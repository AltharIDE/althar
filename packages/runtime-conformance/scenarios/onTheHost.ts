import type { Scenario } from '../src/index'
import { opens, theirs } from './attaching'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'
import { goesBy, type Step } from './turns'

const task = { taskId: '$task.id' }
const worktree = '$worktrees/api/retry-checkout/api'
const renames = (title: string): Step => ({ call: 'RenameTask', with: { ...task, title } })
const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
  { call: 'GetBoard', with: { projectId: '$project.id' } },
]
const says = (body: string): Step => ({
  call: 'Send',
  with: { threadId: '$project.coordinatorThreadId', body, disposition: 'after_current' },
})
const drafts = (title: string, pullRequest: string | number) =>
  ({ call: 'draft_task', input: { title, description: 'As its review asks.', pull_request: pullRequest } }) as const

const commented = (path: string, note: string, more: Readonly<Record<string, unknown>> = {}) => ({
  path,
  side: 'new' as const,
  start: 1,
  end: 2,
  code: [
    { kind: 'context' as const, text: 'one' },
    { kind: 'added' as const, text: 'two' },
  ],
  note,
  ...more,
})
const sends = (comments: ReadonlyArray<ReturnType<typeof commented>>, body = ''): Step => ({
  call: 'Send',
  with: { threadId: '$task.threadId', body, disposition: 'after_current', comments },
})

const upstream = 'https://github.test/mono/api.git'
const goesTo = (changeTarget: 'upstream' | 'fork' | 'upstream_branch') =>
  ({ call: 'SetRepository', with: { projectId: '$project.id', repositoryId: '$all.0.id', changeTarget } }) as const
const repositories: Step = { call: 'GetRepositories', with: { projectId: '$project.id' }, keep: 'all' }

/** What a project's code host is told and asked as the person, or an agent, changes something here. */
export const onTheHost: ReadonlyArray<Scenario> = [
  {
    name: 'a task renamed whose pull request takes its title, by the person and by its coordinator, and one its host keeps as it was',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          { call: 'rename_task', input: { task_id: 'retry-checkout', title: 'Retry the checkout twice' } },
          { say: 'It is called that now.' },
        ],
        [{ call: 'rename_task', input: { task_id: 'retry-checkout', title: 'Retry it' } }, { say: 'Only here.' }],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'OpenChange', with: task },
      renames('Retry a checkout'),
      renames('Retry a checkout'),
      ...looked,
      { host: [{ act: 'fail', method: 'editChange', reason: 'forbidden', message: 'Not yours to edit.' }] },
      renames('Retry any checkout'),
      ...looked,
      { host: [{ act: 'fail', method: 'editChange', reason: 'unreachable', message: 'No answer.' }] },
      renames('Retry every checkout'),
      says('Call it twice.'),
      goesBy,
      { host: [{ act: 'fail', method: 'editChange', reason: 'rejected', message: 'The title is taken.' }] },
      says('Shorter.'),
      goesBy,
      { host: [{ act: 'merge', number: 1 }] },
      { do: 'advance', ms: 30_000 },
      renames('Retried'),
      ...looked,
    ],
  },
  {
    name: 'a task drafted on an open pull request, whose head it starts from, and one drafted on none that is there',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [drafts('Answer its review', '#1'), drafts('Answer another', 9), drafts('Answer it again', '#1'), { say: 'Drafted.' }],
        [{ say: 'They plan them.' }],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, ...theirs('sam/retry')] },
      ...opens('sam/retry'),
      says('Do what the review asks.'),
      goesBy,
      // It drafted some it planned none of, and hears so.
      goesBy,
      { call: 'GetBoard', with: { projectId: '$project.id' }, keep: 'board' },
    ],
  },
  {
    name: 'a task drafted again for a pull request once it is at work: its branch stays where it is, as nobody said to start it over',
    seed: 'fresh',
    compared: ['answers', 'agents', 'disk', 'database'],
    folders,
    turns: {
      coordinator: [
        [
          { call: 'draft_task', input: { title: 'Answer its review', description: 'As its review asks.' } },
          { call: 'propose_plan', input: { task: 'answer-its-review', lead: { agent: 'codex' } } },
          { say: 'Planned.' },
        ],
        [drafts('Answer its review', '#1'), { say: 'It works on already.' }],
      ],
      lead: [[{ say: 'Answering.' }, { steered: 'takes' }]],
    },
    steps: [
      ...atWork,
      { byHand: [...started, ...theirs('sam/retry')] },
      ...opens('sam/retry'),
      says('Do what the review asks.'),
      { do: 'advance', ms: 5_000 },
      // Its plan's countdown ends, and its lead begins.
      { do: 'advance', ms: 30_000, during: true },
      { ...says('On its pull request.'), during: true } as Step,
      { do: 'advance', ms: 5_000, during: true },
      { call: 'GetBoard', with: { projectId: '$project.id' }, during: true },
    ],
    leftAtWork: true,
  },
  {
    name: 'comments on lines of a task’s diff sent with a message, carried as its files change, and addressed once a commit changes them',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: commits('a.txt', 'one\ntwo\nthree') },
      sends([commented('a.txt', 'Why two?'), commented('gone.txt', '', { start: 4, end: 4 })], 'Look at these.'),
      sends([commented('a.txt', '```say```', { side: 'old' as const, under: 1, code: [{ kind: 'removed' as const, text: 'two' }] })]),
      { call: 'GetLineComments', with: task },
      { byHand: [{ write: `${worktree}/a.txt`, text: 'none\none\ntwo\nthree\n' }] },
      { call: 'GetLineComments', with: task },
      { byHand: commits('a.txt', 'none\none\n2\nthree') },
      { call: 'GetLineComments', with: task },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a fork whose branches go upstream only where its host says the person can push there',
    seed: 'fresh',
    folders: {
      api: {
        git: 'committed',
        files: { 'README.md': '# api\n' },
        remotes: { origin: 'https://github.test/kestrel/api.git', upstream },
      },
    },
    steps: [
      { watch: [] },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      repositories,
      { ...goesTo('upstream_branch'), refused: true },
      { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' } },
      { host: [{ act: 'fork', path: ['kestrel', 'api'], of: ['mono', 'api'], canPush: false }] },
      repositories,
      { ...goesTo('upstream_branch'), refused: true },
      goesTo('upstream'),
      { host: [{ act: 'fork', path: ['kestrel', 'api'], of: ['mono', 'api'], canPush: true }] },
      goesTo('upstream_branch'),
      { do: 'advance', ms: 300_000 },
      repositories,
      { host: [{ act: 'fail', method: 'repository', reason: 'unreachable' }] },
      { ...goesTo('upstream_branch'), refused: true },
      goesTo('fork'),
      repositories,
    ],
  },
]
