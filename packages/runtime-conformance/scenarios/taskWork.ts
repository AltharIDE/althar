import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import { atWork, commits, folders, models, reached, started } from './pushes'
import { planned } from './shipping'
import { goesBy, type Step, works } from './turns'

const worktree = '$worktrees/api/retry-checkout/api'
const refused = { refused: true } as const

type Input = Readonly<Record<string, unknown>>
/** A tool called on the task: by the coordinator by its slug, by its own lead by none. */
const does = (call: string, input: Input = {}) => ({ call, input: { task: 'retry-checkout', ...input } }) as const
const own = (call: string, input: Input = {}) => ({ call, input }) as const

const said = (threadId: string, body: string): Step => ({ call: 'Send', with: { threadId, body, disposition: 'after_current' } })
const toCoordinator = (body: string): Step => said('$project.coordinatorThreadId', body)
const toLead = (body: string): Step => said('$task.threadId', body)
/** Said by a client on the socket, which gives none of the person's word. */
const bySocket = (body: string): Step => ({ ...toCoordinator(body), as: 'actor' }) as Step

/** A commit of the task's, kept as `text`. */
const makes = (file: string, text: string): ReadonlyArray<Step> => [{ byHand: commits(file, text) }, { commitAt: worktree, keep: text }]
/** The host says its pull request is at the commit kept as `to`, as it is once that is pushed. */
const at = (to: string): Step => ({ host: [{ act: 'push', number: 1, head: `$${to}` }] })

/** A task whose lead made a run of it, with a commit to its name and none on the host. */
const built: ReadonlyArray<Step> = [
  { call: 'SetCoAuthor', with: { on: false } },
  ...atWork,
  { byHand: [...started, reached] },
  ...makes('a.txt', 'one'),
  models,
  { beside: planned },
]
const leads: Step = { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } }
const looked: Step = { call: 'GetThread', with: { threadId: '$task.threadId' } }

/** A branch of the person's clone, one commit past main, which says `text` in `file`. */
const branch = (name: string, file: string, text: string): ReadonlyArray<ByHand> => [
  { git: ['switch', '-q', '-c', name], at: '$made.api' },
  { write: `$made.api/${file}`, text },
  { git: ['add', '-A'], at: '$made.api' },
  { git: ['commit', '-q', '-m', 'Start it'], at: '$made.api' },
  { git: ['switch', '-q', 'main'], at: '$made.api' },
]

/** What listens to the host looks beside a tool: what is answered, kept and pushed, not when a card is written between. */
const compared = [
  'answers',
  'agents',
  'disk',
  ...['folders', 'mutation_receipts', 'repository_changes', 'runs', 'node_attempts', 'tasks', 'thread_items', 'user_inputs'].map(
    (table) => `database › ${table} `,
  ),
]
const beside = { seed: 'fresh', folders, recordInAnyOrder: true, looksInOwnTime: true, compared } as const

/** What the coordinator, or a task's own lead, does with its work as its card's buttons do. */
export const taskWork: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that pushes a task’s branch, opens its pull request, pushes to it, and ships what came after',
    ...beside,
    turns: {
      coordinator: [
        [
          { ...does('push_task', { head: '$one' }), ...refused },
          { ...does('push_task_branch', { heads: [{ repository: 'api', head: 'main' }] }), ...refused },
          does('push_task_branch'),
          does('open_task_pull_request'),
          { ...does('open_task_pull_request'), ...refused },
          { say: 'It is up.' },
        ],
        [
          { ...does('push_task', { head: 'main' }), ...refused },
          { ...does('push_task', { head: '0123456' }), ...refused },
          { ...does('push_task', { head: '$two', pull_request: '#7' }), ...refused },
          does('push_task', { head: '$two' }),
          { ...does('ship_task', { far: 'ready' }), ...refused },
          { say: 'Pushed.' },
        ],
        [{ ...does('ship_task', { change: 'nobody’s' }), ...refused }, does('ship_task', { far: 'ready' }), { say: 'It ships.' }],
      ],
    },
    steps: [
      ...built,
      toCoordinator('Open its pull request.'),
      goesBy,
      ...makes('b.txt', 'two'),
      at('two'),
      toCoordinator('Push the rest.'),
      goesBy,
      ...makes('c.txt', 'three'),
      at('three'),
      toCoordinator('Ship it, ready for review.'),
      goesBy,
      looked,
    ],
  },
  {
    name: 'a coordinator asked by a socket to open the pull request of work that was cut short, which waits for the person’s word',
    ...beside,
    turns: {
      coordinator: [
        [{ ...does('open_task_pull_request'), ...refused }, { say: 'It waits for you.' }],
        [does('open_task_pull_request'), { say: 'It is up.' }],
      ],
    },
    steps: [
      ...built.slice(0, -1),
      { beside: planned.map((put) => (put.into === 'runs' ? { ...put, row: { ...put.row, state: 'cancelled' } } : put)) },
      bySocket('Open its pull request.'),
      goesBy,
      toCoordinator('Open it as it stands.'),
      goesBy,
      looked,
    ],
  },
  {
    name: 'a lead that ships its own task on the person’s word: it goes once the turn is over, with all it committed',
    ...beside,
    turns: {
      lead: [
        [{ say: 'Ready.' }],
        [own('ship_task', { review: false }), { commit: 'b.txt', message: 'two' }, { say: 'It ships as I stop.' }],
      ],
    },
    steps: [
      ...built,
      leads,
      goesBy,
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      toLead('Finish it and ship it.'),
      goesBy,
      goesBy,
      looked,
    ],
  },
  {
    name: 'a lead whose own Ship is let go by a stop before its turn is over',
    ...beside,
    turns: {
      lead: [[{ say: 'Ready.' }], [own('ship_task', { review: false }), { say: 'It ships as I stop.' }, { steered: 'takes' }]],
    },
    steps: [
      ...built,
      leads,
      goesBy,
      { ...toLead('Ship it.'), during: true } as Step,
      works,
      { call: 'StopTask', with: { taskId: '$task.id' } },
      goesBy,
      goesBy,
      looked,
    ],
  },
  {
    name: 'a coordinator that has a task’s lead resolve its conflicts on its own, only when asked, or as its project says, and now',
    ...beside,
    turns: {
      coordinator: [
        [
          { ...does('resolve_conflicts', { automatically: 'yes' }), ...refused },
          does('resolve_conflicts', { automatically: true }),
          does('resolve_conflicts', { automatically: true, now: true }),
          does('resolve_conflicts', { automatically: false }),
          does('resolve_conflicts', { automatically: null }),
          does('resolve_conflicts'),
          { say: 'As you like.' },
        ],
      ],
    },
    steps: [...built, toCoordinator('Resolve its conflicts.'), goesBy, looked],
  },
  {
    name: 'a coordinator that points a task at another branch and back, and finds its base again once its branch was moved by hand',
    ...beside,
    turns: {
      coordinator: [
        // Its commits move after each answer.
        [does('work_toward', { toward: 'nowhere/at-all' }), { say: 'It moves there.' }],
        [does('work_toward', { toward: 'release/0.8' }), { say: 'It moves there.' }],
        [does('work_toward', { toward: ' release/0.8 ' }), { say: 'It is there.' }],
        [does('work_toward', { toward: null }), { say: 'It moves back.' }],
        [{ ...does('work_toward', { toward: 'main', change: 'docs' }), ...refused }, does('find_base_again'), { say: 'It is on main.' }],
        [does('find_base_again'), does('find_base_again'), { say: 'Found.' }],
      ],
    },
    steps: [
      ...built,
      { byHand: branch('release/0.8', 'release.txt', '0.8\n') },
      ...['It is for nowhere.', 'No, for the release.', 'The release, I said.', 'For main after all.', 'Is it?'].flatMap((words) => [
        toCoordinator(words),
        goesBy,
      ]),
      {
        byHand: [
          { write: '$made.api/later.txt', text: 'later\n' },
          { git: ['add', '-A'], at: '$made.api' },
          { git: ['commit', '-q', '-m', 'Later'], at: '$made.api' },
          { git: ['rebase', '-q', 'main'], at: worktree },
        ],
      },
      toCoordinator('I rebased it.'),
      goesBy,
      looked,
    ],
  },
]
