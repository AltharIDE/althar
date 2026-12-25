import type { AggregateType } from '@althar/domain'

/*
 * The task and the thread a change in the feed is of (docs/plans/refactor.md, 2.4), for every kind of record the feed
 * names: what a change to it may move on that task's card, and which thread a window reads again for it. Each kind
 * says it here, by SQL on the change `c` (a row of change_log), or that it is of none: a kind added to the feed doesn't
 * type-check until it says, so no change to what a card or a thread shows can go unread.
 *
 * The ledger keeps both as it adds a change (`change_log_of`, 0112), worked out from the rows it names as they stand
 * then. The feed's history from before that is kept in the background, newest first (`Ledger.fillHistory`). A change
 * with nothing kept of it yet, of that history, or one a reader meets between the ledger's two writes, is worked out
 * as it is read, as every change was.
 */

/** The task a run's step's try is of. */
const OF_ATTEMPT = (id: string) => `(SELECT r.task_id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
  JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id WHERE a.id = ${id})`

/** The task a thread is of: a task's own, or one of its steps' (a review's); none for a coordinator's. */
const OF_THREAD = (id: string) => `(SELECT task_id FROM threads WHERE id = ${id})`

export const TASK_OF: Readonly<Record<AggregateType, string | null>> = {
  task: 'c.aggregate_id',
  task_plan: '(SELECT task_id FROM task_plans WHERE id = c.aggregate_id)',
  run: '(SELECT task_id FROM runs WHERE id = c.aggregate_id)',
  run_attempt: '(SELECT r.task_id FROM run_attempts a JOIN runs r ON r.id = a.run_id WHERE a.id = c.aggregate_id)',
  workflow_execution: '(SELECT r.task_id FROM workflow_executions e JOIN runs r ON r.id = e.run_id WHERE e.id = c.aggregate_id)',
  node: `(SELECT r.task_id FROM nodes n JOIN workflow_executions e ON e.id = n.execution_id
    JOIN runs r ON r.id = e.run_id WHERE n.id = c.aggregate_id)`,
  node_attempt: OF_ATTEMPT('c.aggregate_id'),
  folder: '(SELECT task_id FROM folders WHERE id = c.aggregate_id)',
  thread: OF_THREAD('c.aggregate_id'),
  // An item of a task's thread; or a task's card in its coordinator's thread, which `touchCard` moves on as the card is
  // to be read again (its moment between agents over, its task renamed).
  thread_item: `(SELECT coalesce(h.task_id, CASE WHEN i.kind = 'task' THEN i.subject_id END)
    FROM thread_items i JOIN threads h ON h.id = i.thread_id WHERE i.id = c.aggregate_id)`,
  user_input: OF_THREAD('(SELECT thread_id FROM user_inputs WHERE id = c.aggregate_id)'),
  turn_delivery: OF_THREAD('(SELECT thread_id FROM turn_deliveries WHERE id = c.aggregate_id)'),
  provider_session: OF_THREAD('(SELECT thread_id FROM provider_sessions WHERE id = c.aggregate_id)'),
  permission_request: OF_THREAD(`(SELECT s.thread_id FROM permission_requests r
    JOIN provider_sessions s ON s.id = r.provider_session_id WHERE r.id = c.aggregate_id)`),
  attention_request: '(SELECT task_id FROM attention_requests WHERE id = c.aggregate_id)',
  // A call answered: by its permission's session, or its attention request.
  decision: `coalesce(
    (SELECT h.task_id FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
      JOIN provider_sessions s ON s.id = r.provider_session_id JOIN threads h ON h.id = s.thread_id WHERE d.id = c.aggregate_id),
    (SELECT a.task_id FROM decisions d JOIN attention_requests a ON a.id = d.attention_request_id WHERE d.id = c.aggregate_id))`,
  finding: OF_ATTEMPT('(SELECT review_attempt_id FROM findings WHERE id = c.aggregate_id)'),
  change_set: '(SELECT task_id FROM change_sets WHERE id = c.aggregate_id)',
  external_link: '(SELECT task_id FROM external_links WHERE id = c.aggregate_id)',
  issue_draft: OF_THREAD('(SELECT thread_id FROM issue_drafts WHERE id = c.aggregate_id)'),
  issue_change: OF_THREAD('(SELECT thread_id FROM issue_changes WHERE id = c.aggregate_id)'),
  review_draft: '(SELECT task_id FROM review_drafts WHERE id = c.aggregate_id)',
  conflict_resolution: '(SELECT task_id FROM conflict_resolutions WHERE id = c.aggregate_id)',
  errand: OF_THREAD('(SELECT thread_id FROM errands WHERE id = c.aggregate_id)'),
  automation_occurrence: '(SELECT task_id FROM automation_occurrences WHERE id = c.aggregate_id)',
  // What isn't any one task's: a project, its notes, rules, automations and canvases, this device's agents, accounts,
  // connections, skills, settings, model preferences, presets and paired devices, a pull request followed for the
  // coordinator, a command's receipt. The card a
  // change came out as is the news itself, never a change to work it out again from.
  project: null,
  project_note: null,
  // What the person decided of a repository's agent settings: the project's, no task's (DEV-280).
  repository_trust: null,
  policy: null,
  automation: null,
  canvas: null,
  followed_pull: null,
  mutation_receipt: null,
  agent_installation: null,
  account_status: null,
  agent_account: null,
  connection: null,
  skill: null,
  setting: null,
  model_preference: null,
  preset: null,
  client_device: null,
  card: null,
}

/** A task's own thread, by the task's id. */
const TASK_THREAD = (taskId: string) => `(SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task')`

/** A record's task's own thread, by the task its row names. */
const THREAD_OF_TASK = (table: string) => `(SELECT t.id FROM ${table} x
  JOIN threads t ON t.task_id = x.task_id AND t.kind = 'task' WHERE x.id = c.aggregate_id)`

export const THREAD_OF: Readonly<Record<AggregateType, string | null>> = {
  thread: 'c.aggregate_id',
  thread_item: '(SELECT thread_id FROM thread_items WHERE id = c.aggregate_id)',
  turn_delivery: '(SELECT thread_id FROM turn_deliveries WHERE id = c.aggregate_id)',
  provider_session: '(SELECT thread_id FROM provider_sessions WHERE id = c.aggregate_id)',
  user_input: '(SELECT thread_id FROM user_inputs WHERE id = c.aggregate_id)',
  permission_request: `(SELECT s.thread_id FROM permission_requests r
    JOIN provider_sessions s ON s.id = r.provider_session_id WHERE r.id = c.aggregate_id)`,
  attention_request: THREAD_OF_TASK('attention_requests'),
  folder: THREAD_OF_TASK('folders'),
  task: TASK_THREAD('c.aggregate_id'),
  // A task's card came out different: its thread's head says where it stands, as the card does.
  card: TASK_THREAD('c.aggregate_id'),
  external_link: THREAD_OF_TASK('external_links'),
  issue_draft: '(SELECT thread_id FROM issue_drafts WHERE id = c.aggregate_id)',
  issue_change: '(SELECT thread_id FROM issue_changes WHERE id = c.aggregate_id)',
  review_draft: '(SELECT thread_id FROM review_drafts WHERE id = c.aggregate_id)',
  // A run and a try at one of its steps belong to their task's thread, whose graph they change.
  run: THREAD_OF_TASK('runs'),
  node_attempt: `(SELECT t.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
    JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
    JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task' WHERE a.id = c.aggregate_id)`,
  // What a window reads no thread again for: the rest of a run, a plan, a call answered, a finding, what a task's
  // change, conflicts, errands and automations are, and what isn't any one task's.
  task_plan: null,
  run_attempt: null,
  workflow_execution: null,
  node: null,
  decision: null,
  finding: null,
  change_set: null,
  conflict_resolution: null,
  errand: null,
  automation_occurrence: null,
  project: null,
  project_note: null,
  repository_trust: null,
  policy: null,
  automation: null,
  canvas: null,
  followed_pull: null,
  mutation_receipt: null,
  agent_installation: null,
  account_status: null,
  agent_account: null,
  connection: null,
  skill: null,
  setting: null,
  model_preference: null,
  preset: null,
  client_device: null,
}

/** SQL for one of the two, by the kind of the change `c`, or NULL. */
const byKind = (of: Readonly<Record<AggregateType, string | null>>) => `CASE c.aggregate_type
  ${Object.entries(of)
    .flatMap(([type, sql]) => (sql === null ? [] : [`WHEN '${type}' THEN ${sql}`]))
    .join('\n  ')}
END`

/**
 * The task a change `c` is of, worked out from the rows it names. A change of no project is of no task: its task isn't
 * looked for, as a store's history is mostly such.
 */
const workedOutTask = `CASE WHEN c.project_id IS NULL THEN NULL ELSE ${byKind(TASK_OF)} END`

/** The thread a change `c` is of, worked out from the rows it names. */
const workedOutThread = byKind(THREAD_OF)

/** SQL for one of what a change `c` of change_log is of, or NULL: as it was kept, or worked out where nothing is yet. */
const kept = (column: 'task_id' | 'thread_id', workedOut: string) =>
  `CASE WHEN EXISTS (SELECT 1 FROM change_log_of o WHERE o.cursor = c.cursor)
    THEN (SELECT o.${column} FROM change_log_of o WHERE o.cursor = c.cursor) ELSE ${workedOut} END`

/** SQL for the task a change `c` of change_log is of, or NULL. */
export const taskOfChange = kept('task_id', workedOutTask)

/** SQL for the thread a change `c` of change_log is of, or NULL. */
export const threadOfChange = kept('thread_id', workedOutThread)

/** SQL that keeps what the changes `c` of change_log the condition `where` finds are of, worked out now. */
export const keepWhatChangesAreOf = (where: string) => `INSERT INTO change_log_of (cursor, task_id, thread_id)
  SELECT c.cursor, ${workedOutTask}, ${workedOutThread} FROM change_log c WHERE ${where}`
