# @althar/transport-node — Architecture

Owner: repository maintainers. Depends on `@althar/contracts`, Effect and `ws`; TLS/HTTP and stream ownership use Node APIs.
Consumed by the runtime's socket compatibility exports and relayed door, Linux host and CLI.
No Electron, database or provider dependency belongs here.

The code is in folders under `src/`, a folder for each way in, beside its entry, `index.ts` ([structure.js](structure.js) names them):

| Folder | What it holds |
| --- | --- |
| `stream/` | A transport's bytes: the length-prefixed stream (`streamPort.ts`), a socket as one (`socketPort.ts`, `socket.ts`), the handshake frame (`authentication.ts`), and how a transport fails (`errors.ts`) |
| `client/` | An API connection over it: the client that checks identity, version and workspace (`client.ts`), the private descriptor it finds (`endpoint.ts`), and disconnecting (`lifetime.ts`) |
| `ssh/` | Reaching a workspace over SSH: the command, OpenSSH's literal arguments, its process, and the stdio bridge's protocol |
| `https/` | Reaching a workspace directly: HTTPS origins and bootstrap, binary WebSocket, pairing credentials, and a self-signed certificate |
| `relay/` | A workspace's link to Althar's relay: its frames (`relayFrames.ts`), the link (`relayLink.ts`), and the Ed25519 key check (`ed25519.ts`) |
| `snapshots/` | A worker's copy of a repository, as git objects in chunks (`workerSnapshot.ts`) |

`stream` is under the rest; `client`, `ssh`, `https` and `relay` import it and not each other.

```mermaid
sequenceDiagram
    participant Client as Attached CLI
    participant SSH as System OpenSSH
    participant Bridge as Host connect-stdio
    participant Home as Running workspace API
    Client->>SSH: Dedicated authenticated connection, strict pinned server key
    SSH->>Bridge: Expected workspace + API version (literal arguments)
    Bridge->>Home: Private descriptor + local secret handshake
    Home-->>Bridge: Authenticated socket identity
    Bridge-->>Client: Public identity + API version (no secret)
    Client->>Home: GetConnectionInfo through bounded framed bridge
    Home-->>Client: Same identity + a place in each of the workspace's logs
    Client->>Home: Normal versioned queries, commands and WatchFrom
    Client--xSSH: Quit / EOF / cancellation
    Note over Home: Host owns sessions, work continues
```

`streamPort` owns separate byte streams or a socket. It uses the existing
four-byte big-endian length prefix and contracts wire codec. Authentication
frames are at most 16 KiB, ordinary RPC frames at most 96 MiB, messages waiting
for a consumer at most 32 with a bounded total size, and queued writes at most
128 MiB. One allocation holds each frame regardless of fragmentation. Invalid
lengths, malformed UTF-8/wire data, EOF, stream errors and overflowing queues
close the transport. Deferred buffered delivery preserves the one-shot auth to
RPC listener handoff even when frames are coalesced.

`authentication` is shared with the existing runtime socket client. It checks
the exact API version, expected workspace and device, and refuses authority upgrades.
`endpoint` reads an existing private descriptor through a bounded no-follow file
handle and checks ownership/modes on POSIX. It neither repairs permissions nor
creates a profile. `apiClient` verifies the RPC identity, version and history workspace
again before returning any command methods.

The SSH bootstrap is one fixed shell command whose values are quoted. The SSH
process has no TTY, interactive prompts, agent forwarding or shared control
socket. Diagnostic memory is bounded and failures expose constant messages.
POSIX cleanup terminates its own process group; Windows uses the native process
tree cleanup. Connect/auth/status deadlines and keepalives bound stalled
connections. A disconnected command has an uncertain outcome: callers keep
command IDs and never automatically replay commands. Feed recovery uses the
checked `FeedPositions` a snapshot says, a place for each log it may see (the
workspace's own and each project's), of the expected workspace, never a cursor or places
of a different workspace; `apiClient` refuses an endpoint whose connection info says
places of another.

SSH proves access as the remote OS account. That account already has access to
the local private endpoint and its socket authority. This is a personal trusted
OS-user boundary, not worker isolation or a paired-device credential. The
bridge must never elevate that authority. The workspace's owner, the person's
window enrolled while the workspace was stopped (`sshClaimArguments`,
ADR-120), signs in through it for itself: given `--device-id`, the bridge opens
the local socket raw (`BridgeOpened`), and the client answers the workspace's
own challenge with its key end to end (`receiveOwnerIdentity`), so the bridge
lends it nothing. A workspace that refuses the owner, or doesn't know the option,
is opened again as the socket (`openSshConnection`). Multiplayer grants,
filesystem/preview channels and worker leases remain separate work. The relay's workspace side is below; its client side, a client
trying the workspace's relay names, is the desktop's and the phone's to build.

## Direct HTTPS/WSS

`https/https.ts` accepts canonical HTTPS origins only. Bootstrap requests are bounded
at 16 KiB, follow no redirects and have a ten-second deadline. The operator's
code supplies the workspace certificate and its SPKI pin out of band, and the
certificate of the workspace's own authority where one signs it (`tlsAuthority`).
With an authority, Node verifies the chain against it alone; without one,
against its normal roots and the paired certificate, as clients released
before do. Then the certificate must name the host the workspace was paired at
and hold the pinned key, in its dates, before any HTTP or WebSocket byte is
sent. A renewal reconnects with the same key and a chain the client still
trusts: the workspace's authority signs a certificate it makes again. Replacing a
self-signed certificate with another self-signed certificate requires pairing
again, which is why a workspace at a .local name keeps its own into 2049.

`https/selfSigned.ts` makes what a workspace serves: its authorities
(`newAuthority`, the workers' and its clients', each CA:TRUE and kept in its
profile), a server certificate one signs (`authoritySignedCertificate`, P-256,
ECDSA-SHA256, serverAuth, 397 days, as iOS asks of a name that isn't .local),
and the self-signed one a .local workspace keeps (`selfSignedCertificate`).

`https/pairing.ts` generates an Ed25519 software key, proves possession against the
invitation/home/name/key, and validates the returned connection-only device.
Codes are bounded, canonical base64url with explicit protocol/API versions.
Private keys remain with the caller and never reach a workspace. Software storage
is not proof of human approval.

`https/webSocket.ts` signs a fresh HTTP challenge and presents its one-use proof in
the WSS upgrade header. The runtime authenticates before upgrade, so large
RPC frames are accepted only on authenticated connections. Binary WebSocket
streams reuse the private socket's wire codec, framing and queue budgets.
Compression is off; clock-driven ping/pong detects half-open peers. The caller
checks the authenticated identity, API version and RPC identity before commands.
`untilPortCloses` releases connection-owned RPC layers and subscriptions while
admitted commands remain owned by the runtime. Commands are not replayed on
reconnect; the shared checked places in each log remain required.

A `WorkspaceDial` has a client connect to another address than its origin's while
TLS and `Host` still name the origin: a workspace's relay name, dialled at its
relay region's address. The certificate is still checked for the workspace's own
name (`workspaceName`, the host it was paired at), and the pin as before;
`openHttpsConnection` takes the relay's name and its nodes as a `RelayRoute`
and sets both.

## The relay link

`relay/relayLink.ts` is a workspace's side of Althar's relay, to the contract in
[`apps/relay/PROTOCOL.md`](../../apps/relay/PROTOCOL.md). It holds one
outbound TLS 1.3 connection to `link.<region>.<domain>` with ALPN
`althar-link/1`, verified against the system's roots or a configured
authority, and proves it with a hello: the workspace's signed pass, sent on
exactly as it was loaded, and an Ed25519 signature by the relay key over
keying material exported from that TLS session. Then the socket carries
HTTP/2 with the relay as the client: Node's HTTP/2 server is given the
socket, never bound. The relay's first stream is the control stream; each
later `CONNECT` is a phone, which the workspace's door takes or turns away (200,
429, 503) and the link hands on as a `Duplex`, with the address the relay
asserts for it. The link reads nothing a phone sends: that is TLS to the
home's own key.

```mermaid
sequenceDiagram
    participant Home as Home's link
    participant Relay as Relay node
    participant Phone
    Home->>Relay: TLS 1.3, ALPN althar-link/1, server name link.<region>.<domain>
    Home->>Relay: ALTHAR-LINK/1 and hello: pass, proof over the TLS exporter
    Relay-->>Home: welcome (or refused, and closes)
    Relay->>Home: HTTP/2 CONNECT control.althar-link:0
    Home-->>Relay: 200, then frames both ways (pass; expiring, draining, displaced)
    Phone->>Relay: TLS ClientHello naming h-<workspace>.<region>.<domain>
    Relay->>Home: CONNECT h-<workspace>…:443, althar-client
    Home-->>Relay: 200 and the stream to the door, or 429 or 503
    Phone-->>Home: TLS to the home's own key, end to end
```

Everything the relay sends is a stranger's. Frames are at most 64 KiB, read
one at a time into one allocation; a frame that is too long, malformed, or a
known message written wrong, closes the link, and an unknown control message,
or a field the workspace doesn't know in one it does, is ignored, so either side
can add some. An instant has the protocol's one form, and a node's name
`[A-Za-z0-9._-]{1,64}`; these are the only text of the relay's that reaches
the workspace's log. `expiring` is acted on once a pass, however often it comes. The hello and its answer have ten seconds. HTTP/2 allows 256
streams of 1 MiB windows within a 16 MiB connection window, header lists of
16 KiB, and the control stream's unsent backlog is bounded. A stream must
name the workspace's relay name in the linked region and carry a well-formed
address; anything else is turned away before the door sees it, and nothing
the relay or the door does may throw out of Node's callbacks. A stream the
door lets go, or can't take, is aborted with RST_STREAM CANCEL, as the
protocol says, never closed plainly. HTTP/2 can't
take a socket with a write still queued in its TLS layer, so the hello is
flushed before the welcome is read, and the welcome read exactly, leaving
what follows for HTTP/2.

The link keeps itself up on Effect's clock. Each side pings every
`pingSeconds`; two intervals without an answer is a dead link. A lost link
relinks with full-jitter backoff, anywhere up to 1 s and doubling to 60 s,
reset once a link has held a minute. `draining` relinks at once, with the
backoff reset, and stays off that node for five minutes; the drained link
keeps the phones on it until the node closes it, or 90 s, four such links at
most. A link drained within ten seconds of its welcome counts as lost for
the backoff, so no relay can keep a workspace relinking without a pause. A relay
that opens no control stream within ten seconds is dropped. Where every
node of a region is one the workspace is staying off, as a self-hosted relay's
only node after it drained, they are tried anyway after a backoff. `displaced` is
told as an event and the workspace waits a minute; a link's first ending stands,
so `displaced` on a link already draining, which the workspace's own new link
elsewhere causes, is nothing. A GOAWAY is not a reason: HTTP/2
may send it ahead of the message that says why, so the link waits two
seconds for that. Regions are tried in the pass's order. Closing the scope
closes the link and anything retiring.

A pass holds while notBefore ≤ now < notAfter, by the workspace's clock as by the
relay's. The link asks for a new one with a `needs-pass` event, which its
caller answers by getting one and calling `renew`: once the pass is 12 hours
old, when the relay says it is `expiring`, when it has ended, and when the
relay refuses it as ended, not Althar Cloud's, or revoked; and each hour
after, until one comes. A pass that has ended or that the relay refused
links no more; a refusal on the control stream is of the pass that relay
was last given. A renewal goes to the live link's relay at once, or as the
next link's control stream opens if it came while that link was being made,
and `renewed` is told only once it has gone. A renewal that hasn't started
waits: the workspace links with the newest pass that holds now, and moves to the
renewal, giving it to the relay, as it starts. A pass's `kid` is opaque, any
printable ASCII up to 256 characters, as a self-hosted relay's signer may
choose. The relay key is
refused if its public half is not a point on the curve or is one of small
order (`relay/ed25519.ts`, the same test as Althar Cloud's), as a signature under
such a key proves nothing.

