-- 0013_project_changes: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_repository_role (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_repository_role (word) VALUES ('service'), ('frontend'), ('infrastructure'), ('library'), ('docs'), ('other');

-- statement 3
CREATE TABLE vocab_change_target (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 4
INSERT INTO vocab_change_target (word) VALUES ('upstream'), ('fork');

-- statement 5
UPDATE repository_bindings SET role = 'other' WHERE role NOT IN (SELECT word FROM vocab_repository_role);

-- statement 6
ALTER TABLE repository_bindings ADD COLUMN change_target TEXT REFERENCES vocab_change_target (word);
