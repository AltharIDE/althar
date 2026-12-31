import type { Scenario } from '../src/index'
import { reports } from './finishing'
import { folders, models } from './pushes'
import { goesBy, type Step } from './turns'

/*
 * What a task's lead and the coordinator do of issues on the harness's GitHub, whose repository has one: #12.
 */

const thread = '$project.coordinatorThreadId'
const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const
const finished = reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] })
const refused = { refused: true } as const
const does = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const
const says = (body: string): Step => ({ call: 'Send', with: { threadId: thread, body, disposition: 'after_current' } })
const page = 'https://github.test/kestrel/api/issues/12'

const project: Scenario['steps'] = [
  { call: 'SetCoAuthor', with: { on: false } },
  { watch: [] },
  { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 1, resolveConflicts: false } },
  models,
]
const looked: ReadonlyArray<Step> = [
  { call: 'GetCoordinator', with: { projectId: '$project.id' } },
  { call: 'GetBoard', with: { projectId: '$project.id' } },
]
const more: Step = {
  host: [
    { act: 'issue', ref: 'kestrel/api#13', title: 'Receipts have no tax', labels: ['bug'], assigned: true },
    { act: 'issue', ref: 'kestrel/api#14', title: 'Receipts are late' },
  ],
}

export const issues: ReadonlyArray<Scenario> = [
  {
    name: 'issues read and found by the coordinator: one with its comments, several, those a search narrows, and what no tracker has',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          does('read_issue', {}, refused),
          does('read_issue', { issue: '#12' }),
          does('read_issue', { issue: page, comments: false }),
          does('read_issue', { issue: '#99' }, refused),
          does('read_issue', { issue: 'DEV-9' }, refused),
          does('read_issue', { issue: 'https://github.test/kestrel/api/pull/3' }, refused),
          does('read_issue', { issue: 'https://linear.app/kestrel/issue/DEV-9' }, refused),
          does('read_issue', { issues: ['#12', '#13', '#99', '#12'], comments: true }),
          does('read_issue', { issues: ['DEV-1..DEV-40'] }, refused),
          does('find_issues'),
          does('find_issues', { state: 'all' }),
          does('find_issues', { text: 'receipts', limit: 1 }),
          does('find_issues', { labels: ['bug'], container: 'kestrel/api' }),
          does('find_issues', { text: 'nothing says this' }),
          does('find_issues', { tracker: 'Linear' }),
          does('find_issues', { keys: 'DEV-9..DEV-1' }, refused),
          does('find_issues', { cursor: 'not one of its own' }, refused),
          does('find_issues', { updated_since: 'yesterday' }, refused),
          does('find_issues', { unassigned: true, assignee: 'mara' }, refused),
          { say: 'Three.' },
        ],
      ],
    },
    steps: [...project, more, says('Which issues are there?'), goesBy, ...looked],
  },
  {
    name: 'issues the coordinator changes, comments on and drafts, on cards that wait for the person and at once on their word',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          does('change_issues', { changes: [{ issue: '#12', add_labels: ['bug'] }], note: 'So it is found.' }),
          does('change_issues', { changes: [{ issue: '#99', add_labels: ['bug'] }] }),
          does('change_issues', { changes: [{ issue: '#13', title: 'Receipts say the tax', add_labels: ['bug'] }], at_once: true }),
          does('change_issues', { changes: [{ issue: '#13', add_labels: ['bug'] }] }),
          does('change_issues', { changes: [{ issue: '#14', cycle: 'next' }] }),
          does('comment_on_issue', { body: 'Which one?' }, refused),
          does('comment_on_issue', { issue: '#12', body: 'It is worked on.' }),
          does('comment_on_issue', { issues: ['#13', '#99'], body: 'So is this.' }),
          does('draft_issue', { title: 'Round the tax', description: 'It loses a cent.', labels: ['bug'], priority: 'high' }),
          does('draft_issue', { title: 'Round the total', file_now: true }),
          does('draft_issue', { title: 'Nowhere', tracker: 'Jira' }, refused),
          does('draft_issue', { title: 'Nowhere', container: 'kestrel/gone' }, refused),
          { say: 'Two wait for you.' },
        ],
      ],
    },
    steps: [...project, more, says('Sort the issues out.'), goesBy, goesBy, ...looked],
  },
  {
    name: 'a task drafted from its issues, one more added and what part of each it does set, by the coordinator',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          does('draft_task', { title: 'Round the tax', issue: '#99', repositories: ['api'] }, refused),
          does('draft_task', {
            title: 'Round the tax',
            issue: page,
            issues: ['#12', { issue: '#13', part_of: true }],
            repositories: ['api'],
          }),
          does('set_part_of_issue', { task: 'retry-checkout', part_of: true }, refused),
          does('set_part_of_issue', { task: 'round-the-tax', part_of: true, issue: '#14' }, refused),
          does('set_part_of_issue', { task: 'round-the-tax', part_of: true, issue: '#12', why: 'The rest is later.' }),
          does('set_part_of_issue', { task: 'round-the-tax', part_of: false }),
          does('add_issue', { issue: '#12' }, refused),
          does('add_issue', { task: 'retry-checkout', issue: '#99' }, refused),
          does('add_issue', { task: 'retry-checkout', issue: '#12', part_of: true, why: 'It is the same fault.' }),
          does('add_issue', { task: 'retry-checkout', issue: page }),
          does('add_issue', { task: 'retry-checkout', issue: '#12', part_of: false }),
          does('set_part_of_issue', { task: 'retry-checkout', part_of: true }),
          does('propose_plan', { task: 'round-the-tax', lead: { agent: 'codex' } }),
          { say: 'Drafted.' },
        ],
      ],
    },
    steps: [
      ...project,
      more,
      { call: 'CreateTask', with: { projectId: '$project.id', title: 'Retry checkout', repositories: ['api'] }, keep: 'task' },
      { watch: [thread, '$task.threadId'] },
      says('The tax is wrong.'),
      { do: 'advance', ms: 5_000 },
      ...looked,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a task the person makes from issues, or starts from them: refused where no tracker has one, tied to each once',
    seed: 'fresh',
    folders,
    turns: {
      // Its issues move on as its work begins, apart from it: read first, they have by the time it writes anything.
      lead: [
        [
          does('read_issue', { issue: '#12' }),
          does('read_issue', { issue: '#13' }),
          does('read_issue', { issue: '#14' }),
          does('find_issues', { state: 'all' }),
          { commit: 'one.txt', message: 'Round the amounts' },
          finished,
          { say: 'Done.' },
        ],
      ],
    },
    steps: [
      ...project,
      more,
      { call: 'CreateTask', with: { projectId: '$project.id', title: 'Gone', issue: '#99' }, refused: true },
      { call: 'CreateTask', with: { projectId: '$project.id', title: 'Gone too', issue: '#12', issues: ['#98'] }, refused: true },
      {
        call: 'CreateTask',
        with: { projectId: '$project.id', title: 'Retry checkout', description: 'Once more.', issue: '#12', issues: ['#13', ' #12 '] },
        keep: 'task',
      },
      { call: 'CreateTask', with: { projectId: '$project.id', title: 'Say the tax', issue: page } },
      { call: 'StartTask', with: { projectId: '$project.id', title: 'Gone again', issue: '#99', steps: [lead] }, refused: true },
      {
        call: 'StartTask',
        with: { projectId: '$project.id', title: 'Round the amounts', issues: ['#13', '#14'], steps: [lead], repositories: ['api'] },
        keep: 'started',
      },
      goesBy,
      goesBy,
      { call: 'GetThread', with: { threadId: '$started.threadId' }, during: true },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GetBoard', with: { projectId: '$project.id' } },
    ],
  },
  {
    name: 'issues a task’s lead reads, changes, comments on and drafts: its own where it names none',
    seed: 'fresh',
    folders,
    turns: {
      lead: [
        [
          does('read_issue', { issue: '#12' }),
          does('change_issue', { add_labels: ['bug'] }, refused),
          does('comment_on_issue', { body: 'Mine?' }, refused),
          does('add_issue', { issue: '#12' }),
          does('change_issue', { add_labels: ['bug'] }),
          does('change_issue', { issue: '#99', add_labels: ['bug'] }, refused),
          does('change_issue', { issues: ['#13', '#99'], add_labels: ['bug'], at_once: true }),
          does('change_issue', { changes: [{ issue: '#14', title: 'Receipts are sent late' }], at_once: true }),
          does('comment_on_issue', { body: 'It retries now.' }),
          does('comment_on_issue', { issues: ['#13', '#14'], body: 'These wait.' }),
          does('draft_issue', { title: 'Retry the refund too', description: 'Found on the way.' }),
          does('add_issue', { issue: '#13', part_of: true }),
          does('comment_on_issue', { body: 'Which?' }, refused),
          { commit: 'one.txt', message: 'Round the amounts' },
          finished,
          { say: 'Done.' },
        ],
      ],
    },
    steps: [
      ...project,
      // An issue added to a task under way moves on apart from what its lead does next, so either may be said first.
      { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 2, moveIssues: false } },
      more,
      {
        call: 'StartTask',
        with: {
          projectId: '$project.id',
          title: 'Round the amounts',
          repositories: ['api'],
          steps: [lead],
        },
        keep: 'task',
      },
      goesBy,
      goesBy,
      { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
      { call: 'GetBoard', with: { projectId: '$project.id' }, during: true },
    ],
  },
]
