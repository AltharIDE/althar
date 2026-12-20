import { hunksOf } from './change.ts'

/*
 * What each direction tells about the change, over the same hunks: the
 * chapters in the order the work was reasoned through (A), the modules and
 * how their ties move (B), the path a round takes at run time (C), the calls
 * only a person can make (D) and what the change made beside its code (E).
 * A real build would have an agent write these from the diff and the task's
 * record; here they are written by hand.
 */

export const P = {
  watcher: 'packages/runtime/src/workflow/changes/checksWatcher.ts',
  runtime: 'packages/runtime/src/runtime.ts',
  model: 'packages/connectors/src/model/model.ts',
  ghChecks: 'packages/connectors/src/codeHosts/github/checks.ts',
  github: 'packages/connectors/src/codeHosts/github/github.ts',
  gitlab: 'packages/connectors/src/codeHosts/gitlab/checks.ts',
  bitbucket: 'packages/connectors/src/codeHosts/bitbucket/checks.ts',
  fake: 'packages/connectors/src/testing/fakeHost.ts',
  migration: 'packages/persistence-sqlite/src/migrations/0187_link_checks.sql',
  schema: 'packages/persistence-sqlite/schema.sql',
  snapshots: 'packages/runtime/src/store/records/linkSnapshots.ts',
  followUps: 'packages/runtime/src/store/records/followUps.ts',
  listening: 'packages/runtime/src/workflow/changes/listening.ts',
  appear: 'packages/runtime/src/workflow/changes/checksAppear.ts',
  words: 'packages/runtime/src/workflow/changes/followUpWords.ts',
  contract: 'packages/contracts/src/api/shared.ts',
  apiSchema: 'packages/contracts/api.schema.json',
  checksWait: 'packages/ui/src/outputs/ChecksWait/ChecksWait.tsx',
  kitWords: 'packages/words/src/en/kit/outputs.ts',
  outputs: 'apps/desktop/src/renderer/features/task/Outputs.tsx',
  adr: 'docs/decisions/connections.md',
  watcherTest: 'packages/runtime/tests/workflow/checksWatcher.test.ts',
  ghTest: 'packages/connectors/tests/github/checks.test.ts',
  listeningTest: 'packages/runtime/tests/workflow/listening.test.ts',
  measures: '.github/measures.json',
} as const

const h = (path: string, n: number) => `${path}#${n}`

/** What each hunk does, in a line: said above it wherever it shows. */
export const CAPTIONS: Readonly<Record<string, string>> = {
  [h(P.watcher, 0)]: 'The new loop: a round per host, kept on the link, a follow-up for each head that went red.',
  [h(P.runtime, 0)]: 'Imported where the runtime starts its background work.',
  [h(P.runtime, 1)]: 'Started beside the runtime’s other loops.',
  [h(P.model, 0)]: 'A host says how many heads one call takes, and how often to read it.',
  [h(P.model, 1)]: '`checks` for one pull request becomes `checksOf` for many.',
  [h(P.ghChecks, 0)]: 'One GraphQL query for up to 50 heads, each an alias, the heads as variables.',
  [h(P.github, 0)]: 'Uses the batch read.',
  [h(P.github, 1)]: 'GitHub takes 50 heads a call.',
  [h(P.github, 2)]: '`checksOf` wired in place of `checks`.',
  [h(P.gitlab, 0)]: 'A project’s latest pipelines in one call, each head picked out by its sha.',
  [h(P.bitbucket, 0)]: 'Still one call a head, every 90 seconds, to stay under Bitbucket’s limit.',
  [h(P.fake, 0)]: 'The fake host takes three heads a call, so tests cross calls…',
  [h(P.fake, 1)]: '…and dies on more, so a batch too big fails its test.',
  [h(P.migration, 0)]: 'When checks were last read, and an index of open links by connection.',
  [h(P.schema, 0)]: 'Regenerated from the migrations.',
  [h(P.snapshots, 0)]: 'The open pull requests on a connection, at their heads, oldest first.',
  [h(P.followUps, 0)]: 'A new kind of end: checks failed at a head, keyed by the head and what failed.',
  [h(P.listening, 0)]: '`Duration` is no longer used here.',
  [h(P.listening, 1)]: 'The poll per pull request, its jitter and its Live publish, taken out.',
  [h(P.appear, 0)]: 'The lead is woken by a follow-up rather than a Live listener.',
  [h(P.words, 0)]: 'What the lead is told names the check, or how many failed.',
  [h(P.contract, 0)]: '`seenAt` on the wire, optional.',
  [h(P.apiSchema, 0)]: 'Regenerated from the contract.',
  [h(P.checksWait, 0)]: 'The kit’s ChecksWait takes `seenAt`…',
  [h(P.checksWait, 1)]: '…reads it…',
  [h(P.checksWait, 2)]: '…and says it as a time ago, the full time on hover.',
  [h(P.kitWords, 0)]: '“Checked 1 min ago”.',
  [h(P.outputs, 0)]: 'The Outputs card passes it on.',
  [h(P.adr, 0)]: 'The decision, and what it gave up.',
  [h(P.watcherTest, 0)]: 'Calls per round, one wake per failure, a refused host holding back only itself.',
  [h(P.ghTest, 0)]: 'One query with the heads as variables; a missing head left out.',
  [h(P.listeningTest, 0)]: 'The poll’s tests go with the poll.',
  [h(P.measures, 0)]: 'Listeners on Live: 41 → 40.',
}

/* A · Chapters: the change in the order the work was reasoned through, the core first. */

export interface Chapter {
  readonly id: string
  readonly title: string
  readonly why: string
  readonly hunks: ReadonlyArray<string>
  /** Folded at the end, read only when asked: what tools made. */
  readonly generated?: boolean
}

export const CHAPTERS: ReadonlyArray<Chapter> = [
  {
    id: 'watcher',
    title: 'One watcher per host',
    why: 'The core of the change. One loop per connected host takes the place of a poll per pull request. Each round reads the host’s open pull requests, asks for their checks in as few calls as the host allows, keeps what it heard, and owes a follow-up for a head that went red.',
    hunks: [h(P.watcher, 0), h(P.runtime, 0), h(P.runtime, 1)],
  },
  {
    id: 'batch',
    title: 'One call for many pull requests',
    why: 'What the watcher asks of each host. The model trades `checks` for `checksOf` and says how many heads a call takes. GitHub reads 50 in one GraphQL query, GitLab a project’s latest pipelines, Bitbucket still one.',
    hunks: [
      h(P.model, 0),
      h(P.model, 1),
      h(P.ghChecks, 0),
      h(P.github, 0),
      h(P.github, 1),
      h(P.github, 2),
      h(P.gitlab, 0),
      h(P.bitbucket, 0),
      h(P.fake, 0),
      h(P.fake, 1),
    ],
  },
  {
    id: 'kept',
    title: 'Where checks are kept',
    why: 'What a round hears is kept on the pull request’s link, with when it was read. Open links are found by a new index, so a round reads the 28 it needs, not all 4,100.',
    hunks: [h(P.migration, 0), h(P.snapshots, 0)],
  },
  {
    id: 'wake',
    title: 'A failure wakes the lead once',
    why: 'A head that went red owes a follow-up instead of publishing on Live. The wake survives a restart, and the same failure heard in two rounds is one wake.',
    hunks: [h(P.followUps, 0), h(P.appear, 0), h(P.words, 0)],
  },
  {
    id: 'out',
    title: 'What it took out',
    why: 'The poll per pull request goes, with its jitter and the Live publish that woke the lead.',
    hunks: [h(P.listening, 1), h(P.listening, 0)],
  },
  {
    id: 'seen',
    title: 'What the person sees',
    why: 'The Outputs card says when checks were last read. The wire gains `seenAt` as optional, so an older window still reads a newer workspace.',
    hunks: [h(P.contract, 0), h(P.outputs, 0), h(P.checksWait, 0), h(P.checksWait, 1), h(P.checksWait, 2), h(P.kitWords, 0)],
  },
  {
    id: 'tests',
    title: 'Tests and the decision record',
    why: 'Tests of the watcher and of GitHub’s batch read take the place of the poll’s. The decision record says what was given up.',
    hunks: [h(P.watcherTest, 0), h(P.ghTest, 0), h(P.listeningTest, 0), h(P.adr, 0)],
  },
  {
    id: 'generated',
    title: 'Made by tools',
    why: 'Regenerated, not written: the schema, the wire’s snapshot and the measures.',
    hunks: [h(P.schema, 0), h(P.apiSchema, 0), h(P.measures, 0)],
    generated: true,
  },
]

/* B · The map: the modules the change touches, in their layers, and the ties between them before and after. */

export type Moved = 'added' | 'changed' | 'same' | 'removed'

export interface Layer {
  readonly id: string
  readonly name: string
  readonly y: number
  readonly height: number
}

export const LAYERS: ReadonlyArray<Layer> = [
  { id: 'window', name: 'Window', y: 0, height: 78 },
  { id: 'contract', name: 'Contract', y: 78, height: 70 },
  { id: 'runtime', name: 'Runtime', y: 148, height: 166 },
  { id: 'hosts', name: 'Code hosts', y: 314, height: 78 },
  { id: 'database', name: 'Database', y: 392, height: 70 },
]

export interface Module {
  readonly id: string
  readonly name: string
  /** Where it lives, short. */
  readonly where: string
  readonly layer: string
  /** Its centre on the map. */
  readonly x: number
  readonly y: number
  readonly w?: number
  readonly moved: Moved
  /** Its place in the reading order, the chapter it is read in. */
  readonly chapter?: string
  readonly files: ReadonlyArray<string>
  /** What it is, for one the change doesn't touch. */
  readonly note?: string
}

export const MODULES: ReadonlyArray<Module> = [
  {
    id: 'outputs',
    name: 'Outputs card',
    where: 'desktop · features/task',
    layer: 'window',
    x: 640,
    y: 40,
    moved: 'changed',
    chapter: 'seen',
    files: [P.outputs],
  },
  {
    id: 'checksWait',
    name: 'ChecksWait',
    where: 'kit · outputs',
    layer: 'window',
    x: 850,
    y: 40,
    moved: 'changed',
    chapter: 'seen',
    files: [P.checksWait, P.kitWords],
  },
  {
    id: 'contract',
    name: 'ChangeChecks',
    where: 'contracts · api/shared',
    layer: 'contract',
    x: 640,
    y: 113,
    moved: 'changed',
    chapter: 'seen',
    files: [P.contract, P.apiSchema],
  },
  {
    id: 'listening',
    name: 'listening',
    where: 'runtime · workflow/changes',
    layer: 'runtime',
    x: 130,
    y: 196,
    moved: 'changed',
    chapter: 'out',
    files: [P.listening, P.listeningTest],
  },
  {
    id: 'watcher',
    name: 'checksWatcher',
    where: 'runtime · workflow/changes',
    layer: 'runtime',
    x: 390,
    y: 196,
    moved: 'added',
    chapter: 'watcher',
    files: [P.watcher, P.runtime, P.watcherTest],
  },
  {
    id: 'snapshots',
    name: 'linkSnapshots',
    where: 'runtime · store/records',
    layer: 'runtime',
    x: 640,
    y: 196,
    moved: 'changed',
    chapter: 'kept',
    files: [P.snapshots],
  },
  {
    id: 'live',
    name: 'Live',
    where: 'runtime · store/instance',
    layer: 'runtime',
    x: 130,
    y: 272,
    moved: 'same',
    files: [],
    note: 'What happens now, for whoever listens. The checks no longer go through it.',
  },
  {
    id: 'followUps',
    name: 'FollowUps',
    where: 'runtime · store/records',
    layer: 'runtime',
    x: 520,
    y: 272,
    moved: 'changed',
    chapter: 'wake',
    files: [P.followUps],
  },
  {
    id: 'appear',
    name: 'checksAppear',
    where: 'runtime · workflow/changes',
    layer: 'runtime',
    x: 730,
    y: 272,
    moved: 'changed',
    chapter: 'wake',
    files: [P.appear, P.words],
  },
  {
    id: 'lead',
    name: 'The lead',
    where: 'runtime · workflow/tasks',
    layer: 'runtime',
    x: 940,
    y: 272,
    moved: 'same',
    files: [],
    note: 'Woken with what failed, as before; only who wakes it changed.',
  },
  {
    id: 'model',
    name: 'CodeHost',
    where: 'connectors · model',
    layer: 'hosts',
    x: 390,
    y: 353,
    moved: 'changed',
    chapter: 'batch',
    files: [P.model],
  },
  {
    id: 'github',
    name: 'GitHub',
    where: 'connectors',
    layer: 'hosts',
    x: 720,
    y: 353,
    w: 112,
    moved: 'changed',
    chapter: 'batch',
    files: [P.ghChecks, P.github, P.ghTest],
  },
  {
    id: 'gitlab',
    name: 'GitLab',
    where: 'connectors',
    layer: 'hosts',
    x: 840,
    y: 353,
    w: 112,
    moved: 'changed',
    chapter: 'batch',
    files: [P.gitlab],
  },
  {
    id: 'bitbucket',
    name: 'Bitbucket',
    where: 'connectors',
    layer: 'hosts',
    x: 960,
    y: 353,
    w: 112,
    moved: 'changed',
    chapter: 'batch',
    files: [P.bitbucket],
  },
  {
    id: 'fake',
    name: 'Fake host',
    where: 'connectors',
    layer: 'hosts',
    x: 1080,
    y: 353,
    w: 112,
    moved: 'changed',
    chapter: 'batch',
    files: [P.fake],
  },
  {
    id: 'links',
    name: 'external_links',
    where: 'persistence-sqlite',
    layer: 'database',
    x: 640,
    y: 427,
    moved: 'changed',
    chapter: 'kept',
    files: [P.migration, P.schema],
  },
]

export interface Edge {
  readonly from: string
  readonly to: string
  readonly moved: Moved
  /** What goes along it. */
  readonly says: string
  /** Points it bends through, where a straight line would cross a module. */
  readonly via?: ReadonlyArray<readonly [number, number]>
  /** Where its words sit, where the middle won't do. */
  readonly label?: readonly [number, number]
}

export const EDGES: ReadonlyArray<Edge> = [
  { from: 'listening', to: 'model', moved: 'removed', says: 'checks(pr), each a minute', label: [284, 288] },
  { from: 'listening', to: 'live', moved: 'removed', says: 'publishes', label: [130, 234] },
  {
    from: 'live',
    to: 'appear',
    moved: 'removed',
    says: 'ChecksFailed, each time heard',
    via: [
      [130, 304],
      [730, 304],
    ],
    label: [622, 304],
  },
  {
    from: 'listening',
    to: 'snapshots',
    moved: 'removed',
    says: 'keeps checks',
    via: [
      [130, 164],
      [600, 164],
    ],
    label: [260, 164],
  },
  { from: 'watcher', to: 'model', moved: 'added', says: 'checksOf(heads)', label: [390, 321] },
  { from: 'watcher', to: 'snapshots', moved: 'added', says: 'keeps checks' },
  { from: 'watcher', to: 'followUps', moved: 'added', says: 'owes ChecksFailed' },
  { from: 'followUps', to: 'appear', moved: 'added', says: 'once' },
  { from: 'appear', to: 'lead', moved: 'same', says: 'wakes' },
  { from: 'snapshots', to: 'links', moved: 'same', says: '' },
  { from: 'snapshots', to: 'contract', moved: 'same', says: '' },
  { from: 'contract', to: 'outputs', moved: 'same', says: '' },
  { from: 'outputs', to: 'checksWait', moved: 'same', says: '' },
  { from: 'model', to: 'github', moved: 'same', says: '' },
]

/* C · The flow: what a round does at run time, step by step, before and after. */

export interface Lane {
  readonly id: string
  readonly name: string
  readonly moved?: Moved
}

export interface Excerpt {
  readonly hunk: string
  /** The lines of the file as it is now (or as it was, with `old`) to show; the whole hunk without them. */
  readonly from?: number
  readonly to?: number
}

export interface Step {
  readonly id: string
  readonly from: string
  readonly to: string
  readonly says: string
  /** What the step is, said fully beside its code. */
  readonly more: string
  readonly code: ReadonlyArray<Excerpt>
}

export const FLOW: {
  readonly after: { readonly lanes: ReadonlyArray<Lane>; readonly steps: ReadonlyArray<Step> }
  readonly before: { readonly lanes: ReadonlyArray<Lane>; readonly steps: ReadonlyArray<Step> }
} = {
  after: {
    lanes: [
      { id: 'timer', name: 'Timer' },
      { id: 'watcher', name: 'Checks watcher', moved: 'added' },
      { id: 'github', name: 'GitHub' },
      { id: 'links', name: 'Link snapshots' },
      { id: 'followUps', name: 'FollowUps' },
      { id: 'lead', name: 'The lead' },
      { id: 'window', name: 'Window' },
    ],
    steps: [
      {
        id: 'tick',
        from: 'timer',
        to: 'watcher',
        says: 'Every 45 s, a round per host',
        more: 'Each connected host has a loop of its own, so a slow or refused host holds back only its pull requests. Bitbucket’s hosting asks for 90 seconds.',
        code: [{ hunk: h(P.watcher, 0), from: 19, to: 20 }, { hunk: h(P.watcher, 0), from: 59, to: 69 }, { hunk: h(P.model, 0) }],
      },
      {
        id: 'heads',
        from: 'watcher',
        to: 'links',
        says: 'Which pull requests are open?',
        more: 'The open pull requests followed on the host, at their heads, oldest first, by the new partial index.',
        code: [
          { hunk: h(P.watcher, 0), from: 30, to: 33 },
          { hunk: h(P.snapshots, 0), from: 56, to: 72 },
        ],
      },
      {
        id: 'ask',
        from: 'watcher',
        to: 'github',
        says: 'Checks for up to 50 heads, one query',
        more: 'The heads go in batches of the host’s `checksPerCall`. On althar, 28 open pull requests are one call.',
        code: [
          { hunk: h(P.watcher, 0), from: 22, to: 24 },
          { hunk: h(P.watcher, 0), from: 33, to: 35 },
          { hunk: h(P.ghChecks, 0), from: 26, to: 34 },
        ],
      },
      {
        id: 'answer',
        from: 'github',
        to: 'watcher',
        says: 'Each head it knows',
        more: 'A head pushed over since, or with no check started, comes back null and is left out; the next round hears it.',
        code: [
          { hunk: h(P.ghChecks, 0), from: 35, to: 42 },
          { hunk: h(P.watcher, 0), from: 36, to: 38 },
        ],
      },
      {
        id: 'keep',
        from: 'watcher',
        to: 'links',
        says: 'Keeps the checks, and when',
        more: 'On the link’s snapshot, where the window already reads checks from, with `checks_seen_at` beside it.',
        code: [
          { hunk: h(P.watcher, 0), from: 39, to: 43 },
          { hunk: h(P.migration, 0), from: 1, to: 2 },
        ],
      },
      {
        id: 'owe',
        from: 'watcher',
        to: 'followUps',
        says: 'A head that went red owes a follow-up',
        more: 'Only from passing, running or never heard; keyed by the head and the failing checks, so two rounds hearing it owe one.',
        code: [{ hunk: h(P.watcher, 0), from: 26, to: 27 }, { hunk: h(P.watcher, 0), from: 44, to: 51 }, { hunk: h(P.followUps, 0) }],
      },
      {
        id: 'wake',
        from: 'followUps',
        to: 'lead',
        says: 'Wakes it once, a restart or not',
        more: 'A reaction on FollowUps, kept until done, where the Live listener it replaces lost a failure heard just before a restart.',
        code: [{ hunk: h(P.appear, 0) }, { hunk: h(P.words, 0) }],
      },
      {
        id: 'show',
        from: 'links',
        to: 'window',
        says: '“Checked 1 min ago”',
        more: 'The card reads the checks as before, and now when they were read.',
        code: [{ hunk: h(P.contract, 0) }, { hunk: h(P.checksWait, 0), from: 27, to: 28 }, { hunk: h(P.checksWait, 2) }],
      },
    ],
  },
  before: {
    lanes: [
      { id: 'timer', name: 'Timer' },
      { id: 'poll', name: 'A poll per PR, ×28', moved: 'removed' },
      { id: 'github', name: 'GitHub' },
      { id: 'links', name: 'Link snapshots' },
      { id: 'live', name: 'Live' },
      { id: 'lead', name: 'The lead' },
      { id: 'window', name: 'Window' },
    ],
    steps: [
      {
        id: 'tick',
        from: 'timer',
        to: 'poll',
        says: 'Every minute, each pull request',
        more: 'Every open pull request had its own poll, jittered by up to ten seconds so they didn’t land together.',
        code: [{ hunk: h(P.listening, 1) }],
      },
      {
        id: 'ask',
        from: 'poll',
        to: 'github',
        says: 'One call per pull request',
        more: '28 calls a minute on althar, 1,680 an hour, beside the leads’ own calls on the same token.',
        code: [{ hunk: h(P.listening, 1) }],
      },
      {
        id: 'refused',
        from: 'github',
        to: 'poll',
        says: 'Refused past the limit',
        more: 'A refused poll was skipped until the next minute, which was refused too while the limit held: checks stopped for every task at once.',
        code: [{ hunk: h(P.listening, 1) }],
      },
      {
        id: 'keep',
        from: 'poll',
        to: 'links',
        says: 'Keeps the checks',
        more: 'With no word of when, so a card couldn’t tell fresh checks from an hour-old read.',
        code: [{ hunk: h(P.listening, 1) }],
      },
      {
        id: 'publish',
        from: 'poll',
        to: 'live',
        says: 'ChecksFailed, every failing poll',
        more: 'Published each minute a pull request stayed red.',
        code: [{ hunk: h(P.listening, 1) }],
      },
      {
        id: 'wake',
        from: 'live',
        to: 'lead',
        says: 'Wakes it, each time heard',
        more: 'A listener on Live: a failure published just before a restart was lost.',
        code: [{ hunk: h(P.appear, 0) }],
      },
    ],
  },
}

/* D · The calls to make: what only the person can decide, the riskiest first; the rest is routine. */

export interface Call {
  readonly id: string
  readonly claim: string
  readonly matters: string
  /** The record's sources it rests on; none where the record never spoke of it. */
  readonly sources: ReadonlyArray<string>
  readonly code: ReadonlyArray<Excerpt>
  /** What the lead is asked, where the person asks. */
  readonly ask: string
}

export const CALLS: ReadonlyArray<Call> = [
  {
    id: 'silent',
    claim: 'A host that refuses a round shows nothing but an older “Checked” time.',
    matters:
      'With GitHub refusing for an hour, every card keeps its last checks and says “Checked 58 min ago”. Nothing says the host refused, and the lead isn’t told.',
    sources: [],
    code: [{ hunk: h(P.watcher, 0), from: 53, to: 57 }],
    ask: 'When a host refuses rounds for a while, should the card say so and offer a way to fix it, rather than only an older time?',
  },
  {
    id: 'bitbucket',
    claim: 'Bitbucket still costs a call per pull request.',
    matters:
      'Its loop slows to 90 seconds to stay under 1,000 calls an hour, which holds up to 25 open pull requests. Past that, rounds are refused as they were on GitHub.',
    sources: ['bitbucket'],
    code: [{ hunk: h(P.bitbucket, 0) }],
    ask: 'What happens on Bitbucket past 25 open pull requests? Could its loop slow itself down as the count grows?',
  },
  {
    id: 'rerun',
    claim: 'A re-run that fails the same way doesn’t wake the lead again.',
    matters:
      'The review asked for this. But if you re-run a flaky check and it fails again, the lead isn’t told a second time, and will think it already answered.',
    sources: ['twice', 'twiceFix'],
    code: [
      { hunk: h(P.watcher, 0), from: 44, to: 51 },
      { hunk: h(P.watcherTest, 0), from: 31, to: 46 },
    ],
    ask: 'Should a failure after a re-run the person asked for wake the lead again?',
  },
  {
    id: 'delay',
    claim: 'A failure reaches the lead up to 45 seconds after it happens.',
    matters: 'Up to a minute before, so a little sooner on average. Webhooks would make it instant, but a host can’t reach this computer.',
    sources: ['every', 'webhooksAnswer'],
    code: [{ hunk: h(P.watcher, 0), from: 19, to: 20 }],
    ask: 'Is 45 seconds right for every project, or should it follow how many pull requests are open?',
  },
]

/** What the calls don't touch: read as routine, each a line, by its chapter. */
export const ROUTINE: ReadonlyArray<{ readonly chapter: string; readonly says: string }> = [
  { chapter: 'batch', says: 'GitHub’s and GitLab’s batch reads, and the fake host' },
  { chapter: 'kept', says: 'A column and an index on external_links; the open heads read' },
  { chapter: 'wake', says: 'The follow-up kind, and the lead’s words' },
  { chapter: 'out', says: 'The poll per pull request, taken out' },
  { chapter: 'seen', says: '`seenAt`, optional on the wire, said on the card' },
  { chapter: 'tests', says: 'Tests, and the decision record' },
]

/* The files each module, chapter or artifact names, as hunks. */
export const hunksOfFiles = (paths: ReadonlyArray<string>) => paths.flatMap(hunksOf)
