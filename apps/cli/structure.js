/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'apps/cli/src',
  file: 'apps/cli/structure.js',
  entries: [
    { path: 'main.ts', purpose: "The command's entry: reads the command line and wires the task, attaching or workers to the terminal" },
  ],
  folders: [
    {
      path: 'terminal',
      purpose:
        "The terminal: what a typed line asks for, the thread as output, writing with backpressure, and where the runtime's log lines go",
    },
    {
      path: 'local',
      purpose:
        "The command line's own task, on a runtime this process starts: which folder, task and agent it is given, and following the thread",
    },
    {
      path: 'attachment',
      purpose:
        'Attaching to a running workspace: its commands, each durable and safe to retry, its options, its input a line at a time, and its printer',
    },
    { path: 'workers', purpose: 'Workers from the command line, and a folder copied to one' },
  ],
}
