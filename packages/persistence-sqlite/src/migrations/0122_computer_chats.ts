import { at, index, table } from './0001_initial/columns'

/*
 * A project is a repository the person works on, or, on a home that is the person's own computer, the place their chats
 * with no project live in: a repository Althar makes in the profile, with its rules and none of a project's board. Each
 * device keeps one such place, its own, and it never goes on a log another device reads.
 *
 * The place has a coordinator's thread, as every project has, but no conversation of its own the person finds in search.
 *
 * A pin is one person's mark on a task, so it is theirs alone and never the task's: who pinned which task, in which
 * project, and when, latest first. It goes with its task.
 */
export const statements: ReadonlyArray<string> = [
  `ALTER TABLE projects ADD COLUMN kind TEXT NOT NULL DEFAULT 'repository' CHECK (kind IN ('repository', 'computer'))`,
  `ALTER TABLE projects ADD COLUMN device_id TEXT REFERENCES devices (id) CHECK ((device_id IS NOT NULL) = (kind = 'computer'))`,
  index('projects_computer', 'projects (device_id)', { unique: true, where: "kind = 'computer'" }),
  'DROP VIEW finder_conversation_source',
  `CREATE VIEW finder_conversation_source AS SELECT t.id AS source_id, t.project_id, t.id AS thread_id, NULL AS task_id, NULL AS item_id,
      p.name || '’s conversation' AS title, '' AS body, '' AS ref, NULL AS url, t.created_at AS changed_at, '' AS state
    FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.kind = 'coordinator' AND p.kind = 'repository'`,
  table(
    'pins',
    [
      'actor_id TEXT NOT NULL REFERENCES actors (id)',
      'task_id TEXT NOT NULL',
      'project_id TEXT NOT NULL REFERENCES projects (id)',
      at('pinned_at'),
    ],
    ['PRIMARY KEY (actor_id, task_id)', 'FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id) ON DELETE CASCADE'],
  ),
  index('pins_latest', 'pins (actor_id, project_id, pinned_at)'),
]
