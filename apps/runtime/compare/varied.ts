import { execFileSync } from 'node:child_process'
import { existsSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import type { Busy } from './seeds'
import { AGO, at, type Row, Task, type Value } from './variedTask'
import { AS_IT_BEGAN, WAYS, ways } from './ways'

/*
 * Tasks standing in every way a thread's head says something of: copies of one a lead brought to a pull request, whole, each
 * then changed by one of the ways below and by a few more drawn by chance, so ways meet that seldom do. They are written
 * straight into the store, both runtimes' alike once each has opened: what is under way there would else be put right as a
 * runtime starts.
 */

/** Numbers drawn from a seed (mulberry32): the same run after run. */
const rolls = (seed: number) => {
  let at = seed
  return (below: number) => {
    at = (at + 0x6d2b79f5) | 0
    let drawn = Math.imul(at ^ (at >>> 15), 1 | at)
    drawn = (drawn + Math.imul(drawn ^ (drawn >>> 7), 61 | drawn)) ^ drawn
    return ((drawn ^ (drawn >>> 14)) >>> 0) % below
  }
}

/** The rows a task is made of, each table by the column that says whose they are and where the ids there are. */
const PARTS = [
  ['tasks', 'id', 'the task'],
  ['threads', 'task_id', 'the task'],
  ['task_plans', 'task_id', 'the task'],
  ['runs', 'task_id', 'the task'],
  ['run_attempts', 'run_id', 'runs'],
  ['workflow_executions', 'run_id', 'runs'],
  ['execution_graph_revisions', 'execution_id', 'workflow_executions'],
  ['nodes', 'execution_id', 'workflow_executions'],
  ['provider_sessions', 'thread_id', 'threads'],
  ['node_attempts', 'node_id', 'nodes'],
  ['turn_deliveries', 'thread_id', 'threads'],
  ['user_inputs', 'thread_id', 'threads'],
  ['turn_delivery_inputs', 'delivery_id', 'turn_deliveries'],
  ['task_request_inputs', 'task_id', 'the task'],
  ['thread_items', 'thread_id', 'threads'],
  ['external_links', 'task_id', 'the task'],
  ['folders', 'task_id', 'the task'],
  ['change_sets', 'task_id', 'the task'],
  ['repository_changes', 'folder_id', 'folders'],
] as const

const TIME = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z/g
const earlier = (said: string) => said.replaceAll(TIME, (time) => new Date(Date.parse(time) - AGO).toISOString())

export interface Varied {
  readonly taskId: string
  readonly threadId: string
  /** What was done to it, by name: said where the two part. */
  readonly ways: ReadonlyArray<string>
}

/** Copies a task whole, each id in it another, its worktree a copy of its own; and gives it with that. */
const copied = (store: DatabaseSync, of: string, number: number) => {
  const rows = new Map<string, ReadonlyArray<Row>>([['the task', [{ id: of }]]])
  for (const [table, by, from] of PARTS) {
    const ids = (rows.get(from) ?? []).map((row) => row.id ?? '')
    const all = store
      .prepare(`SELECT * FROM ${table} WHERE ${by} IN (SELECT value FROM json_each(?)) ORDER BY rowid`)
      .all(JSON.stringify(ids)) as Array<Row>
    rows.set(table, all)
  }
  rows.delete('the task')
  const names = new Map<string, string>()
  for (const all of rows.values())
    for (const { id } of all) if (typeof id === 'string') names.set(id, copyOf(id.slice(0, id.indexOf('_')), number, names.size))
  const known = new RegExp([...names.keys()].join('|'), 'g')
  const other = (value: Value) => (typeof value === 'string' ? earlier(value.replaceAll(known, (id) => names.get(id) ?? id)) : value)
  for (const [table, all] of rows)
    for (const row of all) {
      const its = Object.fromEntries(Object.entries(row).map(([key, value]) => [key, other(value)]))
      if (table === 'tasks') its.slug = `${String(its.slug)}-${number}`
      if (table === 'folders') its.path = worktree(String(its.path), number)
      if (table === 'user_inputs') its.command_id = `${String(its.command_id).slice(0, -4)}${number.toString(16).padStart(4, '0')}`
      const keys = Object.keys(its)
      store
        .prepare(`INSERT INTO ${table} (${keys.map((key) => `"${key}"`).join(', ')}) VALUES (${keys.map(() => '?').join(', ')})`)
        .run(...(Object.values(its) as Array<Value>))
    }
  // What the record says of each, as far as a thread reads it.
  let facts = 0
  const said = store.prepare('SELECT * FROM record_events WHERE aggregate_id = ? ORDER BY sequence')
  for (const [was, now] of names)
    for (const { sequence: _, command_id: _by, ...row } of said.all(was) as Array<Row>) {
      facts += 1
      const its = {
        ...row,
        id: copyOf('evt', number, facts),
        aggregate_id: now,
        payload: other(row.payload ?? null),
        occurred_at: other(row.occurred_at ?? null),
      }
      const keys = Object.keys(its)
      store
        .prepare(`INSERT INTO record_events (${keys.join(', ')}) VALUES (${keys.map(() => '?').join(', ')})`)
        .run(...(Object.values(its) as Array<Value>))
    }
  const [thread] = (rows.get('threads') ?? []).filter((row) => row.kind === 'task')
  return { taskId: names.get(of) ?? '', threadId: names.get(String(thread?.id)) ?? '' }
}

/** An id of a copy, its own by which copy it is in and which there. */
const copyOf = (prefix: string, number: number, which: number) =>
  `${prefix}_c${number.toString(16).padStart(3, '0')}${which.toString(16).padStart(28, '0')}`

const worktree = (path: string, number: number) => `${path}-${number}`

const git = (cwd: string, ...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd, stdio: ['ignore', 'pipe', 'ignore'] })

/**
 * Varies a store at work: gives the tasks there will be, and what writes them into a store, the same into each it is
 * given. Their worktrees are made now, some with work of their own not in any pull request, committed or not.
 */
export const vary = ({ database, tasks }: Busy, seed = 1) => {
  const of = tasks[1]?.taskId ?? ''
  const before = new DatabaseSync(database)
  // The person's own number of agents at once: else each runtime says its machine's, which the TypeScript's here is told.
  before.prepare(`INSERT OR REPLACE INTO settings (key, value, updated_at) VALUES ('agents_at_once', '3', ?)`).run(at(0))
  const paths = (before.prepare('SELECT path FROM folders WHERE task_id = ?').all(of) as Array<{ path: string }>).map(({ path }) => path)
  const base = String((before.prepare('SELECT base_commit FROM folders WHERE task_id = ?').get(of) as Row).base_commit)
  before.close()
  const roll = rolls(seed)
  // The first of each way stands alone; the second meets others.
  const plans = [...ways, ...ways].map((way, number) => ({
    number,
    chosen:
      number < ways.length ? [way] : [...new Set([way, ...Array.from({ length: 1 + roll(3) }, () => ways[roll(ways.length)] ?? way)])],
  }))
  for (const { number, chosen } of plans)
    for (const path of paths) {
      const its = worktree(path, number)
      if (existsSync(its)) rmSync(its, { recursive: true })
      git(path, 'worktree', 'add', '-q', '--detach', its, 'HEAD')
      if (chosen.some((way) => AS_IT_BEGAN.includes(way))) {
        git(its, 'reset', '-q', '--hard', base)
        continue
      }
      if (number % 3 === 1) {
        writeFileSync(join(its, 'more.ts'), `export const more = ${number}\n`)
        git(its, 'add', '-A')
        git(its, '-c', 'user.name=A', '-c', 'user.email=a@example.com', 'commit', '-qm', 'More')
      }
      if (number % 4 === 2) writeFileSync(join(its, 'loose.ts'), 'export {}\n')
    }
  return (into: string): ReadonlyArray<Varied> => {
    const store = new DatabaseSync(into)
    store.exec('PRAGMA busy_timeout = 10000; BEGIN IMMEDIATE; PRAGMA defer_foreign_keys = ON')
    const person = String((store.prepare(`SELECT id FROM actors WHERE kind = 'person'`).get() as Row).id)
    const made = plans.map(({ number, chosen }) => {
      const { taskId, threadId } = copied(store, of, number)
      const task = new Task(store, taskId, threadId, number, person)
      const done = chosen.filter((one) => {
        store.exec('SAVEPOINT way')
        try {
          WAYS[one]?.(task)
          return true
        } catch (error) {
          // Two ways that can't both be so: the store refuses the second.
          if (number < ways.length || !String(error).includes('constraint')) throw error
          store.exec('ROLLBACK TO way')
          return false
        } finally {
          store.exec('RELEASE way')
        }
      })
      return { taskId, threadId, ways: done }
    })
    const astray = store.prepare('SELECT "table", parent, count(*) AS rows FROM pragma_foreign_key_check GROUP BY 1, 2').all()
    if (astray.length > 0) throw new Error(`Rows that point at none: ${JSON.stringify(astray)}`)
    store.exec('COMMIT')
    store.close()
    return made
  }
}
