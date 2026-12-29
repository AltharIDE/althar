import { spawnSync } from 'node:child_process'
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import { getPriority, setPriority, tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { assert, beforeAll, describe, it } from '@effect/vitest'
import { Deferred, Effect, Exit, Fiber, Scope, Stream } from 'effect'
import { until } from '@althar/testing/effect'

import { connect } from '../../src/connection/agentConnection'
import { AgentExited, AgentStartFailed } from '../../src/failures/errors'
import { keeper } from '../../src/processes/keeper'
import {
  adapterNode,
  asNode,
  BACKGROUND,
  type CapturedFrame,
  childEnvironment,
  environmentDigest,
  spawnOwned,
} from '../../src/processes/process'
import { unixTrees } from '../../src/processes/processTrees'
import { agents } from '../../src/registry/registry'
import { fakeAgentMain, scenarios } from '../../src/testing'
import { text } from '../contract'
import { ownTemp } from '../ownTemp'

/** Where the processes run: the system's temporary folder, which every system has, as `/tmp` isn't on Windows. */
const here = tmpdir()
/** Stopping a process group is POSIX's: Windows has none, and how Althar stops an agent there is still to come. */
const windows = process.platform === 'win32'

/** Whether this system lets a process set priorities: it does, but inside a sandbox that forbids it. */
const lowers = (() => {
  try {
    setPriority(0, getPriority())
    return true
  } catch {
    return false
  }
})()
/** A command for any system: Node, running `script`. */
const onNode = (script: string) => ({ command: process.execPath, args: ['-e', script] })

const fakeProcess = { _tag: 'Process' as const, spec: { command: 'bun', args: [fakeAgentMain] }, cwd: here }
const reject = () => Effect.succeed({ decision: 'reject' as const })

const isAlive = (pid: number) => {
  try {
    process.kill(pid, 0)
    // Some container init processes leave a reparented child as a zombie.
    if (process.platform === 'linux' && readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ').at(-1)?.startsWith('Z')) return false
    return true
  } catch {
    return false
  }
}

/** Whether a process is gone within a second: one Althar did not start is reaped by the OS, in its own time. */
/** Waits until the process is gone (@althar/testing), and says it is. */
const goneSoon = (pid: number) =>
  Effect.map(
    until(
      Effect.sync(() => isAlive(pid)),
      (alive) => !alive,
    ),
    (alive) => !alive,
  )

describe('the process transport', () => {
  // On Windows the first process spawned builds the keeper it runs under with the .NET compiler, once for the machine,
  // which takes seconds; built first, so each test times only its own work.
  beforeAll(async () => {
    if (windows) await Effect.runPromise(keeper())
  })

  it.live.skipIf(windows)('stops a process even when its start-time lookup fails after spawn', () =>
    Effect.gen(function* () {
      let pid = 0
      const opened = yield* Effect.exit(
        Effect.scoped(
          spawnOwned(onNode('setInterval(() => {}, 1000)'), here, {
            trees: {
              ...unixTrees,
              startedAt: (started) =>
                Effect.sync(() => {
                  pid = started
                  throw new Error('start time lookup failed')
                }),
            },
          }),
        ),
      )
      assert.isTrue(Exit.isFailure(opened))
      assert.isAbove(pid, 0)
      assert.isFalse(isAlive(pid))
    }),
  )

  it.live.skipIf(windows)('stops a group when the effect that started it times out', () =>
    Effect.gen(function* () {
      const pids: Array<number> = []
      const result = yield* Effect.exit(
        Effect.scoped(
          Effect.gen(function* () {
            const owned = yield* spawnOwned({ command: '/bin/sh', args: ['-c', 'sleep 30 & echo $!; wait'] }, here, {
              stopWithOwner: true,
            })
            const { value } = yield* Effect.promise(() => owned.stdout.getReader().read())
            const child = Number(new TextDecoder().decode(value).trim())
            assert.isAbove(child, 0)
            pids.push(owned.pid, child)
            yield* Effect.never.pipe(Effect.timeout('50 millis'))
          }),
        ),
      )
      assert.isTrue(Exit.isFailure(result))
      assert.lengthOf(pids, 2)
      for (const pid of pids) assert.isTrue(yield* goneSoon(pid))
    }),
  )

  it.live.skipIf(windows)('stops a run and its child when the launcher is killed without running finalizers', () =>
    Effect.gen(function* () {
      const module = fileURLToPath(new URL('../../src/processes/process.ts', import.meta.url))
      const owner = spawnSync(
        'bun',
        [
          '-e',
          `
          import { Effect } from 'effect'
          import { spawnOwned } from ${JSON.stringify(module)}
          await Effect.runPromise(Effect.scoped(Effect.gen(function* () {
            const owned = yield* spawnOwned(
              { command: '/bin/sh', args: ['-c', 'sleep 30 & echo $!; wait'] },
              process.cwd(),
              { stopWithOwner: true },
            )
            const { value } = yield* Effect.promise(() => owned.stdout.getReader().read())
            console.log(owned.pid, new TextDecoder().decode(value).trim())
            process.kill(process.pid, 'SIGKILL')
          })))
        `,
        ],
        { cwd: import.meta.dirname, encoding: 'utf8', timeout: 8000 },
      )
      const [group, child] = owner.stdout.trim().split(/\s+/).map(Number)
      assert.isAbove(group ?? 0, 0, owner.stderr)
      try {
        assert.strictEqual(owner.signal, 'SIGKILL')
        assert.isAbove(child ?? 0, 0)
        assert.isTrue(yield* goneSoon(group!))
        assert.isTrue(yield* goneSoon(child!))
      } finally {
        yield* unixTrees.signal(group!, 'SIGKILL')
      }
    }),
  )

  it.live('runs a turn with the agent as a process it owns, and records what it started', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const connection = yield* connect({ transport: fakeProcess, onPermission: reject })
        assert.isAbove(connection.process?.pid ?? 0, 0)
        assert.match(connection.process?.environmentDigest ?? '', /^[0-9a-f]{64}$/)
        // `ps` says when it started; Windows has no `ps`.
        if (!windows) assert.isFalse(Number.isNaN(Date.parse(connection.process?.osStartedAt ?? '')))
        const session = yield* connection.newSession({ cwd: here, mode: 'ask' })
        assert.strictEqual(text(yield* Stream.runCollect(session.prompt(scenarios.hello))), 'Hello')
      }),
    ),
  )

  it.live('captures the raw protocol in both directions, in order', () =>
    Effect.gen(function* () {
      const frames: Array<CapturedFrame> = []
      yield* Effect.scoped(
        Effect.gen(function* () {
          const connection = yield* connect({ transport: { ...fakeProcess, capture: (frame) => frames.push(frame) }, onPermission: reject })
          const session = yield* connection.newSession({ cwd: here, mode: 'ask' })
          yield* Stream.runCollect(session.prompt(scenarios.hello))
        }),
      )
      assert.deepStrictEqual(
        frames.map((frame) => frame.sequence),
        frames.map((_, index) => index + 1),
      )
      const decoded = frames.map((frame) => [frame.direction, new TextDecoder().decode(frame.bytes)] as const)
      assert.isTrue(decoded[0]?.[0] === 'to_agent' && decoded[0][1].includes('"initialize"'))
      assert.isTrue(decoded.some(([direction, body]) => direction === 'from_agent' && body.includes('agent_message_chunk')))
    }),
  )

  it.live('says the agent has gone when its process exits mid-turn', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const connection = yield* connect({ transport: fakeProcess, onPermission: reject })
        const session = yield* connection.newSession({ cwd: here, mode: 'ask' })
        const error = yield* Effect.flip(Stream.runCollect(session.prompt(scenarios.exit)))
        assert.instanceOf(error, AgentExited)
        assert.strictEqual((error as AgentExited).code, 3)
        assert.deepStrictEqual(yield* connection.closed, { code: 3, signal: null })
      }),
    ),
  )

  it.live('keeps a question waiting when the agent that asked it goes', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const asked = yield* Deferred.make<void>()
        const answered = yield* Deferred.make<void>()
        let dropped = false
        const connection = yield* connect({
          transport: fakeProcess,
          onPermission: reject,
          onQuestion: () =>
            Deferred.succeed(asked, undefined).pipe(
              Effect.andThen(Deferred.await(answered)),
              Effect.as({ action: 'cancel' as const }),
              Effect.onInterrupt(() => Effect.sync(() => (dropped = true))),
            ),
        })
        const session = yield* connection.newSession({ cwd: here, mode: 'ask' })
        const turn = yield* Effect.forkChild(Effect.flip(Stream.runCollect(session.prompt(scenarios.question))))
        yield* Deferred.await(asked)
        process.kill(connection.process?.pid ?? 0, 'SIGKILL')
        assert.instanceOf(yield* Fiber.join(turn), AgentExited)
        yield* connection.closed
        yield* Effect.sleep('50 millis')
        // Its going is not its taking the question back: whoever asked through Althar lets it go.
        assert.isFalse(dropped)
        yield* Deferred.succeed(answered, undefined)
      }),
    ),
  )

  it.live.skipIf(windows)('stops the whole process group when the scope closes, and says how', () =>
    Effect.gen(function* () {
      const scope = yield* Scope.make()
      const connection = yield* Scope.provide(scope)(connect({ transport: fakeProcess, onPermission: reject }))
      const pid = connection.process?.pid ?? 0
      assert.isTrue(isAlive(pid))
      yield* Scope.close(scope, Exit.void)
      assert.isFalse(isAlive(pid))
      assert.deepStrictEqual(yield* connection.process?.stopped ?? Effect.die('no process'), { signal: 'SIGTERM', survivors: false })
    }),
  )

  it.live("runs agents' work in the background, and the rest as it starts", () =>
    Effect.scoped(
      Effect.gen(function* () {
        const set: Array<readonly [number, number]> = []
        const prioritize = (pid: number, priority: number) => void set.push([pid, priority])
        const agent = yield* spawnOwned(onNode(''), here, { background: true, prioritize })
        const run = yield* spawnOwned(onNode(''), here, { prioritize })
        yield* Deferred.await(agent.exited)
        yield* Deferred.await(run.exited)
        assert.deepStrictEqual(set, [[agent.pid, BACKGROUND]])
      }),
    ),
  )

  it.live.runIf(lowers)('lowers what an agent starts with it, on the system itself', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // It asks for a moment's start, then says the priority it and what it starts run at.
        const owned = yield* spawnOwned(
          onNode(
            "setTimeout(() => { const child = require('node:child_process').execFileSync(process.execPath, ['-e', 'process.stdout.write(String(require(\\'node:os\\').getPriority()))']); process.stdout.write(require('node:os').getPriority() + ' ' + child) }, 200)",
          ),
          here,
          { background: true },
        )
        const printed = yield* Effect.promise(() => new Response(owned.stdout).text())
        assert.strictEqual(printed, `${BACKGROUND} ${BACKGROUND}`)
      }),
    ),
  )

  it.live('keeps what a process printed though it exited before it was read, every time', () =>
    Effect.scoped(
      Effect.gen(function* () {
        for (let n = 0; n < 20; n += 1) {
          const owned = yield* spawnOwned(onNode("process.stdout.write('done\\n'); process.exitCode = 3"), here)
          assert.strictEqual((yield* Deferred.await(owned.exited)).code, 3)
          const printed = yield* Effect.promise(() => new Response(owned.stdout).text())
          assert.strictEqual(printed, 'done\n')
        }
      }),
    ),
  )

  it.live.skipIf(windows)('gives a process that asks a temporary folder of its own, and removes it once it has stopped', () =>
    Effect.gen(function* () {
      const scope = yield* Scope.make()
      const owned = yield* Scope.provide(scope)(
        spawnOwned(
          { command: '/bin/sh', args: ['-c', 'echo "$TMPDIR $TEMP $TMP" >&2; touch "$TMPDIR/unpacked"; sleep 30'], privateTemp: true },
          '/tmp',
        ),
      )
      const temp = owned.temp ?? ''
      assert.match(temp, /althar-agent-/)
      yield* until(
        Effect.sync(() => existsSync(join(temp, 'unpacked'))),
        Boolean,
      )
      assert.strictEqual(owned.stderrTail().trim(), `${temp} ${temp} ${temp}`)
      yield* Scope.close(scope, Exit.void)
      assert.isFalse(existsSync(temp))
      // One that doesn't ask shares Althar's.
      const shared = yield* Effect.scoped(spawnOwned({ command: '/bin/sh', args: ['-c', 'exit 0'] }, '/tmp'))
      assert.isUndefined(shared.temp)
    }),
  )

  // Windows holds a folder a moment after a process has gone; here, one in it can't be written to.
  it.live.skipIf(windows || process.getuid?.() === 0)(
    'says it has stopped all the same where its temporary folder can’t be removed yet, and leaves the folder',
    () =>
      Effect.gen(function* () {
        const scope = yield* Scope.make()
        const owned = yield* Scope.provide(scope)(spawnOwned({ command: '/bin/sh', args: ['-c', 'sleep 30'], privateTemp: true }, '/tmp'))
        const temp = owned.temp ?? ''
        const held = join(temp, 'held')
        mkdirSync(held)
        writeFileSync(join(held, 'open'), '')
        chmodSync(held, 0o555)
        yield* Scope.close(scope, Exit.void)
        const stopped = yield* Deferred.isDone(owned.stopped)
        const stayed = existsSync(join(held, 'open'))
        chmodSync(held, 0o755)
        rmSync(temp, { recursive: true, force: true })
        assert.isTrue(stopped)
        assert.isTrue(stayed)
      }),
  )

  it.live('removes the temporary folder of a command that never started', () =>
    Effect.acquireUseRelease(
      Effect.sync(ownTemp),
      ({ folder }) =>
        Effect.gen(function* () {
          yield* Effect.flip(Effect.scoped(spawnOwned({ command: 'althar-no-such-agent', args: [], privateTemp: true }, here)))
          assert.deepStrictEqual(readdirSync(folder), [])
        }),
      ({ restore }) => Effect.sync(restore),
    ),
  )

  it.live('fails to start a command that does not exist', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const error = yield* Effect.flip(spawnOwned({ command: 'althar-no-such-agent', args: [] }, here))
        assert.instanceOf(error, AgentStartFailed)
      }),
    ),
  )

  it.live.skipIf(windows)('kills a process that ignores TERM once the grace period ends', () =>
    Effect.gen(function* () {
      const scope = yield* Scope.fork(yield* Effect.scope)
      const ready = yield* Deferred.make<void>()
      const owned = yield* Scope.provide(scope)(
        spawnOwned(onNode("process.on('SIGTERM', () => {}); console.error('ready'); setInterval(() => {}, 1000)"), here, {
          grace: '200 millis',
          stderr: () => Deferred.doneUnsafe(ready, Effect.void),
        }),
      )
      yield* Deferred.await(ready)
      yield* Scope.close(scope, Exit.void)
      assert.isFalse(isAlive(owned.pid))
      assert.deepStrictEqual(yield* Deferred.await(owned.stopped), { signal: 'SIGKILL', survivors: false })
      assert.strictEqual(owned.stderrTail().trim(), 'ready')
    }).pipe(Effect.scoped),
  )

  it.live.skipIf(windows)('stops what an agent left running after it exited', () =>
    Effect.gen(function* () {
      const scope = yield* Scope.make()
      const owned = yield* Scope.provide(scope)(spawnOwned({ command: '/bin/sh', args: ['-c', 'sleep 30 & echo $! >&2'] }, '/tmp'))
      yield* Deferred.await(owned.exited)
      yield* Effect.sleep('50 millis')
      const orphan = Number(owned.stderrTail().trim())
      assert.isTrue(isAlive(orphan))
      yield* Scope.close(scope, Exit.void)
      assert.isTrue(yield* goneSoon(orphan))
      assert.deepStrictEqual(yield* Deferred.await(owned.stopped), { signal: 'SIGTERM', survivors: false })
    }),
  )

  it.live('reads a character its stderr came cut in two whole, and says one never finished as such', () =>
    Effect.gen(function* () {
      const heard: Array<string> = []
      const half = yield* Deferred.make<void>()
      const ended = yield* Deferred.make<void>()
      // The second half goes only once the first was read, so they never come as one chunk.
      const owned = yield* spawnOwned(
        onNode(
          `const e = Buffer.from('é'); process.stderr.write(Buffer.concat([Buffer.from('caf'), e.subarray(0, 1)])); process.stdin.once('data', () => process.stderr.write(Buffer.concat([e.subarray(1), Buffer.from('!'), e.subarray(0, 1)]), () => process.exit(0)))`,
        ),
        here,
        {
          stderr: (chunk, _, over) => {
            heard.push(chunk)
            Deferred.doneUnsafe(over === true ? ended : half, Effect.void)
          },
        },
      )
      yield* Deferred.await(half)
      yield* Effect.promise(() => owned.stdin.getWriter().write(new TextEncoder().encode('go\n')))
      yield* Deferred.await(ended)
      assert.deepStrictEqual(heard, ['caf', 'é!', '\ufffd', ''])
      assert.strictEqual(owned.stderrTail(), 'café!\ufffd')
    }).pipe(Effect.scoped),
  )

  it.live('hands on what the process writes to stderr as it comes, with its pid, for the app’s log, and says when it ends', () =>
    Effect.gen(function* () {
      const heard: Array<readonly [string, number, boolean]> = []
      const scope = yield* Scope.make()
      const owned = yield* Scope.provide(scope)(
        spawnOwned(onNode("process.stderr.write('one\\n'); process.stderr.write('two')"), here, {
          stderr: (chunk, pid, ended) => heard.push([chunk, pid, ended === true]),
        }),
      )
      yield* Deferred.await(owned.exited)
      yield* Effect.sleep('50 millis')
      yield* Scope.close(scope, Exit.void)
      assert.strictEqual(heard.map(([chunk]) => chunk).join(''), 'one\ntwo')
      assert.isTrue(heard.every(([, pid]) => pid === owned.pid))
      // Once, last, with nothing: its last words, with no newline after them, can go.
      assert.deepStrictEqual(
        heard.filter(([, , ended]) => ended),
        [['', owned.pid, true]],
      )
      assert.isTrue(heard.at(-1)?.[2])
      // It is still kept for an error, too.
      assert.strictEqual(owned.stderrTail(), 'one\ntwo')
    }),
  )

  it.live.skipIf(windows)('stops an adapter on a Node of its own, and all it started, though it ignores TERM', () =>
    Effect.gen(function* () {
      // A Node at a path of its own, as the app ships one: not the binary the runtime runs on.
      const node = join(mkdtempSync(join(tmpdir(), 'althar-node-')), 'node')
      symlinkSync(process.execPath, node)
      const adapter = [
        "process.on('SIGTERM', () => {})",
        "const started = require('node:child_process').spawn('sleep', ['30'])",
        'process.stderr.write(`${started.pid}\\n`)',
        "process.stdout.write(String(process.env.ELECTRON_RUN_AS_NODE ?? 'none'))",
        'setInterval(() => {}, 1000)',
      ].join(';')
      const scope = yield* Scope.make()
      const owned = yield* Scope.provide(scope)(
        spawnOwned({ command: node, args: ['-e', adapter], env: { ALTHAR_NODE: node } }, here, { grace: '200 millis' }),
      )
      const reader = owned.stdout.getReader()
      const said = new TextDecoder().decode((yield* Effect.promise(() => reader.read())).value)
      reader.releaseLock()
      yield* until(
        Effect.sync(() => owned.stderrTail()),
        (tail) => tail !== '',
      )
      const started = Number(owned.stderrTail().trim())
      assert.strictEqual(said, 'none')
      assert.isTrue(isAlive(started))
      yield* Scope.close(scope, Exit.void)
      assert.isFalse(isAlive(owned.pid))
      assert.isTrue(yield* goneSoon(started))
      assert.deepStrictEqual(yield* Deferred.await(owned.stopped), { signal: 'SIGKILL', survivors: false })
      assert.deepStrictEqual(yield* Deferred.await(owned.exited), { code: null, signal: 'SIGKILL' })
    }),
  )

  it.live('has nothing to stop when the group has already gone', () =>
    Effect.gen(function* () {
      const scope = yield* Scope.make()
      const owned = yield* Scope.provide(scope)(spawnOwned(onNode(''), here))
      yield* Deferred.await(owned.exited)
      yield* Effect.sleep('50 millis')
      yield* Scope.close(scope, Exit.void)
      assert.deepStrictEqual(yield* Deferred.await(owned.stopped), { signal: 'none', survivors: false })
    }),
  )

  it.live('runs a spec where it says it lives, with the cwd and environment it assembled', () =>
    Effect.gen(function* () {
      const said: Array<{ cwd?: string; env: Readonly<Record<string, string | undefined>> }> = []
      const spec = {
        command: 'nowhere',
        args: [] as ReadonlyArray<string>,
        onDevice: (at: { cwd?: string; env: Readonly<Record<string, string | undefined>> }) => {
          said.push(at)
          return {
            ...onNode(
              "setTimeout(() => process.stdout.write(`${require('node:fs').realpathSync(process.cwd())}|${process.env.SMOKE}`), 100)",
            ),
            env: { SMOKE: 'yes' },
            inheritEnv: ['DBUS_SESSION_BUS_ADDRESS'],
          }
        },
      }
      const scope = yield* Scope.make()
      const owned = yield* Scope.provide(scope)(spawnOwned(spec, here))
      const reader = owned.stdout.getReader()
      let text = ''
      for (;;) {
        const { done, value } = yield* Effect.promise(() => reader.read())
        if (done) break
        text += new TextDecoder().decode(value)
      }
      yield* Scope.close(scope, Exit.void)
      assert.strictEqual(text, `${realpathSync(here)}|yes`)
      assert.strictEqual(said[0]?.cwd, here)
      assert.strictEqual(said[0]?.env.SMOKE, undefined)
    }),
  )
})

describe('childEnvironment', () => {
  const parent = {
    PATH: '/usr/bin',
    HOME: '/Users/someone',
    LC_ALL: 'C',
    HTTPS_PROXY: 'http://proxy',
    ANTHROPIC_API_KEY: 'test-key',
    OPENAI_API_KEY: 'test-key',
    CLAUDE_CONFIG_DIR: '/tmp/claude',
    ALTHAR_DATABASE: '/tmp/althar.db',
  }

  it('passes on only the allowlist, what the agent names, and its own variables', () => {
    assert.deepStrictEqual(
      childEnvironment(
        { command: 'agent', args: [], inheritEnv: ['CLAUDE_CONFIG_DIR'], env: { MODE: 'x', PATH: '/opt/bin' } },
        parent,
        false,
      ),
      {
        PATH: '/opt/bin',
        HOME: '/Users/someone',
        LC_ALL: 'C',
        HTTPS_PROXY: 'http://proxy',
        CLAUDE_CONFIG_DIR: '/tmp/claude',
        MODE: 'x',
      },
    )
  })

  it('passes the base URLs through when set, and nothing when not, keeping provider keys out', () => {
    const spec = { command: 'agent', args: [] }
    assert.deepStrictEqual(
      childEnvironment(
        spec,
        { ...parent, ANTHROPIC_BASE_URL: 'http://127.0.0.1:8787', OPENAI_BASE_URL: 'http://127.0.0.1:8787/v1' },
        false,
      ),
      {
        PATH: '/usr/bin',
        HOME: '/Users/someone',
        LC_ALL: 'C',
        HTTPS_PROXY: 'http://proxy',
        ANTHROPIC_BASE_URL: 'http://127.0.0.1:8787',
        OPENAI_BASE_URL: 'http://127.0.0.1:8787/v1',
      },
    )
    const bare = childEnvironment(spec, parent, false)
    assert.ok(!('ANTHROPIC_BASE_URL' in bare) && !('OPENAI_BASE_URL' in bare))
  })

  it('inherits the person’s code-host sign-ins and SSH agent, while provider keys stay out', () => {
    const signIns = {
      GH_TOKEN: 'test-gh',
      GITHUB_TOKEN: 'test-github',
      GH_ENTERPRISE_TOKEN: 'test-enterprise',
      GLAB_TOKEN: 'test-glab',
      GITLAB_TOKEN: 'test-gitlab',
      GH_CONFIG_DIR: '/tmp/gh',
      GLAB_CONFIG_DIR: '/tmp/glab',
      SSH_AUTH_SOCK: '/tmp/ssh-agent',
      SSH_AGENT_PID: '123',
      GIT_SSH_COMMAND: 'ssh -F /tmp/config',
      GIT_CONFIG_GLOBAL: '/tmp/gitconfig',
    }
    assert.deepStrictEqual(
      childEnvironment(
        { command: 'agent', args: [] },
        {
          ...signIns,
          ANTHROPIC_API_KEY: 'not-inherited',
          OPENAI_API_KEY: 'not-inherited',
          ALTHAR_DATABASE: '/private/db',
        },
        false,
      ),
      signIns,
    )
  })

  it('runs the bundled adapters on the Node the app names, else on the binary it runs on', () => {
    assert.strictEqual(
      adapterNode({ ALTHAR_NODE: '/Applications/Althar.app/Contents/Resources/node/bin/node' }),
      '/Applications/Althar.app/Contents/Resources/node/bin/node',
    )
    assert.strictEqual(adapterNode({}), process.execPath)
    assert.strictEqual(adapterNode({ ALTHAR_NODE: '' }), process.execPath)
  })

  it('never tells the Node the app ships to run as Electron, even under Electron', () => {
    const node = '/Applications/Althar.app/Contents/Resources/node/bin/node'
    const spec = agents['claude-code'].launch(node)
    assert.strictEqual(spec.command, node)
    assert.isUndefined(childEnvironment(spec, { ELECTRON_RUN_AS_NODE: '1' }, true).ELECTRON_RUN_AS_NODE)
    assert.deepStrictEqual(asNode(spec, true), {})
  })

  it("runs Electron's own binary as Node", () => {
    assert.strictEqual(childEnvironment({ command: process.execPath, args: [] }, {}, true).ELECTRON_RUN_AS_NODE, '1')
    assert.isUndefined(childEnvironment({ command: 'opencode', args: [] }, {}, true).ELECTRON_RUN_AS_NODE)
    assert.isUndefined(childEnvironment({ command: process.execPath, args: [] }, {}, false).ELECTRON_RUN_AS_NODE)
    // The sign-in check runs the same binary, with the same flag.
    assert.deepStrictEqual(asNode({ command: process.execPath, args: [] }, true), { ELECTRON_RUN_AS_NODE: '1' })
    assert.deepStrictEqual(asNode({ command: 'claude', args: [] }, true), {})
  })

  it('digests an environment whatever order it is in', () => {
    assert.strictEqual(environmentDigest({ A: '1', B: '2' }), environmentDigest({ B: '2', A: '1' }))
    assert.notStrictEqual(environmentDigest({ A: '1' }), environmentDigest({ A: '2' }))
  })
})
