/*
 * What changed in a thread since a place (docs/plans/sync.md, "Collections", 2.2): a client keeps a thread's items it
 * no longer follows, the feed naming each change of the thread meanwhile with the thread, and opened again it asks the
 * home for what moved there since it was current (`GetCollections` with `since`), not the thread again. The home reads
 * that from what each change is of (0112), by the thread and then the cursor, which nothing could find but by reading
 * every change after the place: this index finds them.
 *
 * Only the changes of a thread: most of what is logged is of none, and those are never looked for by it.
 */
export const statements: ReadonlyArray<string> = [
  'CREATE INDEX change_log_of_thread ON change_log_of (thread_id, cursor) WHERE thread_id IS NOT NULL',
]
