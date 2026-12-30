import { goalCommand, type GoalControl, type ThreadGoal } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Result } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess } from '../../src/agents/tools/toolServer'
import {
  blockGoalAfterDisconnect,
  controlGoal,
  endGoalRound,
  goalAskedIn,
  goalBrief,
  goalLaunchChoice,
  type GoalLead,
  goalLine,
  goalReportOf,
  type GoalSetter,
  pauseGoal,
  pauseTaskGoal,
  readGoal,
  reportGoal,
  runnableGoal,
  startGoalRound,
} from '../../src/sessions/threadGoals'
import { ACTORS, attentionRow, helperRow, inputRow, planRow, runRow, stepRows, turnRow } from '../support/sessionSeeds'
import {
  at,
  BASE,
  COORDINATOR,
  idOf,
  overStore,
  placed,
  PROJECT,
  READS as ITEMS,
  readRows,
  row,
  SESSION,
  TASK,
  THREAD,
} from '../support/storeVectors'

/*
 * A thread's goal over a store the case makes, each case the moves made of it in order, for the Rust to make the same
 * (apps/runtime/crates/sessions/tests/goals.rs), and what is said of one.
 */

const FILE = new URL('../../../../apps/runtime/crates/sessions/tests/vectors/goals.json', import.meta.url)

const READS = {
  goals: 'SELECT * FROM thread_goals ORDER BY thread_id',
  feed: ITEMS.feed,
  threads: 'SELECT id, revision FROM threads ORDER BY id',
}

type Move =
  | { readonly control: GoalControl; readonly by: GoalSetter; readonly lead?: GoalLead; readonly on?: string }
  | { readonly pause: string | null }
  | { readonly pauseTask: string }
  | { readonly start: number; readonly automatic: boolean }
  | { readonly end: number; readonly failure: string | null }
  | { readonly gone: string }
  | { readonly report: unknown; readonly turn: string | null; readonly session?: string }
  | { readonly write: string }

const card = row('thread_items', {
  id: idOf('item', 90),
  project_id: PROJECT,
  thread_id: COORDINATOR,
  sequence: 1,
  kind: 'task',
  content: JSON.stringify({ taskId: TASK, title: 'Fix the total' }),
  subject_id: TASK,
  created_at: at(-10),
})
const set = (objective: string, by: GoalSetter = 'window'): Move => ({ control: { action: 'set', objective }, by })
const does = (action: 'pause' | 'resume' | 'clear', by: GoalSetter = 'window'): Move => ({ control: { action }, by })
const edit = (objective: string, by: GoalSetter = 'window'): Move => ({ control: { action: 'edit', objective }, by })
const goalTurn = (n: number, more: Record<string, string | number | null> = {}) =>
  turnRow(n, { state: 'delivered', goal_round: 1, goal_revision: 1, ...more })
const said = (status: string, detail: string, turn: unknown = idOf('turn', 1)) => ({ status, detail, turn })
const SHIP = set('Ship it')
const TASK_IS = (columns: string): Move => ({ write: `UPDATE tasks SET ${columns} WHERE id = '${TASK}'` })

const CASES: Readonly<Record<string, ReadonlyArray<Move>>> = {
  'set, changed, paused, resumed and cleared': [
    does('clear'),
    does('pause'),
    does('resume'),
    edit('Ship it'),
    set('  Ship it\n'),
    does('resume'),
    edit(' Ship it '),
    edit('Ship it today'),
    does('pause'),
    does('pause'),
    edit('Ship it tomorrow'),
    does('resume'),
    set('Another'),
    does('clear'),
    does('clear'),
    set('Again'),
  ],
  'an objective of no length, and one too long': [set(' \n'), set('‹x×4001›'), set('‹é×4000›'), edit('‹😀×2001›'), edit('')],
  'the lead it is set with, kept until another is named': [
    { control: { action: 'set', objective: 'Ship it' }, by: 'window', lead: { agentId: 'codex', model: 'large', effort: 'high' } },
    does('pause'),
    { control: { action: 'resume' }, by: 'window', lead: { agentId: 'claude' } },
    does('clear'),
    set('Again'),
  ],
  'a socket’s, and the person’s again': [
    SHIP,
    does('pause'),
    does('resume', 'socket'),
    does('pause'),
    does('resume'),
    edit('Ship it today', 'paired_device'),
    does('pause', 'socket'),
    set('Theirs', 'socket'),
    set('Ours'),
  ],
  'one set before who set it was kept': [SHIP, { write: 'UPDATE thread_goals SET set_by = NULL' }, does('pause')],
  'a coordinator’s thread, and none': [
    { control: { action: 'set', objective: 'Ship it' }, by: 'window', on: COORDINATOR },
    { control: { action: 'clear' }, by: 'window', on: idOf('thr', 99) },
  ],
  'a project that was removed': [SHIP, { write: `UPDATE projects SET archived_at = '${at()}'` }, does('pause')],
  'a task that is over': [TASK_IS(`state = 'done'`), SHIP, does('clear')],
  'a goal of a task that is over since': [
    SHIP,
    does('pause'),
    TASK_IS(`state = 'abandoned'`),
    does('resume'),
    edit('Another'),
    does('clear'),
  ],
  'its card told': [{ write: card }, SHIP, { start: 1, automatic: true }, { pause: 'Why' }, { pause: null }],
  'a turn of its own under way, to stop': [SHIP, { write: goalTurn(1) }, does('pause'), does('pause')],

  'a plan proposed': [SHIP, { write: planRow(1, { state: 'proposed', decided_at: null }) }],
  'a question open': [SHIP, { write: attentionRow(1) }],
  'a helper at work': [SHIP, { write: helperRow(1) }],
  'a task kept for later': [SHIP, TASK_IS(`kept_at = '${at()}'`)],
  'a draft': [SHIP, TASK_IS(`state = 'draft'`)],
  'a run’s other step': [SHIP, ...[runRow(1), ...stepRows(1, 'review')].map((write) => ({ write }))],
  'a run’s own step': [SHIP, ...[runRow(1), ...stepRows(1, 'implement')].map((write) => ({ write }))],
  'a run’s own step, held': [
    SHIP,
    ...[runRow(1), ...stepRows(1, 'implement', { state: 'held', hold_reason: 'checkout' })].map((write) => ({ write })),
  ],
  'a run that waits': [SHIP, { write: runRow(1, { state: 'suspended' }) }],
  'a run that waited before another': [
    SHIP,
    { write: runRow(1, { state: 'suspended' }) },
    { write: runRow(2, { state: 'succeeded', ended_at: at() }) },
  ],

  'its turns, until there are none': [
    SHIP,
    { start: 2, automatic: true },
    { start: 1, automatic: false },
    { start: 1, automatic: true },
    { end: 1, failure: null },
    { write: 'UPDATE thread_goals SET rounds = 11' },
    { start: 1, automatic: true },
    { start: 1, automatic: true },
    { end: 2, failure: null },
    { end: 1, failure: null },
    { start: 1, automatic: false },
    does('resume'),
    { start: 2, automatic: true },
  ],
  'a turn that failed': [SHIP, { start: 1, automatic: true }, { end: 1, failure: 'The agent could not continue.' }, does('resume')],
  'paused by a stop': [SHIP, { pauseTask: TASK }, { pauseTask: TASK }, { pauseTask: idOf('task', 9) }],
  'its lead gone': [SHIP, { gone: idOf('sess', 7) }, { gone: SESSION }, { gone: SESSION }],
  'its lead gone while a run goes on': [SHIP, { write: runRow(1) }, { gone: SESSION }],

  'its reports': [
    SHIP,
    { write: goalTurn(1) },
    { report: said('progress', ' Half done '), turn: idOf('turn', 1) },
    { report: said('progress', 'Half done', 'turn'), turn: idOf('turn', 1) },
    { report: said('progress', 'Half done', 3), turn: idOf('turn', 1) },
    { report: said('progress', 'Half done', null), turn: null },
    { report: said('progress', 'Half done'), turn: idOf('turn', 1), session: idOf('sess', 2) },
    { report: said('done', 'Half done'), turn: idOf('turn', 1) },
    { report: said('progress', ' '), turn: idOf('turn', 1) },
    { report: said('progress', '‹x×4001›'), turn: idOf('turn', 1) },
    { report: { status: 'progress', detail: 'No turn' }, turn: idOf('turn', 1) },
    { report: { status: 'progress', detail: 3, turn: idOf('turn', 1) }, turn: idOf('turn', 1) },
    { report: 'done', turn: idOf('turn', 1) },
    { report: null, turn: idOf('turn', 1) },
    { report: said('complete', 'All of it passed.'), turn: idOf('turn', 1) },
    { report: said('complete', 'All of it passed.'), turn: idOf('turn', 1) },
  ],
  'a blocker': [SHIP, { write: goalTurn(1) }, { report: said('blocked', 'No access.'), turn: idOf('turn', 1) }, does('resume')],
  'a report on a goal changed since': [
    SHIP,
    { write: goalTurn(1) },
    edit('Ship it today'),
    { report: said('complete', 'Passed.'), turn: idOf('turn', 1) },
  ],
  'a report of a turn that ended': [
    SHIP,
    { write: goalTurn(1, { state: 'completed' }) },
    { report: said('complete', 'Passed.'), turn: idOf('turn', 1) },
  ],
}

const failed = (failure: unknown) => {
  const { _tag, message, code, reason } = failure as Record<string, unknown>
  return code === undefined ? { failed: _tag, message } : { failed: _tag, reason, code }
}

const make = (move: Move) =>
  Effect.gen(function* () {
    if ('write' in move) return yield* Effect.orDie(Effect.as((yield* SqlClient.SqlClient).unsafe(move.write), null))
    if ('control' in move) return yield* controlGoal(move.on ?? THREAD, move.control, move.by, move.lead)
    if ('pause' in move) return yield* Effect.as(pauseGoal(THREAD, move.pause), null)
    if ('pauseTask' in move) return yield* Effect.as(pauseTaskGoal(move.pauseTask), null)
    if ('start' in move) return yield* startGoalRound(THREAD, { revision: move.start } as ThreadGoal, move.automatic)
    if ('end' in move) return yield* Effect.as(endGoalRound(THREAD, move.end, move.failure), null)
    if ('gone' in move) return yield* Effect.as(blockGoalAfterDisconnect(THREAD, move.gone), null)
    const access = { threadId: THREAD, sessionId: move.session ?? SESSION, turnId: move.turn } as ToolAccess
    return yield* Effect.flatMap(goalReportOf(move.report), (report) => reportGoal(access, report))
  })

const goal: ThreadGoal = {
  revision: 1,
  objective: 'Ship “it”\n"now"',
  status: 'active',
  rounds: 0,
  roundLimit: 12,
  progress: null,
  detail: null,
  waiting: false,
}
const CONTROLS: ReadonlyArray<GoalControl> = [
  { action: 'set', objective: ' Ship it ' },
  { action: 'edit', objective: ' Ship it ' },
  { action: 'pause' },
  { action: 'resume' },
  { action: 'clear' },
]

const ASKING = {
  role: 'lead',
  turnId: idOf('turn', 1),
  byPerson: true,
  messages: [1, 2, 3, 4, 9].map((n) => idOf('input', n)),
  socketMessages: [idOf('input', 5)],
}
const ASKED: Readonly<Record<string, object>> = {
  'the turn': ASKING,
  'a reviewer’s': { ...ASKING, role: 'reviewer' },
  'no turn': { ...ASKING, turnId: null },
  'a turn not the person’s': { ...ASKING, byPerson: false },
  'a turn of no messages': { role: 'coordinator', turnId: idOf('turn', 1), byPerson: true },
}

/** Messages, and whether each is a goal's command. */
const COMMANDS: ReadonlyArray<string> = [
  '   /GOAL ',
  '/goal',
  '/goal\nrun the checkout tests\nunder Chromium.',
  '/goal\u00a0Ship “it”',
  '/goal EDIT\tImprove the error message.',
  '/goal edit',
  '/goal edit  ',
  '/goal editor starts',
  '/goal PAUSE',
  '/goal resume',
  '/goal clear',
  '/goal clear the test backlog',
  '/goals',
  '/goal—now',
  '/goa',
  '/go💡l it',
  'please explain /goal',
  '',
]

describe('goals, for the Rust', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  for (const [name, moves] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const seed = [...BASE, ...ACTORS]
        const done = yield* overStore(
          { seed },
          () =>
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              yield* sql.unsafe('PRAGMA foreign_keys = OFF')
              const answers: Array<unknown> = []
              for (const move of placed(moves)) {
                const answer = yield* Effect.result(make(move))
                const gave = Result.isSuccess(answer) ? answer.success : failed(answer.failure)
                const now = {
                  goal: yield* readGoal(THREAD),
                  runnable: (yield* runnableGoal(THREAD)) !== null,
                  lead: (yield* goalLaunchChoice(THREAD)) ?? null,
                }
                answers.push({ gave, now })
              }
              return { answers, rows: yield* readRows(READS) }
            }) as Effect.Effect<unknown, unknown, never>,
        )
        vector(name, { seed, moves, reads: READS }, done)
      }),
    )

  it('what is said of one', () => {
    const lines = CONTROLS.flatMap((control) =>
      (['window', 'paired_device', 'socket'] as const).flatMap((by) =>
        [null, goal].flatMap((before) =>
          [null, goal].map((after) => ({ control, before, after, by, line: goalLine(control, before, after, by) })),
        ),
      ),
    )
    const briefs = [
      goal,
      { ...goal, progress: 'Half' },
      { ...goal, setBy: 'anotherConnection' as const },
      { ...goal, setBy: 'person' as const },
    ]
      .flatMap((goal) => [true, false].flatMap((automatic) => [true, false].map((persons) => ({ goal, automatic, persons }))))
      .map((one) => ({ ...one, brief: goalBrief(one.goal, one.automatic, idOf('turn', 1), one.persons) }))
    vector('what is said of one', {}, { lines, briefs })
  })

  it('what a message asks of one', () => {
    vector(
      'what a message asks of one',
      {},
      COMMANDS.map((body) => ({ body, command: goalCommand(body) ?? null })),
    )
  })

  it.effect('who asks for one', () =>
    Effect.gen(function* () {
      const kinds = ['window', 'paired_device', 'socket', 'internal']
      const seed = [
        ...BASE,
        ...ACTORS,
        ...kinds.map((sender_kind, n) => inputRow(n + 1, { sender_kind })),
        inputRow(5, { sender_kind: 'socket' }),
      ]
      const asked = yield* overStore({ seed }, () =>
        Effect.forEach(Object.entries(ASKED), ([name, access]) =>
          Effect.map(
            Effect.forEach([1, 2, 3, 4, 5, 6, 9], (n) =>
              Effect.map(goalAskedIn(access as unknown as ToolAccess, idOf('input', n)), (by) => by ?? null),
            ),
            (by) => ({ name, by }),
          ),
        ),
      )
      vector('who asks for one', { seed, asked: ASKED }, asked)
    }),
  )
})
