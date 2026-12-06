/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/domain/src',
  file: 'packages/domain/structure.js',
  entries: [{ path: 'index.ts', purpose: "The package's one entry: the runtime side's ids, times, states, lifecycles and commands" }],
  folders: [
    {
      path: 'values',
      purpose: 'What every record carries: one branded id per identity and newId, and Timestamp with now from the Effect clock',
    },
    { path: 'states', purpose: 'Every state and kind the store records, and the lifecycles as data with transition' },
    { path: 'commands', purpose: 'CommandEnvelope, the shape of every request to change state' },
  ],
}
