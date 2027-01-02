-- 0022_connection_cli: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_connection_cli (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_connection_cli (word) VALUES ('gh'), ('glab'), ('none');

-- statement 3
ALTER TABLE connections ADD COLUMN cli TEXT REFERENCES vocab_connection_cli (word);
