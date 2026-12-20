import { at, index, project, sameProject, scoped, table } from './0001_initial/columns'

/*
 * What an automation that runs as something happens (docs/plans/automations.md, "Events") has seen: nothing fires
 * for what was already so when it was turned on, nor twice for the same thing. Its first whole look after it was
 * turned on keeps each thing it found, by its subject's key (a pull request, at its head where the event is of one; a
 * branch's head; an issue; a comment), and a row of its own with no subject saying the look was taken, for the `since`
 * it was taken after; turned on again, it takes another in its place. Each it runs on after is kept too, and one that
 * no longer holds, where a look read everything, is let go, so it runs again once it holds again. Rows are made and
 * taken away, never changed.
 *
 * An occurrence that reviews a pull request keeps the commit its listing gave as the pull request's head (`head`), so
 * an automation that reviews new pushes knows what its last review saw. Null for any other, and for those made before.
 */
export const statements: ReadonlyArray<string> = [
  table(
    'automation_seen',
    [scoped('automation_id'), project(), "subject TEXT NOT NULL DEFAULT ''", at('since'), at('listed_at')],
    ['PRIMARY KEY (automation_id, subject)', sameProject('automation_id', 'automations')],
  ),
  index('automation_seen_by_project', 'automation_seen (project_id)'),
  'ALTER TABLE automation_occurrences ADD COLUMN head TEXT',
]
