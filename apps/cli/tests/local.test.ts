import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { agents, type AgentDefinition } from '@althar/provider-adapters'
import { codexLikeMeanings, fakeAgent } from '@althar/provider-adapters/testing'
import { Agents, CALL_FAILED } from '@althar/runtime'
import { removeTreeSync } from '@althar/testing'
import { until } from '@althar/testing/effect'
import { assert, it } from '@effect/vitest'
import { Effect, Fiber, Layer, Logger, Queue } from 'effect'
import { vi } from 'vitest'

import { localSession, startLocal, terminalLogger } from '../src/local'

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

it('leaves the runtime’s line about a call that failed off the terminal, and writes the rest as before', () => {
  const written: Array<unknown> = []
  const spies = (['log', 'warn', 'error'] as const).map((method) =>
    vi.spyOn(console, method).mockImplementation((...args) => void written.push(args)),
  )
  try {
    const logged = (log: Effect.Effect<void>) => Effect.runSync(log.pipe(Effect.provide(Logger.layer([terminalLogger]))))
    logged(Effect.logWarning(CALL_FAILED, 'its whole cause'))
    assert.lengthOf(written, 0)
    logged(Effect.logWarning('Event loop ran late'))
    assert.lengthOf(written, 1)
  } finally {
    for (const spy of spies) spy.mockRestore()
  }
})
