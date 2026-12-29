import { createHash } from 'node:crypto'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { lookedAtAgain, openedProfile } from './openedProfile'

/*
 * The opened profile (openedProfile.ts) with what agents would have left waiting on the person, written beside the
 * runtime since none runs here: plans counting down and held, drafts of a review and of issues, changes to an issue, a
 * lead's move for a small change, and pull requests open and merged. The tracker and host they are of wants its sign-in
 * again, so neither runtime asks it anything.
 */

const DAY_BEFORE = '2026-11-30T09:00:00.000Z'
/** Far enough off that no scenario's clock comes to it. */
const NEXT_YEAR = '2027-11-30T09:00:00.000Z'

const id = (prefix: string, name: string) => `${prefix}_${createHash('sha256').update(`waiting:${name}`).digest('hex').slice(0, 32)}`

/** What waits, by the name a scenario has for it: no call that is asked here gives the ids of all of it. */
export const WAITING = {
  plan: { counting: id('plan', 'counting'), drafted: id('plan', 'drafted'), held: id('plan', 'held'), begun: id('plan', 'begun') },
  review: { pending: id('rdr', 'pending'), failed: id('rdr', 'failed'), posted: id('rdr', 'posted') },
  issue: { pending: id('idr', 'pending'), failed: id('idr', 'failed'), filed: id('idr', 'filed') },
  changes: { pending: id('ich', 'pending'), failed: id('ich', 'failed'), applied: id('ich', 'applied'), over: id('ich', 'over') },
  moved: id('item', 'moved'),
} as const

type Value = string | number | null

const filled = (profile: string) => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'))
  const put = (table: string, row: Readonly<Record<string, Value>>) => {
    const keys = Object.keys(row)
    db.prepare(`INSERT INTO ${table} (${keys.join(', ')}) VALUES (${keys.map(() => '?').join(', ')})`).run(...Object.values(row))
  }
  const one = <A>(sql: string, ...values: ReadonlyArray<Value>) => {
    const found = db.prepare(sql).get(...values)
    if (found === undefined) throw new Error(`Nothing found by ${sql}`)
    return found as A
  }
  const person = one<{ id: string }>(`SELECT id FROM actors WHERE kind = 'person'`).id
  const task = (title: string) =>
    one<{ id: string; project: string; thread: string; coordinator: string }>(
      `SELECT k.id, k.project_id AS project, t.id AS thread, (SELECT id FROM threads WHERE project_id = k.project_id AND kind = 'coordinator') AS coordinator
       FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.title = ?`,
      title,
    )
  type Task = ReturnType<typeof task>
  let items = 0
  const item = (its: Task, thread: string, kind: string, subject: string | null, content: unknown, called?: string) =>
    put('thread_items', {
      id: called ?? id('item', `${++items}`),
      project_id: its.project,
      thread_id: thread,
      sequence: one<{ next: number }>('SELECT coalesce(max(sequence), 0) + 1 AS next FROM thread_items WHERE thread_id = ?', thread).next,
      kind,
      content: JSON.stringify(content),
      created_at: DAY_BEFORE,
      subject_id: subject,
    })

  db.exec('BEGIN')
  const [cents, page, dark, left] = ['Round to the cent', 'Page on failure', 'A dark page', 'Import the old book'].map(task)
  if (cents === undefined || page === undefined || dark === undefined || left === undefined) throw new Error('Its tasks aren’t there')

  put('workflow_definitions', { id: id('wdef', 'waits'), name: 'waits', created_at: DAY_BEFORE })
  put('workflow_versions', {
    id: id('wver', 'waits'),
    definition_id: id('wdef', 'waits'),
    version: 1,
    content_hash: '0'.repeat(64),
    definition: '{}',
    created_at: DAY_BEFORE,
  })
  const step = (key: string, agentId: string, skipped = false) => ({ key, agentId, model: null, skipped })
  const plan = (
    its: Task,
    called: string,
    startsAt: string | null,
    steps: ReadonlyArray<unknown>,
    state: 'proposed' | 'accepted' = 'proposed',
  ) => {
    put('task_plans', {
      id: called,
      project_id: its.project,
      task_id: its.id,
      workflow_version_id: id('wver', 'waits'),
      parameters: JSON.stringify({ steps, reason: null, end: null, here: true }),
      proposed_by_actor_id: person,
      state,
      proposed_at: DAY_BEFORE,
      starts_at: startsAt,
      decided_at: state === 'accepted' ? DAY_BEFORE : null,
    })
    if (
      db.prepare(`SELECT 1 FROM thread_items WHERE thread_id = ? AND kind = 'task' AND subject_id = ?`).get(its.coordinator, its.id) ===
      undefined
    )
      item(its, its.coordinator, 'task', its.id, { taskId: its.id })
  }
  const lead = step('implement', 'claude-code')
  plan(cents, WAITING.plan.counting, NEXT_YEAR, [lead, step('review', 'codex')])
  plan(page, WAITING.plan.drafted, NEXT_YEAR, [lead, step('review', 'codex', true)])
  plan(dark, WAITING.plan.held, null, [lead])
  // Of a run that is over, so nothing of it can be held any more.
  plan(left, WAITING.plan.begun, null, [lead], 'accepted')

  const connection = id('conn', 'host')
  put('connections', {
    id: connection,
    device_id: one<{ id: string }>('SELECT id FROM devices ORDER BY created_at, id LIMIT 1').id,
    product: 'github',
    web_url: 'https://github.com',
    api_url: 'https://api.github.com',
    account_id: '1',
    account_login: 'person',
    auth: 'token',
    credential_ref: 'none',
    state: 'reauth_required',
    created_at: DAY_BEFORE,
    updated_at: DAY_BEFORE,
  })
  const url = (number: number) => `https://github.com/people/ledger/pull/${number}`

  const failing = { pending: null, failed: 'It didn’t go out.', posted: null, filed: null, applied: null } as const
  const review = (called: string, its: Task, number: number, state: 'pending' | 'failed' | 'posted') => {
    const said = {
      product: 'github',
      repository: 'people/ledger',
      number,
      url: url(number),
      title: 'Round up',
      author: 'someone',
      drafter: null,
      account: 'person',
      suggested: 'changes',
      summary: 'It loses a cent.',
      state,
      error: failing[state],
    }
    const comments = [{ id: 'c1', path: 'round.ts', line: 3, body: 'This rounds down.', severity: 'major', kept: true }]
    const verdict = state === 'posted' ? 'changes' : null
    put('review_drafts', {
      ...said,
      id: called,
      project_id: its.project,
      task_id: its.id,
      thread_id: its.thread,
      connection_id: connection,
      outside: 0,
      head_commit: 'a'.repeat(40),
      verdict,
      comments: JSON.stringify(comments),
      review_ref: state === 'posted' ? '7' : null,
      review_url: state === 'posted' ? url(number) : null,
      decided_at: state === 'posted' ? DAY_BEFORE : null,
      drafted_by_actor_id: person,
      created_at: DAY_BEFORE,
      updated_at: DAY_BEFORE,
    })
    const posted = state === 'posted' ? { url: url(number), at: DAY_BEFORE } : null
    item(its, its.thread, 'review_draft', called, {
      draftId: called,
      ...said,
      outside: false,
      fork: false,
      verdict,
      comments,
      review: posted,
      automation: null,
      revision: 1,
    })
  }
  review(WAITING.review.pending, page, 4, 'pending')
  review(WAITING.review.failed, cents, 5, 'failed')
  review(WAITING.review.posted, left, 6, 'posted')

  const issue = (called: string, its: Task, thread: string, state: 'pending' | 'failed' | 'filed') => {
    const filed = state === 'filed' ? { key: '#9', url: 'https://github.com/people/ledger/issues/9' } : null
    put('issue_drafts', {
      id: called,
      project_id: its.project,
      thread_id: thread,
      connection_id: connection,
      product: 'github',
      tracker_name: 'GitHub',
      container: 'people/ledger',
      container_name: 'people/ledger',
      title: 'A cent goes missing',
      body: 'In every third sum.',
      labels: '["bug"]',
      state,
      error: failing[state],
      issue_ref: filed === null ? null : '9',
      issue_key: filed?.key ?? null,
      issue_url: filed?.url ?? null,
      drafted_by_actor_id: person,
      created_at: DAY_BEFORE,
      updated_at: DAY_BEFORE,
    })
    item(its, thread, 'issue_draft', called, {
      draftId: called,
      product: 'github',
      tracker: 'GitHub',
      container: 'people/ledger',
      title: 'A cent goes missing',
      body: 'In every third sum.',
      labels: ['bug'],
      priority: null,
      state,
      error: failing[state],
      issue: filed,
      fields: [],
      direct: false,
      leftOff: [],
      waitingUntil: null,
      revision: 1,
    })
  }
  issue(WAITING.issue.pending, cents, cents.coordinator, 'pending')
  issue(WAITING.issue.failed, left, left.thread, 'failed')
  issue(WAITING.issue.filed, cents, cents.coordinator, 'filed')

  const changes = (called: string, its: Task, thread: string, state: 'pending' | 'failed' | 'applied', by: 'coordinator' | 'lead') => {
    const its9 = { product: 'github', tracker: 'GitHub', key: '#9', url: 'https://github.com/people/ledger/issues/9', title: 'A cent' }
    const applied = state === 'applied' ? true : null
    const entry = { ...its9, connectionId: connection, ref: '9', change: { title: 'A lost cent' }, assignees: 'many', applied, error: null }
    put('issue_changes', {
      id: called,
      project_id: its.project,
      thread_id: thread,
      changes: JSON.stringify([entry]),
      note: 'It is one cent.',
      state,
      error: failing[state],
      proposed_by: by,
      proposed_by_actor_id: person,
      created_at: DAY_BEFORE,
      updated_at: DAY_BEFORE,
    })
    item(its, thread, 'issue_changes', called, {
      changesId: called,
      note: 'It is one cent.',
      state,
      error: failing[state],
      direct: false,
      issues: [{ ...its9, from: null, became: null, changes: [{ field: 'title', to: 'A lost cent' }], applied, error: null }],
    })
  }
  changes(WAITING.changes.pending, dark, dark.coordinator, 'pending', 'coordinator')
  changes(WAITING.changes.failed, cents, cents.thread, 'failed', 'coordinator')
  changes(WAITING.changes.applied, cents, cents.coordinator, 'applied', 'coordinator')
  changes(WAITING.changes.over, left, left.thread, 'pending', 'lead')

  const reviewer = (model: string) => ({ agentId: 'claude-code', model, effort: null })
  put('task_model_keeps', { task_id: page.id, agent_id: 'claude-code', model: 'large', kept_at: DAY_BEFORE })
  item(
    page,
    page.thread,
    'model_move',
    null,
    {
      taskId: page.id,
      from: reviewer('large'),
      to: reviewer('small'),
      why: { percent: 91, plan: 'A plan', window: 'week', resetsAt: null },
      kept: true,
    },
    WAITING.moved,
  )

  // One open, for what its review after the merge does to be told still; one merged, for that to be settled.
  const pull = (its: Task, number: number, state: 'open' | 'merged') => {
    const merged = state === 'merged'
    put('external_links', {
      id: id('xlink', `${number}`),
      project_id: its.project,
      task_id: its.id,
      connection_id: null,
      product: 'github',
      kind: 'change',
      external_id: `${number}`,
      ref: `${number}`,
      key: `#${number}`,
      url: url(number),
      snapshot: JSON.stringify({ state, number, title: its.id, repository: ['People', 'Ledger'], url: url(number) }),
      state,
      created_at: DAY_BEFORE,
      updated_at: DAY_BEFORE,
    })
    if (merged)
      put('merge_reviews', {
        url: url(number),
        task_id: its.id,
        project_id: its.project,
        number,
        head: 'b'.repeat(40),
        state: 'clear',
        created_at: DAY_BEFORE,
        updated_at: DAY_BEFORE,
      })
  }
  pull(dark, 11, 'open')
  pull(left, 12, 'merged')
  db.exec('COMMIT')
  db.close()
}

/** That profile, made once more for itself, its cards as its record says them. */
export const waitingProfile = async (): Promise<string> => {
  const profile = await openedProfile()
  filled(profile)
  return lookedAtAgain(profile, 'waiting')
}
