/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/worker-protocol/src',
  file: 'packages/worker-protocol/structure.js',
  entries: [
    {
      path: 'index.ts',
      purpose: "The package's main entry: the handshake, the generated messages and what a workspace and a worker share",
    },
  ],
  folders: [
    { path: 'handshake', purpose: 'Mutual hello and version negotiation, capped at 4 KiB' },
    {
      path: 'agentRuns',
      purpose:
        'An agent run on a worker as the workspace keeps it: its stream and timing, checkout, files, managed commands, previews, received bytes, skill files, tools, and frames that wait while the ledger is busy',
    },
    { path: 'grpc', purpose: "The workspace's gRPC listener with mutual TLS: enrollment by certificate, the control and agent streams" },
    { path: 'relay', purpose: "The outbound relay: a route's path, the workspace's side, and the gateway that pairs two peers" },
    { path: 'testing', purpose: "A worker's side of its agent stream, for a harness that plays one" },
    { path: 'gen', purpose: "The bindings buf generates from proto/, with buf's names" },
  ],
}
