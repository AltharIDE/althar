/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/transport-node/src',
  file: 'packages/transport-node/structure.js',
  entries: [{ path: 'index.ts', purpose: "The package's one entry: the API's Node transports and their clients" }],
  folders: [
    {
      path: 'stream',
      purpose: "A transport's bytes: the length-prefixed stream, a socket as one, the handshake frame, and how a transport fails",
    },
    {
      path: 'client',
      purpose:
        'An API connection over a stream: the client that checks identity, version and workspace, the private descriptor it finds, and disconnecting',
    },
    {
      path: 'ssh',
      purpose:
        "Reaching a workspace over SSH: the command, OpenSSH's literal arguments, its process and clean-up, and the stdio bridge's protocol",
    },
    {
      path: 'wsl',
      purpose:
        "Reaching a workspace in a WSL distro on this PC: wsl.exe's literal arguments, what it says as it fails, and the stdio bridge through it",
    },
    {
      path: 'https',
      purpose:
        'Reaching a workspace directly: HTTPS origins and bootstrap, binary WebSocket, pairing credentials, and a self-signed certificate for a workspace phones reach',
    },
    {
      path: 'relay',
      purpose:
        "A workspace's link to Althar's relay: the frames outside HTTP/2, the link itself, and whether an Ed25519 key is worth trusting",
    },
    { path: 'snapshots', purpose: "A worker's copy of a repository, as git objects in chunks" },
  ],
}
