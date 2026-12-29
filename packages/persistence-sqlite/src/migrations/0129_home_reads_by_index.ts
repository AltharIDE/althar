/*
 * What the window reads as Home opens, found by an index: on the person's store of 3 GB, three of its reads went
 * through a table that grows with every agent's turn, row by row, on the runtime's one thread, and Home took two minutes
 * to show (the runtime's tests/api/homeScans.test.ts holds every read Home makes to an index).
 *
 * What the boundary stopped (the runtime's policy/permissions/tally.ts): a tool call git's guard or the sandbox refused
 * says so on its item's content (`stopped`), which the project's rules count by kind over the last days. Found by reading
 * every tool call's content, that took 20 seconds a project on a store of 3 GB, on the runtime's one thread, and the rules
 * screen asks for it as a project's tab is pointed at. So each stop is kept here as its item says it, by the triggers
 * below, and the count reads only these.
 *
 * Kept from now on: the stops said before are left in the items, unread, as reading them all to fill this would take as
 * long once as the count took each time.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE tool_call_stops (
    item_id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects (id),
    kind TEXT NOT NULL,
    created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z')
  ) STRICT`,
  'CREATE INDEX tool_call_stops_by_project ON tool_call_stops (project_id, created_at)',
  `CREATE TRIGGER tool_call_stopped AFTER INSERT ON thread_items
    WHEN new.kind = 'tool_call' AND json_extract(new.content, '$.stopped') IS NOT NULL BEGIN
    INSERT INTO tool_call_stops (item_id, project_id, kind, created_at)
    VALUES (new.id, new.project_id, json_extract(new.content, '$.stopped'), new.created_at)
    ON CONFLICT (item_id) DO UPDATE SET kind = excluded.kind;
  END`,
  `CREATE TRIGGER tool_call_stopped_later AFTER UPDATE OF content ON thread_items
    WHEN new.kind = 'tool_call' AND json_extract(new.content, '$.stopped') IS NOT NULL BEGIN
    INSERT INTO tool_call_stops (item_id, project_id, kind, created_at)
    VALUES (new.id, new.project_id, json_extract(new.content, '$.stopped'), new.created_at)
    ON CONFLICT (item_id) DO UPDATE SET kind = excluded.kind;
  END`,
  `CREATE TRIGGER tool_call_stop_gone AFTER DELETE ON thread_items WHEN old.kind = 'tool_call' BEGIN
    DELETE FROM tool_call_stops WHERE item_id = old.id;
  END`,
  /*
   * The review and triage bots that spoke on a project's pull requests, which its rules suggest trusting: found among
   * every observation of every pull request, which a busy store holds hundreds of thousands of, without it.
   */
  "CREATE INDEX observations_bots ON observations (project_id, observed_at) WHERE kind = 'bot_spoke'",
  /*
   * The steps each model ended twice without its report this week (the runtime's agents/models/missedReports.ts), which
   * every model picker and the presets read: found among every fact of the record without it.
   */
  /*
   * The pictures a task's lead showed in its thread, which each of its cards reads as it is worked out, so a screenshot
   * left uncommitted isn't counted among what it changed (the runtime's store/artifacts/evidence.ts): found among every item of the
   * thread without it, thousands in a long one, on the reader every screen waits on. Its kind alone is read to make it.
   */
  "CREATE INDEX thread_items_pictures ON thread_items (thread_id, sequence) WHERE kind = 'pictures'",
  "CREATE INDEX record_events_no_report ON record_events (occurred_at) WHERE type = 'node_attempt.no_report'",
]
