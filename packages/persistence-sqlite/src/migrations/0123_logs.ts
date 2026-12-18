/*
 * A log per project (docs/plans/shape.md, 1.1). Each change on the feed takes its place in the one log it is on: its
 * project's, or the home's own, for what is of no project (the census, docs/research/what-spans-projects.md). A
 * change of a project itself, as it is made, renamed, inked, archived or brought back, is its project's, as every
 * other of the project's is: the home's log is read by whoever may see the home, and a copy there of a project's
 * changes would show it to someone who may not see the project. A client follows each log from its place there, so
 * one project's history can move, or start again, without the others'.
 *
 * `change_log` keeps its cursor, the runtime's one order of what it wrote; the places are kept beside it, in
 * `change_log_places`, a row for each change, by its cursor, and found in its log by its sequence there. A log is its
 * project's id, or '' for the home's own: a key that is never null, so the home's log is as unique as a project's,
 * where SQLite's UNIQUE would let null `project_id`s repeat. A fact in `record_events` needs no place of its own: a
 * client follows changes, and a fact is read with the change it was recorded with, by the change's cursor.
 *
 * A change's place is the one after its log's last, given in the statement that adds it, by the trigger here:
 * whatever adds a change, the ledger or a test's history, numbers it the same, and a change rolled back takes its
 * place with it, so a log has no gaps. The writer is the only one, so no two changes take the same place. A log's
 * last place is found by its key, with no table of heads to keep: one was no faster.
 *
 * The places name their changes by cursor without a foreign key: the trigger is their only writer, in the statement
 * that adds the change, and no change is ever removed, so none can point at nothing, and the check of what points at
 * nothing as the store opens would read every place for it, 70 ms a launch on a million changes. A column on
 * `change_log` would have been read into every row as it was added (0112), longer than this whole migration. On a
 * million changes over ten projects, one in seven of no project, this takes 1.6 s and 90 MB; on a million of no
 * project, as the responsiveness run's history, 0.9 s and 26 MB. A change costs a row and its index more: a commit of
 * one change takes 33 µs at the median where it took 22, by SQLite alone.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE change_log_places (
    -- The change, by its cursor in change_log.
    cursor INTEGER PRIMARY KEY,
    -- The log: a project's id, or '' for the home's own.
    log TEXT NOT NULL CHECK (log = '' OR (substr(log, 1, 5) = 'proj_' AND length(log) = 37 AND substr(log, 6) NOT GLOB '*[^0-9a-f]*')),
    -- Its place there: 1 for the log's first change, and one more for each after it.
    sequence INTEGER NOT NULL CHECK (sequence >= 1)
  ) STRICT`,
  // Every change there is, in the order of its cursor: a project's on its log, and what is of none on the home's.
  `INSERT INTO change_log_places (cursor, log, sequence)
    SELECT cursor, coalesce(project_id, ''), row_number() OVER (PARTITION BY project_id ORDER BY cursor) FROM change_log ORDER BY cursor`,
  // A log in order, and its last place, by its key.
  'CREATE UNIQUE INDEX change_log_places_in_log ON change_log_places (log, sequence)',
  `CREATE TRIGGER change_log_place AFTER INSERT ON change_log BEGIN
    INSERT INTO change_log_places (cursor, log, sequence)
      SELECT NEW.cursor, coalesce(NEW.project_id, ''), coalesce(max(sequence), 0) + 1 FROM change_log_places WHERE log = coalesce(NEW.project_id, '');
  END`,
]
