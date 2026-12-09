/*
 * A log per project (docs/plans/shape.md, 1.1). Each change on the feed takes its place in the log it is on: its
 * project's, or the home's own, for what is of no project (the census, docs/research/what-spans-projects.md). A
 * change of a project itself, as it is made, renamed, inked, removed or brought back, is on both, as a client learns
 * that a project is there from the home's log before it follows the project's. A client follows each log from its
 * place there, so one project's history can move, or start again, without the others'.
 *
 * `change_log` keeps its cursor, the runtime's one order of what it wrote; the places are kept beside it, in
 * `change_log_places`, a row for each log a change is on, by the change's cursor, and found in its log by its
 * sequence there. A log is its project's id, or '' for the home's own: a key that is never null, so the home's log is
 * as unique as a project's, where SQLite's UNIQUE would let null `project_id`s repeat. A fact in `record_events` is
 * on the log of the change it makes, its project's, or the home's where it has none, and its place is that change's.
 *
 * A change's place is the one after its log's last, given in the statement that adds it, by the trigger here:
 * whatever adds a change, the ledger or a test's history, numbers it the same, and a change rolled back takes its
 * place with it, so a log has no gaps. The writer is the only one, so no two changes take the same place. A log's
 * last place is found by its key, with no table of heads to keep: one was no faster.
 *
 * Kept by the cursor, the places are in the order of the changes they point at, so the check of what points at
 * nothing, as the store opens, reads them in one pass: kept by the log, it took half a second more on each launch of a
 * store of a million changes. A column on `change_log` would have been read into every row as it was added (0112),
 * twice as long again. On a million changes over ten projects, one in seven of no project, this takes 2.1 s and 95 MB;
 * on a million of no project, as the responsiveness run's history, 1.2 s. A change costs a row and its index more,
 * about 15 µs on a commit of one change, by SQLite alone.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE change_log_places (
    cursor INTEGER NOT NULL REFERENCES change_log (cursor),
    -- The log: a project's id, or '' for the home's own.
    log TEXT NOT NULL CHECK (log = '' OR (substr(log, 1, 5) = 'proj_' AND length(log) = 37 AND substr(log, 6) NOT GLOB '*[^0-9a-f]*')),
    -- Its place there: 1 for the log's first change, and one more for each after it.
    sequence INTEGER NOT NULL CHECK (sequence >= 1),
    PRIMARY KEY (cursor, log)
  ) WITHOUT ROWID, STRICT`,
  // Every change there is, in the order of its cursor: a project's on its log, and on the home's what is of none, or of a project itself.
  `INSERT INTO change_log_places (cursor, log, sequence)
    SELECT cursor, log, sequence FROM (
      SELECT cursor, project_id AS log, row_number() OVER (PARTITION BY project_id ORDER BY cursor) AS sequence FROM change_log WHERE project_id IS NOT NULL
      UNION ALL
      SELECT cursor, '', row_number() OVER (ORDER BY cursor) FROM change_log WHERE project_id IS NULL OR aggregate_type = 'project')
    ORDER BY cursor, log`,
  // A log in order, and its last place, by its key.
  'CREATE UNIQUE INDEX change_log_places_in_log ON change_log_places (log, sequence)',
  `CREATE TRIGGER change_log_place AFTER INSERT ON change_log BEGIN
    INSERT INTO change_log_places (log, sequence, cursor)
      SELECT coalesce(NEW.project_id, ''), coalesce(max(sequence), 0) + 1, NEW.cursor FROM change_log_places WHERE log = coalesce(NEW.project_id, '');
    INSERT INTO change_log_places (log, sequence, cursor)
      SELECT '', (SELECT coalesce(max(sequence), 0) + 1 FROM change_log_places WHERE log = ''), NEW.cursor
      WHERE NEW.project_id IS NOT NULL AND NEW.aggregate_type = 'project';
  END`,
]
