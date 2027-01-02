import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import { folders, instructed, started } from './pushes'
import { goesBy, type Step, works } from './turns'

type Input = Readonly<Record<string, unknown>>
type HostActs = Extract<Scenario['steps'][number], { readonly host: unknown }>['host']

const projectId = '$project.id'
const thread = '$project.coordinatorThreadId'
const path = ['kestrel', 'api']
const link = (number: number) => `https://github.test/kestrel/api/pull/${number}`

const connects: Step = { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' }
const opened: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { watch: [thread] },
  { byHand: started },
]
const board: Step = { call: 'GetBoard', with: { projectId } }
const said = (body: string): Step => ({ call: 'Send', with: { threadId: thread, body, disposition: 'after_current' } })
const minutes = (count: number): Step => ({ do: 'advance', ms: count * 60_000 })

/** What someone's pull request changes: a line of the README, and a file of its own. */
const changes = (number: number, text: string): ReadonlyArray<ByHand> => [
  { git: ['checkout', '-q', '--detach', 'main'], at: '$made.api' },
  { write: '$made.api/README.md', text: `# api, ${text}\n` },
  { write: '$made.api/send.ts', text: `export const sendBack = () => '${text}'\n\nexport const twice = 2\n` },
  { git: ['add', '-A'], at: '$made.api' },
  { git: ['commit', '-q', '-m', text], at: '$made.api' },
  { git: ['push', '-q', '--force', '$made.kestrel', `HEAD:refs/pull/${number}/head`], at: '$made.api' },
]
const toMain: Step = { byHand: [{ git: ['checkout', '-q', 'main'], at: '$made.api' }] }
/** One pushed to the harness's GitHub, and opened there. */
const theirs = (number: number, title: string, more: Input = {}): ReadonlyArray<Step> => [
  { byHand: changes(number, title) },
  { commitAt: '$made.api', keep: `head${number}` },
  { host: [{ act: 'open', path, title, author: 'sam', headSha: `$head${number}`, ...more }] as HostActs },
  toMain,
]

const asks = (pull: string | number, more: Input = {}) =>
  ({ call: 'review_pull_request', input: { pull_request: pull, lead: { agent: 'codex', reason: 'It knows checkout.' } }, ...more }) as const
const finding = { path: 'send.ts', line: 1, body: 'This never sends it back.', severity: 'major' }
const drafts = (more: Input = {}, how: Input = {}) =>
  ({
    call: 'draft_review',
    input: { verdict: 'changes', summary: 'It never sends anything back.', comments: [finding], ...more },
    ...how,
  }) as const
const reads = { say: 'Reading the change.' } as const
const done = { say: 'It is drafted.' } as const

/** Its countdown over, and what it planned at work. */
const starts: ReadonlyArray<Step> = [{ do: 'advance', ms: 30_000 }, goesBy]
/** The same, of one posted by itself: its task settles as its lead's session ends, and its card is said just before or after. */
const startsAndPosts: ReadonlyArray<Step> = [{ do: 'advance', ms: 30_000 }, works, goesBy]
/** The review's task, as the board and its thread have it. */
const looked = (at = 0): ReadonlyArray<Step> => [
  { ...board, keep: 'board' } as Step,
  { call: 'GetThread', with: { threadId: `$board.tasks.${at}.threadId` }, keep: 'shown' },
]
/** Posted, and its task settled: its card is said as its lead's session ends, just before or just after. */
const posts: Step = { call: 'PostReviewDraft', with: { draftId: '$shown.items.1.content.draftId' }, during: true }
const discards: Step = { call: 'DiscardReviewDraft', with: { draftId: '$shown.items.1.content.draftId' } }
/** A review as its lead drafts it, and says so. */
const reviews = (...given: ReadonlyArray<Input>) => [reads, ...given.map((more) => drafts(more)), done] as const

const host = (...acts: HostActs): Step => ({ host: acts })
const opens = (title: string, author = 'sam', more: Input = {}) => ({ act: 'open', path, title, author, ...more }) as HostActs[number]

/** Reviews what is open each weekday at half past nine. */
const definition = {
  name: 'Morning reviews',
  prompt: 'Review what is open, the risky parts first.',
  schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:30' },
  zone: 'Europe/London',
  lead: { agentId: 'codex', model: null },
  work: { kind: 'review' },
  allowEverything: false,
  minutes: 45,
  late: 'once',
}
const make = (more: Input = {}): Step =>
  ({ call: 'MakeAutomation', with: { projectId, definition: { ...definition, ...more }, on: true } }) as Step
const page: Step = { call: 'GetAutomation', with: { automationId: '$all.automations.0.id' } }
const read: ReadonlyArray<Step> = [{ call: 'GetAutomations', with: { projectId }, keep: 'all' }, page]
const runNow: Step = { call: 'RunAutomationNow', with: { automationId: '$all.automations.0.id' } }
const itsTime: ReadonlyArray<Step> = [minutes(45), minutes(2), goesBy]
const settles = minutes(2)
const looks: ReadonlyArray<Step> = [minutes(5), minutes(2), goesBy]

/** Reviews of someone else's pull request: asked of the coordinator or by an automation, drafted by a lead that reads it, and posted. */
export const reviewsOfOthers: ReadonlyArray<Scenario> = [
  {
    name: 'a review of someone’s pull request, asked of the coordinator, drafted by its lead and drafted again',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [asks(link(1)), asks('#1'), asks('#9', { refused: true }), asks('sam/api', { refused: true }), { say: 'Planned.' }],
        [asks(1), { say: 'It is on it.' }],
        [asks(1), { say: 'Planned again.' }],
      ],
      lead: [
        [
          reads,
          drafts({ comments: [{ ...finding, line: 40 }] }, { refused: true }),
          drafts({ comments: [{ ...finding, path: 'none.ts' }] }, { refused: true }),
          drafts({ summary: '   ', comments: [] }, { refused: true }),
          drafts(),
          drafts({ verdict: 'approve', summary: 'It holds, but for one thing.', comments: [{ ...finding, severity: 'minor' }] }),
          done,
        ],
      ],
    },
    steps: [
      connects,
      ...opened,
      ...theirs(1, 'Send back'),
      said('Review sam’s pull request'),
      goesBy,
      board,
      ...starts,
      ...looked(),
      said('And?'),
      goesBy,
      posts,
      goesBy,
      ...looked(),
      said('Review it again'),
      goesBy,
      board,
      { do: 'advance', ms: 5_000, during: true },
      { app: 'told', during: true },
    ],
  },
  {
    name: 'a teammate’s review posted by itself, as the person has it, and one from outside never',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [asks(1), { say: 'Planned.' }],
        [asks(2), { say: 'Planned.' }],
        [asks(3, { refused: true }), asks(4, { refused: true }), { say: 'Neither can be read.' }],
      ],
      lead: [reviews({ verdict: 'approve', comments: [] }), reviews({ verdict: 'approve' })],
    },
    steps: [
      connects,
      ...opened,
      { call: 'SetPostTeamReviews', with: { on: true } },
      ...theirs(1, 'Send back'),
      ...theirs(2, 'Send twice', { author: 'ninemate', member: false, fork: ['ninemate', 'api'] }),
      ...theirs(3, 'Never mind', { state: 'closed' }),
      { byHand: changes(4, 'Moved on') },
      toMain,
      host(opens('Moved on', 'sam', { headSha: 'a'.repeat(40) })),
      said('Review the first'),
      goesBy,
      ...startsAndPosts,
      ...looked(),
      said('And the second'),
      goesBy,
      ...starts,
      ...looked(),
      ...looked(1),
      said('And the rest'),
      goesBy,
      board,
    ],
  },
  {
    name: 'a review put away and its copy of the pull request removed: opened again, it comes back at the head its lead read',
    seed: 'fresh',
    folders: instructed,
    turns: { coordinator: [[asks(1), { say: 'Planned.' }]], lead: [reviews({ verdict: 'approve', comments: [] })] },
    steps: [
      connects,
      ...opened,
      ...theirs(1, 'Send back'),
      said('Review it'),
      goesBy,
      ...starts,
      ...looked(),
      { call: 'AbandonTask', with: { taskId: '$board.tasks.0.taskId' }, during: true },
      goesBy,
      { byHand: [{ erase: '$worktrees/api/review-1-send-back/api' }] },
      // Pushed to since: the copy is of what was read.
      { byHand: changes(1, 'Send back, twice') },
      toMain,
      { call: 'ReopenTask', with: { taskId: '$board.tasks.0.taskId' } },
      goesBy,
      ...looked(),
    ],
  },
  {
    name: 'an automation that reviews what is open, each once, and one again as it is pushed to',
    seed: 'fresh',
    folders,
    compared: ['answers', 'agents', 'disk', 'database ›'],
    recordInAnyOrder: true,
    turns: { lead: [reviews({}), reviews({ verdict: 'comment', comments: [] }), reviews({ verdict: 'approve', comments: [] })] },
    steps: [
      connects,
      ...opened,
      ...theirs(1, 'Send back'),
      ...theirs(2, 'Send twice', { author: 'lee' }),
      ...theirs(3, 'Mine', { author: 'you' }),
      ...theirs(4, 'Not yet', { draft: true }),
      make({ work: { kind: 'review', newPushes: true } }),
      ...read,
      ...itsTime,
      page,
      ...looked(),
      posts,
      ...looked(1),
      discards,
      goesBy,
      page,
      // Its last review over, only the one pushed to since is read again.
      { byHand: changes(1, 'Send back, twice') },
      { commitAt: '$made.api', keep: 'pushed' },
      host({ act: 'push', number: 1, head: '$pushed' }),
      toMain,
      runNow,
      goesBy,
      page,
      board,
    ],
  },
  {
    name: 'an automation that reviews each pull request as it opens, and asks no review of what was open before',
    seed: 'fresh',
    folders,
    turns: { lead: [reviews({})] },
    steps: [
      connects,
      ...opened,
      ...theirs(1, 'There before'),
      make({ schedule: { every: 'pullRequestOpened' } }),
      ...read,
      settles,
      ...theirs(2, 'Send back'),
      ...looks,
      page,
      ...looked(),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation that reviews where the person’s review is asked for, and says what couldn’t be listed',
    seed: 'fresh',
    folders,
    turns: { lead: [reviews({ verdict: 'comment' })] },
    steps: [
      connects,
      ...opened,
      ...theirs(1, 'Send back'),
      ...theirs(2, 'Send twice', { reviewers: ['you'] }),
      make({ work: { kind: 'review', reviewRequested: true } }),
      ...read,
      runNow,
      goesBy,
      page,
      ...looked(),
      discards,
      goesBy,
      host({ act: 'fail', method: 'listChanges', reason: 'forbidden', status: 403 }),
      runNow,
      goesBy,
      page,
      host({ act: 'fail', method: 'listChanges', reason: 'unreachable' }),
      runNow,
      goesBy,
      page,
    ],
  },
]
