/*
 * An artifact in the thread that started it (ADR-104): an item that shows it, drawing while its chat draws the first version,
 * then its latest; a later version arriving there as an item of its own.
 */
export const statements: ReadonlyArray<string> = ["INSERT INTO vocab_thread_item_kind (word) VALUES ('artifact')"]
