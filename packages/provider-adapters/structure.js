/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/provider-adapters/src',
  file: 'packages/provider-adapters/structure.js',
  entries: [
    {
      path: 'index.ts',
      purpose: "The package's main entry: the registry of agents, the connection over ACP, sign-in, usage, and the person's servers",
    },
  ],
  folders: [
    {
      path: 'processes',
      purpose:
        "An agent process Althar owns, in its own group, every process it started, Windows' keeper, a worker's Linux scheduling group, and removing files",
    },
    { path: 'failures', purpose: "Why a request failed, when a limit resets, why an agent couldn't start, and the start errors" },
    { path: 'programs', purpose: "An agent's program: found on each system, bundled with Althar, pinned by the lockfile, and its version" },
    {
      path: 'registry',
      purpose:
        "Each agent as an entry, a connection the person chose, Copilot's account, where its shell is, and where people keep keys and sign-ins",
    },
    { path: 'signIn', purpose: "Checking sign-in, an agent's own sign-in run by Althar, and its way out through a proxy on macOS" },
    {
      path: 'usage',
      purpose:
        "How much of a plan is left, where each agent's usage comes from and how it is read, and the one place that opens a credential store",
    },
    {
      path: 'servers',
      purpose:
        "The person's own MCP servers and skills: each agent's file and its keeper, what a session is kept from or passes through, a call's server and its status, and what of the rest of their setup can be read without the agent",
    },
    {
      path: 'connection',
      purpose:
        'One connection to one agent over ACP, what its updates become, what it does beyond the repository, leaves running and asks, and a short live contract',
    },
    { path: 'native', purpose: "Althar's in-process agent loop, its tools, and Copilot's inference" },
    { path: 'testing', purpose: 'The fake agent, in process and as a process, its scripts and recordings (the `./testing` entry)' },
  ],
}
