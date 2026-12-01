/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds. It is exempt until the package is moved into folders: the pull
 * request that moves it fills the table in and takes `exempt` away.
 */
export const structure = {
  root: 'packages/persistence-sqlite/src',
  file: 'packages/persistence-sqlite/structure.js',
  exempt: true,
  entries: [],
  folders: [],
}
