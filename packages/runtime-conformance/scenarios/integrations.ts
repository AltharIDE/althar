import type { Scenario } from '../src/index'
import { ANOTHER, REVIEW, reader, reading, review } from './drafts'
import { folders, models } from './pushes'
import { goesBy, type Step } from './turns'

/*
 * What the coordinator does of the connected services past what Althar models of one, on the harness's GitHub: its model
 * answers, and its own API is out of reach, as every network is here. So a raw call that reads fails, and one that writes is
 * said as not known, and never sent again.
 */

const thread = '$project.coordinatorThreadId'
const refused = { refused: true } as const
const does = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const
const readsTurn = { call: 'read_turn' } as const
/** The person's message in the turn at hand, which gives their word. */
const message = '$read_turn.messages.0'
const says = (body: string): Step => ({ call: 'Send', with: { threadId: thread, body, disposition: 'after_current' } })
const head = 'a'.repeat(40)

const project: Scenario['steps'] = [
  { call: 'SetCoAuthor', with: { on: false } },
  { watch: [] },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 1, resolveConflicts: false } },
  models,
]
const connected: Step = { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' }
const theirs: Step = {
  host: [
    { act: 'open', path: ['kestrel', 'api'], title: 'Round up', author: 'mara', source: 'round-up', headSha: head },
    {
      act: 'open',
      path: ['kestrel', 'api'],
      title: 'Round down',
      author: 'mara',
      source: 'round-down',
      headSha: 'b'.repeat(40),
      draft: true,
    },
  ],
}
const looked: ReadonlyArray<Step> = [{ call: 'GetCoordinator', with: { projectId: '$project.id' } }]

export const integrations: ReadonlyArray<Scenario> = [
  {
    name: 'integrations with nothing connected: said so, each call refused before anything is asked',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('list_integrations'),
          does('code_host_api', { path: '/user' }, refused),
          does('tracker_api', { path: '/user' }, refused),
          does('list_linear_resource', { entity: 'document' }, refused),
          does('read_linear_resource', { entity: 'document' }, refused),
          does('save_linear_resource', { entity: 'document', data: {} }, refused),
          does('save_linear_resource', { entity: 'document', data: { title: 'Notes' }, message }, refused),
          does('search_pull_requests', { query: 'org:kestrel' }, refused),
          does('request_pull_request_reviewers', { pull_request: 1, message }, refused),
          does('request_pull_request_reviewers', { pull_request: 1, reviewers: ['mara'], message }, refused),
          does('resolve_review_thread', { pull_request: '#1', thread: 't1', message }, refused),
          does('mark_pull_request_draft', { pull_request: 'https://github.test/kestrel/api/pull/1', message }, refused),
          does('post_review', { message }, refused),
          does('change_issue_relation', { issue: '#12', message }, refused),
          does('change_issue_relation', { issue: '#12', related: '#13', type: 'blocks', message }, refused),
          does('read_issue_comments', { issue: 'KES-1' }, refused),
          does('read_issue_relations', { issue: '' }, refused),
          { say: 'Nothing is connected.' },
        ],
      ],
    },
    steps: [...project, says('What is connected?'), goesBy, { call: 'GetHome' }],
  },
  {
    name: 'a service’s own API out of reach: a read fails, a write is said as not known and never sent again, and none goes without the person’s word',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('list_integrations'),
          does('code_host_api', { connection: 'GitLab', path: '/user' }, refused),
          does('code_host_api', { connection: 'GitHub', path: '/user' }, refused),
          does('code_host_api', { path: 'https://elsewhere.test/user' }, refused),
          does('code_host_api', { method: 'POST', path: '/repos/kestrel/api/labels', body: { name: 'bug' } }, refused),
          does(
            'code_host_api',
            { method: 'POST', path: '/repos/kestrel/api/labels', body: { name: 'bug' }, message: 'input_none' },
            refused,
          ),
          does('code_host_api', { method: 'POST', path: '/repos/kestrel/api/labels', body: { name: 'bug' }, message }, refused),
          does('code_host_api', { method: 'POST', path: '/repos/kestrel/api/labels', body: { name: 'bug' }, message }, refused),
          does('tracker_api', { query: '{ viewer { id } }' }, refused),
          does('read_issue_comments', { issue: '#12' }, refused),
          does('read_issue_comments', { issue: '#99' }, refused),
          does('read_issue_attachments', { issue: '#12' }, refused),
          does('read_issue_relations', { issue: '#12' }, refused),
          does('change_issue_relation', { issue: '#12', related: '#13', type: 'blocks', message }, refused),
          does('edit_issue_comment', { issue: '#12', comment: '7', body: 'Again.', message }, refused),
          does('reply_to_issue_comment', { issue: '#12', comment: '7', body: 'Yes.', message }, refused),
          does('upload_issue_attachment', { issue: '#12', path: 'gone.png', message }, refused),
          does('upload_issue_attachment', { issue: '#12', path: '/etc/hostname', message }, refused),
          does('search_pull_requests', { query: 'org:kestrel' }, refused),
          { say: 'It can’t be reached.' },
        ],
      ],
    },
    steps: [connected, ...project, says('Label it, please.'), goesBy, ...looked],
  },
  {
    name: 'a review the coordinator posts on the person’s word, once, at the commit it read, and what else it does of a pull request',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('post_review', { message }, refused),
          does('post_review', { draft: 'rdr_none', body: 'Fine.', message }, refused),
          does('post_review', { draft: 'rdr_none', message }, refused),
          does('post_review', { pull_request: 1, verdict: 'comment', body: 'It rounds.', commit: 'c'.repeat(40), message }, refused),
          does(
            'post_review',
            {
              pull_request: 1,
              verdict: 'comment',
              body: 'It rounds.',
              commit: head,
              comments: [{ path: 'a.ts', line: 0, body: 'x' }],
              message,
            },
            refused,
          ),
          does('post_review', { pull_request: 1, verdict: 'comment', body: 'It rounds.', commit: head }, refused),
          does('post_review', {
            pull_request: 1,
            verdict: 'request_changes',
            body: 'It loses a cent.',
            commit: head,
            comments: [{ path: 'round.ts', line: 3, body: 'This rounds down.' }],
            message,
          }),
          // Unsure the first went, it asks again: the same answer, and one review.
          does('post_review', {
            pull_request: 1,
            verdict: 'request_changes',
            body: 'It loses a cent.',
            commit: head,
            comments: [{ path: 'round.ts', line: 3, body: 'This rounds down.' }],
            message,
          }),
          does('request_pull_request_reviewers', { pull_request: 1, reviewers: ['noor'], teams: ['core'], message }, refused),
          does('resolve_review_thread', { pull_request: 1, thread: 't1', message }, refused),
          does('mark_pull_request_draft', { pull_request: 1, message }, refused),
          does('mark_pull_request_draft', { pull_request: 2, message }, refused),
          does('mark_pull_request_draft', { pull_request: 9, message }, refused),
          { say: 'Posted.' },
        ],
      ],
    },
    steps: [connected, ...project, theirs, says('Ask for changes on the first.'), goesBy, ...looked],
  },
  {
    name: 'a review a lead drafted, posted from its card by the coordinator on the person’s word, once, and not where its host refuses it or its head moved',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('post_review', { draft: REVIEW, verdict: 'approve' }, refused),
          does('post_review', { draft: REVIEW, body: 'Fine.', message }, refused),
          does('post_review', { pull_request: 1, verdict: 'comment', body: 'Beside it.', commit: head, message }, refused),
          // Its host refuses it first: nothing was posted, so it may be asked for again.
          does('post_review', { draft: REVIEW, message }, refused),
          does('post_review', { draft: REVIEW, message }),
          // The other's head moved since its lead read it.
          does('post_review', { draft: ANOTHER, verdict: 'request_changes', message }, refused),
          { say: 'Posted.' },
        ],
      ],
    },
    steps: [
      connected,
      ...project,
      theirs,
      { beside: [...reading, ...review('1', 1, reader), ...review('2', 2, reader)] },
      { host: [{ act: 'fail', method: 'postReview', reason: 'rejected', message: 'The line isn’t part of the diff.' }] },
      says('Post what its lead wrote.'),
      goesBy,
      ...looked,
      { call: 'GetThread', with: { threadId: reader.threadId } },
    ],
  },
]
