import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { at, atWork, commits, folders, models, ran, reached, started } from './pushes'

/*
 * What an agent drafted that goes outside once the person says: a review, an issue and changes to issues, each changed on its
 * card, sent, refused where it moved since, and sent again where it didn't go. No agent runs here to draft one, so each is put
 * where it was drafted, by the lead of a task or the coordinator, with words an agent writes: a credit line, what looks like a
 * credential.
 */

/** What an agent wrote that Althar cleans as it goes out. */
const CREDENTIAL = 'Authorization: Basic made-up-for-a-test'
const CREDIT = 'Co-Authored-By: Claude <noreply@anthropic.com>'

const project = { project_id: '$project.id' }
const written = { created_at: at, updated_at: at }
const inThread = { threadId: '$task.threadId' }
const soon = { do: 'advance', ms: 1_000 } as const
const reads = { call: 'GetThread', with: inThread } as const

const item = (kind: string, threadId: string, subject: string, content: unknown): Put => ({
  into: 'thread_items',
  row: {
    id: `item_${subject.slice(4)}`,
    ...project,
    thread_id: threadId,
    sequence: 1000 + Number.parseInt(subject.slice(-2), 16),
    kind,
    content,
    created_at: at,
    subject_id: subject,
  },
})

const named = (kind: string, digit: string) => `${kind}_${digit.repeat(32)}`

const pull = (number: number) => `https://github.test/kestrel/api/pull/${number}`
/** A review of someone's pull request, as its lead drafted it in the task's thread. */
export const review = (digit: string, number: number, of = { taskId: '$task.id', threadId: '$task.threadId' }): ReadonlyArray<Put> => {
  const id = named('rdr', digit)
  const said = {
    product: 'github',
    repository: 'kestrel/api',
    number,
    url: pull(number),
    title: 'Round up',
    author: 'mara',
    drafter: null,
    account: 'person',
    suggested: 'changes',
    summary: `It loses a cent.\n\n${CREDENTIAL}\n\n${CREDIT}`,
    state: 'pending',
    error: null,
    verdict: null,
  }
  const comments = [
    { id: 'c1', path: 'round.ts', line: 3, body: `This rounds down. ${CREDENTIAL}`, severity: 'major', kept: true },
    { id: 'c2', path: 'round.ts', line: 9, body: 'And this up.', severity: 'minor', kept: true },
  ]
  return [
    {
      into: 'review_drafts',
      row: {
        ...said,
        ...project,
        ...written,
        id,
        task_id: of.taskId,
        thread_id: of.threadId,
        connection_id: '$connection.id',
        outside: 0,
        head_commit: 'a'.repeat(40),
        comments,
        drafted_by_actor_id: { lastOf: 'actors' },
      },
    },
    item('review_draft', of.threadId, id, {
      draftId: id,
      ...said,
      outside: false,
      fork: false,
      comments,
      review: null,
      automation: null,
      revision: 1,
    }),
  ]
}
export const REVIEW = named('rdr', '1')
export const ANOTHER = named('rdr', '2')

/** A task that only reads someone's pull request: it has no folder of its own, and is done once its review is posted. */
export const reader = { taskId: named('task', '7'), threadId: named('thr', '7') }
export const reading: ReadonlyArray<Put> = [
  {
    into: 'tasks',
    row: {
      id: reader.taskId,
      ...project,
      title: 'Read it',
      slug: 'read-it',
      state: 'open',
      created_by_actor_id: { lastOf: 'actors' },
      created_at: at,
    },
  },
  { into: 'threads', row: { id: reader.threadId, ...project, kind: 'task', task_id: reader.taskId, created_at: at } },
]

/** An issue drafted for the harness's GitHub, in the coordinator's thread or a lead's. */
export const issue = (digit: string, threadId: string, more: Readonly<Record<string, unknown>> = {}): ReadonlyArray<Put> => {
  const id = named('idr', digit)
  const words = { title: `A cent goes missing (${CREDENTIAL})`, body: `In every third sum.\n\n${CREDIT}`, labels: ['bug'] }
  return [
    {
      into: 'issue_drafts',
      row: {
        id,
        ...project,
        ...written,
        ...words,
        thread_id: threadId,
        connection_id: '$connection.id',
        product: 'github',
        tracker_name: 'GitHub',
        container: 'kestrel/api',
        container_name: 'kestrel/api',
        state: 'pending',
        drafted_by_actor_id: { lastOf: 'actors' },
        ...more,
      },
    },
    item('issue_draft', threadId, id, {
      draftId: id,
      product: 'github',
      tracker: 'GitHub',
      container: 'kestrel/api',
      ...words,
      priority: null,
      state: 'pending',
      error: null,
      issue: null,
      fields: [],
      direct: false,
      leftOff: [],
      waitingUntil: null,
      revision: 1,
    }),
  ]
}
export const ISSUE = named('idr', '3')
const LEADS = named('idr', '4')
const coordinator = '$listed.projects.0.coordinatorThreadId'

/** Changes to the issue the harness's GitHub has, proposed in a thread. */
export const changes = (digit: string, threadId: string, by: 'coordinator' | 'lead', its: ReadonlyArray<object>): ReadonlyArray<Put> => {
  const id = named('ich', digit)
  const shown = {
    product: 'github',
    tracker: 'GitHub',
    key: '#12',
    url: 'https://github.test/kestrel/api/issues/12',
    title: 'Checkout gives up after one try',
  }
  return [
    {
      into: 'issue_changes',
      row: {
        id,
        ...project,
        ...written,
        thread_id: threadId,
        changes: its.map((one) => ({
          ...shown,
          change: {},
          connectionId: '$connection.id',
          ref: 'kestrel/api#12',
          assignees: 'many',
          applied: null,
          error: null,
          ...one,
        })),
        note: 'It is one cent.',
        state: 'pending',
        proposed_by: by,
        proposed_by_actor_id: { lastOf: 'actors' },
      },
    },
    item('issue_changes', threadId, id, {
      changesId: id,
      note: 'It is one cent.',
      state: 'pending',
      error: null,
      direct: false,
      issues: its.map(() => ({ ...shown, from: null, became: null, changes: [], applied: null, error: null })),
    }),
  ]
}
export const CHANGES = named('ich', '5')
const MORE = named('ich', '6')
const PART = named('ich', '7')

/** The issue the task came from. */
const from: Put = {
  into: 'external_links',
  row: {
    id: named('xlink', '8'),
    ...project,
    ...written,
    task_id: '$task.id',
    connection_id: '$connection.id',
    product: 'github',
    kind: 'issue',
    external_id: 'kestrel/api#12',
    ref: 'kestrel/api#12',
    key: '#12',
    url: 'https://github.test/kestrel/api/issues/12',
    snapshot: { title: 'Checkout gives up after one try', status: { name: 'Open', category: 'unstarted' } },
  },
}

/** The coordinator's thread of a project with tasks. */
const home = '$listed.projects.1.coordinatorThreadId'

/** What agents drafted that goes outside, as the person sends it. */
export const drafts: ReadonlyArray<Scenario> = [
  {
    name: 'a review an agent drafted, changed and posted as it was seen, and one its host refused, posted again',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { call: 'ListProjects', keep: 'listed' },
      { host: [1, 2].map((number) => ({ act: 'open', path: ['kestrel', 'api'], author: 'mara', title: `Round up ${number}` }) as const) },
      { beside: [...reading, ...review('1', 1), ...review('2', 2, reader)] },
      { call: 'PostReviewDraft', with: { draftId: REVIEW }, refused: true },
      { call: 'ChangeReviewDraft', with: { draftId: REVIEW, summary: '  ' }, refused: true },
      { call: 'ChangeReviewDraft', with: { draftId: REVIEW, comments: [{ id: 'c1', body: ' ' }] }, refused: true },
      { call: 'ChangeReviewDraft', with: { draftId: 'rdr_gone', verdict: 'approve' }, refused: true },
      {
        call: 'ChangeReviewDraft',
        with: {
          draftId: REVIEW,
          verdict: 'changes',
          comments: [
            { id: 'c2', kept: false, body: ' Not this. ' },
            { id: 'c9', kept: true },
          ],
        },
        command: 'changed',
      },
      {
        call: 'ChangeReviewDraft',
        with: {
          draftId: REVIEW,
          verdict: 'changes',
          comments: [
            { id: 'c2', kept: false, body: ' Not this. ' },
            { id: 'c9', kept: true },
          ],
        },
        command: 'changed',
      },
      // Another window, or its lead, changed it since: what the person hadn't before them isn't posted.
      { call: 'PostReviewDraft', with: { draftId: REVIEW, revision: 1 }, refused: true },
      { call: 'PostReviewDraft', with: { draftId: REVIEW, revision: 2 }, command: 'posted' },
      { call: 'PostReviewDraft', with: { draftId: REVIEW, revision: 2 }, command: 'posted' },
      { call: 'PostReviewDraft', with: { draftId: REVIEW, revision: 2 }, refused: true },
      { call: 'ChangeReviewDraft', with: { draftId: REVIEW, verdict: 'approve' }, refused: true },
      soon,
      // The person's own words go as they typed them, a credit line and all.
      { call: 'ChangeReviewDraft', with: { draftId: ANOTHER, verdict: 'comment', summary: `Mine.\n\n${CREDIT}` }, as: 'device' },
      { host: [{ act: 'fail', method: 'postReview', reason: 'rejected', message: 'The line isn’t part of the diff.' }] },
      { call: 'PostReviewDraft', with: { draftId: ANOTHER } },
      { call: 'GetThread', with: { threadId: reader.threadId } },
      { host: [{ act: 'fail', method: 'postReview', reason: 'unreachable', message: 'No answer.' }] },
      { call: 'PostReviewDraft', with: { draftId: ANOTHER } },
      { call: 'GetThread', with: { threadId: reader.threadId } },
      { call: 'PostReviewDraft', with: { draftId: ANOTHER } },
      soon,
      reads,
      { call: 'GetThread', with: { threadId: reader.threadId } },
      { call: 'GetHome' },
    ],
  },
  {
    name: 'issues an agent drafted, changed and filed as they were seen, one again once its tracker answers and one once it may be asked',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { call: 'ListProjects', keep: 'listed' },
      { beside: [...issue('3', coordinator), ...issue('4', '$task.threadId', { fields: { due: '2027-01-08' } })] },
      { call: 'ChangeIssueDraft', with: { draftId: ISSUE, title: ' ', body: '', labels: [] }, refused: true },
      { call: 'ChangeIssueDraft', with: { draftId: 'idr_gone', title: 'A', body: '', labels: [] }, refused: true },
      {
        call: 'ChangeIssueDraft',
        with: {
          draftId: ISSUE,
          title: ' A cent is lost ',
          body: `In every third sum.\n\n${CREDIT}`,
          labels: ['bug', ' ', 'bug', 'money'],
          priority: 'high',
        },
        command: 'changed',
      },
      {
        call: 'ChangeIssueDraft',
        with: {
          draftId: ISSUE,
          title: 'A cent is lost',
          body: `In every third sum, I think.\n\n${CREDIT}`,
          labels: ['bug'],
          priority: null,
        },
      },
      { call: 'FileIssueDraft', with: { draftId: ISSUE, revision: 1 }, refused: true },
      { call: 'FileIssueDraft', with: { draftId: ISSUE, revision: 3 }, command: 'filed' },
      { call: 'FileIssueDraft', with: { draftId: ISSUE, revision: 3 }, command: 'filed' },
      { call: 'FileIssueDraft', with: { draftId: ISSUE }, refused: true },
      soon,
      { host: [{ act: 'fail', method: 'create', reason: 'unreachable', message: 'No answer.' }] },
      { call: 'FileIssueDraft', with: { draftId: LEADS } },
      soon,
      reads,
      { call: 'GetBoard', with: { projectId: '$project.id' } },
      { host: [{ act: 'fail', method: 'create', reason: 'rejected', message: 'Issues are off here.' }] },
      { call: 'FileIssueDraft', with: { draftId: LEADS }, as: 'device' },
      soon,
      // Too many calls, and no word of when: asked again after a wait of its own, which its card says meanwhile.
      { host: [{ act: 'fail', method: 'create', reason: 'rate_limited', message: 'Slow down.' }] },
      { call: 'FileIssueDraft', with: { draftId: LEADS }, unanswered: 'filed' },
      { recorded: { last: 'issue_drafts', says: { state: 'waiting' } } },
      reads,
      { do: 'advance', ms: 5_000 },
      { answered: 'filed' },
      // Its lead is told, in its next turn: none has begun, so the clock stays where it is.
      reads,
    ],
  },
  {
    name: 'changes an agent asked of issues, applied, and only what didn’t go again',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { call: 'ListProjects', keep: 'listed' },
      {
        beside: [
          ...changes('5', coordinator, 'coordinator', [
            { change: { title: `Try three times (${CREDENTIAL})`, description: `It should retry.\n\nThree times.\n\n${CREDIT}` } },
            { comment: `Three is enough.\n\n${CREDIT}` },
          ]),
          ...changes('6', '$task.threadId', 'lead', [{ change: { status: { id: 'closed', name: 'Closed' } } }, { comment: 'Done.' }]),
        ],
      },
      { call: 'ApplyIssueChanges', with: { changesId: 'ich_gone' }, refused: true },
      { host: [{ act: 'fail', method: 'comment', reason: 'rejected', message: 'It is locked.' }] },
      { call: 'ApplyIssueChanges', with: { changesId: CHANGES }, command: 'applied' },
      { call: 'ApplyIssueChanges', with: { changesId: CHANGES }, command: 'applied' },
      soon,
      { call: 'ApplyIssueChanges', with: { changesId: CHANGES } },
      soon,
      { call: 'ApplyIssueChanges', with: { changesId: CHANGES }, refused: true },
      { host: [{ act: 'fail', method: 'comment', reason: 'unreachable', message: 'No answer.' }] },
      // Its lead is told of each, in its next turn: none has begun, so the clock stays where it is.
      { call: 'ApplyIssueChanges', with: { changesId: MORE }, as: 'device' },
      reads,
      // A comment whose answer was lost goes again as the person, told to look first, presses Apply again.
      { call: 'ApplyIssueChanges', with: { changesId: MORE }, as: 'device' },
      reads,
    ],
  },
  {
    name: 'changes an agent asked of issues, discarded after some went through and one’s answer was lost, which its lead hears once',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      {
        beside: changes('7', '$task.threadId', 'lead', [
          { change: { status: { id: 'closed', name: 'Closed' } } },
          { comment: 'Done.' },
          { change: { title: 'Try three times' } },
        ]),
      },
      { host: [{ act: 'fail', method: 'comment', reason: 'unreachable', message: 'No answer.' }] },
      { call: 'ApplyIssueChanges', with: { changesId: PART } },
      reads,
      { call: 'DiscardIssueChanges', with: { changesId: PART }, command: 'discarded' },
      { call: 'DiscardIssueChanges', with: { changesId: PART }, command: 'discarded' },
      { call: 'DiscardIssueChanges', with: { changesId: PART }, refused: true },
      reads,
    ],
  },
  {
    name: 'a task that does a part of its issue, or all of it: its pull request says so on its host, and it is refused where that isn’t its issue',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: [...ran, from] },
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      soon,
      { call: 'SetTaskIssuePart', with: { taskId: '$task.id', partOf: true }, command: 'part' },
      { call: 'SetTaskIssuePart', with: { taskId: '$task.id', partOf: true }, command: 'part' },
      soon,
      reads,
      { call: 'SetTaskIssuePart', with: { taskId: '$task.id', partOf: false, issue: '#12' }, as: 'device' },
      { call: 'SetTaskIssuePart', with: { taskId: '$task.id', partOf: true, issue: '#13' }, refused: true },
      { call: 'SetTaskIssuePart', with: { taskId: 'task_gone', partOf: true }, refused: true },
      soon,
      reads,
    ],
  },
  {
    name: 'how the person wants issues’ cards, said to the coordinator from one, and to the lead it was on',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'I keep that.' }]] },
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { watch: [home] },
      { call: 'PreferIssueCards', with: { threadId: home, atOnce: true }, command: 'once' },
      { call: 'PreferIssueCards', with: { threadId: home, atOnce: true }, command: 'once' },
      { do: 'advance', ms: 60_000 },
      { call: 'PreferIssueCards', with: { threadId: 'thr_gone', atOnce: false }, refused: true },
      { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' }, keep: 'board' },
      // No turn has begun of what either is told now, so the clock stays where it is.
      // From their phone: its lead hears it from there too, as its receipt says.
      { call: 'PreferIssueCards', with: { threadId: '$board.tasks.0.threadId', atOnce: false }, as: 'device' },
      { call: 'GetThread', with: { threadId: '$board.tasks.0.threadId' } },
      { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id' } },
    ],
  },
]
