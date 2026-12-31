/*
 * An account the person paused (DEV-327): kept, signed in and in its place, but no new work goes to it, in any project, until
 * they resume it. One flag on the account, which the runtime's `allowed` reads, so no agent has code of its own for it. Every
 * account made before is not paused.
 */
export const statements: ReadonlyArray<string> = [
  `ALTER TABLE agent_accounts ADD COLUMN paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1))`,
]
