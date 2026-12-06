import { ConnectorFailed } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Logger, References } from 'effect'

import { defineTool, type Tool } from '../../../src/store/tools/toolDefinition'
import { ToolRefused } from '../../../src/kit/errors/toolErrors'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'

/*
 * What a tool's failure leaves in the log: the words the agent was told, with what looks like a credential taken out,
 * never the error itself; a service's answer to what the agent asked at info, so probing an API doesn't fill a bug
 * report's last errors, and Althar's own failing, a defect too, as a warning.
 */

const TOKEN = 'ghp_abcdefghijklmnopqrstuvwxyz0123456789'

const access: ToolAccess = { role: 'lead', projectId: 'p', threadId: 't', sessionId: 's', taskId: 'k' }

/** What was logged: each line's level, its parts and what it was annotated with. */
const logged = () => {
  const lines: Array<{
    readonly level: string
    readonly message: ReadonlyArray<unknown>
    readonly annotations: Readonly<Record<string, unknown>>
  }> = []
  const logger = Logger.make((options) =>
    lines.push({
      level: options.logLevel,
      message: Array.isArray(options.message) ? options.message : [options.message],
      annotations: { ...options.fiber.getRef(References.CurrentLogAnnotations) },
    }),
  )
  return { lines, layer: Logger.layer([logger]) }
}

/** A tool whose call fails, or dies, as given. */
const failing = (fails: Effect.Effect<string, unknown>): Tool =>
  defineTool({ name: 'probe', roles: 'lead', description: 'Fails.', input: { type: 'object' }, call: () => fails })

const called = (tool: Tool) => (tool.kind === 'asked-for' ? Effect.die('not a call') : tool.call({}, access))

describe('a tool’s failure in the log', () => {
  it.effect('keeps a service’s answer at info, its words without the token in it', () => {
    const { lines, layer } = logged()
    const answer = new ConnectorFailed({ product: 'github', reason: 'not_found', status: 404, message: `No such issue for ${TOKEN}.` })
    return Effect.gen(function* () {
      const refused = yield* Effect.flip(called(failing(Effect.fail(answer))))
      assert.instanceOf(refused, ToolRefused)
      assert.lengthOf(lines, 1)
      const [line] = lines
      assert.strictEqual(line?.level, 'Info')
      assert.deepStrictEqual(line?.annotations, { tool: 'probe', error: 'ConnectorFailed' })
      // Words alone: never the error, which can carry a service's body or a header.
      assert.isTrue(line?.message.every((part) => typeof part === 'string'))
      assert.notInclude(JSON.stringify(line?.message), TOKEN)
      assert.match(String(line?.message[0]), /^Althar's tool probe did not succeed: /)
    }).pipe(Effect.provide(layer))
  })

  it.effect('keeps a service that failed, and Althar’s own failing, as a warning', () => {
    const { lines, layer } = logged()
    const down = new ConnectorFailed({ product: 'github', reason: 'rejected', status: 503, message: 'Service unavailable.' })
    return Effect.gen(function* () {
      yield* Effect.flip(called(failing(Effect.fail(down))))
      yield* Effect.flip(
        called(failing(Effect.fail(new ConnectorFailed({ product: 'linear', reason: 'unreachable', message: 'No answer.' })))),
      )
      yield* Effect.flip(called(failing(Effect.fail(new Error(`The store broke with Bearer ${TOKEN}`)))))
      assert.deepStrictEqual(
        lines.map((line) => line.level),
        ['Warn', 'Warn', 'Warn'],
      )
      assert.notInclude(JSON.stringify(lines.map((line) => line.message)), TOKEN)
    }).pipe(Effect.provide(layer))
  })

  it.effect('keeps a defect as a warning with its stack, taken out of as its words are, and leaves it a defect', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const exit = yield* Effect.exit(called(failing(Effect.die(new Error(`Broke on ${TOKEN}`)))))
      // Still a defect: the server says "what it did is in its log", which it now is.
      assert.isTrue(Exit.isFailure(exit) && exit.cause.reasons.some((reason) => reason._tag === 'Die'))
      assert.lengthOf(lines, 1)
      assert.strictEqual(lines[0]?.level, 'Warn')
      assert.lengthOf(lines[0]?.message ?? [], 2)
      assert.include(String(lines[0]?.message[1]), 'toolDefinition.test.ts')
      assert.notInclude(JSON.stringify(lines[0]?.message), TOKEN)
    }).pipe(Effect.provide(layer))
  })

  it.effect('logs nothing of a refusal, which is the agent’s to act on', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      yield* Effect.flip(called(failing(Effect.fail(new ToolRefused({ message: 'Say which issue.' })))))
      assert.deepStrictEqual(lines, [])
    }).pipe(Effect.provide(layer))
  })
})
