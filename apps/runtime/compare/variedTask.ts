import type { DatabaseSync } from 'node:sqlite'

/*
 * A copy of a task in a store of varied tasks (varied.ts), and what changes it there: its rows, written as each way it is
 * varied by (ways.ts) says.
 */

export type Value = string | number | null
export type Row = Record<string, Value>

/** How long ago the copied tasks stood as they do: a day before the one they are of, past every wait of either runtime's. */
export const AGO = 86_400_000
const started = Date.now()

/** A minute of what came to a task after it was copied. */
export const at = (minute: number) => new Date(started - AGO + 3_600_000 + minute * 60_000).toISOString()

/** When a helper at work was last asked: one at it for hours on end is stopped by the TypeScript. */
export const asked = new Date(started).toISOString()

/** A copy of a task in a store, and what changes it there. */
export class Task {
  constructor(
    readonly store: DatabaseSync,
    readonly id: string,
    readonly thread: string,
    readonly number: number,
    /** The person, by their actor. */
    readonly person: string,
  ) {}

  private made = 0

  /** An id of its own, the same in both stores. */
  name(prefix: string) {
    this.made += 1
    return `${prefix}_${this.number.toString(16).padStart(4, 'e')}${this.made.toString(16).padStart(28, 'f')}`
  }

  run(sql: string, ...values: ReadonlyArray<Value>) {
    this.store.prepare(sql).run(...values)
  }

  row(sql: string, ...values: ReadonlyArray<Value>) {
    return this.store.prepare(sql).get(...values) as Row | undefined
  }

  put(table: string, row: Readonly<Row>) {
    const keys = Object.keys(row)
    this.run(`INSERT INTO ${table} (${keys.join(', ')}) VALUES (${keys.map(() => '?').join(', ')})`, ...Object.values(row))
  }

  /** A row's copy, with some of it another. */
  copy(table: string, id: string, other: Readonly<Row>) {
    const row = this.row(`SELECT * FROM ${table} WHERE id = ?`, id)
    if (row !== undefined) this.put(table, { ...row, ...other })
  }

  project() {
    return String(this.row('SELECT project_id FROM tasks WHERE id = ?', this.id)?.project_id)
  }

  /** Its latest run, with its execution and the attempt at its first step. */
  latest() {
    return this.row(
      `SELECT r.id, r.workflow_version_id, r.policy_id, e.id AS execution, r.created_at FROM runs r JOIN workflow_executions e ON e.run_id = r.id
       WHERE r.task_id = ? ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1`,
      this.id,
    ) as { id: string; workflow_version_id: string; policy_id: string; execution: string; created_at: string }
  }

  /** Changes the parameters of its accepted plan and of its latest run. */
  plan(sql: string, ...values: ReadonlyArray<Value>) {
    this.run(`UPDATE task_plans SET parameters = ${sql} WHERE task_id = ?`, ...values, this.id)
    this.run(`UPDATE runs SET parameters = ${sql} WHERE id = ?`, ...values, this.latest().id)
  }

  /** Changes what Althar last saw of its pull requests. */
  change(sql: string, ...values: ReadonlyArray<Value>) {
    this.run(`UPDATE external_links SET snapshot = ${sql} WHERE task_id = ? AND kind = 'change'`, ...values, this.id)
    this.run(`UPDATE external_links SET state = json_extract(snapshot, '$.state') WHERE task_id = ? AND kind = 'change'`, this.id)
  }

  /** As one that opened no pull request, or none Althar still knows. */
  forgetChange() {
    this.run('UPDATE repository_changes SET pull_request_url = NULL WHERE folder_id IN (SELECT id FROM folders WHERE task_id = ?)', this.id)
    const its = `(SELECT id FROM external_links WHERE task_id = ? AND kind = 'change')`
    this.run(`DELETE FROM pull_request_pictures WHERE link_id IN ${its}`, this.id)
    this.run(`DELETE FROM external_links WHERE id IN ${its}`, this.id)
  }

  item(kind: string, content: object, minute: number, more: Readonly<Row> = {}) {
    const top = this.row('SELECT max(sequence) AS top FROM thread_items WHERE thread_id = ?', this.thread)?.top
    this.put('thread_items', {
      id: this.name('item'),
      project_id: this.project(),
      thread_id: this.thread,
      sequence: Number(top ?? 0) + 1,
      kind,
      content: JSON.stringify(content),
      created_at: at(minute),
      ...more,
    })
  }

  /** What the person said, and where it stands. */
  words(body: string, state: string, minute: number) {
    const id = this.name('input')
    const top = this.row('SELECT max(sequence) AS top FROM user_inputs WHERE thread_id = ?', this.thread)?.top
    this.put('user_inputs', {
      id,
      project_id: this.project(),
      thread_id: this.thread,
      sequence: Number(top ?? 0) + 1,
      command_id: this.name('cmd'),
      disposition: 'after_current',
      body,
      author_actor_id: this.person,
      state,
      accepted_at: at(minute),
    })
    return id
  }

  fact(type: string, aggregate: string, id: string, payload: object, minute: number) {
    this.put('record_events', {
      id: this.name('evt'),
      project_id: this.project(),
      aggregate_type: aggregate,
      aggregate_id: id,
      aggregate_revision: 1,
      type,
      payload: JSON.stringify(payload),
      actor_id: this.person,
      occurred_at: at(minute),
    })
  }

  /** A run after those it has, its steps each on an attempt that stands so. */
  round(
    parameters: object,
    state: string,
    minute: number,
    steps: ReadonlyArray<readonly [key: string, node: string, attempt: string | null, hold?: string, output?: object]>,
  ) {
    const last = this.latest()
    const [run, execution, attempt] = [this.name('run'), this.name('wexe'), this.name('ratt')]
    const ended = state === 'running' || state === 'suspended' ? null : at(minute + 5)
    const project_id = this.project()
    const { workflow_version_id, policy_id } = last
    this.put('runs', {
      id: run,
      project_id,
      task_id: this.id,
      workflow_version_id,
      policy_id,
      parameters: JSON.stringify(parameters),
      state,
      created_at: at(minute),
      ended_at: ended,
    })
    const [before] = [this.row('SELECT * FROM run_attempts WHERE run_id = ?', last.id)]
    if (before === undefined) throw new Error('A run with no attempt')
    this.put('run_attempts', {
      ...before,
      id: attempt,
      run_id: run,
      state: ended === null ? 'active' : 'succeeded',
      started_at: at(minute),
      ended_at: ended,
    })
    this.put('workflow_executions', {
      id: execution,
      project_id,
      run_id: run,
      workflow_version_id,
      state: ended === null ? 'running' : 'succeeded',
      created_at: at(minute),
      ended_at: ended,
    })
    const graph = { steps: steps.filter(([, , on]) => on !== null).map(([key]) => ({ key })) }
    this.put('execution_graph_revisions', {
      project_id,
      execution_id: execution,
      revision: 1,
      graph: JSON.stringify(graph),
      cause: 'materialized',
      created_at: at(minute),
    })
    const session = this.row('SELECT id FROM provider_sessions WHERE thread_id = ? ORDER BY started_at LIMIT 1', this.thread)?.id ?? null
    steps.forEach(([node_key, node, on, hold, output], index) => {
      const id = this.name('node')
      this.put('nodes', {
        id,
        project_id,
        execution_id: execution,
        node_key,
        iteration: steps.slice(0, index).filter(([key]) => key === node_key).length,
        type: String(this.row('SELECT type FROM nodes LIMIT 1')?.type),
        added_in_revision: 1,
        state: node,
        created_at: at(minute),
      })
      if (on === null) return
      const over = ['succeeded', 'failed', 'cancelled'].includes(on)
      this.put('node_attempts', {
        id: this.name('natt'),
        project_id,
        node_id: id,
        attempt_number: 1,
        run_attempt_id: attempt,
        controller_generation: 1,
        provider_session_id: hold === undefined ? session : null,
        state: on,
        hold_reason: hold ?? null,
        output: output === undefined ? null : JSON.stringify(output),
        admitted_at: at(minute + index),
        started_at: hold === undefined ? at(minute + index) : null,
        ended_at: over ? at(minute + index + 1) : null,
      })
    })
    return { run, execution }
  }

  session(state: string, minute: number, more: Readonly<Row> = {}) {
    const id = this.name('sess')
    const like = this.row('SELECT * FROM provider_sessions WHERE thread_id = ? ORDER BY started_at LIMIT 1', this.thread)
    if (like === undefined) throw new Error('A thread with no session')
    this.put('provider_sessions', { ...like, id, state, started_at: at(minute), ended_at: null, external_session_id: id, ...more })
    return id
  }

  link(kind: string, product: string, number: number, snapshot: object, more: Readonly<Row> = {}) {
    const url = `https://${product}.test/${this.number}/${number}`
    const id = this.name('xlink')
    this.put('external_links', {
      id,
      project_id: this.project(),
      task_id: this.id,
      product,
      kind,
      external_id: `${product}-${number}`,
      ref: `ref-${number}`,
      key: `KEY-${number}`,
      url,
      snapshot: JSON.stringify(snapshot),
      created_at: at(number),
      updated_at: at(number),
      ...more,
    })
    return id
  }
}
