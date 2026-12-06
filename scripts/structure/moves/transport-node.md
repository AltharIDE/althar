# @althar/transport-node after the move

The API's transports for Node, a folder for each way in: the framed stream every one carries, the client over it, SSH, and direct HTTPS and WebSocket, with a worker's snapshot of a repository beside them. `src/` keeps `index.ts`. Tests mirror the folders; `tests/fixtures/tls/`, which several tests read, stays where it is.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/stream/` | A transport's bytes: the four-byte length-prefixed stream (`streamPort.ts`), a socket as one (`socketPort.ts`, `socket.ts`), the one handshake frame (`authentication.ts`), and how a transport fails (`errors.ts`) |
| `src/client/` | An API connection over it: the client that checks identity, version and home before any command (`client.ts`), the private descriptor it finds (`endpoint.ts`), and disconnecting (`lifetime.ts`) |
| `src/ssh/` | Reaching a home over SSH: the command (`ssh.ts`), OpenSSH's literal arguments (`sshArguments.ts`), its process and clean-up (`sshProcess.ts`), and the stdio bridge's protocol (`bridgeProtocol.ts`) |
| `src/https/` | Reaching a home directly: canonical HTTPS origins and bootstrap (`https.ts`), binary WebSocket (`webSocket.ts`), pairing credentials (`pairing.ts`), and a self-signed certificate for a home phones reach (`selfSigned.ts`) |
| `src/relay/` | A home's link to Althar's relay: the frames a link and the relay say outside HTTP/2 (`relayFrames.ts`), the link that holds a home's relay names and answers phones through it (`relayLink.ts`), and whether an Ed25519 key is worth trusting (`ed25519.ts`) |
| `src/snapshots/` | A worker's copy of a repository, as git objects in chunks (`workerSnapshot.ts`) |

`stream` is under every other folder; `client`, `ssh` and `https` import only `stream`, and `https/pairing.ts` its own folder; `relay` imports `stream`.

## Renames

None.

## Judgment calls

- `errors.ts` sits with the stream: everything fails through it, and the stream is the bottom.
- `bridgeProtocol.ts` is SSH's, though it frames with the stream: only the SSH path uses it.
- `workerSnapshot.ts` has nothing in common with the transports but the package. It keeps a folder of its own rather than leaving the root holding a file that isn't an entry; it could move to where workers are served (the runtime's worker home) later.
- `relay/` was added after the plan was first written. `ed25519.ts` sits with it: only the relay's frames check a key with it. `tests/fakeRelay.ts`, the relay the link's tests talk to, stays at the root of `tests/`, as the fixtures do: the runtime's and the host's tests import it too.
- `homeCalls.test.ts` checks a client of a newer release on an older home; it mirrors `client/`.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, no cycle between folders.

## Paths named elsewhere

- `tests/https.test.ts` reads `new URL('./fixtures/tls/…', import.meta.url)`: from `tests/https/` it is `../fixtures/tls/…`. `apps/host/tests/network.test.ts` reads the same fixtures from outside, unchanged.
- `vite.config.ts` already takes `tests/**/*.test.ts`.
