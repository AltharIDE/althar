/*
 * The version of each canvas the person last opened, so the window can say
 * which artifacts have something they haven't seen: a canvas is new to them
 * while its latest version is past this one. Every canvas there already
 * counts as seen at its latest, so nothing made before reads as new.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE canvas_seen (
    canvas_id TEXT PRIMARY KEY NOT NULL REFERENCES canvases(id) ON DELETE CASCADE,
    version INTEGER NOT NULL CHECK (version >= 1),
    seen_at TEXT NOT NULL
  ) STRICT`,
  `INSERT INTO canvas_seen (canvas_id, version, seen_at)
    SELECT canvas_id, max(number), max(created_at) FROM canvas_versions GROUP BY canvas_id`,
]
