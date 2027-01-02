/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/testing/src',
  file: 'packages/testing/structure.js',
  entries: [
    {
      path: 'index.ts',
      purpose:
        "The package's main entry: waiting, times, paths, ports, git and refused moves for a test; its other entries point into the folders",
    },
  ],
  folders: [
    {
      path: 'budget',
      purpose:
        "A test's time: budgets by size, scaled for the machine, its deadline, waiting by it, what a wait last read, times relative to its present, and measuring",
    },
    {
      path: 'setup',
      purpose:
        "What a package's tests run under: Vitest's shared settings, the setup file, git kept to the test's folder, the runtime's refused moves, paths, and a port of a test's own",
    },
    { path: 'reporters', purpose: "Vitest's reporter, Playwright's, and the timings both write" },
    {
      path: 'quarantine',
      purpose:
        'Flaky tests: how one is named, quarantine, filing what CI found, whether a fix landed, tending the open ones nightly, and what the workflows must say for it',
    },
    { path: 'shards', purpose: 'Spreading files over shards by their durations, and merging the durations CI measured' },
    { path: 'ci', purpose: 'What a change needs from CI, and the stress run of new and changed tests' },
    { path: 'phones', purpose: "What a phone proves of its approval key, made as Android's keystore and Apple's App Attest make it" },
    { path: 'vectors', purpose: 'What the TypeScript answers, kept as JSON for the Rust that replaces it to answer the same' },
  ],
}
