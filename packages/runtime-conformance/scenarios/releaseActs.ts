import type { Scenario } from '../src/index'
import { atWork, folders, started } from './pushes'
import { goesBy, type Step } from './turns'

const path = ['kestrel', 'api']
const thread = '$project.coordinatorThreadId'
const [v1, main] = ['1'.repeat(40), 'a'.repeat(40)]

const refused = { refused: true } as const
const does = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const
const readsTurn = { call: 'read_turn' } as const
const readsErrands = { call: 'read_errands' } as const
/** The person's message in the turn at hand, which gives their word. */
const message = '$read_turn.messages.0'
const errand = '$read_errands.0.id'
/** The same, on that word. */
const asked = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  does(tool, { ...input, message }, more)
const says = (body: string): Step => ({ call: 'Send', with: { threadId: thread, body, disposition: 'after_current' } })

/** What of a release goes on the person's word alone, each once. */
export const releaseActs: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that tags, moves a tag and deletes one, on the person’s word alone, each once',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('push_tag', { tag: 'v0.1.0' }, refused),
          does('push_tag', { tag: 'v0.1.0', message: 'input_none' }, refused),
          asked('push_tag', { tag: '-delete' }, refused),
          asked('push_tag', { tag: 7 }, refused),
          asked('push_tag', { tag: 'v0.1.0', repository: 'web' }, refused),
          asked('push_tag', { tag: 'v0.1.0' }),
          asked('push_tag', { tag: 'refs/tags/v0.1.0' }),
          asked('push_tag', { tag: 'v0.0.9' }, refused),
          asked('push_tag', { tag: 'v0.0.8', commit: v1 }),
          asked('push_tag', { tag: 'v0.0.7', commit: 'task:retry-checkout' }, refused),
          asked('push_tag', { tag: 'v0.0.7', commit: 'task:no-such-task' }, refused),
          { say: 'Tagged.' },
        ],
        [
          readsTurn,
          asked('push_tag', { tag: 'v0.0.9', move: true }),
          asked('push_tag', { tag: 'v0.0.9', move: true }),
          asked('push_tag', { tag: 'v0.0.8', delete: true, move: true }, refused),
          asked('push_tag', { tag: 'v0.0.8', delete: true, commit: v1 }, refused),
          asked('push_tag', { tag: 'v0.0.8', delete: true }),
          asked('push_tag', { tag: 'v0.0.8', delete: true }),
          { say: 'Moved.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      {
        host: [
          { act: 'moveBranch', path, branch: 'main', commit: main },
          { act: 'tag', path, name: 'v0.0.9', commit: v1 },
        ],
      },
      says('Tag it 0.1.0.'),
      goesBy,
      says('Move 0.0.9 to main, and take 0.0.8 away.'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator that approves a tag’s run and publishes its release, on the person’s word alone, each once',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('approve_release_run', { tag: 'v0.1.0' }, refused),
          asked('approve_release_run', { tag: 'v0.1.0' }, refused),
          asked('approve_release_run', { tag: 'v0.1.0', gate: 'release' }, refused),
          asked('publish_release', { tag: 'v0.1.0' }, refused),
          { say: 'There is nothing yet.' },
        ],
        [
          readsTurn,
          asked('approve_release_run', { tag: 'v0.1.0', gate: 'release', workflow: 'homebrew-tap' }),
          asked('approve_release_run', { tag: 'v0.1.0', gate: 'production' }, refused),
          asked('approve_release_run', { tag: 'v0.1.0', gate: 'staging' }, refused),
          asked('approve_release_run', { tag: 'v0.1.0', gate: 'release', workflow: 'release' }),
          asked('approve_release_run', { tag: 'v0.1.0', gate: 'release', workflow: 'release' }, refused),
          does('publish_release', { tag: 'v0.1.0' }, refused),
          asked('publish_release', { tag: 'v0.1.0', files: ['README.md'] }, refused),
          asked('publish_release', { tag: 'v0.1.0' }),
          asked('publish_release', { tag: 'v0.1.0' }),
          does('read_release', { tag: 'v0.1.0' }),
          { say: 'It is out.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      { host: [{ act: 'tag', path, name: 'v0.1.0', commit: v1 }] },
      says('Approve the run, and publish it.'),
      goesBy,
      {
        host: [
          { act: 'startRun', path, ref: 'v0.1.0', gates: [{ name: 'release' }, { name: 'production', approvable: false }] },
          { act: 'startRun', path, ref: 'v0.1.0', name: 'homebrew-tap', state: 'passed' },
          { act: 'draftRelease', path, tag: 'v0.1.0', files: ['api.zip', 'api.dmg'] },
        ],
      },
      says('Again?'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator that makes a branch, and opens a pull request from one of the repository’s into another, on the person’s word alone',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('create_branch', { branch: 'release/0.1.0' }, refused),
          asked('create_branch', { branch: 'release..0' }, refused),
          asked('create_branch', { branch: 'release/0.1.0', from: 'nowhere' }, refused),
          asked('create_branch', { branch: 'release/0.1.0' }),
          asked('create_branch', { branch: 'release/0.1.0', from: 'main' }),
          { say: 'Made.' },
        ],
        [
          readsTurn,
          does('open_pull_request', { from: 'release/0.1.0', title: 'Release 0.1.0' }, refused),
          asked('open_pull_request', { from: 'main', title: 'Release 0.1.0' }, refused),
          asked('open_pull_request', { from: 'release/0.1.0', title: ' ' }, refused),
          asked('open_pull_request', { from: 'release/0.1.0', title: 'Release 0.1.0', body: 'Its fixes.' }),
          asked('open_pull_request', { from: 'release/0.1.0', into: 'main', title: 'Release 0.1.0' }),
          { say: 'Opened.' },
        ],
      ],
    },
    steps: [...atWork, { byHand: started }, says('Make a release branch.'), goesBy, says('Bring it back into main.'), goesBy],
  },
  {
    name: 'an errand that approves what a tag’s run waits on and then publishes its release, its thread woken for each',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('keep_errand', {
            message,
            steps: [
              {
                key: 'approve',
                tool: 'approve_release_run',
                target: 'kestrel/api tag v0.1.0 approval',
                request: { tag: 'v0.1.0', workflow: 'release', gate: 'release' },
                waits: [{ kind: 'run', target: 'v0.1.0', says: 'once its run waits on release.' }],
              },
              {
                key: 'publish',
                tool: 'publish_release',
                target: 'kestrel/api release v0.1.0',
                request: { tag: 'v0.1.0' },
                waits: [{ kind: 'draft', target: 'v0.1.0', says: 'once its release is drafted.' }],
              },
            ],
          }),
          readsErrands,
          { say: 'Kept.' },
        ],
        [
          readsErrands,
          does('approve_release_run', { tag: 'v0.1.0', workflow: 'release', gate: 'release', errand, step: 'approve' }),
          { say: 'Approved.' },
        ],
        [readsErrands, does('publish_release', { tag: 'v0.1.0', errand, step: 'publish' }), readsErrands, { say: 'It is out.' }],
      ],
    },
    steps: [
      ...atWork,
      { host: [{ act: 'tag', path, name: 'v0.1.0', commit: v1 }] },
      says('Once it is built, approve it and publish it.'),
      goesBy,
      { host: [{ act: 'startRun', path, ref: 'v0.1.0', gates: [{ name: 'release' }] }] },
      goesBy,
      goesBy,
      goesBy,
      { host: [{ act: 'draftRelease', path, tag: 'v0.1.0', files: ['api.zip'] }] },
      goesBy,
      goesBy,
      goesBy,
    ],
  },
]
