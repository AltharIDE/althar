/*
 * The repository's own instructions for its reviewers that a review draft's lead was given as it drafted it (the
 * runtime's `policy/reviewInstructions.ts`): each file by its repository, path and the branch it was read from, and
 * whether only its start was given, as a JSON list its card shows. A draft made before has none.
 */
export const statements: ReadonlyArray<string> = [
  `ALTER TABLE review_drafts ADD COLUMN instructions TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(instructions))`,
]
