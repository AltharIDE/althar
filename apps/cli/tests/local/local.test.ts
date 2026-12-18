import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { ApiError } from '@althar/contracts'
import { agents, type AgentDefinition } from '@althar/provider-adapters'
import { codexLikeMeanings, fakeAgent } from '@althar/provider-adapters/testing'
import { Agents } from '@althar/runtime'
import type { Host } from '@althar/runtime/host'
import { removeTreeSync } from '@althar/testing'
import { until } from '@althar/testing/effect'
import { assert, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer, Queue, Stream } from 'effect'

import type { AttachedApi } from '../../src/attachment/attachment'
import { localSession, startLocal } from '../../src/local/local'

/** Claude Code's entry, signed in, led by the scripted fake agent in this process, with no sandbox or service of its own to look for. */
const claude = (home: string): AgentDefinition => {
  const { service: _service, contains: _contains, ready: _ready, upFront: _upFront, ...real } = agents['claude-code']
  return {
    ...real,
    modes: { ask: 'ask', readOnly: 'read-only', reader: 'read-only' },
    options: { mode: 'mode', model: 'model', effort: 'effort' },
    signIn: { status: () => ({ command: 'true', args: [] }), read: () => true, paidBy: () => 'plan', login: real.signIn.login },
    home: { variable: 'ALTHAR_FAKE_HOME', usual: () => home, shared: () => [] },
    permissions: codexLikeMeanings,
    permissionJudge: { sessionMeta: { fake: { tools: [] } } },
  }
}

it.live('opens the folder, starts the task and its agent through the API, and says what happens as the person talks to it', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = mkdtempSync(join(tmpdir(), 'althar-cli-local-'))
      yield* Effect.addFinalizer(() => Effect.sync(() => removeTreeSync(root)))
      const repository = join(root, 'meridian')
      execFileSync('git', ['init', '--quiet', '-b', 'main', repository])
      execFileSync('git', [
        '-C',
        repository,
        '-c',
        'user.name=Test',
        '-c',
        'user.email=test@althar.test',
        'commit',
        '--allow-empty',
        '-qm',
        'Start',
      ])
      const started = yield* startLocal({
        database: ':memory:',
        worktreeRoot: join(root, 'worktrees'),
        appVersion: 'test',
        deviceName: 'fixture',
        agents: Layer.succeed(
          Agents,
          Agents.from([{ definition: claude(join(root, 'home')), transport: () => ({ _tag: 'InProcess', agent: fakeAgent() }) }]),
        ),
      })
      const lines = yield* Queue.unbounded<string>()
      let said = ''
      const saying = Effect.sync(() => said)
      const session = yield* Effect.forkScoped(
        localSession(
          started,
          { folder: repository, task: 'Say hello', agent: 'claude-code', model: 'large' },
          {
            lines,
            write: (text) => {
              said += text
            },
          },
          (agentId) => (agentId === 'claude-code' ? Effect.void : Effect.fail(`There is no agent ${agentId}.`)),
        ),
      )
      yield* until(saying, (text) => text.includes('● claude-code (large) started.'), 'the session to start')
      assert.match(said, /Project meridian, .*meridian\n/)
      assert.match(said, /Task "Say hello" in .+, on .+\n/)

      // Its first turn, on its brief, ends as any turn does.
      const count = (text: string, part: string) => text.split(part).length - 1
      yield* until(saying, (text) => text.includes('— completed\n'), 'the first turn to end')
      Queue.offerUnsafe(lines, 'hello')
      yield* until(saying, (text) => text.includes('Hello') && count(text, '— completed\n') === 2, 'the agent to answer')
      // `/goal` asks the thread its goal, as the window's composer does with it: said in the thread, and no turn stopped.
      for (const line of ['', '/help', '/dance', '/allow', '/interrupt /goal', '/agent nobody', '/model large'])
        Queue.offerUnsafe(lines, line)
      yield* until(
        saying,
        (text) => text.includes('! There is no agent nobody.') && text.includes('● Set an objective with /goal.'),
        'the lines to be read',
      )
      assert.include(said, 'There is no /dance.')
      assert.include(said, 'No permission is waiting.')

      // A turn stopped here ended, whether a message stops it or the session is stopped: the runtime says it stopped it on no
      // item, so it isn't said to be interrupted.
      Queue.offerUnsafe(lines, 'slow')
      yield* until(saying, (text) => text.includes('Starting'), 'the slow turn to start')
      Queue.offerUnsafe(lines, '/interrupt go on')
      yield* until(saying, (text) => text.includes('— ended\n'), 'the turn to be stopped')
      Queue.offerUnsafe(lines, 'slow')
      yield* until(saying, (text) => count(text, 'Starting') === 2, 'the slow turn to start again')
      Queue.offerUnsafe(lines, '/stop')
      yield* until(saying, (text) => text.includes('● The session ended: completed.\n'), 'the session to end')
      assert.strictEqual(count(said, '— ended\n'), 2)
      Queue.offerUnsafe(lines, '/interrupt anyone there?')
      yield* until(saying, (text) => text.includes('No agent is running; your message waits for one.'), 'the message to wait')
      // Another agent, or the same one again, takes the task and reads what waits.
      Queue.offerUnsafe(lines, '/agent claude-code')
      yield* until(saying, (text) => text.split('● claude-code').length > 2, 'the session to start again')
      // What it said before the person left is written before it goes.
      Queue.offerUnsafe(lines, '/later')
      Queue.offerUnsafe(lines, '/quit')
      yield* Fiber.join(session)
      assert.include(said, 'There is no /later.')
    }),
  ),
)

/** Where a workspace with nothing in its logs yet stands, as a thread read from its latest says it. */
const AT_START = { workspaceId: `home_${'1'.repeat(32)}`, logs: [] }

it.live('says a turn’s end that waits as the session is stopped from outside, as Ctrl-C does', () =>
  Effect.scoped(
    Effect.gen(function* () {
      // A thread whose turn has ended, with nothing yet to say how it went: its end waits.
      const snapshot = {
        threadId: 't',
        cursor: 0,
        task: { worktree: '/tmp/w', branch: 'b' },
        positions: AT_START,
        session: null,
        attention: [],
        items: [{ id: 'm', kind: 'agent_message', turn: 'u1', sequence: 1, content: { text: 'All done.' } }],
        turns: [{ id: 'u1' }],
      }
      const api = {
        OpenProject: () => Effect.succeed({ id: 'p', name: 'meridian', repository: '/tmp/meridian' }),
        CreateTask: () => Effect.succeed({ threadId: 't' }),
        GetThread: () => Effect.succeed(snapshot),
        StartSession: () => Effect.succeed('s'),
        WatchFrom: () => Stream.never,
      } as unknown as AttachedApi
      const host = { allowFolder: () => Effect.succeed('grant') } as unknown as Host
      const lines = yield* Queue.unbounded<string>()
      let said = ''
      const session = yield* Effect.forkScoped(
        localSession(
          { host, api },
          { folder: '/tmp/meridian', task: 'Deploy', agent: 'codex' },
          { lines, write: (text) => void (said += text) },
          () => Effect.void,
        ),
      )
      yield* until(
        Effect.sync(() => said),
        (text) => text.includes('/quit'),
        'the session to start',
      )
      assert.notInclude(said, '— completed')
      yield* Fiber.interrupt(session)
      assert.include(said, '— completed\n')
    }),
  ),
)

it.live('says an answer to a permission as it goes, and takes it back where it didn’t go through', () =>
  Effect.scoped(
    Effect.gen(function* () {
      // A runtime that asks two permissions and answers the first answer when the test says, and refuses the second.
      const first = yield* Deferred.make<void>()
      let answers = 0
      const ask = (id: string) => ({ id, kind: 'permission', title: `Run ${id}`, reason: 'It always asks.', stuck: null })
      const snapshot = {
        threadId: 't',
        cursor: 0,
        task: { worktree: '/tmp/w', branch: 'b' },
        positions: AT_START,
        session: null,
        attention: [ask('a0'), ask('a1')],
        items: [],
      }
      const api = {
        OpenProject: () => Effect.succeed({ id: 'p', name: 'meridian', repository: '/tmp/meridian' }),
        CreateTask: () => Effect.succeed({ threadId: 't' }),
        GetThread: () => Effect.succeed(snapshot),
        StartSession: () => Effect.succeed('s'),
        WatchFrom: () => Stream.never,
        Answer: () =>
          (answers += 1) === 1
            ? Deferred.await(first)
            : Effect.fail(new ApiError({ reason: 'AttentionClosed', message: 'It was answered meanwhile.' })),
      } as unknown as AttachedApi
      const host = { allowFolder: () => Effect.succeed('grant') } as unknown as Host
      const lines = yield* Queue.unbounded<string>()
      let said = ''
      const saying = Effect.sync(() => said)
      const session = yield* Effect.forkScoped(
        localSession(
          { host, api },
          { folder: '/tmp/meridian', task: 'Deploy', agent: 'codex' },
          { lines, write: (text) => void (said += text) },
          () => Effect.void,
        ),
      )
      yield* until(saying, (text) => text.includes('? Run a1'), 'the permissions')
      // Said as it goes, before the runtime has answered it.
      Queue.offerUnsafe(lines, '/allow')
      yield* until(
        Effect.sync(() => answers),
        (count) => count === 1,
        'the answer to go',
      )
      yield* Effect.sleep('50 millis')
      assert.include(said, '  allowed\n')
      yield* Deferred.succeed(first, undefined)
      // The next answers the one before it, which the runtime refuses: taken back, and it waits for /allow again.
      Queue.offerUnsafe(lines, '/allow')
      yield* until(
        saying,
        (text) => text.includes('! The answer didn’t go through: AttentionClosed: It was answered meanwhile.\n'),
        'it taken back',
      )
      assert.strictEqual(said.split('  allowed\n').length - 1, 2)
      Queue.offerUnsafe(lines, '/allow')
      yield* until(
        Effect.sync(() => answers),
        (count) => count === 3,
        'the answer to go again',
      )
      Queue.offerUnsafe(lines, '/quit')
      yield* Fiber.join(session)
    }),
  ),
)
