/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/access/src',
  file: 'packages/access/structure.js',
  entries: [
    {
      path: 'index.ts',
      purpose: "The package's one entry: the permissions, the access list, setup and teamwork, as Althar Cloud and a home both read them",
    },
  ],
  folders: [
    {
      path: 'permissions',
      purpose: 'Every permission by name, the built-in roles, and authorize: may this person or service account do this, here',
    },
    {
      path: 'accessList',
      purpose:
        'The access list the cloud compiles for one home, and its sync service applies to projects in the cloud; its signature, and the checks a home runs before keeping one',
    },
    { path: 'setup', purpose: 'Which presets, skills and MCP servers reach one person on one project' },
    {
      path: 'rules',
      purpose: 'The rules themselves: the WebAssembly built from core/ (Rust), the one call into it, and the lists it holds indexed',
    },
    {
      path: 'teamwork',
      purpose: "What crosses between people's work: tasks that run into each other, and agents messaging and waking teammates' agents",
    },
  ],
}
