/*
 * More of what reads find rows by, kept rather than worked out or read out of JSON (docs/plans/refactor.md, 2.4).
 *
 * The task and thread each change in the feed is of: what the card watcher and the feed's readers worked out by SQL for
 * every change, the ledger writes as it adds one (`changeOf.ts`).
 *
 * The feed is never trimmed, so nothing here reads its history: working it out for every change a store ever had
 * would make the window wait for it at launch, and so would a column added to `change_log`, which SQLite checks every
 * row of a STRICT table with checks against as it adds one (2.2 s for each column on a feed of two million changes).
 * They are kept beside it instead, in `change_log_of`, a row a change, by its cursor; a change with no row yet is
 * worked out as it is read, as every change was. Where the feed stood is kept in `change_log_history`: the changes
 * before `unfilled_before` have none, and the runtime fills them in the background, a batch at a time from the newest
 * down, moving `unfilled_before` down with each, and takes the row away once none is left. A store with no changes
 * has none.
 *
 * A change's row is found by its cursor, its key; no read finds changes by their task or thread, so neither has an
 * index.
 *
 * An external link's state, a pull request's or a review's as its host last said it (`open`, `merged`, `closed`), read
 * by some thirty queries out of its snapshot, is its own column, written beside the snapshot by the one module that
 * writes either (the runtime's `linkSnapshots.ts`), and filled here from the JSON, reading only the links that have one.
 * The JSON keeps it too, for a release, as 0110's keys: what still reads it there reads it as before. The finder's
 * mark of a link that changed is set aside while it is filled, as nothing it shows of a link changes (0.5 s to add the
 * column, 0.5 s to fill it and 0.1 s for its index on a store of 200,000 links, three in four of them pull requests).
 *
 * A step result's step (`implement`, `review`, `publish`, `settle`), which some fifteen queries find a step's report by,
 * is the item's own column too, filled from its JSON for the step results that have one and written beside it from
 * here on by `addItem` and `updateItem` (the runtime's `itemContent.ts`, `stepOf`), the JSON keeping it for a release.
 * The finder's mark of a changed item is set aside while it is filled, as for links; a step's reports are found by
 * their thread and step through their own index. On a store of 400,000 items, one in twenty a report, it takes 1.6 s:
 * 1.2 s of it SQLite checking every item as the column is added, 0.2 s filling it and 0.2 s for its index.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE change_log_of (
    cursor INTEGER PRIMARY KEY REFERENCES change_log (cursor),
    -- The task it may move the card of, and the thread a window reads again for it: none where it is of none.
    task_id TEXT,
    thread_id TEXT
  ) STRICT`,
  `CREATE TABLE change_log_history (
    -- Changes before this one have no row of what they are of yet.
    unfilled_before INTEGER NOT NULL
  ) STRICT`,
  'INSERT INTO change_log_history (unfilled_before) SELECT latest + 1 FROM (SELECT max(cursor) AS latest FROM change_log) WHERE latest IS NOT NULL',
  'ALTER TABLE external_links ADD COLUMN state TEXT',
  'DROP TRIGGER finder_link_update',
  `UPDATE external_links SET state = json_extract(snapshot, '$.state') WHERE json_type(snapshot, '$.state') = 'text'`,
  // As 0097 made it, word for word.
  `CREATE TRIGGER finder_link_update AFTER UPDATE ON external_links BEGIN
        INSERT INTO finder_dirty(source, source_id) VALUES ('link', new.id) ON CONFLICT(source, source_id) DO NOTHING;
      END`,
  'CREATE INDEX external_links_by_state ON external_links (state) WHERE state IS NOT NULL',
  'ALTER TABLE thread_items ADD COLUMN step TEXT',
  'DROP TRIGGER finder_said_update',
  `UPDATE thread_items SET step = json_extract(content, '$.step') WHERE kind = 'step_result' AND json_type(content, '$.step') = 'text'`,
  // As 0097 made it, word for word.
  `CREATE TRIGGER finder_said_update AFTER UPDATE ON thread_items WHEN new.kind IN ('user_message', 'agent_message', 'step_result', 'arrival') OR old.kind IN ('user_message', 'agent_message', 'step_result', 'arrival') BEGIN
        INSERT INTO finder_dirty(source, source_id) VALUES ('said', new.id) ON CONFLICT(source, source_id) DO NOTHING;
      END`,
  "CREATE INDEX thread_items_steps ON thread_items (thread_id, step) WHERE kind = 'step_result'",
]
