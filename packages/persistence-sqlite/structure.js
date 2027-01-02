/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/persistence-sqlite/src',
  file: 'packages/persistence-sqlite/structure.js',
  // Beside it, `./canonicalJson` is writes/canonicalJson.ts alone, for what writes the store's JSON without opening one.
  entries: [{ path: 'index.ts', purpose: "The package's entry: the store's database, readers, ledger, commands and revisions" }],
  folders: [
    {
      path: 'database',
      purpose:
        "Opening the store: the writer, its lock and the layer that migrates, the readers' lanes, managed maintenance's reservation, and the copy before a migration",
    },
    {
      path: 'writes',
      purpose:
        'What a write goes through: commands run once, the record and the change feed and what each change is of, revisions, JSON with its keys sorted, and the conflicts a write can meet',
    },
    {
      path: 'migrations',
      purpose: 'Each migration, NNNN_name.ts or a folder of its name, and the loader that finds them',
      cap: 1000,
      why: "a migration is never moved, split or renamed once main has it (numbers.py holds it to main's), and the loader finds each by its number here, so the folder only grows",
    },
  ],
}
