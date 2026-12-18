import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { userInfo } from 'node:os'
import { join, resolve } from 'node:path'

import { Agents } from '@althar/runtime'
import { agents } from '@althar/provider-adapters'
import { fakeAgent } from '@althar/provider-adapters/testing'
import { apiClient, inspectSshHost, openSshConnection } from '@althar/transport-node'
import { until } from '@althar/testing/effect'
import { assert, it } from '@effect/vitest'
import { Deferred, Effect, Layer } from 'effect'

import { initializeWorkspace, serveWorkspace, type WorkspaceReady } from '../../src/workspace/workspace'
import { parseOptions } from '../../src/config/options'
import { temporary } from '../support'

const quote = (text: string) => `'${text.replaceAll("'", "'\\''")}'`
const portNumber = () =>
  new Promise<number>((resolve, reject) => {
    const server = createServer()
    server.once('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      if (address === null || typeof address === 'string') {
        server.close()
        reject(new Error('No test port'))
        return
      }
      server.close((error) => (error == null ? resolve(address.port) : reject(error)))
    })
  })

it.live('uses real OpenSSH with pinned keys, preserves host state after disconnect and rejects changed host keys and workspaces', () =>
  Effect.scoped(
    Effect.gen(function* () {
      // This daemon uses only fixture keys. Container root ownership may be anonymized; StrictModes is off only on this isolated test daemon.
      const root = temporary(process.cwd())
      chmodSync(root, 0o700)
      const profile = join(root, "profile '$literal")
      const repo = join(root, 'repo')
      execFileSync('git', ['init', '-b', 'main', repo], { stdio: 'ignore' })
      execFileSync(
        'git',
        ['-c', 'user.name=SSH Fixture', '-c', 'user.email=balazs@otakomaiya.com', 'commit', '--allow-empty', '-m', 'Initial'],
        { cwd: repo, stdio: 'ignore' },
      )
      const options = parseOptions(['init', '--profile', profile, '--key-file', join(root, 'keys/master'), '--project', repo], {}, root)
      let waiting = false
      let released = false
      const dependencies = {
        agents: Layer.succeed(
          Agents,
          Agents.from([
            {
              definition: {
                ...agents.codex,
                modes: { ask: 'ask', readOnly: 'read-only', reader: 'read-only' },
                options: { mode: 'mode', model: 'model', effort: 'effort' },
                name: 'SSH fixture',
                signIn: {
                  status: () => ({ command: process.execPath, args: ['-e', 'process.stdout.write("signed-in")'] }),
                  read: () => true,
                  paidBy: () => 'plan',
                  login: 'fixture-only',
                },
                home: { variable: 'SSH_FIXTURE_HOME', usual: () => join(root, 'provider'), shared: () => [] },
                skills: null,
              },
              transport: () => ({
                _tag: 'InProcess',
                agent: fakeAgent({
                  holds: {
                    has: (marker) => marker === '[answers-after:5s]',
                    open: () => {
                      released = true
                    },
                    opened: () => {
                      waiting = true
                      return released
                    },
                  },
                }),
              }),
            },
          ]),
        ),
        agentConfigs: { homeDir: root, folder: join(root, 'agent-sync') },
      }
      const initialized = yield* initializeWorkspace(options, dependencies)
      const ready = yield* Deferred.make<WorkspaceReady>()
      yield* Effect.forkScoped(serveWorkspace(options, (info) => Effect.asVoid(Deferred.succeed(ready, info)), dependencies))
      yield* Deferred.await(ready)
      for (const name of ['host-key', 'client-key', 'wrong-key'])
        execFileSync('/usr/bin/ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-f', join(root, name)], {
          stdio: 'pipe',
          env: { PATH: '/usr/bin:/bin' },
        })
      const port = yield* Effect.promise(portNumber)
      const config = join(root, 'sshd.conf')
      writeFileSync(
        config,
        `Port ${port}\nListenAddress 127.0.0.1\nHostKey ${join(root, 'host-key')}\nPidFile ${join(root, 'sshd.pid')}\nAuthorizedKeysFile ${join(root, 'client-key.pub')}\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nStrictModes no\nAllowUsers ${userInfo().username}\nLogLevel VERBOSE\n`,
        { mode: 0o600 },
      )
      const sshd = spawn('/usr/sbin/sshd', ['-D', '-e', '-f', config], {
        stdio: ['ignore', 'ignore', 'pipe'],
        env: { PATH: '/usr/bin:/bin' },
      })
      let log = ''
      sshd.stderr.on('data', (bytes: Buffer) => {
        log = (log + bytes.toString('utf8')).slice(-16_384)
      })
      const closed = new Promise<void>((done) => {
        sshd.once('close', () => done())
        sshd.once('error', () => done())
      })
      yield* Effect.addFinalizer(() =>
        Effect.promise(async () => {
          sshd.kill('SIGTERM')
          await closed
        }),
      )
      yield* until(
        Effect.sync(() => {
          if (sshd.exitCode !== null) throw new Error(log)
          return log.includes('Server listening')
        }),
        Boolean,
      )
      const knownHosts = join(root, 'known_hosts')
      const pinned = (name: string) => `[127.0.0.1]:${port} ${readFileSync(join(root, `${name}.pub`), 'utf8')}`
      writeFileSync(knownHosts, pinned('host-key'), { mode: 0o600 })
      const sshConfig = join(root, 'ssh.conf')
      writeFileSync(
        sshConfig,
        `Host fixture\n  HostName 127.0.0.1\n  Port ${port}\n  User ${userInfo().username}\n  IdentityFile ${join(root, 'client-key')}\n  IdentitiesOnly yes\n  UserKnownHostsFile ${knownHosts}\n  GlobalKnownHostsFile /dev/null\n`,
        { mode: 0o600 },
      )
      const launcher = join(root, "launcher '$literal")
      writeFileSync(launcher, `#!/bin/sh\nexec ${quote(process.execPath)} ${quote(resolve('dist/althar-host.js'))} "$@"\n`, { mode: 0o700 })
      const target = { target: 'fixture', launcher, profile, configFile: sshConfig }
      const status = yield* inspectSshHost(target, { environment: { PATH: '/usr/bin:/bin', HOME: root } }).pipe(
        Effect.mapError((error) => new Error(`${error.reason}\n${log}`)),
      )
      assert.strictEqual(status.workspaceId, initialized.workspaceId)
      const connect = Effect.scoped(
        Effect.gen(function* () {
          const connection = yield* openSshConnection(
            { ...target, workspaceId: initialized.workspaceId },
            { environment: { PATH: '/usr/bin:/bin', HOME: root } },
          )
          const { api, info } = yield* apiClient(connection)
          assert.strictEqual(info.identity.role, 'socket')
          assert.strictEqual((yield* api.ListProjects()).projects.length, 1)
          assert.strictEqual(
            (yield* Effect.flip(api.Answer({ commandId: `cmd_${'1'.repeat(32)}`, attentionId: 'none', decision: 'allow' }))).reason,
            'PersonRequired',
          )
          return info.identity
        }),
      )
      assert.deepStrictEqual(yield* connect, yield* connect)
      const connection = () =>
        Effect.gen(function* () {
          return yield* apiClient(
            yield* openSshConnection(
              { ...target, workspaceId: initialized.workspaceId },
              { environment: { PATH: '/usr/bin:/bin', HOME: root } },
            ),
          )
        })
      const task = yield* Effect.scoped(
        Effect.gen(function* () {
          const { api } = yield* connection()
          const projectId = initialized.projects[0]!
          const task = yield* api.CreateTask({ commandId: `cmd_${'2'.repeat(32)}`, projectId, title: 'Independent SSH work' })
          yield* api.StartSession({ commandId: `cmd_${'3'.repeat(32)}`, threadId: task.threadId, agentId: 'codex' })
          yield* until(api.GetThread({ threadId: task.threadId }), (snapshot) => snapshot.session !== null && !snapshot.session.turnRunning)
          yield* api.Send({
            commandId: `cmd_${'4'.repeat(32)}`,
            threadId: task.threadId,
            body: '[answers-after:5s]',
            disposition: 'after_current',
          })
          yield* until(
            Effect.sync(() => waiting),
            Boolean,
          )
          return task
        }),
      )
      yield* Effect.scoped(
        Effect.gen(function* () {
          const { api } = yield* connection()
          assert.isTrue((yield* api.GetThread({ threadId: task.threadId })).session?.turnRunning)
          released = true
          const finished = yield* until(
            api.GetThread({ threadId: task.threadId }),
            (snapshot) =>
              snapshot.session !== null &&
              !snapshot.session.turnRunning &&
              snapshot.items.some((item) => item.kind === 'agent_message' && item.content.text.startsWith('Looked into it:')),
          )
          assert.strictEqual(finished.task.title, 'Independent SSH work')
          yield* api.StopSession({ commandId: `cmd_${'5'.repeat(32)}`, threadId: task.threadId })
        }),
      )
      const wrongWorkspace = yield* Effect.scoped(
        Effect.flip(
          openSshConnection({ ...target, workspaceId: `home_${'9'.repeat(32)}` }, { environment: { PATH: '/usr/bin:/bin', HOME: root } }),
        ),
      )
      assert.strictEqual(wrongWorkspace.reason, 'HomeMismatch')
      writeFileSync(knownHosts, pinned('wrong-key'))
      const refused = yield* Effect.flip(inspectSshHost(target, { environment: { PATH: '/usr/bin:/bin', HOME: root } }))
      assert.strictEqual(refused.reason, 'SshHostKeyRejected')
    }),
  ),
)
