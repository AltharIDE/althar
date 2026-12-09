/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'apps/host/src',
  file: 'apps/host/structure.js',
  entries: [
    { path: 'main.ts', purpose: "The workspace's release: the command line, `althar-host`, as the build bundles it" },
    { path: 'worker.ts', purpose: "A worker's release: the commands a worker runs for itself, as its own build bundles them" },
  ],
  folders: [
    {
      path: 'config',
      purpose:
        'What the host is told and keeps: its options, its configured paths, files only this account reads, the release it is, and how it fails',
    },
    { path: 'service', purpose: "The workspace as a system service: its systemd user unit, its vault's keys, and its status" },
    {
      path: 'network',
      purpose:
        "Reaching the workspace: its listener and certificates, pairing a device, approval keys, phones through Althar's relay, and the stdio bridge an SSH account comes in by",
    },
    {
      path: 'workspace',
      purpose:
        "Serving the workspace: started with what it is given, its agents' stderr in its journal, how its agents run, and its terminals' environment",
    },
    {
      path: 'worker',
      purpose: "What a worker does for itself: checks itself, reaches its workspace, installs a project's tools, and runs its agents",
    },
    { path: 'workerPort', purpose: "The workspace's side of its workers: opening its worker port, and its ledger" },
    { path: 'updates', purpose: 'Updates: a release staged, checked, published, run and kept' },
    {
      path: 'setup',
      purpose: "Setting another computer up: a workspace over SSH, and a worker from a signed release, published beside the workspace's",
    },
    { path: 'commands', purpose: 'The command line: each command and what it runs' },
  ],
}
