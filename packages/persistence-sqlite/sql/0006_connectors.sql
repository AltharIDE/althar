-- 0006_connectors: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_connection_product (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_connection_product (word) VALUES ('github'), ('gitlab'), ('bitbucket_cloud'), ('bitbucket_dc'), ('linear'), ('jira_cloud'), ('jira_dc'), ('trello');

-- statement 3
CREATE TABLE vocab_connection_auth (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 4
INSERT INTO vocab_connection_auth (word) VALUES ('device_flow'), ('pkce'), ('token');

-- statement 5
CREATE TABLE vocab_connection_state (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 6
INSERT INTO vocab_connection_state (word) VALUES ('ready'), ('reauth_required'), ('removed');

-- statement 7
CREATE TABLE vocab_external_kind (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 8
INSERT INTO vocab_external_kind (word) VALUES ('issue'), ('change');

-- statement 9
INSERT INTO vocab_thread_item_kind (word) VALUES ('arrival');

-- statement 10
INSERT INTO vocab_aggregate_type (word) VALUES ('connection'), ('external_link');

-- statement 11
CREATE TABLE connections (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 5) = 'conn_' AND length(id) = 37 AND substr(id, 6) NOT GLOB '*[^0-9a-f]*'),
  device_id TEXT NOT NULL REFERENCES devices (id),
  product TEXT NOT NULL REFERENCES vocab_connection_product (word),
  web_url TEXT NOT NULL,
  api_url TEXT NOT NULL,
  account_id TEXT NOT NULL,
  account_login TEXT NOT NULL,
  account_name TEXT,
  auth TEXT NOT NULL REFERENCES vocab_connection_auth (word),
  credential_ref TEXT NOT NULL,
  expires_at TEXT CHECK (expires_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  state TEXT NOT NULL REFERENCES vocab_connection_state (word),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1)
) STRICT;

-- statement 12
CREATE UNIQUE INDEX one_connection_per_account ON connections (device_id, product, web_url, account_id) WHERE state <> 'removed';

-- statement 13
CREATE TABLE external_links (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 6) = 'xlink_' AND length(id) = 38 AND substr(id, 7) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  task_id TEXT NOT NULL,
  connection_id TEXT REFERENCES connections (id),
  product TEXT NOT NULL REFERENCES vocab_connection_product (word),
  kind TEXT NOT NULL REFERENCES vocab_external_kind (word),
  external_id TEXT NOT NULL,
  ref TEXT NOT NULL,
  key TEXT NOT NULL,
  url TEXT NOT NULL,
  snapshot TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(snapshot)),
  listening INTEGER NOT NULL DEFAULT 0 CHECK (listening IN (0, 1)),
  cursor TEXT,
  polled_at TEXT CHECK (polled_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  UNIQUE (task_id, kind, product, external_id),
  FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id),
  UNIQUE (id, project_id)
) STRICT;

-- statement 14
CREATE INDEX external_links_by_task ON external_links (task_id);

-- statement 15
CREATE INDEX external_links_listening ON external_links (listening) WHERE listening = 1;

-- statement 16
CREATE UNIQUE INDEX observations_once ON observations (subject_type, subject_id, kind, json_extract(payload, '$.id')) WHERE json_extract(payload, '$.id') IS NOT NULL;
