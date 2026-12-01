/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds. It is exempt until the package is moved into folders: the pull
 * request that moves it fills the table in and takes `exempt` away.
 */
export const structure = {
  root: 'packages/contracts/src',
  file: 'packages/contracts/structure.js',
  exempt: true,
  entries: [],
  folders: [
    {
      path: 'api',
      purpose: "The API's calls, a module for each area, each call with its rules (ARCHITECTURE.md, Adding a call)",
      cap: 30,
      why: 'one file per area of the API, as the runtime has them',
    },
  ],
}
