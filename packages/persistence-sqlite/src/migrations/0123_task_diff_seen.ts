import { at, table } from './0001_initial/columns'

/*
 * When the person last opened a task's diff, and the turn of its lead that had ended by then (decisions: desktop-app
 * § A diff since you looked): its end is what Since you looked is measured from, the files Althar kept of the task's
 * worktrees as that turn ended. One row a task, written as the person opens it again; null where no turn had ended.
 * The look before it is kept beside it (`before_`), as the diff open now is measured from it. It goes with its task.
 */
export const statements: ReadonlyArray<string> = [
  table(
    'task_diff_seen',
    [
      'task_id TEXT PRIMARY KEY NOT NULL',
      'project_id TEXT NOT NULL REFERENCES projects (id)',
      at('seen_at'),
      'turn_id TEXT',
      'before_at TEXT',
      'before_turn_id TEXT',
    ],
    ['FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id) ON DELETE CASCADE'],
  ),
]
