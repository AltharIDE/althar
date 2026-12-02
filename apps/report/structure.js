/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'apps/report/src',
  file: 'apps/report/structure.js',
  entries: [
    { path: 'index.ts', purpose: "The Worker's entry (wrangler's main): the fetch handler, its route, configuration, checks and answers" },
  ],
  folders: [
    {
      path: 'reports',
      purpose:
        "A report: read and checked field by field with its files, described as an issue, how many may come in a minute, and checks for values whose shape isn't known yet",
    },
    { path: 'linear', purpose: 'The GraphQL calls that turn a report into an issue' },
    { path: 'testing', purpose: 'A fake Linear and its storage, for the tests and bun run fake-linear; never bundled' },
  ],
}
