import { type Answer, type Sent, variablesOf } from '../stub'
import { field, said, type Service, serving, textOf } from './service'

/*
 * The trackers, each with one issue that is the account's, still to do, and
 * what is said and linked on it: what the trackers' contract reads and
 * writes, and no more.
 */

const AT = '2026-10-01T09:00:00.000Z'

/** Linear, whose calls are one GraphQL address's, told apart by the field each query asks for. */
export const linearService = (): Service => {
  const issue = {
    id: 'issue-231',
    identifier: 'MER-231',
    title: 'Retry refunds',
    description: 'Refunds fail at times.',
    url: 'https://linear.app/meridian/issue/MER-231',
    priority: 2,
    priorityLabel: 'High',
    updatedAt: AT,
    createdAt: AT,
    state: { name: 'Todo', type: 'unstarted' },
    assignee: { id: 'user-1', name: 'You', displayName: 'you' },
    labels: { nodes: [{ name: 'Bug' }] },
    team: { key: 'MER', name: 'Meridian' },
    project: null,
    projectMilestone: null,
    cycle: null,
    parent: null,
    dueDate: null,
    estimate: 2,
  }
  const states = [
    { id: 'state-1', name: 'Todo', type: 'unstarted', position: 0 },
    { id: 'state-2', name: 'In Progress', type: 'started', position: 1 },
  ]
  const lastPage = { hasNextPage: false, endCursor: null }
  const fields: ReadonlyArray<readonly [asked: string, data: (variables: Readonly<Record<string, unknown>>) => unknown]> = [
    ['assignedIssues(', () => ({ viewer: { assignedIssues: { nodes: [issue] } } })],
    [
      'viewer {',
      () => ({ viewer: { id: 'user-1', name: 'You', displayName: 'you' }, organization: { name: 'Meridian', urlKey: 'meridian' } }),
    ],
    ['items: states(', () => ({ issue: { team: { items: { nodes: states, pageInfo: lastPage } } } })],
    ['commentCreate(', ({ issueId }) => ({ commentCreate: { success: issueId === issue.id } })],
    ['attachmentLinkURL(', ({ issueId }) => ({ attachmentLinkURL: { success: issueId === issue.id } })],
    ['...IssueFields', ({ id }) => ({ issue: id === issue.identifier || id === issue.id ? issue : null })],
  ]
  return serving({ apiUrl: 'https://api.linear.app', webUrl: 'https://linear.app' }, [
    [
      'POST',
      '/graphql',
      (_, sent): Answer => {
        const query = textOf(sent, 'query')
        const answer = fields.find(([asked]) => query.includes(asked))
        return answer === undefined
          ? { json: { errors: [{ message: `The stand-in for Linear has no answer to ${query}` }] } }
          : { json: { data: answer[1]((variablesOf(sent) ?? {}) as Readonly<Record<string, unknown>>) } }
      },
    ],
  ])
}

/** Jira of either edition, with a project, MER: text is a document on Cloud and wiki markup on Data Center. */
export const jiraService = (edition: 'cloud' | 'dataCenter'): Service => {
  const cloud = edition === 'cloud'
  const you = cloud
    ? { accountId: 'account-1', displayName: 'You', emailAddress: 'you@example.com', accountType: 'atlassian' }
    : { name: 'you', key: 'JIRAUSER1', displayName: 'You' }
  const text = 'Refunds fail at times.'
  const issue = {
    id: '10231',
    key: 'MER-231',
    fields: {
      summary: 'Retry refunds',
      description: cloud ? { type: 'doc', version: 1, content: [{ type: 'paragraph', content: [{ type: 'text', text }] }] } : text,
      status: { name: 'To Do', statusCategory: { key: 'new' } },
      priority: { name: 'High' },
      assignee: you,
      labels: ['refunds'],
      project: { key: 'MER', name: 'Meridian' },
      updated: '2026-10-01T09:00:00.000+0000',
      created: '2026-10-01T09:00:00.000+0000',
      resolution: null,
      fixVersions: [],
      components: [],
      parent: null,
      issuetype: { name: 'Task' },
      duedate: null,
    },
  }
  const page = { issues: [issue], ...(cloud ? { isLast: true } : { startAt: 0, total: 1 }) }
  /** An answer about the issue, where its key is the one asked for. */
  const of =
    (json: unknown, status = 200) =>
    ([key]: ReadonlyArray<string>) =>
      said(key === issue.key ? json : undefined, status)
  const webUrl = cloud ? 'https://meridian.atlassian.net' : 'https://jira.example.test'
  return serving({ apiUrl: `${webUrl}/rest/api/${cloud ? 3 : 2}`, webUrl }, [
    ['GET', '/myself', () => said(you)],
    ['GET', cloud ? '/search/jql' : '/search', () => said(page)],
    ['GET', '/issue/*', of(issue)],
    ['POST', '/issue/*/comment', of({ id: '1' }, 201)],
    ['POST', '/issue/*/remotelink', of({ id: 1 }, 201)],
    [
      'GET',
      '/issue/*/transitions',
      of({ transitions: [{ id: '21', isAvailable: true, to: { name: 'In Progress', statusCategory: { key: 'indeterminate' } } }] }),
    ],
  ])
}

/** Trello, with a card on a board of two lists. */
export const trelloService = (): Service => {
  const board = { id: 'board1', name: 'Meridian', closed: false }
  const lists = [
    { id: 'list1', name: 'To do', closed: false },
    { id: 'list2', name: 'Doing', closed: false },
  ]
  const you = { id: 'member1', username: 'you', fullName: 'You' }
  const card = {
    id: 'card1',
    name: 'Retry refunds',
    desc: 'Refunds fail at times.',
    url: 'https://trello.com/c/a1B2c3D4/1-retry-refunds',
    shortLink: 'a1B2c3D4',
    dateLastActivity: AT,
    closed: false,
    due: null,
    dueComplete: false,
    labels: [{ name: 'Bug' }],
    idBoard: board.id,
    idList: 'list1',
    members: [you],
  }
  const attached: Array<{ readonly url: string }> = []
  const keep = (sent: Sent) => {
    attached.push({ url: textOf(sent, 'url') })
    return said(attached.at(-1))
  }
  const its = (id: string | undefined) => id === card.id || id === card.shortLink
  return serving({ apiUrl: 'https://api.trello.com/1', webUrl: 'https://trello.com' }, [
    [
      'GET',
      '/members/me',
      (_, { url }) => said(url.includes('cards=') ? { id: you.id, cards: [card], boards: [{ ...board, lists }] } : you),
    ],
    ['GET', '/cards/*', ([id]) => said(its(id) ? { ...card, list: lists[0], board } : undefined)],
    ['POST', '/cards/*/actions/comments', ([id], sent) => said(its(id) ? { data: { text: field(sent, 'text') } } : undefined)],
    ['GET', '/cards/*/attachments', ([id]) => said(its(id) ? attached : undefined)],
    ['POST', '/cards/*/attachments', ([id], sent) => (its(id) ? keep(sent) : said(undefined))],
    ['GET', '/boards/*/lists', ([id]) => said(id === board.id ? lists : undefined)],
  ])
}

/** ClickUp, with a workspace of one list, and a task on it. */
export const clickUpService = (): Service => {
  const you = { id: 183, username: 'You', email: 'you@example.com' }
  const list = {
    id: '901',
    name: 'Meridian',
    space: { id: '790' },
    statuses: [
      { status: 'to do', type: 'open' },
      { status: 'in progress', type: 'custom' },
      { status: 'complete', type: 'closed' },
    ],
  }
  const task = {
    id: '86a1b2c3',
    custom_id: null,
    name: 'Retry refunds',
    markdown_description: 'Refunds fail at times.',
    status: { status: 'to do', type: 'open' },
    date_created: '1790845200000',
    date_updated: '1790845200000',
    archived: false,
    assignees: [you],
    tags: [{ name: 'refunds' }],
    priority: { priority: 'high' },
    due_date: null,
    url: 'https://app.clickup.com/t/86a1b2c3',
    list: { id: list.id, name: list.name },
    team_id: '9001',
    parent: null,
    points: null,
    custom_item_id: 0,
  }
  const comments: Array<{ readonly id: string; readonly comment_text: string; readonly user: typeof you; readonly date: string }> = []
  const say = (sent: Sent) => {
    comments.unshift({ id: String(comments.length + 1), comment_text: textOf(sent, 'comment_text'), user: you, date: task.date_created })
    return said({ id: comments[0]?.id })
  }
  return serving({ apiUrl: 'https://api.clickup.com/api/v2', webUrl: 'https://app.clickup.com' }, [
    ['GET', '/user', () => said({ user: you })],
    ['GET', '/team', () => said({ teams: [{ id: task.team_id, name: 'Meridian' }] })],
    ['GET', '/team/*/task', () => said({ tasks: [task], last_page: true })],
    ['GET', '/team/*/custom_item', () => said({ custom_items: [{ id: 1, name: 'Milestone' }] })],
    ['GET', '/task/*', ([id]) => said(id === task.id ? task : undefined)],
    ['GET', '/task/*/comment', ([id]) => said(id === task.id ? { comments: [...comments] } : undefined)],
    ['POST', '/task/*/comment', ([id], sent) => (id === task.id ? say(sent) : said(undefined))],
    ['GET', '/list/*', ([id]) => said(id === list.id ? list : undefined)],
  ])
}
