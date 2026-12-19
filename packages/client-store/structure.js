/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/client-store/src',
  file: 'packages/client-store/structure.js',
  entries: [
    {
      path: 'index.ts',
      purpose:
        "The package's main entry: the store, what keeps it current with its workspace, and what screens read of it; its testing entry points into its folder",
    },
  ],
  folders: [
    {
      path: 'store',
      purpose: 'The store itself: the objects as the workspace said them, the collections held, the presses held, and each snapshot',
    },
    { path: 'sync', purpose: 'What keeps the store current: the workspace it reads, the reads gathered, the watch and the presses sent' },
    { path: 'kept', purpose: 'Where a client keeps the store between runs: the port a client gives it, and the store kept in memory' },
    {
      path: 'screens',
      purpose: 'What a screen reads of a snapshot: a board, Home, a thread, cards by id, each the same while its parts are',
    },
    {
      path: 'testing',
      purpose:
        'What the tests of a client stand on: a workspace in small, objects in its shape, the store kept in memory, and random numbers',
    },
  ],
}
