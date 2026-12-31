import type { Scenario } from '../src/index'
import { atWork, folders } from './pushes'
import { goesBy, type Step } from './turns'

const path = ['kestrel', 'api']
const thread = '$project.coordinatorThreadId'
const v1 = '1'.repeat(40)
const v2 = '2'.repeat(40)

const refused = { refused: true } as const
const does = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const
const says = (body: string, threadId = thread): Step => ({ call: 'Send', with: { threadId, body, disposition: 'after_current' } })

/** A repository that says how it is released, in a workflow and a doc, beside a file that says nothing of it. */
const releasing = {
  ...folders,
  api: {
    ...folders.api,
    files: {
      'README.md': '# api\n',
      'RELEASING.md': 'Tag it, approve it, publish it.\n',
      '.github/workflows/verify.yml': 'on: push\n',
      '.github/workflows/release.yml': 'on:\n  push:\n    tags: [v*]\n',
      '.github/workflows/deploy.yaml': 'on: workflow_dispatch\n',
      '.github/workflows/notes.txt': 'release\n',
    },
  },
} as const

/** What anyone may read of a release, and what of it can be undone. */
export const releases: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that reads tags’ releases and runs, runs failed jobs again, and reads how the project is released',
    seed: 'fresh',
    folders: releasing,
    turns: {
      coordinator: [
        [
          does('read_release', { tag: 'v0.1.0' }),
          does('read_release', { tag: '-v' }, refused),
          does('read_release', { tag: 'v0..1' }, refused),
          does('read_release', { tag: 'v0.1.0', repository: 'web' }, refused),
          does('rerun_failed_jobs', { tag: 'v0.1.0' }),
          does('rerun_failed_jobs', { tag: 'v0.1.0', workflow: 'Release' }),
          does('read_release_steps'),
          does('read_release_steps', { repository: 'API' }),
          does('leave_queue', { pull_request: '#1' }),
          does('leave_queue', { pull_request: '#9' }, refused),
          { say: 'Nothing is out.' },
        ],
        [
          does('read_release', { tag: ' refs/tags/v0.1.0 ' }),
          does('read_release', { tag: 'v0.2.0', repository: 'kestrel/api' }),
          does('rerun_failed_jobs', { tag: 'v0.1.0', workflow: 'homebrew-tap' }),
          does('rerun_failed_jobs', { tag: 'v0.1.0', workflow: ' RELEASE ' }),
          does('rerun_failed_jobs', { tag: 'v0.1.0' }),
          does('read_release', { tag: 'v0.1.0' }),
          { say: 'The first runs again, and the second waits.' },
        ],
        [does('leave_queue', { pull_request: '#1' }), does('leave_queue', { pull_request: '#1' }), { say: 'It is out.' }],
      ],
    },
    steps: [
      ...atWork,
      { host: [{ act: 'open', path, author: 'mara', title: 'Round up' }] },
      says('What is out?'),
      goesBy,
      {
        host: [
          { act: 'tag', path, name: 'v0.1.0', commit: v1 },
          { act: 'startRun', path, ref: 'v0.1.0', state: 'failed' },
          { act: 'startRun', path, ref: 'v0.1.0', name: 'homebrew-tap', state: 'passed' },
          { act: 'tag', path, name: 'v0.2.0', commit: v2 },
          { act: 'startRun', path, ref: 'v0.2.0', gates: [{ name: 'release' }, { name: 'production', approvable: false }] },
          { act: 'draftRelease', path, tag: 'v0.2.0', files: ['api.zip', 'api.dmg'] },
          { act: 'draftRelease', path, tag: 'v0.1.0' },
        ],
      },
      says('And now?'),
      goesBy,
      { host: [{ act: 'queues' }, { act: 'enqueue', number: 1 }] },
      says('Take the first out of the queue.'),
      goesBy,
    ],
  },
]
