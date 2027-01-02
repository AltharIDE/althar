-- 0130_cards_as_of: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE board_cards_as_of (
    one INTEGER PRIMARY KEY NOT NULL CHECK (one = 1),
    cursor INTEGER NOT NULL
  ) STRICT;
