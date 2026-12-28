/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/runtime-conformance/src',
  file: 'packages/runtime-conformance/structure.js',
  entries: [{ path: 'index.ts', purpose: "The package's one entry: a runtime as a process, scenarios, and two runtimes compared" }],
  folders: [
    {
      path: 'process',
      purpose: 'A runtime as a process: its program, the folder and seed it runs on, the channel to it, and the script its agents play',
    },
    { path: 'scenario', purpose: 'What a scenario is, as data, and how one runs against a runtime' },
    { path: 'compare', purpose: 'What two runs differ in: ids and folders made alike, values, rows, and the differences accepted' },
  ],
}
