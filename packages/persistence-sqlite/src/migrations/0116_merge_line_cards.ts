/*
 * A project's merge line cards, found by their project without reading the rest of its thread items. The merge line
 * reads them on its runtime's one thread each time it looks at the line, every 30 seconds while anything waits on it
 * (the runtime's `coordinator/mergeLine.ts`): without this, each look read every thread item of the store, seconds of a
 * large one, long enough for a worker's lease to lapse.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE INDEX thread_items_merge_lines ON thread_items (project_id) WHERE kind = 'merge_line'`,
]
