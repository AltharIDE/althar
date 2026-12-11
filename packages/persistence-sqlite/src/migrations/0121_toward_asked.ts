/*
 * A task's change pointed at another branch to work toward is asked at once and moved behind the call (the runtime's
 * `workflow/runs/runCheckouts.ts`): the branch fetched, its lead's turn waited out, then its branch rebased or picked
 * onto the new one. Until then the workspace keeps the branch asked for (`toward_asked`, the empty string for its
 * repository's default branch) and the ask's own id (`toward_asked_id`), so a later ask, or a plan's choice, supersedes it
 * and only its own settling lets it go. A change moved onto a fresh branch whose pull request is still to open into the
 * new one is marked so (`toward_opening`) in the move's own transaction, until it has opened, so a restart between them
 * opens it all the same. A restart picks each up again where it was left. Nothing was asked before.
 */
export const statements: ReadonlyArray<string> = [
  `ALTER TABLE workspaces ADD COLUMN toward_asked TEXT`,
  `ALTER TABLE workspaces ADD COLUMN toward_asked_id TEXT`,
  `ALTER TABLE workspaces ADD COLUMN toward_opening INTEGER NOT NULL DEFAULT 0 CHECK (toward_opening IN (0, 1))`,
]
