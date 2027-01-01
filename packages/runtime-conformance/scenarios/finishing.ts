import type { Scenario } from '../src/index'
import { card, yes } from './coordinatorsMoves'
import { folders as hosted, models, reached, started } from './pushes'
import type { Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

/** One dot, as a GIF, whose every byte is a letter's. */
const DOT = 'GIF89a\x01\x00\x01\x00\x00\x00\x00;'

/** A project of the scenario's own, whose repositories have no remote: its work ends on its branch. */
export const MADE = {
  books: {},
  'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n', 'shots/ledger.gif': DOT } },
  'books/tax': { git: 'committed', files: { 'two.ts': 'export {}\n' } },
} as const

/** A project of two repositories of GitHub's. */
const TWO = {
  shop: {},
  'shop/api': { git: 'committed', files: { 'README.md': '# api\n' }, remotes: { origin: 'https://github.test/kestrel/api.git' } },
  'shop/web': {
    git: 'committed',
    files: { 'README.md': '# web\n', 'shots/ledger.gif': DOT },
    remotes: { origin: 'https://github.test/kestrel/web.git' },
  },
} as const

const during = (step: Step): Step => ({ ...step, during: true }) as Step

/** Some seconds go by, five at a time, as many times as asked. */
export const goesOn = (times: number): ReadonlyArray<Step> => Array.from({ length: times }, () => during({ do: 'advance', ms: 5_000 }))

const starts = (repositories: ReadonlyArray<string>, more: Readonly<Record<string, unknown>> = {}): Step =>
  ({
    call: 'StartTask',
    with: { projectId: '$project.id', title: 'Round the amounts', steps: [lead], repositories, ...more },
    keep: 'task',
    during: true,
  }) as Step

/** A task on its own computer, its lead at work. */
export const under = (repositories: ReadonlyArray<string>, more: Readonly<Record<string, unknown>> = {}): ReadonlyArray<Step> => [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  starts(repositories, more),
]

/** The harness's GitHub takes no branch of Althar's. */
const takesNone = { git: ['config', 'receive.hideRefs', 'refs/heads/althar'], at: '$made.kestrel' } as const

const takesAny = { git: ['config', '--unset-all', 'receive.hideRefs'], at: '$made.kestrel' } as const

/** A task whose project is on the harness's GitHub, connected, which takes its pushes or doesn't. */
export const onHost = (takes: boolean): ReadonlyArray<Step> => [
  { call: 'SetCoAuthor', with: { on: false } },
  { watch: [] },
  { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { byHand: takes ? [...started, reached] : [...started, reached, takesNone] },
  models,
  // No conflict is looked for, which would have the branch it goes into fetched.
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 1, resolveConflicts: false } },
  starts(['api']),
]

/** The same, with nothing connected to it yet. */
const offHost: ReadonlyArray<Step> = onHost(true).filter((step) => !('call' in step) || step.call !== 'ConnectToken')
const connects: Step = during({ call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' } })
const opens = (more: { readonly refused?: true } = {}): Step =>
  during({ call: 'OpenChange', with: { taskId: '$task.id' }, ...more } as Step)
const project: Step = during({ call: 'GetCoordinator', with: { projectId: '$project.id' } })

export const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown', during: true },
  { call: 'GetBoard', with: { projectId: '$project.id' }, during: true },
  { call: 'GetHome', during: true },
]

/**
 * A lead's last words in the turn it waits from, still being said as its wait is first looked at, which is done as it is kept:
 * the look is put off to a second after, and made as the clock next moves.
 */
export const stillSays = (words: string) => ({ writes: words, every: Math.ceil(6_000 / words.length) }) as const

export const tells = (body: string): Step => ({
  call: 'Send',
  with: { threadId: '$task.threadId', body, disposition: 'after_current' },
  during: true,
})

/** Waits until its lead said so. */
const said = (words: string): Step => ({ call: 'GetThread', with: { threadId: '$task.threadId' }, until: words, during: true })

const summary = 'The amounts are rounded.'
const built = 'Every amount is rounded to a whole cent, in one.ts. Nothing is left open.'
export const reports = (more: Readonly<Record<string, unknown>> = {}) =>
  ({ call: 'finish_step', input: { summary, built, ...more } }) as const
const refuses = (more: Readonly<Record<string, unknown>>) => ({ ...reports(more), refused: true }) as const

/** An edit of the collection as its first report left it that can't be made. */
const edits = (gallery: Readonly<Record<string, unknown>>, revision = 1) =>
  refuses({ gallery: { mode: 'patch', ...gallery }, expected_gallery_revision: revision })

/** A turn whose work is done, and is on its way up. */
const ships = [
  { commit: 'one.txt', message: 'Round the amounts' },
  reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
  { say: 'It is on its way.' },
] as const

const answers = (answer: { readonly kind: 'abandon' } | { readonly kind: 'retry'; readonly agentId: string }): Step => ({
  call: 'AnswerStuck',
  with: { attentionId: '$shown.attention.0.id', answer },
  during: true,
})

/** A picture of one of its views. */
const shot = (caption: string, more: Readonly<Record<string, unknown>> = {}) => ({
  kind: 'screenshot',
  caption,
  path: 'shots/ledger.gif',
  ...more,
})

/** A lead that commits in both repositories of its task, each to have a pull request of its own. */
const OF_TWO = [
  { commit: 'api/one.txt', message: 'Round the amounts' },
  { commit: 'web/one.txt', message: 'Round the tax' },
  reports({
    descriptions: [
      { repository: 'api', text: 'Rounds each amount.' },
      { repository: 'web', text: 'Rounds the tax.' },
    ],
  }),
  { say: 'Both are on their way.' },
] as const

/** Its task, on a host that has only the first of the two, up to its publish. */
const ofTwo: ReadonlyArray<Step> = [
  { call: 'SetCoAuthor', with: { on: false } },
  { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.shop' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  models,
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 1, resolveConflicts: false } },
  starts(['api', 'web']),
  ...goesOn(4),
  ...looked,
]

/**
 * What was sent, held and answered: the two folders are set up apart, before the plan is made or after, which moves on every
 * change after them in the logs.
 */
const WHAT_WAS_SENT = [
  'answers ›',
  'disk ›',
  ...['folders', 'runs', 'node_attempts', 'attention_requests', 'external_links', 'repository_changes'].map(
    (table) => `database › ${table} ›`,
  ),
]

/** A lead that says its step is done, and what becomes of the task: each answer or refusal as its tool gives it. */
export const finishing: ReadonlyArray<Scenario> = [
  {
    name: 'a lead that says its step is done, its task on its branch, and gives a summary in a turn after',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { commit: 'one.ts', message: 'Round the amounts' },
          { call: 'finish_step', input: { summary }, refused: true },
          { call: 'finish_step', input: { built }, refused: true },
          reports({
            title: ' Whole cents ',
            evidence: [
              shot('A1 · The ledger'),
              { kind: 'command', caption: 'The tests', command: 'bun test', exit_code: 0, output: '3 passed\n' },
              { kind: 'note', caption: 'Screens', text: 'n/a' },
            ],
            unverified: [' The old ones ', 'The old ones', ''],
          }),
          { say: 'All of it is in.' },
        ],
        [
          { commit: 'one.ts', message: 'Round the tax too' },
          { call: 'finish_step', input: { summary: 'The tax is rounded.' }, refused: true },
          { call: 'read_gallery' },
          edits({ remove: ['B1'] }),
          edits({ remove: ['A1'], invalidate: ['A1'] }),
          edits({ mode: 'replace' }, 2),
          { call: 'finish_step', input: { summary: 'The tax is rounded.', built, kept_views: ['A1', ' A1 ', ''] } },
          { say: 'The tax too.' },
        ],
        [{ call: 'finish_step', input: { summary: 'Nothing is new.' }, refused: true }, { say: 'It holds.' }],
      ],
    },
    steps: [
      ...under(['ledger']),
      ...goesOn(12),
      ...looked,
      tells('And the tax?'),
      ...goesOn(12),
      ...looked,
      tells('Is that all?'),
      ...goesOn(12),
      ...looked,
    ],
  },
  {
    name: 'a lead whose report can’t be taken as it is, told why each time',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { commit: 'one.ts', message: 'Round the amounts' },
          refuses({ evidence: [shot('')] }),
          refuses({ evidence: [{ kind: 'screenshot', caption: 'Gone', path: 'shots/gone.gif' }] }),
          refuses({ evidence: [{ kind: 'screenshot', caption: 'On screen', computer_capture: 'item_missing' }] }),
          refuses({ evidence: [{ kind: 'command', caption: 'The tests' }] }),
          refuses({
            evidence: [shot('A1 · One', { path: 'ledger/shots/ledger.gif' }), shot('A1 · Two', { path: 'ledger/shots/ledger.gif' })],
          }),
          refuses({ descriptions: [{ text: 'Rounds.' }] }),
          refuses({ descriptions: [{ repository: 'books', text: 'Rounds.' }] }),
          refuses({ gallery: { mode: 'replace' } }),
          refuses({ gallery: { mode: 'patch' }, expected_gallery_revision: 9_999 }),
          { say: 'I look again.' },
          { steered: 'takes' },
        ],
      ],
    },
    leftAtWork: true,
    steps: [...under(['ledger', 'tax']), ...goesOn(12), ...looked],
  },
  {
    name: 'a report sent back for its pictures: none of them kept, and the description given before it remembered',
    seed: 'fresh',
    folders: TWO,
    turns: {
      lead: [
        [
          { commit: 'api/README.md', message: 'Round the amounts' },
          { commit: 'web/README.md', message: 'Round the tax' },
          refuses({ descriptions: [{ repository: 'api', text: 'Rounds each amount.' }] }),
          refuses({
            descriptions: [{ repository: 'web', text: 'Rounds the tax.' }],
            evidence: [shot('A1 · One', { path: 'web/shots/ledger.gif' }), shot('A1 · Two', { path: 'web/shots/ledger.gif' })],
          }),
          refuses({
            descriptions: [{ repository: 'web', text: 'Rounds the tax.' }],
            evidence: [shot('A1 · One', { path: 'web/shots/ledger.gif' })],
            gallery: { mode: 'patch', remove: ['B1'] },
          }),
          reports({ descriptions: [{ repository: 'web', text: 'Rounds the tax.' }] }),
          { say: 'All of it is in.' },
        ],
      ],
    },
    steps: [
      { call: 'SetCoAuthor', with: { on: false } },
      { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.shop' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      models,
      starts(['api', 'web']),
      ...goesOn(12),
      ...looked,
    ],
  },
  {
    name: 'a lead that built nothing on its branch, whose task is ready with nothing to review',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { call: 'finish_step', input: { summary: 'The amounts are whole already.' }, refused: true },
          reports({ summary: 'The amounts are whole already.' }),
          { say: 'Nothing to do.' },
        ],
      ],
    },
    steps: [...under(['ledger']), ...goesOn(12), ...looked],
  },
  {
    name: 'a lead of an aside that says it is done with nothing changed, and then changes the repository, which gets it a branch',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [{ call: 'finish_step', input: { summary: 'The amounts are whole already.' } }, { say: 'They are.' }],
        [{ commit: 'one.ts', message: 'Round them' }, reports(), { say: 'Done.' }],
      ],
    },
    steps: [
      ...under([], { chat: true, description: 'Are the amounts whole?' }),
      ...goesOn(12),
      ...looked,
      tells('Round them, then.'),
      ...goesOn(12),
      ...looked,
    ],
  },
  {
    name: 'a lead that says its step is done opens its task’s pull request, and describes it again after',
    seed: 'fresh',
    folders: hosted,
    turns: {
      lead: [
        [
          { commit: 'one.txt', message: 'Round the amounts' },
          { leaves: 'notes.txt' },
          refuses({}),
          { deletes: 'notes.txt' },
          refuses({}),
          reports({ descriptions: [{ repository: ' API ', text: 'Rounds each amount to a whole cent.' }] }),
          // Its client gave up waiting: told what the first was, with nothing kept twice.
          reports({ descriptions: [{ repository: ' API ', text: 'Rounds each amount to a whole cent.' }] }),
          { say: 'It is up.' },
        ],
        [
          reports({ summary: 'It says how now.', descriptions: [{ text: 'Rounds each amount to a whole cent, half to even.' }] }),
          reports({ summary: 'As it was.', descriptions: [{ text: 'Rounds each amount to a whole cent, half to even.' }] }),
          { say: 'Said.' },
        ],
      ],
    },
    steps: [...onHost(true), ...goesOn(12), ...looked, tells('Say how it rounds.'), ...goesOn(12), ...looked],
  },
  {
    name: 'a lead whose step is done, whose task’s push is refused: the person’s to put right',
    seed: 'fresh',
    folders: hosted,
    turns: {
      lead: [ships],
    },
    steps: [...onHost(false), ...goesOn(20), ...looked],
  },
  {
    name: 'a task’s push refused, tried again: refused again, and opened once its host takes it',
    seed: 'fresh',
    folders: hosted,
    turns: { lead: [ships] },
    steps: [
      ...onHost(false),
      ...goesOn(20),
      ...looked,
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...goesOn(4),
      ...looked,
      { byHand: [takesAny] },
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task’s push refused, tried again by the coordinator’s card and then by the coordinator: its run goes on, as the person’s own press',
    seed: 'fresh',
    folders: hosted,
    turns: {
      lead: [ships],
      coordinator: [
        [{ call: 'answer_stuck_step', input: { task: 'round-the-amounts', answer: 'again' } }, { say: 'It is on its way again.' }],
      ],
    },
    steps: [
      ...onHost(false),
      ...goesOn(20),
      ...looked,
      {
        beside: [
          card('1', 101, 'again', {
            attentionId: '$shown.attention.0.id',
            answer: { kind: 'retry', agentId: 'claude-code' },
          }),
        ],
      },
      yes('1', { during: true }),
      ...goesOn(4),
      ...looked,
      { byHand: [takesAny] },
      { call: 'Send', with: { threadId: '$project.coordinatorThreadId', body: 'Try it again.', disposition: 'after_current' } },
      // Over before the next half minute, when Rust asks about all it listens to.
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a step’s work kept, and its end that couldn’t be: the person is asked, and it goes up as they try again',
    seed: 'fresh',
    folders: hosted,
    turns: { lead: [ships] },
    steps: [
      ...onHost(true).slice(0, -1),
      {
        beside: [{ refuses: 'INSERT', of: 'node_attempts', when: `(SELECT node_key FROM nodes WHERE id = NEW.node_id) = 'publish'` }],
      },
      starts(['api']),
      ...goesOn(20),
      ...looked,
      { beside: [{ takes: 'node_attempts' }] },
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...goesOn(3),
      ...looked,
    ],
  },
  {
    name: 'a task’s push refused, its lead at work again: not tried again until it rests, then only what its step was to send goes',
    seed: 'fresh',
    // All but the feed: which step hears the lead's turn begin is a matter of how long git takes.
    compared: ['answers ›', 'database ›', 'disk ›'],
    folders: hosted,
    turns: {
      lead: [ships, [{ commit: 'two.txt', message: 'Round the tax too' }, { say: 'Looking.' }, { steered: 'takes' }, { say: 'It holds.' }]],
    },
    steps: [
      ...onHost(false),
      // Opened just after a half minute, and over before the next: Rust asks about all it listens to each half minute, where the
      // TypeScript counts it again from each task that asked.
      ...goesOn(22),
      ...looked,
      tells('And the tax?'),
      ...goesOn(1),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, until: 'Looking.', during: true },
      { byHand: [takesAny], during: true },
      { ...answers({ kind: 'retry', agentId: 'claude-code' }), refused: true } as Step,
      { call: 'Interrupt', with: { threadId: '$task.threadId' } },
      ...goesOn(2),
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a task’s push refused, and its commit written again by hand: tried again, the branch goes as it is now, nothing held',
    seed: 'fresh',
    folders: hosted,
    turns: { lead: [ships] },
    steps: [
      ...onHost(false),
      // Opened just after a half minute, as above.
      ...goesOn(25),
      ...looked,
      { byHand: [{ git: ['commit', '-q', '--amend', '-m', 'Round each amount'], at: '$worktrees/api/round-the-amounts/api' }, takesAny] },
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'one pull request opened and the other refused: the one that opened is asked about at once, before the next look at all',
    seed: 'fresh',
    compared: WHAT_WAS_SENT,
    folders: { ...TWO, kestrel: hosted.kestrel },
    turns: { lead: [OF_TWO] },
    steps: [...ofTwo],
  },
  {
    name: 'one pull request opened and the other refused, gone on without it: what its lead committed since is held for Ship',
    seed: 'fresh',
    compared: WHAT_WAS_SENT,
    // The harness's GitHub has no kestrel/web to open one in.
    folders: { ...TWO, kestrel: hosted.kestrel },
    turns: {
      lead: [
        OF_TWO,
        [{ commit: 'api/two.txt', message: 'Say what was rounded' }, { say: 'It says so now.' }, { steered: 'takes' }],
        [{ say: 'It holds.' }, { steered: 'takes' }],
      ],
    },
    steps: [
      ...ofTwo,
      tells('Say it in words too.'),
      ...goesOn(1),
      said('It says so now.'),
      { call: 'Interrupt', with: { threadId: '$task.threadId' } },
      ...goesOn(2),
      answers({ kind: 'abandon' }),
      ...goesOn(1),
      tells('Does it hold?'),
      ...goesOn(1),
      said('It holds.'),
      { call: 'Interrupt', with: { threadId: '$task.threadId' } },
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a task’s push refused, gone on without: not while its lead is at work, then its task is ready on its branch',
    seed: 'fresh',
    // All but the feed: which step hears the lead's turn begin is a matter of how long git takes.
    compared: ['answers ›', 'database ›', 'disk ›'],
    folders: hosted,
    turns: { lead: [ships, [{ say: 'Looking.' }, { steered: 'takes' }, { say: 'It holds.' }]] },
    steps: [
      ...onHost(false),
      ...goesOn(20),
      ...looked,
      tells('Does it hold?'),
      ...goesOn(1),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, until: 'Looking.', during: true },
      { ...answers({ kind: 'abandon' }), refused: true } as Step,
      { call: 'Interrupt', with: { threadId: '$task.threadId' } },
      ...goesOn(2),
      answers({ kind: 'abandon' }),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a task that ends on its branch, as its host isn’t connected, whose pull request the person opens once it is, once',
    seed: 'opened',
    folders: hosted,
    turns: { lead: [ships] },
    steps: [
      ...offHost,
      ...goesOn(4),
      ...looked,
      project,
      opens({ refused: true }),
      connects,
      project,
      opens(),
      ...goesOn(2),
      opens({ refused: true }),
      ...looked,
    ],
  },
  {
    name: 'a task stopped before its work is done, whose host is connected since: what it has goes up as a draft',
    seed: 'opened',
    folders: hosted,
    turns: { lead: [[{ commit: 'one.txt', message: 'Round the amounts' }, { say: 'Half of it is in.' }, { steered: 'takes' }]] },
    steps: [
      ...offHost,
      said('Half of it is in.'),
      opens({ refused: true }),
      connects,
      // Its lead is at work on it still.
      opens({ refused: true }),
      { call: 'StopSession', with: { threadId: '$task.threadId' }, during: true },
      ...goesOn(1),
      opens(),
      ...goesOn(2),
      ...looked,
    ],
  },
]
