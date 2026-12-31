//! The ledger's tables (packages/runtime/src/api/workerWorkspace/store.ts). The file has no migrations: its tables and columns
//! keep their first names (`worker_home`, `home_id`, a run's `workspace_id`), and what a later release keeps is a table of its
//! own beside them, which an older one leaves alone.

/// What a new ledger is made with.
pub(super) const FIRST: &str = "
  CREATE TABLE worker_home (key INTEGER PRIMARY KEY CHECK(key = 1), home_id TEXT NOT NULL) STRICT;
  CREATE TABLE worker_enrollment (
    id TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL UNIQUE,
    revoked INTEGER NOT NULL DEFAULT 0 CHECK(revoked IN (0, 1))
  ) STRICT;
  CREATE TABLE diagnostic (
    id TEXT PRIMARY KEY,
    worker_id TEXT NOT NULL REFERENCES worker_enrollment(id),
    fence TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('queued', 'offered', 'claimed', 'succeeded', 'failed', 'unknown')),
    lease_until INTEGER,
    output BLOB CHECK(output IS NULL OR length(output) <= 1024)
  ) STRICT;
  CREATE UNIQUE INDEX diagnostic_active ON diagnostic(worker_id) WHERE state IN ('queued', 'offered', 'claimed');
  PRAGMA user_version = 1;
";

/// What is added to one where it isn't there yet.
pub(super) const ADDED: &str = "
  CREATE TABLE IF NOT EXISTS diagnostic_log (
    attempt_id TEXT PRIMARY KEY REFERENCES diagnostic(id),
    output BLOB NOT NULL CHECK(length(output) <= 1024)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS project_attempt (
    id TEXT PRIMARY KEY,
    worker_id TEXT NOT NULL REFERENCES worker_enrollment(id),
    fence TEXT NOT NULL,
    project_id TEXT NOT NULL,
    command_name TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('queued', 'offered', 'claimed', 'succeeded', 'failed', 'unknown', 'cancelled')),
    lease_until INTEGER,
    cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK(cancel_requested IN (0, 1)),
    output BLOB CHECK(output IS NULL OR length(output) <= 1024)
  ) STRICT;
  CREATE UNIQUE INDEX IF NOT EXISTS project_active ON project_attempt(worker_id) WHERE state IN ('queued', 'offered', 'claimed');
  CREATE TABLE IF NOT EXISTS project_log (
    attempt_id TEXT PRIMARY KEY REFERENCES project_attempt(id),
    output BLOB NOT NULL CHECK(length(output) <= 65536)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS agent_worker_journal (
    worker_id TEXT PRIMARY KEY REFERENCES worker_enrollment(id),
    journal_id TEXT NOT NULL UNIQUE
  ) STRICT;
  CREATE TABLE IF NOT EXISTS agent_worker_project (
    worker_id TEXT NOT NULL REFERENCES worker_enrollment(id),
    project_id TEXT NOT NULL,
    PRIMARY KEY (worker_id, project_id)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS agent_worker_run (
    id TEXT PRIMARY KEY,
    worker_id TEXT NOT NULL REFERENCES agent_worker_journal(worker_id),
    project_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('active', 'exited', 'stopped', 'start_failed')),
    exit_code INTEGER CHECK(exit_code IS NULL OR exit_code BETWEEN 0 AND 255)
  ) STRICT;
  CREATE UNIQUE INDEX IF NOT EXISTS agent_workspace_active ON agent_worker_run(workspace_id) WHERE state = 'active';
  CREATE INDEX IF NOT EXISTS agent_worker_previous ON agent_worker_run(worker_id, workspace_id) WHERE state IN ('exited', 'stopped');
  CREATE INDEX IF NOT EXISTS agent_worker_running ON agent_worker_run(worker_id) WHERE state = 'active';
  CREATE TABLE IF NOT EXISTS agent_worker_withdrawn (
    run_id TEXT PRIMARY KEY REFERENCES agent_worker_run(id)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS agent_worker_folder (
    run_id TEXT PRIMARY KEY REFERENCES agent_worker_run(id),
    record TEXT NOT NULL CHECK(length(record) <= 65536),
    lost INTEGER NOT NULL DEFAULT 0 CHECK(lost IN (0, 1))
  ) STRICT;
  CREATE TABLE IF NOT EXISTS worker_profile (
    worker_id TEXT PRIMARY KEY REFERENCES worker_enrollment(id),
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 80),
    ssh TEXT CHECK(ssh IS NULL OR length(ssh) BETWEEN 1 AND 255),
    enrolled_at INTEGER NOT NULL
  ) STRICT;
  CREATE TABLE IF NOT EXISTS worker_seen (
    worker_id TEXT PRIMARY KEY REFERENCES worker_enrollment(id),
    connected_at INTEGER NOT NULL,
    left_at INTEGER
  ) STRICT;
  CREATE TABLE IF NOT EXISTS worker_seen_since (key INTEGER PRIMARY KEY CHECK(key = 1), at INTEGER NOT NULL) STRICT;
";

/// A ledger an earlier build of this release made has no `lost` yet.
pub(super) const LOST: &str = "ALTER TABLE agent_worker_folder ADD COLUMN lost INTEGER NOT NULL DEFAULT 0 CHECK(lost IN (0, 1))";
