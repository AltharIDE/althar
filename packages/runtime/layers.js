/*
 * The runtime's layers, top to bottom (ARCHITECTURE.md, "Where a file goes"; lint/layers.js checks them). A module
 * imports from its own layer and the ones below it, never from one above: so each can be read, and changed, knowing
 * only what is under it. Every module under src/ is in its layer's folder (`workflow/**`), and the package's entries at
 * the root by name, so a file's path says what it may import. A new file goes in the folder of the lowest layer whose
 * modules it needs, in the area of what it is like. An exception is an import that still points up, with why: each one
 * is debt, paid by moving what it needs down. Type imports may point up: they load nothing.
 *
 * It is the runtime's structure table too (lint/tables.js, lint/structure.js): a file it names at the root is an
 * entry, and a folder it names is where code may live, holding at most twenty files of its own but where its entry
 * gives it a cap and says why.
 */
export const layers = {
  root: 'packages/runtime/src',
  file: 'packages/runtime/layers.js',
  layers: [
    {
      /* What clients call: the API's handlers, command receipts, who is calling, the sockets and pages they come in by, the workers' side of the workspace, the composition root, and the Host port hosts start it by. */
      name: 'api',
      modules: [
        'index.ts',
        'host.ts',
        'runtime.ts',
        { path: 'api/**', cap: 30, why: 'one file per area of the API, as the contract has them' },
      ],
    },
    {
      /* What screens show, read from the store: Queries, each screen's reads a module of read/queries/, with the one watcher that writes the board's cards there as they change (read/queries/cardWatcher.ts); the workspace's and the board's cards, the finder, the feed's history filled in, the meter, what usage data says, and what a host reads for itself. */
      name: 'read',
      modules: [
        'read/**',
        {
          path: 'read/queries/**',
          cap: 26,
          why: 'one module per screen’s reads (a task’s diff since a point among them), which Queries puts together behind one service (queries.ts), and what the feed sends of them as objects and collections',
        },
      ],
    },
    {
      /* What the coordinator and the agents' tools do: the coordinator, steering a task as the person's buttons do, the merge line, canvases, helpers, and the tool modules of Settings, pages, the computer and integrations. */
      name: 'coordinator · tools',
      modules: ['coordinator/**'],
    },
    {
      /* A task's work as it goes: places among the agents at work, runs and their steps, its change on the code host and listening to it, releases there (the coordinator's, and a lead's tag), reviews, plans, the task's course, automations, the errands the merge line keeps. */
      name: 'workflow',
      modules: ['workflow/**'],
    },
    {
      /* An agent's session on a thread: starting and stopping it, delivering turns, briefs and handovers, the coordinator's news, stalls, and what the person sends with a message. */
      name: 'sessions',
      modules: ['sessions/**'],
    },
    {
      /*
       * Four peers in one layer, which may import each other (no-cycle keeps them from going round): the agents, their
       * accounts, models, usage and sign-ins, their MCP servers and skills, and the tool server sessions are given; the
       * rules and what they permit or keep for the person; the connections to code hosts and trackers, and the errands
       * Althar runs on them; and the workspace: projects and tasks, their folders and worktrees, setups and launches.
       */
      name: 'agents · policy · connections · workspace',
      areas: {
        agents: ['agents/**'],
        policy: ['policy/**'],
        connections: ['connections/**'],
        workspace: ['workspace/**'],
      },
    },
    {
      /* What every part writes and is told: records and their revisions, a state's moves along its lifecycle and where its rows are made, a node attempt's, a task's, a run's, an attention request's, a plan's and a review or issue draft's state, what an external link last saw, this launch and reconciling the last, the runtime's config, what is live and what follows from a change, thread items and cards, the search rows, artifacts, what an agent hands back, a plan's parameters, failures, and what a tool is and how a failed one is worded. */
      name: 'store',
      modules: ['store/**'],
    },
    {
      /* Tools that know nothing of Althar's records, and the errors every layer fails with and their codes: git, processes and the machine, pictures, files and where things are kept on disk, time, background work by name, the bridges to the app's main process, and reading DER, certificates and CBOR. */
      name: 'kit',
      modules: ['kit/**'],
    },
  ],
  exceptions: [],
}
