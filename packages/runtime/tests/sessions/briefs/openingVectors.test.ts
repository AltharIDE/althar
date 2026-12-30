import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Models } from '../../../src/agents/models/models'
import { Policies } from '../../../src/policy/policies'
import { makeSessionBriefs } from '../../../src/sessions/briefs/briefs'
import { COMPACT } from '../../../src/sessions/briefs/compact'
import { failedStartOf, retriesNothingOfTheirs, retryOf } from '../../../src/sessions/retries'
import type { Running, Store, TaskThread, Why } from '../../../src/sessions/state'
import { Agents } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { ACTORS, eventRows, helperRow, inputRow, INSTANCE, planRow, turnRow } from '../../support/sessionSeeds'
import { at, BASE, DEVICE, idOf, itemRow, overStore, placed, PROJECT, row, SESSION, TASK, THREAD } from '../../support/storeVectors'

/*
 * What a session starts with, what one that is replaced leaves undone, and what Try again reads of a thread, for the Rust that
 * says it to say the same (apps/runtime/crates/sessions/src/briefs/opening.rs and retries.rs). Each thread is asked all of it.
 */

const { kept, vector } = vectors(new URL('../../../../../apps/runtime/crates/sessions/tests/vectors/openings.json', import.meta.url))

const REQUEST = 'What is the total?'

/** An aside the person started, opened with what they asked, if they asked anything. */
const aside = (request: string | null, ...more: ReadonlyArray<string>): Case => ({
  request,
  seed: [
    ...ACTORS,
    `UPDATE tasks SET shelf = 'scratch', request = ${request === null ? 'NULL' : `'${request}'`} WHERE id = '${TASK}'`,
    planRow(1, { parameters: JSON.stringify({ steps: [], reason: null, aside: true }) }),
    ...more,
  ],
})

/** The person's words, their line in the thread, and the turn they were given to. */
const said = (n: number, state = 'delivered', turn = n) => [
  inputRow(n, { state }),
  itemRow(n, 'user_message', { text: `Words ${n}` }, { user_input_id: idOf('input', n), delivery_id: idOf('turn', turn) }),
  row('turn_delivery_inputs', { project_id: PROJECT, delivery_id: idOf('turn', turn), user_input_id: idOf('input', n), position: n }),
]

const answered = (n: number) => itemRow(n, 'agent_message', { text: `Answer ${n}` })

/** A first turn, asked and answered. */
const DONE = [turnRow(1), ...said(1), answered(11)]

const interrupted = (by?: string) =>
  eventRows([['turn_delivery', idOf('turn', 2), 'turn_delivery.interrupted', by === undefined ? {} : { stoppedBy: by }]])

/** A later start that failed, once its session was recorded, or before. */
const FAILED_LATER = (session: string | null) =>
  itemRow(
    12,
    'notice',
    { source: 'runtime', severity: 'error', title: 'It could not start.', startFailed: { agentId: 'codex' } },
    { provider_session_id: session, created_at: at(-20) },
  )

const sessionRow = (n: number, state: string, started: number) =>
  row('provider_sessions', {
    id: idOf('sess', n),
    project_id: PROJECT,
    thread_id: THREAD,
    agent_id: 'codex',
    state,
    started_at: at(started),
  })

const FAILED_START = (started: unknown) => [
  `DELETE FROM provider_sessions`,
  itemRow(1, 'notice', { source: 'runtime', severity: 'error', title: 'It could not start.', startFailed: started }),
]

interface Case {
  readonly seed: ReadonlyArray<string>
  readonly request?: string | null
  readonly helper?: boolean
}

const THREADS: Readonly<Record<string, Case>> = {
  'a task’s lead': { seed: DONE },
  'a helper on an aside': { ...aside(null, helperRow(1), ...DONE), helper: true },
  'an aside with nothing said': aside(null),
  'an aside yet to do what it was opened for': aside(REQUEST),
  'an aside opened with a blank': aside('  '),
  'an aside that failed at what it was opened for': aside(REQUEST, turnRow(1, { state: 'failed' })),
  'an aside stopped at what it was opened for': aside(REQUEST, turnRow(1, { state: 'interrupted' })),
  'an aside that undid what it was opened for': aside(REQUEST, turnRow(1, { undone_at: at() })),
  'an aside that did it, and failed since': aside(REQUEST, turnRow(1), answered(11), turnRow(2, { state: 'failed' })),
  'an aside answered': aside(null, ...DONE),
  'an aside whose words were all undone': aside(
    null,
    ...DONE,
    'UPDATE thread_items SET undone_at = created_at',
    'UPDATE turn_deliveries SET undone_at = requested_at',
  ),
  'an aside with words that wait': aside(
    null,
    inputRow(1, { state: 'queued' }),
    itemRow(1, 'user_message', { text: 'Words 1' }, { user_input_id: idOf('input', 1) }),
  ),
  'an aside with words taken back': aside(null, turnRow(1, { state: 'failed' }), ...said(1, 'withdrawn')),
  'an aside whose turn failed': aside(null, ...DONE, turnRow(2, { state: 'failed' }), ...said(2)),
  'an aside whose turn failed on words that went back': aside(null, ...DONE, turnRow(2, { state: 'failed' }), ...said(2, 'queued')),
  'an aside whose turn failed on words, some of which went back': aside(
    null,
    ...DONE,
    turnRow(2, { state: 'failed' }),
    ...said(2, 'queued'),
    ...said(3, 'delivered', 2),
  ),
  'an aside whose turn failed on news': aside(
    null,
    ...DONE,
    turnRow(2, { state: 'failed' }),
    ...said(2),
    `UPDATE user_inputs SET sender_kind = 'internal' WHERE id = '${idOf('input', 2)}'`,
  ),
  'an aside whose turn is under way': aside(null, ...DONE, turnRow(2, { state: 'delivered' }), ...said(2)),
  'an aside whose turn is pending': aside(null, ...DONE, turnRow(2, { state: 'pending' }), ...said(2)),
  'an aside whose turn the person interrupted': aside(
    null,
    ...DONE,
    turnRow(2, { state: 'interrupted' }),
    ...said(2),
    ...interrupted('person'),
  ),
  'an aside whose turn an earlier release says the person interrupted': aside(
    null,
    ...DONE,
    turnRow(2, { state: 'interrupted' }),
    ...said(2),
    ...interrupted(),
    itemRow(
      12,
      'notice',
      { source: 'runtime', severity: 'info', title: 'Interrupted', role: 'interrupted' },
      { delivery_id: idOf('turn', 2) },
    ),
  ),
  'an aside whose turn Althar interrupted': aside(
    null,
    ...DONE,
    turnRow(2, { state: 'interrupted' }),
    ...said(2),
    ...interrupted('althar'),
  ),
  'an aside whose compaction failed': aside(null, ...DONE, turnRow(2, { state: 'failed', prompt: COMPACT })),
  'an aside whose turn failed before a compaction was cut short': aside(
    null,
    ...DONE,
    turnRow(2, { state: 'failed' }),
    ...said(2),
    turnRow(3, { state: 'delivered', prompt: COMPACT }),
  ),
  'an aside whose goal’s round failed': aside(null, ...DONE, turnRow(2, { state: 'failed', goal_round: 1 })),
  'an aside whose failed turn was undone': aside(null, ...DONE, turnRow(2, { state: 'failed', undone_at: at() }), ...said(2)),
  'a conversation brought in': {
    seed: [
      `UPDATE tasks SET shelf = 'scratch' WHERE id = '${TASK}'`,
      row('brought_in', { project_id: PROJECT, key: 'one', kind: 'conversation', tool: 'codex', task_id: TASK, created_at: at(-20) }),
      ...DONE,
    ],
  },
  'a chat on this computer': { seed: [`UPDATE projects SET kind = 'computer', device_id = '${DEVICE}' WHERE id = '${PROJECT}'`, ...DONE] },
  'an artifact’s own chat': { seed: [`UPDATE tasks SET artifact_chat = 1 WHERE id = '${TASK}'`, ...DONE] },
  'a thread whose first start failed': { seed: FAILED_START({ agentId: 'codex', model: 'small', effort: 'high' }) },
  'an aside whose later start failed': aside(null, ...DONE, sessionRow(2, 'failed', -21), FAILED_LATER(idOf('sess', 2))),
  'an aside whose later start failed before its session was recorded': aside(null, ...DONE, FAILED_LATER(null)),
  'an aside whose start failed, and another since': aside(null, ...DONE, FAILED_LATER(null), sessionRow(2, 'completed', -10)),
  'an aside whose start failed, and asked for a turn since': aside(
    null,
    ...DONE,
    FAILED_LATER(null),
    turnRow(2, { requested_at: at(-10) }),
  ),
  'a thread whose first start failed on an agent alone': { seed: FAILED_START({ agentId: 'codex', model: 3 }) },
  'a thread whose first start failed on nobody knows what': { seed: FAILED_START({ model: 'small' }) },
}

const WHYS: ReadonlyArray<Why> = [
  { kind: 'start' },
  { kind: 'takeover', from: 'Codex' },
  { kind: 'handover', lost: true },
  { kind: 'handover', lost: false },
]

/** Whether a session about to begin what it was asked, one that waits, or another, is the one replaced; and the turn cut short. */
const REPLACED: ReadonlyArray<{ readonly session?: string; readonly begins?: boolean; readonly cut?: string }> = [
  {},
  { session: SESSION },
  { session: SESSION, begins: true },
  { session: SESSION, cut: idOf('turn', 2) },
  { session: SESSION, cut: idOf('turn', 3) },
  { session: idOf('sess', 2) },
]

const lead = ({ request = null, helper = false }: Case): TaskThread =>
  ({
    role: 'task',
    threadId: THREAD,
    projectId: PROJECT,
    taskId: TASK,
    title: 'Fix the total',
    description: '',
    request,
    worktree: '$FOLDER',
    branch: 'althar/fix-the-total',
    baseRef: 'main',
    baseCommit: null,
    defaultBranch: 'main',
    repositories: [],
    cwd: '$FOLDER',
    review: null,
    ...(helper ? { helper: { name: 'Helper 1', brief: 'Look at the tests.' } } : {}),
  }) as unknown as TaskThread

describe('what a session starts with, and what is left to go on with', () => {
  vector('shared', { base: BASE, whys: WHYS, replaced: REPLACED }, null)
  for (const [name, one] of Object.entries(THREADS))
    it.effect(name, () =>
      Effect.gen(function* () {
        const { seed } = one
        const thread = lead(one)
        const output = yield* overStore({ seed: BASE }, (folder) =>
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            yield* sql.unsafe('PRAGMA foreign_keys = OFF')
            for (const statement of placed(seed, folder)) yield* sql.unsafe(statement)
            const { leftUndone, openingBrief, turnAt } = makeSessionBriefs({
              instance: INSTANCE,
              policies: yield* Policies,
              threads: new Map(),
            })
            const openings = yield* Effect.forEach(WHYS, (why) =>
              Effect.forEach([false, true], (goesOn) =>
                Effect.map(openingBrief(placed(thread, folder), why, goesOn), ({ text, carriesOn, waitsForWords }) => ({
                  written: text !== '',
                  carriesOn: carriesOn ?? null,
                  waits: waitsForWords === true,
                })),
              ),
            )
            const undone = yield* Effect.forEach(REPLACED, ({ session, begins, cut }) =>
              leftUndone(
                THREAD,
                session === undefined
                  ? undefined
                  : ({ sessionId: session, brief: begins === true ? { text: 'A brief' } : { text: '', waitsForWords: true } } as Running),
                cut,
              ),
            )
            const { last, ...retry } = yield* retryOf(new Map(), THREAD)
            return {
              openings,
              undone,
              turnAt: (yield* turnAt({ sessionId: SESSION } as Running)) ?? null,
              last:
                last === undefined
                  ? null
                  : {
                      id: last.id,
                      state: last.state,
                      own: last.compacting === 0 && last.back === 0 && last.goalRound === 0 && last.stopped === 0,
                    },
              started: ('started' in retry ? retry.started : undefined) ?? null,
              // Whether a start that failed is still the last that happened there: what a tool may try again.
              startFailed: (yield* failedStartOf(THREAD))?.stands ?? null,
              nothingOfTheirs: yield* retriesNothingOfTheirs(THREAD),
            }
          }).pipe(
            Effect.provide(
              Layer.mergeAll(
                Layer.succeed(Agents, { list: [] } as never),
                Layer.succeed(Models, { catalog: Effect.succeed([]) } as never),
                Policies.layer,
              ).pipe(Layer.provideMerge(Layer.succeed(Instance, INSTANCE))),
            ) as <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.Effect<A, E, Exclude<R, Store>>,
          ),
        )
        vector(name, { seed, thread }, output)
      }),
    )
  afterAll(kept)
})
