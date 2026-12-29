import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import type { Running } from '../../../src/sessions/state'
import { makeSteering, type SteeringDependencies } from '../../../src/sessions/turns/steering'
import { ACTORS, inputRow, INSTANCE, LEAD_ACTOR, turnRow } from '../../support/sessionSeeds'
import { at, BASE, idOf, itemRow, overStore, placed, PROJECT, readRows, row, TASK, THREAD, TURN } from '../../support/storeVectors'

/*
 * What the person sends now while an agent works, said in the turn it is at, over a store the case makes and a session that
 * takes the words or not, for the Rust to do the same (apps/runtime/crates/sessions/tests/steering.rs).
 */

const FILE = new URL('../../../../../apps/runtime/crates/sessions/tests/vectors/steering.json', import.meta.url)

const waiting = (n: number, body: string, more: Parameters<typeof inputRow>[1] = {}) =>
  inputRow(n, { body, state: 'queued', disposition: 'interrupt_and_continue', ...more })
const shown = (n: number) => itemRow(n, 'user_message', { text: 'Words' }, { user_input_id: idOf('input', n) })
const given = (turn: number, input: number, position: number) =>
  row('turn_delivery_inputs', { project_id: PROJECT, delivery_id: idOf('turn', turn), user_input_id: idOf('input', input), position })
const file = (input: number, path: string) =>
  row('user_input_files', {
    project_id: PROJECT,
    user_input_id: idOf('input', input),
    position: 1,
    name: 'a.txt',
    kind: 'file',
    media_type: 'text/plain',
    bytes: 5,
    path,
  })
const RUNS = turnRow(1, { state: 'delivered', delivered_at: at(-20) })

/** What the session and its agent do. */
interface Case {
  readonly seed: ReadonlyArray<string>
  /** Whether it took the words: `never` answers, or `fails`. */
  readonly agent?: 'takes' | 'refuses' | 'fails' | 'never'
  /** Its prompt hasn't gone out, and never does. */
  readonly unsent?: true
  /** It can't be told any more, once its images are read. */
  readonly closes?: true
  /** It can't be told any more, from the first. */
  readonly over?: true
  /** The images each input has, by its id; or none can be had. */
  readonly images?: Readonly<Record<string, ReadonlyArray<string>>> | 'withheld'
  /** What is written while its images are read, and as the agent is asked. */
  readonly meanwhile?: string
  readonly asked?: string
  /** It can't show the words where they are read. */
  readonly unshown?: true
  /** The turn is the person's already. */
  readonly persons?: true
}

const NOW = waiting(2, 'Look here.')
const CASES: Readonly<Record<string, Case>> = {
  'one, taken': { seed: [RUNS, NOW, shown(2)] },
  'one, not shown in the thread': { seed: [RUNS, NOW] },
  'one, in a turn that is the person’s already': { seed: [RUNS, NOW, shown(2)], persons: true },
  'several, with a note and what another wrote, after what it began with': {
    seed: [
      ...ACTORS,
      turnRow(1, { state: 'delivered', delivered_at: at(-20), revision: 3 }),
      inputRow(1),
      given(1, 1, 1),
      waiting(2, 'A note.', { state: 'noted', disposition: 'after_current', author_actor_id: LEAD_ACTOR, sender_kind: 'internal' }),
      waiting(3, 'Then this.', { disposition: 'after_current', revision: 2 }),
      waiting(4, 'And now this.', { dictated: 1 }),
      shown(3),
    ],
  },
  'with images and files': {
    seed: [RUNS, NOW, waiting(3, 'And this.'), file(2, '$FOLDER/a.txt')],
    images: { [idOf('input', 3)]: ['AAAA', 'BBBB'], [idOf('input', 2)]: ['CCCC'] },
  },
  'with an image it can’t have': { seed: [RUNS, NOW], images: 'withheld' },
  'with a file that went': { seed: [RUNS, NOW, file(2, '$FOLDER/gone.txt')] },
  'nothing waiting': { seed: [RUNS] },
  'nothing sent now': { seed: [RUNS, waiting(2, 'Later.', { disposition: 'after_current' })] },
  'only a note sent now': { seed: [RUNS, waiting(2, 'Later.', { state: 'noted' })] },
  'one a turn was given before': {
    seed: [RUNS, turnRow(2, { state: 'interrupted', delivered_at: at(-25) }), waiting(2, 'Again.'), given(2, 2, 1)],
  },
  'one a turn never went out with': { seed: [RUNS, turnRow(2, { state: 'failed' }), waiting(2, 'Again.'), given(2, 2, 1)] },
  'up to a compaction': { seed: [RUNS, NOW, waiting(3, '/compact'), waiting(4, 'After.')] },
  'after a compaction': { seed: [RUNS, waiting(2, '/compact'), waiting(3, 'After.')] },
  'a prompt that never goes out': { seed: [RUNS, NOW], unsent: true },
  'a turn that ends as it is read': { seed: [RUNS, NOW], closes: true },
  'a turn over already': { seed: [RUNS, NOW], over: true },
  'another sent as it is read': { seed: [RUNS, NOW], meanwhile: waiting(3, 'And this.') },
  'one taken back as it is read': { seed: [RUNS, NOW], meanwhile: "UPDATE user_inputs SET state = 'withdrawn' WHERE state = 'queued'" },
  'a turn recorded as over': { seed: [turnRow(1, { state: 'completed' }), NOW] },
  'one it can’t show': { seed: [RUNS, NOW, shown(2)], unshown: true },
  'one its agent refuses': { seed: [RUNS, NOW, waiting(3, 'A note.', { state: 'noted' }), shown(2)], agent: 'refuses' },
  'one its agent fails on': { seed: [RUNS, NOW], agent: 'fails' },
  'one its agent never answers': { seed: [RUNS, NOW], agent: 'never' },
  'one its turn’s end put back first': {
    seed: [RUNS, NOW, waiting(3, 'And this.')],
    agent: 'refuses',
    asked: `UPDATE user_inputs SET state = 'queued', revision = revision + 1 WHERE id = '${idOf('input', 2)}'`,
  },
}

const WRITTEN = {
  inputs: 'SELECT id, state, revision FROM user_inputs ORDER BY sequence',
  given: 'SELECT delivery_id, user_input_id, position FROM turn_delivery_inputs ORDER BY delivery_id, position',
  turns: 'SELECT id, state, revision FROM turn_deliveries ORDER BY id',
  facts:
    'SELECT aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id, command_id FROM record_events ORDER BY sequence',
}

describe.skipIf(process.platform === 'win32')('what is sent now while an agent works', () => {
  const { kept, vector } = vectors(FILE)
  afterAll(kept)

  for (const [name, one] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const { seed, agent = 'takes', unsent, closes, over, images = {}, meanwhile, asked, unshown, persons } = one
        const run = (folder: string) =>
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const write = (statement: string | undefined) => (statement === undefined ? Effect.void : Effect.orDie(sql.unsafe(statement)))
            yield* sql.unsafe('PRAGMA foreign_keys = OFF')
            for (const statement of placed(seed, folder)) yield* write(statement)
            const heard: Array<unknown> = []
            const turn = {
              turnId: TURN,
              inputs: [{ id: idOf('input', 1), state: 'queued', author: 'person', senderKind: 'window' }],
              persons: persons === true,
              split: false,
            }
            const running = {
              steered: turn,
              entry: { definition: { strategy: { steers: true } } },
              connection: { info: { steering: true, images: true } },
              blockedInputs: undefined,
              goalRoundTurn: undefined,
              promptSent: unsent === true ? yield* Deferred.make<void>() : null,
              turnRunning: over !== true,
              stopping: false,
              handover: 'none',
              moving: undefined,
              moved: false,
              sessionId: idOf('sess', 1),
              thread: { role: 'task', threadId: THREAD, projectId: PROJECT, taskId: TASK },
              agent: {
                steer: (words: string, parts: ReadonlyArray<unknown>) =>
                  Effect.gen(function* () {
                    heard.push({ steered: words, parts })
                    yield* write(asked)
                    if (agent === 'never') return yield* Effect.never
                    if (agent === 'fails') return yield* Effect.fail(new Error('Gone'))
                    return agent === 'takes'
                  }),
              },
            }
            const steering = makeSteering({
              instance: INSTANCE,
              threads: new Map([[THREAD, running as unknown as Running]]),
              imagesFor: () =>
                Effect.gen(function* () {
                  yield* write(meanwhile)
                  if (closes === true) running.stopping = true
                  if (images === 'withheld') return { images: new Map(), withheld: new Map([[idOf('input', 2), 1]]) }
                  const read = Object.entries(images).map(
                    ([id, all]) => [id, all.map((data) => ({ data, mimeType: 'image/png' }))] as const,
                  )
                  return { images: new Map(read), withheld: new Map() }
                }),
              shownWhereRead: (_: Running, turnId: string, inputs: ReadonlyArray<{ readonly id: string }>) => {
                heard.push({ shown: inputs.map(({ id }) => id), turnId })
                return unshown === true ? Effect.fail(new Error('Gone')) : Effect.void
              },
              personsTurn: (of: { readonly deliveryId: string }) => {
                heard.push({ persons: of.deliveryId })
                return Effect.void
              },
            } as unknown as SteeringDependencies)
            const steered = yield* Effect.forkChild(steering.steer(running as unknown as Running))
            // As long as anything here waits for: the prompt, then the agent.
            yield* TestClock.adjust('5 seconds')
            yield* TestClock.adjust('10 seconds')
            return { took: yield* Fiber.join(steered), heard, turn, rows: yield* readRows(WRITTEN) }
          }) as Effect.Effect<unknown, unknown, never>
        const done = yield* overStore({ seed: BASE, files: { 'a.txt': Buffer.from('hello').toString('base64') } }, run)
        vector(name, { files: { 'a.txt': Buffer.from('hello').toString('base64') }, ...one, reads: WRITTEN }, done)
      }),
    )
})
