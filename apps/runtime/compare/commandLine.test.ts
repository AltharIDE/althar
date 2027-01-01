import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { API_VERSION } from '@althar/contracts'
import { apiClient, openLocalConnection } from '@althar/transport-node'
import { assert, beforeAll, describe, it } from '@effect/vitest'
import { Effect, type Scope } from 'effect'

import { startHost } from '../../../packages/runtime/src/host'
import { Secrets } from '../../../packages/runtime/src/connections/secrets'
import { fakeAgents } from '../../../packages/runtime/tests/support/support'
import { folder } from './folders'

/*
 * `althar` in Rust (crates/cli) held to apps/cli's: both given the same arguments, the same words typed and the same signals,
 * on one workspace that runs, and what each writes, where, and what it ends with compared. It builds both, unless
 * ALTHAR_COMMAND_LINE names the Rust one built already.
 */

const root = join(import.meta.dirname, '../../..')
const windows = process.platform === 'win32'
const CLI = join(root, 'apps/cli')
const rust = process.env.ALTHAR_COMMAND_LINE ?? join(root, 'target/debug', windows ? 'althar.exe' : 'althar')
const programs = {
  TypeScript: [process.execPath, join(CLI, 'dist/althar.js')],
  Rust: [rust],
} as const
type Name = keyof typeof programs

beforeAll(() => {
  execFileSync(process.execPath, [join(CLI, 'node_modules/vite-plus/bin/vp'), 'build'], {
    cwd: CLI,
    stdio: ['ignore', 'ignore', 'inherit'],
  })
  if (process.env.ALTHAR_COMMAND_LINE === undefined)
    execFileSync('cargo', ['build', '--locked', '-p', 'althar-cli'], { cwd: root, stdio: ['ignore', 'ignore', 'inherit'] })
})

interface Ended {
  readonly code: number | string | null
  readonly out: string
  readonly err: string
}

/** What is done once the program has written `after`: words typed, the input ended, or a signal sent. */
type Act = { readonly after: string | RegExp } & (
  | { readonly types: string }
  | { readonly ends: true }
  | { readonly signal: NodeJS.Signals }
  | { readonly does: () => Promise<void> }
)

const WITHIN = 60_000

const runs = (name: Name, args: ReadonlyArray<string>, acts: ReadonlyArray<Act> = [], home = folder('cli-home')): Promise<Ended> =>
  new Promise((done, failed) => {
    const [command, ...before] = programs[name]
    const child = spawn(command, [...before, ...args], {
      stdio: 'pipe',
      env: {
        HOME: home,
        USERPROFILE: home,
        PATH: process.env.PATH,
        ...(process.env.SystemRoot === undefined ? {} : { SystemRoot: process.env.SystemRoot }),
      },
    })
    let [out, err] = ['', '']
    const left = [...acts]
    // Each waits for what is written past where the one before found its own.
    let from = 0
    const late = setTimeout(() => {
      child.kill('SIGKILL')
      failed(new Error(`${name}: ${args.join(' ')} waits for ${String(left[0]?.after)}, having said:\n${out}\n${err}`))
    }, WITHIN)
    const goOn = () => {
      for (let next = left[0]; next !== undefined; next = left[0]) {
        const rest = out.slice(from)
        const at = typeof next.after === 'string' ? rest.indexOf(next.after) : rest.search(next.after)
        if (at === -1) return
        from += at + (typeof next.after === 'string' ? next.after.length : 1)
        left.shift()
        if ('types' in next) child.stdin.write(next.types)
        else if ('ends' in next) child.stdin.end()
        else if ('signal' in next) child.kill(next.signal)
        else void next.does()
      }
    }
    child.stdin.on('error', () => undefined)
    child.stdout.on('data', (data: Buffer) => {
      out += data.toString()
      goOn()
    })
    child.stderr.on('data', (data: Buffer) => void (err += data.toString()))
    child.once('error', failed)
    child.once('close', (code, signal) => {
      clearTimeout(late)
      done({ code: code ?? signal, out, err })
    })
    goOn()
  })

/** What a program ended as, but for the ids made as it ran. */
const told = ({ code, out, err }: Ended): Ended => {
  const named = (text: string) => text.replaceAll(/\b(cmd|thr)_[0-9a-f]{32}\b/g, '$1_*')
  return { code, out: named(out), err: named(err) }
}

const both = async (args: ReadonlyArray<string>, acts: ReadonlyArray<Act> = []) => {
  const [typescript, inRust] = [await runs('TypeScript', args, acts), await runs('Rust', args, acts)]
  assert.deepStrictEqual(told(inRust), told(typescript), args.join(' '))
  return inRust
}

const id = (of: string, digit: string) => `${of}_${digit.repeat(32)}`

/** A workspace that runs, its project, and a task of it with nobody on it. */
const workspace: Effect.Effect<
  { readonly profile: string; readonly workspaceId: string; readonly projectId: string; readonly threadId: () => Promise<string> },
  unknown,
  Scope.Scope
> = Effect.gen(function* () {
  const at = folder('cli')
  const [profile, repository] = [join(at, 'profile'), join(at, 'meridian')]
  mkdirSync(profile, { mode: 0o700 })
  execFileSync('git', ['init', '--quiet', '-b', 'main', repository])
  const author = ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test']
  execFileSync('git', ['-C', repository, ...author, 'commit', '--allow-empty', '-qm', 'Start'])
  const host = yield* startHost({
    database: join(profile, 'althar.sqlite'),
    worktreeRoot: join(at, 'worktrees'),
    accountsRoot: join(at, 'accounts'),
    artifactsRoot: join(at, 'artifacts'),
    agentConfigs: { homeDir: at, folder: join(at, 'sync') },
    appVersion: 'test',
    deviceName: 'fixture',
    agents: fakeAgents({}),
    secrets: Secrets.memory(),
  })
  const { projectId } = yield* host.openProject(repository)
  const { workspaceId } = yield* host.listenLocal(profile)
  const { api } = yield* apiClient(yield* openLocalConnection(profile, workspaceId))
  let made = 0
  const threadId = () =>
    Effect.runPromise(
      Effect.map(
        api.CreateTask({ commandId: `cmd_${String(++made).padStart(32, '0')}`, projectId, title: 'Keep working' }),
        (task) => task.threadId,
      ),
    )
  return { profile, workspaceId, projectId, threadId }
})

describe('althar on a workspace', () => {
  it('says what is wrong with what it is given, and ends with 2', async () => {
    const remote = ['--ssh', 'fixture', '--workspace', id('home', '1')]
    const local = ['--profile', '/p']
    for (const args of [
      ['inspect'],
      ['attach'],
      ['inspect', '--profile', 'relative'],
      ['inspect', '--ssh', 'h', ...local],
      ['inspect', '--ssh', 'h', '--ssh', 'h'],
      ['inspect', '--ssh'],
      ['inspect', '--ssh', ' '],
      ['inspect', '--ssh', '--json'],
      ['inspect', '--ssh', 'h', '--json', '--json'],
      ['inspect', '--ssh', 'h', '--unknown', 'x'],
      ['inspect', 'oops'],
      ['inspect', '-p'],
      ['inspect', ...local, '--ssh-config', '/c'],
      ['inspect', ...local, '--workspace', 'wrong'],
      ['inspect', ...local, '--workspace', id('ws', '3')],
      ['inspect', ...local, '--workspace', id('home', '1'), '--home', id('home', '1')],
      ['inspect', ...local, '--thread', id('thr', '2')],
      ['attach', ...remote, '--json', '--thread', id('thr', '2')],
      ['attach', '--ssh', 'h', '--thread', id('thr', '2')],
      ['attach', ...remote],
      ['attach', ...remote, '--thread', 'wrong'],
      ['attach', ...remote, '--thread', id('thr', '2'), '--agent', 'codex'],
      ['attach', ...remote, '--project', id('proj', '3')],
      ['attach', ...remote, '--project', 'wrong', '--task', 'x'],
      ['attach', ...remote, '--project', id('proj', '3'), '--task', 'x', '--command-id', 'wrong'],
    ])
      assert.strictEqual((await both(args)).code, 2, args.join(' '))
  })

  it('says why no workspace is reached by a profile, and ends with 1', async () => {
    const at = folder('cli-profiles')
    const inspect = async (profile: string, ...more: ReadonlyArray<string>) => {
      const ended = await both(['inspect', '--profile', profile, ...more])
      assert.strictEqual(ended.code, 1, profile)
      return ended.err
    }
    const described = (name: string, said: Readonly<Record<string, unknown>> | string, mode = 0o600) => {
      const profile = join(at, name)
      mkdirSync(join(profile, 'api'), { recursive: true, mode: 0o700 })
      const file = join(profile, 'api/endpoint.json')
      const whole = {
        protocol: 1,
        homeId: id('home', '1'),
        apiVersion: API_VERSION,
        address: windows ? `\\\\.\\pipe\\althar-nobody-${process.pid}` : join(at, 'nobody.sock'),
        secret: 'a'.repeat(64),
      }
      writeFileSync(file, typeof said === 'string' ? said : JSON.stringify({ ...whole, ...said }))
      chmodSync(file, mode)
      return profile
    }
    await inspect(join(at, 'nowhere'))
    mkdirSync(join(at, 'quiet'), { mode: 0o700 })
    assert.include(await inspect(join(at, 'quiet')), 'Althar isn’t open on this profile')
    assert.include(await inspect(described('gone', {})), 'Althar isn’t open on this profile')
    await inspect(described('rubbish', 'not JSON'))
    await inspect(described('long', ' '.repeat(16_385)))
    await inspect(described('secretless', { secret: 'short' }))
    await inspect(described('relative', { address: 'here.sock' }))
    await inspect(described('newer', { apiVersion: API_VERSION + 1 }))
    await inspect(described('older', { apiVersion: 1 }))
    await inspect(described('other', {}), '--workspace', id('home', '2'))
    if (!windows) await inspect(described('open', {}, 0o644))
  })

  it('says why no workspace is reached over SSH', async () => {
    const config = join(folder('cli-ssh'), 'config')
    writeFileSync(config, 'Host fixture\n  HostName 127.0.0.1\n  Port 1\n')
    chmodSync(config, 0o600)
    const ssh = ['--ssh', 'fixture', '--ssh-config', config]
    for (const args of [
      ['inspect', ...ssh],
      ['inspect', ...ssh, '--ssh-port', 'x'],
      ['inspect', ...ssh, '--ssh-port', '0'],
      ['inspect', ...ssh, '--remote-profile', 'relative'],
      ['inspect', '--ssh', 'a host'],
      ['attach', ...ssh, '--workspace', id('home', '1'), '--thread', id('thr', '2')],
      ['attach', ...ssh, '--workspace', id('home', '1'), '--thread', id('thr', '2'), '--remote-launcher', 'relative'],
    ])
      assert.strictEqual((await both(args)).code, 1, args.join(' '))
  })

  it.live('inspects a workspace, in words and in JSON', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { profile, workspaceId, projectId } = yield* workspace
        yield* Effect.promise(async () => {
          const said = await both(['inspect', '--profile', profile])
          assert.deepStrictEqual(said, { code: 0, out: `Workspace: ${workspaceId}\n${projectId}: meridian\n`, err: '' })
          await both(['inspect', '--profile', profile, '--workspace', workspaceId])
          const json = ['inspect', '--profile', profile, '--json']
          const [typescript, inRust] = [await runs('TypeScript', json), await runs('Rust', json)]
          assert.deepStrictEqual([inRust.code, inRust.err], [0, ''])
          assert.match(inRust.out, /^\{.*\}\n$/)
          const read = (ended: Ended) => JSON.parse(ended.out) as { info: { identity: Record<string, unknown> } }
          assert.deepStrictEqual(read(inRust), read(typescript))
          assert.strictEqual(read(inRust).info.identity.homeId, workspaceId)
        })
      }),
    ),
  )

  it.live('joins a task, says what it can’t do there, and leaves it as it was however it is left', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { profile, threadId, workspaceId } = yield* workspace
        yield* Effect.promise(async () => {
          const thread = await threadId()
          const attach = ['attach', '--profile', profile, '--thread', thread]
          const here = 'No agent is running.'
          const typed = '\n  \n/help\n/allow yes\n/reject\n/dance\n/model\n/agent\n/interrupt\n/stop\n/quit\nnever read\n'
          const ended = await both([...attach, '--workspace', workspaceId], [{ after: here, types: typed }])
          assert.strictEqual(ended.code, 0)
          assert.include(ended.out, 'can’t answer permissions')
          assert.include(ended.out, 'There is no /dance.')
          // The last line needs no end, and no more of them is a way to leave.
          await both(attach, [
            { after: here, types: '/dance' },
            { after: '', ends: true },
          ])
          for (const signal of windows ? [] : (['SIGINT', 'SIGTERM'] as const))
            assert.strictEqual((await both(attach, [{ after: here, signal }])).code, 0, signal)
          const missing = await both(['attach', '--profile', profile, '--thread', id('thr', '9')])
          assert.strictEqual(missing.code, 1)
          await both(attach, [{ after: here, types: `${'a'.repeat(1024 * 1024 + 1)}\n` }])
        })
      }),
    ),
  )

  it.live('starts a task and talks to its agent, a creation given again the same one', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { profile, projectId } = yield* workspace
        yield* Effect.promise(async () => {
          const session = async (name: Name, digit: string) => {
            const attach = [
              'attach',
              '--profile',
              profile,
              '--project',
              projectId,
              '--task',
              ' Say hello ',
              '--agent',
              'codex',
              '--model',
              'large',
            ]
            const command = ['--command-id', id('cmd', digit)]
            const ended = await runs(
              name,
              [...attach, ...command],
              [
                { after: 'Start on the task.', types: 'hello\n' },
                { after: 'Hello', types: '/model no-such-model\n' },
                { after: /\n! /, types: 'slow\n' },
                { after: 'Starting', types: '/stop\n' },
                { after: here, types: '/quit\n' },
              ],
            )
            const again = await runs(name, [...attach, ...command], [{ after: 'Hello', ends: true }])
            const thread = (said: string) => /thr_[0-9a-f]{32}/.exec(said)?.[0]
            assert.strictEqual(thread(again.out), thread(ended.out), name)
            assert.deepStrictEqual([again.code, again.err], [0, ''], name)
            return ended
          }
          const here = 'No agent is running.'
          const [typescript, inRust] = [await session('TypeScript', '5'), await session('Rust', '6')]
          assert.deepStrictEqual([inRust.code, inRust.err], [typescript.code, typescript.err])
          // How often the thread is read as it goes is each one's own: what was said, in the order it was, is the same.
          const said = ({ out }: Ended) =>
            told({ code: 0, out, err: '' })
              .out.split('\n')
              .filter((line) => line.startsWith('You: ') || line.startsWith('! ') || /Hello|Starting|Creation|Thread/.test(line))
          assert.deepStrictEqual(said(inRust), said(typescript))
        })
      }),
    ),
  )

  it.live('says the workspace went, and ends with 1, where it does', () =>
    Effect.gen(function* () {
      const ended = yield* Effect.scoped(
        Effect.gen(function* () {
          const { profile, threadId } = yield* workspace
          const thread = yield* Effect.promise(threadId)
          const attach = ['attach', '--profile', profile, '--thread', thread]
          let [up, bothUp] = [0, () => {}]
          const there = new Promise<void>((resolve) => void (bothUp = resolve))
          const does = async () => void (++up === 2 && bothUp())
          const acts = [{ after: 'No agent is running.', does }]
          const both = Promise.all([runs('TypeScript', attach, acts), runs('Rust', attach, acts)])
          yield* Effect.promise(() => Promise.race([there, both]))
          return both
        }),
      )
      const [typescript, inRust] = yield* Effect.promise(() => ended)
      assert.deepStrictEqual([inRust.code, told(inRust).out], [typescript.code, told(typescript).out])
      assert.strictEqual(inRust.code, 1)
      // Its watch is ended first, or its connection goes under it: whichever comes first, either says it so.
      const went =
        /^(Interrupted: Althar could not complete this action\.|WorkerReceiveError: The Althar connection closed or sent an invalid message\.)\n$/
      for (const { err } of [typescript, inRust]) assert.match(err, went)
    }),
  )
})
