import type { PlanStep } from '@althar/contracts'
import type { ActorId, ProjectId } from '@althar/domain'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit, Option, Scope } from 'effect'

import { Background } from '../../src/kit/background/background'
import { makeNeverStarted } from '../../src/sessions/neverStarted'
import { isBack, standInOf, type StandIn, whenBack } from '../../src/sessions/standIn'
import type { ThreadContext } from '../../src/sessions/state'
import { type HeldTeamLead, teamLeadOf, teamLeadsOf } from '../../src/sessions/teamLead'
import { makeThreadPlace } from '../../src/sessions/threadPlace'
import { sayWaiting } from '../../src/sessions/workerWaitWords'
import type { WorkerExecutionPlatform } from '../../src/store/plans/workerExecution'
import { fact } from '../../src/store/records/records'
import { eventRows, OTHER_TASK, OTHER_THREAD, planRow, stepRows, taskRow, threadRow } from '../support/sessionSeeds'
import { at, BASE, idOf, overStore, PROJECT, readRows, READS, row, SESSION, SYSTEM, TASK, THREAD } from '../support/storeVectors'

/*
 * Who leads a thread, who stands in for them, where a thread's session starts, and what is written where a start failed or
 * waits for its worker, over a store the case makes, for the Rust to answer the same
 * (apps/runtime/crates/sessions/tests/leads.rs).
 */

const FILE = new URL('../../../../apps/runtime/crates/sessions/tests/vectors/leads.json', import.meta.url)
const { kept, vector } = vectors(FILE)
afterAll(kept)

const over = <A, E, R>(seed: ReadonlyArray<string>, work: Effect.Effect<A, E, R>) => overStore({ seed: [...BASE, ...seed] }, () => work)

type Event = Parameters<typeof eventRows>[0][number]
const sessionRow = (n: number, more: Parameters<typeof row>[1] = {}) =>
  row('provider_sessions', {
    id: idOf('sess', n),
    project_id: PROJECT,
    thread_id: THREAD,
    agent_id: 'claude-code',
    state: 'stopped',
    model: 'large',
    effort: 'low',
    started_at: at(-40 + n),
    ...more,
  })
/** What a session's lead was said of: `[session, type, payload]`. */
const of = (session: number, type: string, payload: unknown = {}): Event => [
  'provider_session',
  idOf('sess', session),
  `provider_session.${type}`,
  payload,
]
const plan = (type: string, payload: unknown = {}): Event => ['task_plan', idOf('plan', 1), `task_plan.${type}`, payload]
const LED = [of(1, 'starting'), of(1, 'active')]
const PLANNED: PlanStep = { key: 'implement', agentId: 'opencode', model: 'zen/glm-5', effort: 'high', skipped: false }

describe('who leads a thread', () => {
  interface Case {
    readonly seed?: ReadonlyArray<string>
    readonly events?: ReadonlyArray<Event>
    readonly changedAt?: string
    readonly held?: HeldTeamLead
  }
  const PICK = { agentId: 'opencode', model: 'zen/glm-5' }
  const CASES: Readonly<Record<string, Case>> = {
    'no session yet': {},
    'one that never came up': { events: [of(1, 'starting')] },
    'the session, no plan of its own': { events: LED },
    'the session of the last to start': {
      seed: [sessionRow(2), sessionRow(3, { agent_id: 'opencode', effort: null, started_at: at(-60) })],
      events: [...LED, of(3, 'starting'), of(3, 'active'), of(2, 'active')],
    },
    'the held one, as its replacement starts': {
      seed: [sessionRow(2)],
      events: [...LED, of(2, 'starting'), of(2, 'active')],
      held: { sessionId: SESSION },
    },
    'a held one still starting': { events: [of(1, 'starting')], held: { sessionId: SESSION } },
    'the held one’s next': {
      events: LED,
      held: { sessionId: SESSION, nextLead: { agentId: 'opencode', model: 'zen/glm-5', effort: 'high' } },
    },
    'the held one’s next model, its own effort kept': {
      seed: ["UPDATE provider_sessions SET model = 'large', effort = 'low'"],
      events: LED,
      held: { sessionId: SESSION, nextLead: { agentId: 'codex', model: 'small' } },
    },
    'the held one’s next agent, with no model': { events: LED, held: { sessionId: SESSION, nextLead: { agentId: 'opencode' } } },
    'a plan changed since it started': {
      seed: [planRow(1)],
      events: [...LED, plan('changed', { leadChanged: at(-10) })],
      changedAt: at(-10),
    },
    'a plan changed since the held one started, and it told of nobody': {
      seed: [planRow(1)],
      events: [...LED, plan('changed', { leadChanged: at(-10) })],
      changedAt: at(-10),
      held: { sessionId: SESSION },
    },
    'a plan changed before it started': {
      seed: [planRow(1)],
      events: [plan('changed', { leadChanged: at(-10) }), ...LED],
      changedAt: at(-10),
    },
    'a plan proposed since it started': {
      seed: [planRow(1, { state: 'proposed', proposed_at: at(-20) })],
      events: [...LED, plan('proposed')],
      changedAt: at(-20),
    },
    'a plan replaced since': {
      seed: [planRow(1, { state: 'replaced' })],
      events: [...LED, plan('changed', { leadChanged: at(-10) })],
      changedAt: at(-10),
    },
    'a plan of before its changes were kept, since': { events: LED, changedAt: at(-10) },
    'a plan of before its changes were kept, earlier': { events: LED, changedAt: at(-50) },
    'a pick waiting': { events: [...LED, of(1, 'lead_choice_changed', { choice: PICK, nextLead: PICK })] },
    'a pick waiting, of the agent alone': {
      events: [...LED, of(1, 'lead_choice_changed', { choice: { agentId: 'codex' }, nextLead: { agentId: 'codex', model: null } })],
    },
    'a pick waiting, held, with another next': {
      events: [...LED, of(1, 'lead_choice_changed', { choice: PICK, nextLead: PICK })],
      held: { sessionId: SESSION, nextLead: { agentId: 'codex', effort: 'high' } },
    },
    'a pick waiting, and a plan changed since': {
      seed: [planRow(1)],
      events: [
        ...LED,
        of(1, 'lead_choice_changed', { choice: { agentId: 'codex', model: 'small' }, nextLead: { agentId: 'codex' } }),
        plan('changed', { leadChanged: at(-10) }),
      ],
      changedAt: at(-10),
    },
    'a pick since a plan changed': {
      seed: [planRow(1)],
      events: [
        ...LED,
        plan('changed', { leadChanged: at(-10) }),
        of(1, 'lead_choice_changed', { choice: { agentId: 'codex', model: 'small' }, nextLead: null }),
      ],
      changedAt: at(-10),
    },
    'a pick taken': {
      events: [
        ...LED,
        of(1, 'lead_choice_changed', { choice: PICK, nextLead: PICK }),
        of(1, 'lead_choice_changed', { nextLead: null, resolved: true }),
      ],
    },
    'a pick acknowledged, and a later one waiting': {
      events: [
        ...LED,
        of(1, 'lead_choice_changed', { choice: PICK, nextLead: PICK }),
        of(1, 'model_changed'),
        of(1, 'lead_choice_changed', { nextLead: { agentId: 'codex', effort: 'high' } }),
      ],
    },
    'an earlier pick acknowledged, not settled': {
      events: [
        ...LED,
        of(1, 'lead_choice_changed', { choice: PICK, nextLead: PICK }),
        of(1, 'effort_changed'),
        of(1, 'lead_choice_changed', { nextLead: null }),
      ],
    },
    'a pick a model set since is over': {
      events: [...LED, of(1, 'lead_choice_changed', { choice: PICK, nextLead: null }), of(1, 'model_changed')],
    },
    'a pick made at once, nothing since': { events: [...LED, of(1, 'lead_choice_changed', { choice: PICK, nextLead: null })] },
    'a choice of nothing': { events: [...LED, of(1, 'lead_choice_changed')] },
    'a pick a plan of before its changes were kept follows': {
      events: [...LED, of(1, 'lead_choice_changed', { choice: PICK, nextLead: null })],
      changedAt: at(-27),
    },
    'a pick a plan of before its changes were kept comes before': {
      events: [...LED, of(1, 'lead_choice_changed', { choice: PICK, nextLead: PICK })],
      changedAt: at(-27.5),
    },
  }
  for (const [name, { seed = [], events = [], changedAt, held }] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const rows = [...seed, ...eventRows(events)]
        const [team, next] = yield* over(
          rows,
          Effect.all([teamLeadsOf(THREAD, PLANNED, changedAt, held), teamLeadOf(THREAD, PLANNED, changedAt, held)]),
        )
        if (JSON.stringify(team.next) !== JSON.stringify(next)) throw new Error('teamLeadOf is teamLeadsOf’s next')
        vector(`team: ${name}`, { does: 'team', seed: rows, planned: PLANNED, changedAt, held }, team)
      }),
    )
})

const KEPT: StandIn = { agentId: 'codex', model: 'gpt/large', effort: 'high', accountId: 'acc_1', until: at(60), why: 'limit' }

describe('who a session stands in for', () => {
  const started = (standsIn?: unknown): Event => of(1, 'starting', standsIn === undefined ? {} : { standsIn })
  const steps = (lead: unknown) => ({ parameters: JSON.stringify({ steps: [{ key: 'review', agentId: 'x', model: 'y' }, lead] }) })
  const lead = (agentId: string | null, model: string | null, effort?: string) => ({
    key: 'implement',
    agentId,
    model,
    ...(effort === undefined ? {} : { effort }),
  })
  const ON = ["UPDATE provider_sessions SET agent_id = 'claude-code', model = 'opus'"]
  const CASES: Readonly<Record<string, { readonly seed?: ReadonlyArray<string>; readonly events?: ReadonlyArray<Event> }>> = {
    'no one': { events: [started()] },
    'no one, never started': {},
    'one kept in another shape': { events: [started({ agentId: 'codex' })] },
    'one, with no plan': { events: [started(KEPT)] },
    'one of before why was kept': { events: [started({ agentId: 'codex', model: null, effort: null, accountId: null, until: null })] },
    'a model set since': { events: [started(KEPT), of(1, 'model_changed')] },
    'an effort set since': { events: [started(KEPT), of(1, 'effort_changed')] },
    'a lead picked since': { events: [started(KEPT), of(1, 'lead_choice_changed', { choice: { agentId: 'x' } })] },
    'a pick taken since': { events: [started(KEPT), of(1, 'lead_choice_changed', { resolved: true })] },
    'the plan’s lead, its model': { seed: [...ON, planRow(1, steps(lead('codex', 'gpt/large')))], events: [started(KEPT)] },
    'another than the plan’s lead': { seed: [...ON, planRow(1, steps(lead('opencode', 'zen/glm', 'low')))], events: [started(KEPT)] },
    'a plan whose lead has no model': { seed: [...ON, planRow(1, steps(lead('opencode', null)))], events: [started(KEPT)] },
    'a plan with no lead': { seed: [...ON, planRow(1, steps(lead(null, 'zen/glm')))], events: [started(KEPT)] },
    'a plan replaced': { seed: [...ON, planRow(1, { ...steps(lead('opencode', 'zen/glm')), state: 'replaced' })], events: [started(KEPT)] },
    'on the plan’s own model': { seed: [...ON, planRow(1, steps(lead('opencode', 'zen/opus')))], events: [started(KEPT)] },
    'a lead picked before it, since the plan': {
      seed: [...ON, sessionRow(2), planRow(1, steps(lead('opencode', 'zen/glm')))],
      events: [
        plan('proposed'),
        of(2, 'lead_choice_changed', { choice: { agentId: 'x', model: 'x/large', effort: 'max' } }),
        started(KEPT),
      ],
    },
    'a lead picked with no model, since the plan': {
      seed: [...ON, sessionRow(2), planRow(1, steps(lead('opencode', 'zen/glm')))],
      events: [plan('proposed'), of(2, 'lead_choice_changed', { choice: { agentId: 'x' } }), started(KEPT)],
    },
    'a lead picked before the plan changed': {
      seed: [...ON, sessionRow(2), planRow(1, steps(lead('opencode', 'zen/glm')))],
      events: [
        plan('proposed'),
        of(2, 'lead_choice_changed', { choice: { agentId: 'x', model: 'x/large' } }),
        plan('changed', { leadChanged: at(1) }),
        started(KEPT),
      ],
    },
    'a lead picked, with a plan nothing says when of': {
      seed: [...ON, sessionRow(2), planRow(1, steps(lead('opencode', 'zen/glm')))],
      events: [of(2, 'lead_choice_changed', { choice: { agentId: 'x', model: 'x/sonnet' } }), plan('changed'), started(KEPT)],
    },
    'a lead picked, with no plan': {
      seed: [...ON, sessionRow(2)],
      events: [of(2, 'lead_choice_changed', { choice: { agentId: 'x', model: 'x/sonnet' } }), started(KEPT)],
    },
  }
  const same = (a: { readonly model: string | null }, b: { readonly model: string | null }) =>
    a.model?.split('/').at(-1) === b.model?.split('/').at(-1)
  for (const [name, { seed = [], events = [] }] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const rows = [...seed, ...eventRows(events)]
        let models = false
        const found = yield* over(
          rows,
          standInOf(
            SESSION,
            Effect.sync(() => {
              models = true
              return same
            }),
          ),
        )
        vector(
          `stands in: ${name}`,
          { does: 'stands in', seed: rows },
          { found: Option.getOrNull(found as Option.Option<StandIn>), models },
        )
      }),
    )
})

describe('when the lead it stands in for is back', () => {
  const stall = (state?: string): ReadonlyArray<string> =>
    state === undefined ? [] : stepRows(1, 'implement', { state, hold_reason: state === 'held' ? 'usage_limit' : null })
  const after: StandIn = { ...KEPT, why: 'stall', until: null, attemptId: idOf('natt', 1) }
  const { attemptId: _, ...unnamed } = after
  const CASES: Readonly<Record<string, { readonly standsIn: StandIn; readonly out?: string; readonly seed?: ReadonlyArray<string> }>> = {
    'its usage, back': { standsIn: KEPT },
    'its usage, out still': { standsIn: KEPT, out: at(90) },
    'its usage, out until now': { standsIn: KEPT, out: at(0) },
    'of before why was kept': { standsIn: { agentId: 'codex', model: null, effort: null, accountId: null, until: at(60) } },
    'nearly out, its window not yet reset': { standsIn: { ...KEPT, why: 'low' } },
    'nearly out, its window reset': { standsIn: { ...KEPT, why: 'low', until: at(-1) } },
    'nearly out, no window known': { standsIn: { ...KEPT, why: 'low', until: null }, out: at(30) },
    'nearly out, then out for longer': { standsIn: { ...KEPT, why: 'low' }, out: at(600) },
    'nearly out, then out for less': { standsIn: { ...KEPT, why: 'low' }, out: at(30) },
    'a step not named': { standsIn: unnamed },
    'a step not there': { standsIn: after },
    ...Object.fromEntries(
      ['admitted', 'running', 'waiting_attention', 'held', 'completed', 'failed', 'interrupted'].map((state) => [
        `a step ${state}`,
        { standsIn: after, seed: stall(state) },
      ]),
    ),
  }
  for (const [name, { standsIn, out, seed = [] }] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const limit = () => Effect.succeed(out === undefined ? Option.none() : Option.some({ until: out } as never))
        const [when, back] = yield* over(
          seed,
          Effect.all([Effect.map(whenBack(standsIn, limit), Option.getOrNull), isBack(standsIn, limit)]),
        )
        vector(`back: ${name}`, { does: 'back', seed, standsIn, out }, { when, back })
      }),
    )
})

describe('where a thread’s session starts', () => {
  const step = (node_key: string, more = {}) =>
    threadRow(3, { kind: 'step', node_key, task_id: TASK, execution_id: idOf('wexe', 1), ...more })
  const MORE = [
    sessionRow(2, { started_at: at(-10) }),
    sessionRow(3, { state: 'failed', started_at: at(-5) }),
    sessionRow(4, { state: 'starting', started_at: at(-4) }),
  ]
  const CASES: Readonly<Record<string, { readonly seed?: ReadonlyArray<string>; readonly thread?: string; readonly live?: string }>> = {
    'a task’s': { thread: THREAD },
    'none there': { thread: idOf('thr', 9) },
    'a review’s, of a lead that runs': { seed: [step('review'), ...MORE], live: SESSION },
    'a review’s, of a lead that stopped': { seed: [step('review'), ...MORE] },
    'a review after a merge': { seed: [step('merge_review'), ...MORE] },
    'a review’s, of a task with no lead yet': {
      seed: [taskRow(2), threadRow(4, { task_id: OTHER_TASK }), step('review', { task_id: OTHER_TASK })],
    },
    'a review’s, of a task with no thread': { seed: [taskRow(2), step('review', { task_id: OTHER_TASK })] },
    'another step’s': { seed: [step('helper'), ...MORE] },
  }
  for (const [name, { seed = [], thread = OTHER_THREAD, live }] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const place = makeThreadPlace({ workers: undefined, liveSession: (id) => (id === THREAD ? live : undefined) })
        const found = yield* over(
          seed,
          Effect.map(place.placeOf(thread), (one) => one ?? null),
        )
        vector(`place: ${name}`, { does: 'place', seed, thread, live }, found)
      }),
    )

  const placed = (workerId: string | null, n = 1, more = {}) => planRow(n, { parameters: JSON.stringify({ steps: [], workerId }), ...more })
  const WORKERS: Readonly<Record<string, { readonly seed: ReadonlyArray<string>; readonly thread?: string }>> = {
    'a task’s on this computer': { seed: [placed(null)] },
    'a task’s with no plan': { seed: [] },
    'a task’s on a worker': { seed: [placed('worker_1')] },
    'a task’s moved to another': {
      seed: [placed('worker_1'), placed('worker_2', 2, { decided_at: at(-1) }), placed('worker_3', 3, { state: 'proposed' })],
    },
    'a review’s': { seed: [placed('worker_1'), step('review')], thread: OTHER_THREAD },
    'none there': { seed: [placed('worker_1')], thread: idOf('thr', 9) },
  }
  for (const [name, { seed, thread = THREAD }] of Object.entries(WORKERS))
    it.effect(`its worker: ${name}`, () =>
      Effect.gen(function* () {
        // The worker it is on is the one that is there for it, of a list of that one alone.
        const found: Array<{ readonly projectId: string; readonly workerId: string }> = []
        for (const workerId of ['worker_1', 'worker_2', 'worker_3']) {
          let asked = ''
          const list = (projectId: string) => {
            asked = projectId
            return [{ workerId }]
          }
          const place = makeThreadPlace({ workers: { list } as unknown as WorkerExecutionPlatform, liveSession: () => undefined })
          const connected = yield* over(
            seed,
            Effect.map(place.leadWorker(thread), (worker) => worker?.connected === true),
          )
          if (connected) found.push({ projectId: asked, workerId })
        }
        vector(`worker: ${name}`, { does: 'worker', seed, thread }, found[0] ?? null)
      }),
    )
})

const WRITTEN = {
  items: READS.items,
  feed: READS.feed,
  sessions: 'SELECT id, state, revision, ended_at FROM provider_sessions ORDER BY id',
  // Why it failed is said as each side says an error.
  facts: `SELECT aggregate_type, aggregate_id, aggregate_revision, type, json_remove(payload, '$.reason'), actor_id, occurred_at
    FROM record_events ORDER BY sequence`,
}

describe('what a thread says', () => {
  const unstarted = (model?: string, effort?: string) => ({
    thread: { projectId: PROJECT, threadId: THREAD } as unknown as ThreadContext,
    sessionId: SESSION,
    agent: { id: 'codex', name: 'Codex' },
    model,
    effort,
  })
  const full = Object.assign(new Error('database or disk is full'), { code: 'ERR_SQLITE_ERROR', errcode: 13 })
  const inState = (state: string) => [`UPDATE provider_sessions SET state = '${state}'`]
  const CASES: Readonly<
    Record<
      string,
      {
        readonly seed: ReadonlyArray<string>
        readonly holds?: string
        readonly full?: boolean
        readonly model?: string
        readonly effort?: string
      }
    >
  > = {
    'one starting': { seed: inState('starting'), model: 'large', effort: 'high' },
    'one starting, on no model': { seed: inState('starting') },
    'one starting, with the disk full': { seed: inState('starting'), full: true, model: 'large' },
    'one that came up': { seed: inState('active') },
    'one said already': { seed: inState('failed') },
    'one that has its thread': { seed: inState('active'), holds: SESSION },
    'one another took the thread from': { seed: inState('active'), holds: idOf('sess', 2) },
  }
  for (const [name, { seed, holds, model, effort, ...one }] of Object.entries(CASES))
    it.effect(`of a start that failed: ${name}`, () =>
      Effect.gen(function* () {
        const rows = yield* over(
          seed,
          Effect.gen(function* () {
            const background = yield* Background
            const scope = yield* Scope.make()
            const record = makeNeverStarted({
              background,
              reserve: { written: (write) => write, kept: (write) => write, leaving: Effect.void, letGo: Effect.void },
              sessionFact: (thread, sessionId, revision, type, payload = {}) =>
                fact({
                  projectId: thread.projectId,
                  aggregateType: 'provider_session',
                  aggregateId: sessionId,
                  revision,
                  type,
                  payload,
                  actorId: SYSTEM as ActorId,
                }),
              sessionsScope: scope,
              holds: () => holds,
            } as Parameters<typeof makeNeverStarted>[0])
            yield* record(unstarted(model, effort), Cause.fail(one.full === true ? full : new Error('Gone')))
            yield* background.settled
            yield* Scope.close(scope, Exit.void)
            return yield* readRows(WRITTEN)
          }) as Effect.Effect<unknown, unknown, never>,
        )
        vector(`unstarted: ${name}`, { does: 'unstarted', seed, holds, full: one.full === true, model, effort, reads: WRITTEN }, rows)
      }),
    )

  for (const [name, words] of Object.entries({
    'why too': { title: 'Waiting for Studio: another run holds it.', description: 'Its release works on one task at a time.' },
    'no more': { title: 'Waiting for Studio to connect again.', description: null },
  }))
    it.effect(`of its worker: ${name}`, () =>
      Effect.gen(function* () {
        const ref = { projectId: PROJECT as ProjectId, threadId: THREAD }
        const rows = yield* over(
          [],
          Effect.andThen(sayWaiting(ref, 'worker_1', words), readRows(WRITTEN)) as Effect.Effect<unknown, unknown, never>,
        )
        vector(`waiting: ${name}`, { does: 'waiting', seed: [], words, reads: WRITTEN }, rows)
      }),
    )
})
