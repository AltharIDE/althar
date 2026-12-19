import { at, index, project, sameProject, scoped, table } from './0001_initial/columns'

/*
 * What an automation that runs as pull requests come in (docs/plans/automations.md, "Events") found open when it
 * started listening: nothing fires for what was already there. Its first whole listing after it was turned on keeps
 * each pull request it found, by its subject's key, and a row of its own with no subject saying the listing was
 * taken, for the `since` it was taken after; turned on again, it takes another in its place. A pull request it keeps
 * here is reviewed only once the person asks it to run now. Rows are made and taken away, never changed.
 *
 * An occurrence that reviews a pull request keeps the commit its listing gave as the pull request's head (`head`), so
 * an automation that reviews new pushes knows what its last review saw. Null for any other, and for those made before.
 */
export const statements: ReadonlyArray<string> = [
  table(
    'automation_open_before',
    [scoped('automation_id'), project(), "subject TEXT NOT NULL DEFAULT ''", at('since'), at('listed_at')],
    ['PRIMARY KEY (automation_id, subject)', sameProject('automation_id', 'automations')],
  ),
  index('automation_open_before_by_project', 'automation_open_before (project_id)'),
  'ALTER TABLE automation_occurrences ADD COLUMN head TEXT',
]
