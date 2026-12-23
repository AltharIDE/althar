/*
 * A lead asks a helper that has ended more (`ask_helper`, DEV-225). One done is kept, its copy and, while its agent is
 * at work or not idle for long, its session, until its task settles, then let go (`let_go_at`), as one stopped or that
 * couldn't go on is at its end. Each ask puts it at work again: `asks` counts them, and `asked_at` is when the last was
 * made, from which its hour runs. An ask it couldn't answer leaves it done, as it was, and why is kept (`unanswered`) for
 * its lead to hear. Every helper that ended before was let go as it ended.
 */
export const statements: ReadonlyArray<string> = [
  `ALTER TABLE helpers ADD COLUMN asks INTEGER NOT NULL DEFAULT 0 CHECK (asks >= 0)`,
  `ALTER TABLE helpers ADD COLUMN asked_at TEXT CHECK (asked_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z')`,
  `ALTER TABLE helpers ADD COLUMN let_go_at TEXT CHECK (let_go_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z')`,
  `ALTER TABLE helpers ADD COLUMN unanswered TEXT`,
  `UPDATE helpers SET let_go_at = coalesce(ended_at, started_at) WHERE state <> 'working'`,
]
