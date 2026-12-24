import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { seedHistory } from './longHistory'

/** Tasks long finished, and changes the feed has carried, as a week of work leaves. */
export const SETTLED = 150
const CHANGES = 200_000

/**
 * Makes the workspace of the app closed on `home` a week old: a long past in its first conversation, tasks long finished,
 * copies of the first it has, and as many changes on its feed as a week records. Written straight into the store, as making
 * each as the person does would take the week.
 */
export const aWeekLater = (home: string) => {
  seedHistory(home)
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  try {
    const columns = (table: string) =>
      store
        .prepare('SELECT name FROM pragma_table_info(?)')
        .all(table)
        .map((row) => String(row.name))
    const from = String(store.prepare("SELECT id FROM tasks WHERE state = 'open' ORDER BY created_at LIMIT 1").get()?.id)
    const numbered = 'WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?)'
    const copy = (table: string, where: string, own: Readonly<Record<string, string>>) => {
      const names = columns(table)
      store
        .prepare(
          `${numbered} INSERT INTO ${table} (${names.join(', ')})
           SELECT ${names.map((name) => own[name] ?? `o.${name}`).join(', ')} FROM n, (SELECT * FROM ${table} WHERE ${where}) o`,
        )
        .run(SETTLED, from)
    }
    copy('tasks', 'id = ?', {
      id: "'task_' || printf('%032x', n.i)",
      slug: "'old-task-' || n.i",
      title: "'Old task ' || n.i",
      state: "'done'",
      settled_at: "strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || n.i || ' hours')",
      parent_task_id: 'NULL',
    })
    copy('threads', "task_id = ? AND kind = 'task'", { id: "'thr_' || printf('%032x', n.i)", task_id: "'task_' || printf('%032x', n.i)" })
    store
      .prepare(
        `${numbered} INSERT INTO change_log (project_id, aggregate_type, aggregate_id, aggregate_revision, changed_at)
         SELECT NULL, 'thread_item', 'item_' || printf('%032x', i), 1, '2026-10-01T09:00:00.000Z' FROM n`,
      )
      .run(CHANGES)
  } finally {
    store.close()
  }
}
