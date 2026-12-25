/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/contracts/src',
  file: 'packages/contracts/structure.js',
  entries: [
    {
      path: 'index.ts',
      purpose: "The package's main entry: the API, its areas' calls and what they are made of, as every client and workspace reads them",
    },
  ],
  folders: [
    {
      path: 'api',
      purpose: "The API's calls, a module for each area, each call with its rules (ARCHITECTURE.md, Adding a call)",
      cap: 30,
      why: 'one file per area of the API, as the runtime has them',
    },
    {
      path: 'versions',
      purpose: 'What a client of another version reads: unions a newer workspace may add to, and what went wrong as a stable code',
    },
    {
      path: 'workspaces',
      purpose:
        "A workspace and reaching it: its identity, pairing a device by the operator's code, what counts as a local address, and its names and pass at Althar's relay",
    },
    {
      path: 'agents',
      purpose:
        "A person's own ACP executable and its options, how a model is named where agents' models meet, and the host an account signs in on",
    },
    {
      path: 'messages',
      purpose:
        "What a message carries beside its words: the person's files and folders, a goal as the whole message, and comments on lines of a diff",
    },
    {
      path: 'pictures',
      purpose: "What a picture's bytes say it is and what a message's images may be, and a task's screenshots as a collection",
    },
    {
      path: 'attention',
      purpose:
        'What waits on the person: what a workspace nudges about, the one rule every place counts, and what stands between a ready change and merging it',
    },
    {
      path: 'tables',
      purpose:
        'CSV and TSV as both sides read them, from their bytes a row at a time: an entry of its own, so reading one loads nothing else',
    },
    { path: 'automations', purpose: 'Automations as the window and the coordinator see them, and when one runs' },
    { path: 'canvases', purpose: "A project's canvases, as every side reads them" },
    { path: 'settings', purpose: "The Settings screens' sections by the ids their addresses name" },
    { path: 'elsewhere', purpose: "What other tools left for a project's repositories, and what of it a project brings in" },
    { path: 'workers', purpose: 'A worker as the window names it and places work on it, its previews and snapshots' },
    {
      path: 'protocol',
      purpose:
        'The API as one: its areas merged, its version, lanes and who a call comes from; Effect RPC over a message port; and versioned values for a port without structured clone',
    },
    { path: 'words', purpose: 'What a client says: of an error, from its code, and of a tool call' },
    {
      path: 'sync',
      purpose: 'What a client keeps in step by: the objects the feed carries, by kind, and the places a change touches',
    },
    {
      path: 'projects',
      purpose:
        "A project's ink, its tasks' branch and title names by a pattern, its lead's sandbox as its rules write it, and a link that drafts a task in it",
    },
    {
      path: 'conformance',
      purpose:
        "The ./conformance entry: the protocol's cases, which any server of it runs through an adapter of its own, over the wire alone",
    },
    {
      path: 'testing',
      purpose: 'The ./testing entry: what the tests of the contract and of its clients share, never imported by what ships',
    },
  ],
}
