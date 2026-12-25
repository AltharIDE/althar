/*
 * Where an agent's sandbox may leave a placeholder (DEV-286, sandboxLeftovers.ts):
 * a row a path and process, recorded before the process starts, with the shape
 * its sandbox makes there (an empty read-only file, or an empty folder),
 * whether the path was missing then, and the identity of the entry a sandbox
 * was last seen mounted on there; settled and removed once every process that
 * recorded it has ended.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE sandbox_places (
    path TEXT NOT NULL,
    process_id TEXT NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
    shape TEXT NOT NULL CHECK (shape IN ('file', 'folder')),
    missing INTEGER NOT NULL CHECK (missing IN (0, 1)),
    seen TEXT CHECK (seen IS NULL OR missing = 1),
    PRIMARY KEY (path, process_id)
  ) STRICT`,
  'CREATE INDEX sandbox_places_by_process ON sandbox_places (process_id)',
]
