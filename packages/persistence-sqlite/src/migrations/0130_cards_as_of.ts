/*
 * How far the record had been read when each card in `board_card_views` was last as it stands: the runtime works a card out
 * again as a change moves its task, and writes here how far it has. Opened again, a card none of whose task's changes came
 * after is shown as it was written, with no word from git, and one that moved since is worked out from the record first.
 * One row; none until the runtime first says it, for a store from before.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE board_cards_as_of (
    one INTEGER PRIMARY KEY NOT NULL CHECK (one = 1),
    cursor INTEGER NOT NULL
  ) STRICT`,
]
