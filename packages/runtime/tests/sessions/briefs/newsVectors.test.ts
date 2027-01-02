import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'

import { Models } from '../../../src/agents/models/models'
import { Policies } from '../../../src/policy/policies'
import { makeSessionBriefs } from '../../../src/sessions/briefs/briefs'
import { COMPACT } from '../../../src/sessions/briefs/compact'
import { coordinatorNews, modelNamer } from '../../../src/sessions/briefs/coordinatorNews'
import type { Store } from '../../../src/sessions/state'
import { alsoPlanned, siblingsOf } from '../../../src/sessions/siblings'
import { Agents } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import {
  ACTORS,
  COORDINATOR_ACTOR,
  eventRows,
  folderRow,
  INSTANCE,
  linkRow,
  planRow,
  taskRow,
  threadRow,
  turnRow,
} from '../../support/sessionSeeds'
import { at, BASE, COORDINATOR, idOf, overStore, PERSON, PROJECT, row, TASK, THREAD } from '../../support/storeVectors'

/*
 * What a coordinator hears of what happened while it wasn't speaking, a task's siblings, and the pull request it only
 * reviews, for the Rust that tells them to say the same (apps/runtime/crates/sessions/src/briefs/news, siblings.rs).
 */

const FILE = new URL('../../../../../apps/runtime/crates/sessions/tests/vectors/news.json', import.meta.url)
const { kept, vector } = vectors(FILE)
afterAll(kept)

const AGENTS = [
  { id: 'codex', name: 'Codex', models: [{ id: 'gpt-6-large', name: '6 Large' }] },
  {
    id: 'claude-code',
    name: 'Claude Code',
    models: [
      { id: 'swift', name: 'Swift 2' },
      { id: 'default', name: 'Default (recommended)' },
    ],
  },
  {
    id: 'open',
    name: 'Open',
    models: [
      { id: 'zen/glm-5', name: 'Zen/GLM-5' },
      { id: 'some/plume-3', name: 'Some/3 Quill' },
      { id: 'odd', name: '4 Odd' },
    ],
  },
]

const LAYERS = Policies.layer.pipe(
  Layer.provideMerge(
    Layer.mergeAll(
      Layer.succeed(Instance, INSTANCE),
      Layer.succeed(Agents, { list: AGENTS.map(({ id, name }) => ({ definition: { id, name } })) } as never),
      Layer.succeed(Models, { catalog: Effect.succeed(AGENTS.map(({ id, models }) => ({ agentId: id, models }))) } as never),
    ),
  ),
)

const over = <A>(seed: ReadonlyArray<string>, effect: Effect.Effect<A, unknown, Store>) =>
  overStore({ seed: [...BASE, ...seed] }, () => Effect.provide(effect, LAYERS as never)) as Effect.Effect<A, unknown>

type Event = Parameters<typeof eventRows>[0][number]

/** The coordinator's turn before, recorded first: what happened since is its news. */
const SPOKE: Event = ['turn_delivery', idOf('turn', 1), 'turn_delivery.requested']
const TURN = turnRow(1, { thread_id: COORDINATOR, prompt: 'What the person said' })

const step = (key: string, agentId: string, model: string | null, more: object = {}) => ({ key, agentId, model, skipped: false, ...more })
const LEAD = step('implement', 'codex', 'gpt-6-large')
const REVIEW = step('review', 'claude-code', 'swift')
const plan = (steps: ReadonlyArray<object>, end?: string | null, more: object = {}) =>
  JSON.stringify({ steps, reason: null, ...(end === undefined ? {} : { end }), ...more })

/** A plan of the coordinator's for a task of its own, as it stands, with what happened to it. */
const planned = (
  n: number,
  now: string,
  state: string,
  events: ReadonlyArray<readonly [type: string, actor?: string]>,
  more: { readonly before?: string; readonly by?: string; readonly task?: string; readonly startsAt?: string } = {},
) => ({
  rows: [
    taskRow(n, { state: more.task ?? 'open' }),
    planRow(n, { task_id: idOf('task', n), state, parameters: now, ...(more.startsAt === undefined ? {} : { starts_at: more.startsAt }) }),
  ],
  // Proposed before the coordinator last spoke, and what came after.
  before:
    more.before === undefined
      ? []
      : [['task_plan', idOf('plan', n), 'task_plan.proposed', JSON.parse(more.before), more.by ?? COORDINATOR_ACTOR] as Event],
  after: events.map(([type, actor]): Event => ['task_plan', idOf('plan', n), type, {}, actor ?? PERSON]),
})

const seedOf = (
  parts: ReadonlyArray<{
    readonly rows: ReadonlyArray<string>
    readonly before?: ReadonlyArray<Event>
    readonly after: ReadonlyArray<Event>
  }>,
) => [
  ...ACTORS,
  TURN,
  ...parts.flatMap(({ rows }) => rows),
  ...eventRows([...parts.flatMap(({ before }) => before ?? []), SPOKE, ...parts.flatMap(({ after }) => after)]),
]

const BOTH = plan([LEAD, REVIEW])

const PLANS = [
  planned(10, plan([LEAD, step('review', 'claude-code', 'default')], 'ready'), 'proposed', [['task_plan.changed']], { before: BOTH }),
  planned(
    11,
    plan([step('implement', 'codex', 'gpt-6-large', { effort: 'high' }), step('review', 'open', 'zen/glm-5', { skipped: true })], 'none'),
    'accepted',
    [['task_plan.changed'], ['task_plan.accepted']],
    {
      before: plan([step('implement', 'codex', null), step('review', 'open', 'some/plume-3')], 'draft'),
      by: PERSON,
    },
  ),
  planned(12, plan([step('implement', 'open', 'odd'), step('review', 'gone', 'its-own')], null), 'accepted', [['task_plan.accepted']], {
    task: 'done',
  }),
  planned(13, BOTH, 'accepted', [['task_plan.accepted']], { task: 'abandoned' }),
  planned(14, BOTH, 'declined', [['task_plan.declined']]),
  planned(15, BOTH, 'proposed', [['task_plan.held']]),
  planned(16, BOTH, 'proposed', [['task_plan.held']], { startsAt: at(30) }),
  planned(17, BOTH, 'replaced', [['task_plan.changed']]),
  planned(18, plan([LEAD], null, { aside: true }), 'accepted', [['task_plan.accepted']]),
  // Changed by the coordinator itself, and by the person with nothing recorded of how it was proposed.
  planned(19, BOTH, 'accepted', [['task_plan.changed', COORDINATOR_ACTOR], ['task_plan.accepted']]),
  planned(
    20,
    plan([step('implement', 'codex', 'gpt-6-large', { effort: 'low' }), REVIEW]),
    'proposed',
    [['task_plan.changed'], ['task_plan.changed']],
    {
      before: plan([step('implement', 'codex', 'gpt-6-large', { effort: 'high' })]),
      startsAt: at(30),
    },
  ),
  planned(21, plan([step('implement', 'codex', 'gpt-6-large')]), 'proposed', [['task_plan.changed']], {
    before: plan([step('implement', 'codex', 'gpt-6-large', { effort: 'high' })]),
  }),
  { rows: [], after: [['task_plan', idOf('plan', 99), 'task_plan.changed'] as Event] },
]

const drafted = (
  n: number,
  state: string,
  events: ReadonlyArray<readonly [type: string, actor?: string]>,
  more: { readonly was?: string; readonly thread?: string } = {},
) => ({
  rows: [
    row('issue_drafts', {
      id: idOf('idr', n),
      project_id: PROJECT,
      thread_id: more.thread ?? COORDINATOR,
      connection_id: idOf('conn', 1),
      product: 'linear',
      tracker_name: 'Linear',
      container: 'DEV',
      container_name: 'Development',
      title: `Issue ${n}`,
      body: 'Its words',
      state,
      drafted_by_actor_id: COORDINATOR_ACTOR,
      created_at: at(-20),
      updated_at: at(-20),
      ...(state === 'filed' ? { issue_ref: 'x1', issue_key: `DEV-${n}`, issue_url: `https://linear.app/acme/issue/DEV-${n}` } : {}),
      ...(state === 'failed' || state === 'uncertain' ? { error: 'Linear is down.' } : {}),
    }),
  ],
  before:
    more.was === undefined ? [] : [['issue_draft', idOf('idr', n), 'issue_draft.drafted', { title: more.was }, COORDINATOR_ACTOR] as Event],
  after: events.map(([type, actor]): Event => ['issue_draft', idOf('idr', n), type, {}, actor ?? PERSON]),
})

const DRAFTS = [
  drafted(1, 'filed', [['issue_draft.changed'], ['issue_draft.filed']], { was: 'What it was' }),
  drafted(2, 'filed', [['issue_draft.filed']], { was: 'Issue 2' }),
  drafted(3, 'discarded', [['issue_draft.discarded']]),
  drafted(4, 'discarded', [['issue_draft.uncertain'], ['issue_draft.changed'], ['issue_draft.discarded']], { was: 'What it was' }),
  drafted(5, 'failed', [['issue_draft.failed']]),
  drafted(6, 'uncertain', [['issue_draft.uncertain']]),
  drafted(7, 'draft', [['issue_draft.changed']], { was: 'What it was' }),
  drafted(8, 'draft', [['issue_draft.changed']], { was: 'Issue 8' }),
  drafted(9, 'draft', [['issue_draft.changed', COORDINATOR_ACTOR]], { was: 'What it was' }),
  drafted(10, 'filed', [['issue_draft.filed']], { thread: THREAD }),
  drafted(11, 'draft', [['issue_draft.changed']]),
]

const changed = (
  n: number,
  state: string,
  by: 'coordinator' | 'althar',
  events: ReadonlyArray<readonly [type: string, actor?: string]>,
  more: {
    readonly note?: string
    readonly thread?: string
    /** Its entries, beside the one it has; and the receipts of what became of them, by its entry and its state. */
    readonly entries?: ReadonlyArray<Readonly<Record<string, unknown>>>
    readonly receipts?: ReadonlyArray<readonly [entry: number, state: string]>
  } = {},
) => ({
  rows: [
    ...(more.receipts ?? []).map(([entry, state], place) =>
      row('mutation_receipts', {
        id: idOf('mut', n * 10 + place),
        project_id: PROJECT,
        work_item_id: idOf('work', n * 10 + place),
        target: 'linear:DEV',
        operation: 'change_issue',
        idempotency_key: `issue_change:${idOf('ich', n)}:${entry}`,
        state,
        request: '{}',
        created_at: at(-20),
      }),
    ),
    row('issue_changes', {
      id: idOf('ich', n),
      project_id: PROJECT,
      thread_id: more.thread ?? COORDINATOR,
      changes: JSON.stringify([
        { key: `DEV-${n}`, tracker: 'Linear', change: { status: { id: 's1', name: 'Done' } }, comment: 'It is done.' },
        ...(more.entries ?? []),
      ]),
      note: more.note ?? null,
      state,
      error: state === 'failed' ? 'DEV-1 is gone.' : null,
      proposed_by: by,
      proposed_by_actor_id: COORDINATOR_ACTOR,
      created_at: at(-20),
      updated_at: at(-20),
    }),
  ],
  after: events.map(([type, actor]): Event => ['issue_change', idOf('ich', n), type, {}, actor ?? PERSON]),
})

const CHANGES = [
  changed(1, 'applied', 'coordinator', [['issue_change.applied']]),
  changed(2, 'applied', 'althar', [['issue_change.applied']], { note: 'its task is done' }),
  changed(3, 'discarded', 'coordinator', [['issue_change.discarded']]),
  changed(4, 'discarded', 'althar', [['issue_change.discarded']]),
  changed(5, 'failed', 'coordinator', [['issue_change.failed']]),
  changed(6, 'pending', 'althar', [['issue_change.proposed', INSTANCE.systemId]], { note: 'its task is done' }),
  changed(7, 'pending', 'althar', [['issue_change.proposed', INSTANCE.systemId]]),
  changed(8, 'applied', 'coordinator', [
    ['issue_change.proposed', COORDINATOR_ACTOR],
    ['issue_change.applied', COORDINATOR_ACTOR],
  ]),
  changed(9, 'pending', 'coordinator', [['issue_change.failed']]),
  changed(10, 'applied', 'coordinator', [['issue_change.applied']], { thread: THREAD }),
  changed(11, 'discarded', 'coordinator', [['issue_change.discarded']], {
    entries: [
      { key: 'DEV-2', tracker: 'Linear', change: {}, comment: 'So is this.' },
      { key: '#3', tracker: 'GitHub', change: { close: true } },
      { key: '#4', tracker: 'GitHub', change: { title: 'New' }, applied: true },
      { key: '#5', tracker: 'GitHub', change: {}, link: { url: 'https://github.test/pull/1', title: 'One' } },
      { key: '#6', tracker: 'GitHub', change: { due: null } },
    ],
    receipts: [
      [0, 'confirmed'],
      [1, 'uncertain'],
      [1, 'failed'],
      [2, 'intended'],
      [5, 'failed'],
    ],
  }),
  changed(12, 'discarded', 'althar', [['issue_change.discarded']], { receipts: [[0, 'uncertain']] }),
]

/** An issue moved as its task started, by link 1. */
const STARTED = {
  rows: [
    linkRow(1, { product: 'linear', kind: 'issue', connection_id: idOf('conn', 1) }),
    linkRow(2, { product: 'gitlab', kind: 'issue' }),
    linkRow(3, { kind: 'issue' }),
  ],
  after: [
    ['external_link', idOf('xlink', 1), 'external_link.issue_started', { key: 'DEV-1', moved: true, status: { name: 'Doing' } }],
    ['external_link', idOf('xlink', 2), 'external_link.issue_started', { moved: true }],
    ['external_link', idOf('xlink', 1), 'external_link.issue_started', { key: 'DEV-1', moved: false }],
    ['external_link', idOf('xlink', 3), 'external_link.issue_start_failed', { key: '#4', error: 'it refused' }],
    ['external_link', idOf('xlink', 1), 'external_link.issue_start_failed', {}],
  ] as ReadonlyArray<Event>,
}

const MADE = {
  rows: [],
  after: [
    ['task', TASK, 'task.made_change', { was: 'Try it', review: REVIEW, end: 'ready' }],
    ['task', TASK, 'task.made_change', { was: 'Fix the total', review: null, end: null }],
    ['task', TASK, 'task.made_change', { end: 'none' }],
  ] as ReadonlyArray<Event>,
}

const news = (payload: object, link = 1): Event => ['external_link', idOf('xlink', 4 + link), 'external_link.news', payload]
const followed = (payload: object): Event => ['followed_pull', idOf('fpull', 1), 'followed_pull.news', payload]
const SAME = { name: '#4', repository: 'acme/app' }

const PULLS = {
  rows: [linkRow(5, { snapshot: '{"number":12}' }), linkRow(6, { snapshot: '{}' })],
  after: [
    news({ kind: 'merged' }, 2),
    ...['passed', 'failed', 'running'].map((outcome) => news({ kind: 'checks', outcome })),
    ...['checks_handed', 'merged', 'closed', 'said'].map((kind) => news({ kind })),
    ...['approved', 'changes_requested', 'commented'].map((verdict) => news({ kind: 'review', verdict })),
    ...['checks', 'conflict', 'removed', undefined].map((reason) => news({ kind: 'queue_left', reason })),
    news({ kind: 'queue_left', reason: 'checks', failed: ['lint', 'test'], main: 'Main is red.', jobs: [] }),
    news({
      kind: 'queue_left',
      reason: 'checks',
      failed: ['lint', 'test', 'build', 'e2e', 'one'],
      jobs: [
        { name: 'lint', url: 'https://example.com/1' },
        { name: '', url: '' },
        { missing: 'it is gone', url: 'https://example.com/2' },
        { name: 'test', url: null, missing: null },
      ],
    }),
    news({ kind: 'queue_left', reason: 'checks', failed: ['lint', 'test', 'e2e'], jobs: [{ name: 'lint' }] }),
    news({ kind: 'queue_left', reason: 'checks', failed: ['lint'], jobs: [{ name: 'lint' }] }),
    ...['opened', 'merged', 'closed', 'said'].map((kind) => followed({ kind, ...SAME })),
    ...['passed', 'failed', 'running'].map((outcome) => followed({ kind: 'checks', outcome, sha: 'a1b2c3d4e5f6', ...SAME })),
    followed({ kind: 'checks', outcome: 'passed', sha: 'not a commit', fromFork: true, ...SAME }),
    followed({ kind: 'checks', outcome: 'failed', ...SAME }),
    followed({ kind: 'opened', name: '#4' }),
    followed({ kind: 'opened', repository: 'acme/app' }),
    ...[
      'stop',
      'stop_turn',
      'hold',
      'restart',
      'done',
      'keep',
      'discard',
      'merge_here',
      'push_here',
      'as_is',
      'skip_review',
      'again',
      'hand_on',
      'odd',
    ].map((move): Event => ['task', TASK, 'task.ask_answered', { move, state: 'done', said: 'It stopped.' }]),
    ...['done', 'moot', 'no'].map((state): Event => ['task', TASK, 'task.ask_answered', { move: 'stop', state, said: null }]),
    ['task', TASK, 'task.ask_answered', { move: 'stop', state: 'moot', said: 'It had stopped.' }] as Event,
  ],
}

const MERGED = { rows: PULLS.rows, after: [news({ kind: 'merged' })] }
const turns = (rows: ReadonlyArray<string>, count: number) => [
  ...ACTORS,
  ...rows,
  linkRow(5, { snapshot: '{"number":12}' }),
  ...eventRows(
    Array.from({ length: count }, (_, n): ReadonlyArray<Event> => [
      ['turn_delivery', idOf('turn', n + 1), 'turn_delivery.requested'],
      news({ kind: 'merged' }),
      news({ kind: n === 0 ? 'closed' : 'checks_handed' }),
    ]).flat(),
  ),
]

const NEWS: Readonly<Record<string, ReadonlyArray<string>>> = {
  'never having spoken': [...ACTORS, linkRow(5, { snapshot: '{"number":12}' }), ...eventRows([news({ kind: 'merged' })])],
  'nothing since': seedOf([]),
  'nothing to say of what happened': seedOf([PLANS[7]!]),
  'all there is': seedOf([...PLANS, ...DRAFTS, ...CHANGES, STARTED, MADE, PULLS]),
  'plans alone': seedOf(PLANS),
  'issues alone': seedOf(DRAFTS),
  'changes to issues alone': seedOf(CHANGES),
  'issues moved alone': seedOf([STARTED]),
  'issues moved, and plans': seedOf([STARTED, PLANS[4]!]),
  'tasks made changes alone': seedOf([MADE]),
  'pull requests alone': seedOf([MERGED]),
  'since the last turn that was read': turns(
    [
      turnRow(1, { thread_id: COORDINATOR, prompt: 'One', state: 'interrupted' }),
      turnRow(2, { thread_id: COORDINATOR, prompt: 'Two', state: 'failed' }),
      turnRow(3, { thread_id: COORDINATOR, prompt: COMPACT }),
      turnRow(4, { thread_id: THREAD, prompt: 'Another’s' }),
    ],
    4,
  ),
  'since one with no prompt kept': turns(
    [turnRow(1, { thread_id: COORDINATOR, prompt: 'One' }), turnRow(2, { thread_id: COORDINATOR })],
    2,
  ),
  'since the first, where none was read': turns(
    [turnRow(1, { thread_id: COORDINATOR, prompt: 'One', state: 'failed' }), turnRow(2, { thread_id: COORDINATOR, prompt: COMPACT })],
    2,
  ),
}

describe('what a coordinator hears happened', () => {
  for (const [name, seed] of Object.entries(NEWS))
    it.effect(name, () =>
      Effect.gen(function* () {
        const said = yield* over(
          seed,
          Effect.flatMap(modelNamer, (named) => coordinatorNews(COORDINATOR, PROJECT, named)) as Effect.Effect<
            string | null,
            unknown,
            Store
          >,
        )
        vector(`news: ${name}`, { does: 'news', seed, agents: AGENTS }, said)
      }),
    )
})

const asked = (request: string | null) => `UPDATE tasks SET request = ${request === null ? 'NULL' : `'${request}'`} WHERE id = '${TASK}'`
const sibling = (n: number, more: Parameters<typeof taskRow>[1] = {}) => [
  taskRow(n, { request: 'Do both', ...more }),
  threadRow(100 + n, { task_id: idOf('task', n) }),
]
const COORDINATING = turnRow(9, { thread_id: COORDINATOR, requested_at: '2026-11-02T08:00:00.000Z', ended_at: null })

const SIBLINGS: Readonly<Record<string, ReadonlyArray<string>>> = {
  'made in one turn, still under way': [
    asked('Do both'),
    COORDINATING,
    ...sibling(3),
    ...sibling(2),
    ...sibling(4, { request: 'Another' }),
    turnRow(1, { thread_id: idOf('thr', 103) }),
  ],
  'made in one turn, over since': [
    asked('Do both'),
    turnRow(9, { thread_id: COORDINATOR, requested_at: at(-3600), ended_at: at(3600) }),
    ...sibling(2),
  ],
  'made in another turn': [
    asked('Do both'),
    turnRow(9, { thread_id: COORDINATOR, requested_at: at(-3600), ended_at: at(-3599) }),
    ...sibling(2),
  ],
  'made with no request': [asked(null), COORDINATING, ...sibling(2)],
}

describe('a task’s siblings', () => {
  for (const [name, seed] of Object.entries(SIBLINGS))
    it.effect(name, () =>
      Effect.gen(function* () {
        const found = yield* over(seed, siblingsOf(TASK) as Effect.Effect<Effect.Success<ReturnType<typeof siblingsOf>>, unknown, Store>)
        vector(
          `siblings: ${name}`,
          { does: 'siblings', seed },
          {
            found: found.map(({ heard, ...of }) => ({ ...of, heard: heard === 1 })),
            said: alsoPlanned(found),
            since: alsoPlanned(found, true),
          },
        )
      }),
    )
})

const REVIEWED = {
  repository: ['acme', 'app'],
  number: 12,
  url: 'https://github.com/acme/app/pull/12',
  title: 'Count from zero',
  author: 'someone',
  member: false,
  fork: null,
  outside: true,
  head: 'a'.repeat(40),
  base: 'main',
  baseCommit: 'b'.repeat(40),
  since: 'c'.repeat(40),
  additions: null,
  deletions: null,
  changedFiles: null,
  words: { noun: 'pull request', short: 'PR', prefix: '#' },
}
const { fork: _, ...FORKLESS } = REVIEWED
const reviewLink = (snapshot: unknown, more: Parameters<typeof linkRow>[1] = {}) =>
  linkRow(1, { kind: 'review', connection_id: idOf('conn', 1), snapshot: JSON.stringify(snapshot), ...more })

const REVIEWS: Readonly<Record<string, ReadonlyArray<string>>> = {
  'reviews nothing': [linkRow(1)],
  'reviews one its connection is gone from': [reviewLink(REVIEWED, { connection_id: null })],
  'reviews one that doesn’t read': [reviewLink(FORKLESS)],
  'reviews one, and works too': [reviewLink(REVIEWED), folderRow(1)],
  'reviews one, with no copy yet': [reviewLink(REVIEWED)],
  'reviews one trusted': [
    reviewLink({ ...REVIEWED, fork: ['someone', 'app'], merged: true }),
    folderRow(1, { access: 'read', trust: 'full' }),
    folderRow(2, { access: 'read', trust: 'safe', path: '$FOLDER/next' }),
  ],
  'reviews one not trusted yet': [
    reviewLink(REVIEWED),
    folderRow(1, { access: 'read' }),
    folderRow(2, { state: 'removed', path: '$FOLDER/next' }),
  ],
}

describe('the pull request a task only reviews', () => {
  for (const [name, seed] of Object.entries(REVIEWS))
    it.effect(name, () =>
      Effect.gen(function* () {
        const found = yield* over(
          seed,
          Effect.gen(function* () {
            const briefs = makeSessionBriefs({ instance: INSTANCE, policies: yield* Policies, threads: new Map() })
            return yield* briefs.reviewingOf(TASK)
          }) as Effect.Effect<{ readonly review: { readonly linkId: string } | null; readonly trust: string | null }, unknown, Store>,
        )
        vector(`review: ${name}`, { does: 'review', seed }, found)
      }),
    )
})
