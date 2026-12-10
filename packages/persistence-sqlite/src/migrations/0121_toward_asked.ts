/*
 * A task's change pointed at another branch to work toward, on the person's or the coordinator's word, is asked at once and
 * moved behind the call (the runtime's `workflow/runs/runCheckouts.ts`): the branch fetched, its lead's turn waited out,
 * then its branch rebased or picked onto the new one. Until then the workspace keeps the branch asked for
 * (`toward_asked`), the empty string for its repository's default branch, so a restart picks the move up again where it
 * left it. Nothing was asked before.
 */
export const statements: ReadonlyArray<string> = [`ALTER TABLE workspaces ADD COLUMN toward_asked TEXT`]
