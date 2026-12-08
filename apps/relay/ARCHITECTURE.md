# althar-relay — Architecture

**Owner:** repository maintainers. One node of Althar's relay: a blind pipe between a client and a home that can't accept connections, as [PROTOCOL.md](PROTOCOL.md) specifies. The repository's [engineering target](../../ARCHITECTURE.md) applies. The relay holds no key that can read what it carries: the client's TLS runs to the home, pinned to the home's certificate. What it does hold is authority over routing, so everything below is about refusing what isn't allowed, bounding what strangers can make it do, and failing in a way that tells a client nothing but "can't be reached".

## Modules

| Module | What it does |
| --- | --- |
| `names` | Server names: `link.<region>.<domain>`, and `h-<home>.<region>.<domain>` and `w-<home>.<region>.<domain>`, a home's two doors (its API, its workers), any case, trailing dot or not. |
| `client_hello` | The ClientHello, reassembled from at most 64 records into at most 16 KiB and parsed by RFC 8446 §4.1.2: exactly one `host_name`, the ALPN list. Sans-IO, so every input can be tried without a socket. |
| `proxy` | PROXY protocol v2: TCP over IPv4 or IPv6, or `LOCAL`; TLVs checked for shape and skipped. Address ranges for `proxy_protocol_from`. |
| `canonical` | Canonical JSON exactly as JavaScript writes it: keys by UTF-16 code unit, `JSON.stringify`'s strings and numbers. |
| `edwards`, `keys` | Ed25519 keys and signatures, verified strictly: keys and `R` decoded by RFC 8032 and refused when of small order, `S` below the group's order, then `ring` checks the equation. |
| `time` | Timestamps exactly as `toISOString` writes them; the clock passes and bundles are read against. |
| `pass` | The relay pass, read strictly and checked in §3.2's order. |
| `trust` | Trust bundles: the root's signature, higher `seq` only, stored before use, loaded at start. |
| `fetch` | The bundle over HTTPS every 30 s. |
| `frames` | The link's length-prefixed JSON frames and their messages. |
| `limits` | Token buckets by key in bounded tables; a throughput limit per stream. |
| `h2io` | An HTTP/2 stream as a byte pipe, within flow control both ways. |
| `splice` | A client joined to its home: the ClientHello first, then both ways, each direction half-closing on its own. |
| `link` | A home's link from TLS to close: hello, welcome, HTTP/2 as the client, the control stream, liveness, the pass's window, renewal, revocation, displacement, draining. |
| `router` | Which node holds a home: this node's links, peers' announcements, look-up answers. |
| `mesh` | Between nodes: announce, look up, forward, over mutual TLS and HTTP/2. |
| `listener` | The public port: PROXY header, ClientHello, routing by name, the alerts. |
| `admin`, `metrics` | `/metrics`, `/healthz`, `/readyz` on a private port; counters and gauges as atomics with fixed labels. |
| `drain` | The node's phases: serving, leaving, draining, stopped. |
| `config`, `tls`, `node`, `main` | The TOML file, TLS material, the node's state and tasks, the binary. |

Dependencies point one way: the parsers and checks (`names` to `trust`) know nothing of sockets; the data path (`limits`, `h2io`, `splice`) knows nothing of the protocol's objects; `link`, `mesh`, `listener` and `node` put them together. Everything a test needs to drive a node in-process is public: `node::prepare` and `node::start` run a node on listeners the caller bound, with any `Clock`.

## How a connection goes

```mermaid
flowchart LR
  Client -->|PROXY v2, ClientHello| Listener
  Home -->|TLS 1.3, althar-link/1| Listener
  Listener -->|link.region| Link[link: hello, welcome, HTTP/2 as client]
  Listener -->|h-home.region, w-home.region| Route{router}
  Route -->|here| Stream[CONNECT on the home's link]
  Route -->|on a peer| Mesh[CONNECT over the mesh] --> PeerNode[peer node] --> Stream2[CONNECT on its link]
  Route -->|nowhere| Alert[unrecognized_name]
```

1. **Accept.** The public listener takes the connection if fewer than `max_connections` are open. With `proxy_protocol = "required"` it reads the PROXY header, then the ClientHello, both within `client_hello_seconds` together, reading no byte past the records that carry the ClientHello. Until the ClientHello is read, and for a link until its hello is decided, the connection counts against its client's address, which may have `handshakes_per_address` at once.
2. **Route by name.** A name not in this node's region, or not of either form, is answered `unrecognized_name` while the client's `unrecognized` limit allows, then closed in silence. The link's name goes to `link`; a home's name, for either door, to passthrough.
3. **Link.** The link's ALPN is checked from the ClientHello already read, before any handshake. rustls then terminates TLS 1.3, fed the ClientHello again through `tls::Prefixed`. The hello is checked and the link takes its place under `max_links`; the home gets `welcome` or `refused`. HTTP/2 starts with the relay as the client, the control stream opens, and only then is the link registered with the router and announced to peers, unless a newer link for the home, here or on a peer, holds it by then: the link is then told `displaced` and closed, never routed to.
4. **Passthrough.** ALPN must be absent or only `h2` and `http/1.1`. The client's limit across homes is taken, the router says where the home is (asking peers if it doesn't know), the client's limit for that home is taken, and a stream opens: `CONNECT` on the home's link with `althar-client` and `althar-relay-node`, or over the mesh to the node that holds it, to the name of the door the client asked for (`h-` or `w-`); limits and routing go by the home alone. On `200` the ClientHello is sent first and the two are spliced; on anything else the client's connection is closed.
5. **Splice.** Bytes are copied both ways in 16 KiB pieces, each direction within its throughput limit. A side's end half-closes the other; a failure, an idle stream or the link closing aborts both, with TCP `RST` and HTTP/2 `RST_STREAM CANCEL`, so a cut connection never reads as a finished one.

## State

| State | Owner | Lifetime and bounds |
| --- | --- | --- |
| The trust bundle | `trust::Trust` | One, replaced only by a newer one, written to `trust.state` first (temporary file, `fsync`, rename, folder `fsync`). Read back at start. A `watch` channel tells live links. |
| Links | `router` (`own`) and each link's task | One per home; at most `max_links`, counting links welcomed and still starting. |
| Connections before their ClientHello | `limits::Concurrency` | A count per client address, kept only while it has connections: at most `handshakes_per_address` each, so at most `max_connections` in all. The mesh port's handshakes, 4 per address. |
| Peers' announcements | `router` (`announced`) | At most 1,000,000; each is dropped when the peer's connection it came on closes. |
| Look-up answers | `router` (`answers`) | 10 s each; at most 65,536, expired ones swept when full. |
| Limiters' buckets | `limits::Limiter` | `limiter_keys` per limiter, in 16 shards; full buckets swept every 30 s and when a shard is full, and the longest untouched evicted if that makes no room. |
| Peer connections | `mesh` | One outbound per configured peer; up to 256 inbound connections being served. |

Nothing else outlives a connection. A restart loses links (homes relink with backoff), announcements (peers re-announce their links when the connection comes back) and limiters' state; it keeps the trust bundle.

## Trust boundaries

- **Clients** are strangers. Everything they send before a home answers is parsed strictly, bounded and rate-limited: PROXY headers only from `proxy_protocol_from`, a few connections per address until their ClientHello, the ClientHello within its size and time, the name and ALPN checked before any routing. Past the ClientHello nothing is read: it's TLS for the home.
- **Homes** are authenticated by their pass and their proof, and then trusted only as far as the pass goes: one home, the regions it lists, until `notAfter`. What a home sends after the welcome is still bounded: frames to 64 KiB, header blocks to 16 KiB, control messages to 120 a minute, renewals checked no more than every 10 s (the newest waiting its turn), a stream's receive window to 1 MiB.
- **Peers** are the operator's own nodes, known by mesh certificates from a private authority and by name. An announcement must name the peer that sends it, a look-up answer must be the answering peer's own, and a forwarded connection is never forwarded again. Their bodies are still bounded to 4 KiB.
- **Althar Cloud** signs passes and bundles with keys the root vouches for. The relay trusts the root alone; the trust URL's TLS only keeps the fetch private. A compromised URL can withhold bundles (the node keeps its last one, which lapses in 7 days) but not forge or roll them back.

## When things fail

| Failure | What happens |
| --- | --- |
| A malformed ClientHello or PROXY header, or none in time | Closed without a reply. |
| A link refused | The home gets `refused` with the first reason that applies (§3.2's order, `busy` last), then a TLS `close_notify`. |
| A link's PINGs unanswered for two intervals | The link is closed; clients mid-connect fail and retry. |
| A pass reaching `notAfter` with no renewal | `refused` `expired` as a last control frame, then close. `expiring` was sent six hours before. |
| A new bundle revoking a linked home or pass, or dropping its signing key | `refused` `revoked` or `pass` at once. |
| The trust bundle lapsing | New links are refused `trust`; links already up stay. |
| The trust URL failing | Logged once, retried every 30 s; the held bundle stays in use until it lapses. |
| A bundle that can't be written to disk | Not used. |
| A peer unreachable | Retried with jittered backoff to 10 s; look-ups and forwards skip it; its announcements are dropped. |
| A peer answering 404 for a home it announced | Its claim is forgotten and the client answered `unrecognized_name`, as for any absent home. |
| A home's stream refused (`429`, `503`) or not answered in 10 s | The client's TCP connection is closed. |
| A splice side failing or idling 15 minutes | Both sides aborted. |
| The stored bundle unreadable or not the root's at start | Logged as an error; the node starts with none and waits for a fetch. |

Every wait on a peer has a deadline: the ClientHello (5 s), a link's hello and welcome, its HTTP/2 start and its control stream (10 s each), a stream's `200` (10 s), a look-up (2 s), an announcement and a peer's handshake (5 s), a trust fetch (10 s), an alert (1 s), an admin connection (30 s). A live link is held to its PINGs, a splice to its idle time.

## What each limit protects

| Limit | Default | Protects against |
| --- | --- | --- |
| New client connections per home and client address | 20 a minute, bursts of 10 | One client hammering one home: the home's own devices still get in. |
| New client connections per client address | 120 a minute, bursts of 120 | One client sweeping many names, and the look-ups at peers that unknown names cause. |
| `unrecognized_name` answers per client address | 30 a minute, bursts of 30, then silence | Using the node to test which homes are online faster than the limits allow (§10). |
| Link attempts per address | 30 a minute, bursts of 10 | Strangers making the node do TLS handshakes and signature checks. |
| Connections per address before their ClientHello | 16 | A stranger holding sockets open to fill `max_connections`. Each address is counted apart, so a home's own devices still get in; filling a node takes `max_connections / 16` addresses. A link's connection is counted until its hello is decided. Not in the protocol. |
| Open client streams per home | 255 | One home's clients holding all of a node's memory and tasks. The protocol's 256 are the home's, and include its control stream. |
| Throughput per client stream | 8 MB/s each way | One stream taking a node's bandwidth. |
| Idle client stream | 15 minutes | Connections left open by clients that went away without closing. |
| ClientHello | 5 s | Slow-loris connections holding the listener's slots. |
| Link hello and welcome | 10 s | The same, for links. |
| `max_connections` | 50,000 | File descriptors and memory: past it, new connections are closed at once. Links count. |
| `max_links` | 20,000 | Memory: each link can have 16 MiB in flight from its home. Past it, links are refused `busy`. |
| `limiter_keys` | 100,000 per limiter | Memory under attack from many addresses. When a limiter is full of buckets in use, the one longest untouched is evicted: an address evicted early can start again with a full bucket, but no client is locked out because others filled the table. |
| Control messages per link | 120 a minute | A home making the node parse frames without end. |

IPv6 clients are limited by their /64, the block one subscriber usually gets; otherwise one machine could take a new bucket per address. A rate given as "so many a minute" without a burst (the protocol's 120 and 30) gets a burst of the same number, which is what a fixed one-minute window would allow.

## Decisions the protocol leaves open

- **Strict passes, lenient bundles.** A pass with a field the relay doesn't know is refused (`pass`): an unknown field may narrow what the pass allows, and a home is better refused than half-understood. A bundle's unknown fields are ignored, as Althar Cloud asked, so it can add `revoked.keys` without taking relays down; its signature is checked over the JSON as received, unknown fields included. In both, a known field appearing twice is refused, so no two readers can see different objects.
- **Times** are read in `toISOString`'s form, `YYYY-MM-DDTHH:MM:SS.sssZ`, or the same without milliseconds (§3.1), and always written with them. Windows include their start and exclude their end: a pass is valid from `notBefore` until just before `notAfter`; a signing key covers passes issued from its `from` until just before its `until`; a bundle authorizes links from its `issuedAt` until its `expiresAt`, or seven days after its `issuedAt` if that's sooner. No leeway is added anywhere.
- **A bundle issued ahead of the node's clock** is refused, not kept for later: kept, it would replace the bundle in force with one not yet in force, and every new link would be refused until then. It is fetched again in 30 seconds and taken once it's in force (`trust_fetches_total{result="early"}`).
- **Not yet valid** reads as `pass`: there's no reason of its own.
- **`kid`** is only looked up, bounded to 256 bytes so a log line stays a line.
- **Small-order keys and signatures** are refused, and `S` must be canonical; see `keys`.
- **Serials** are read as homes read them: a decimal of at most 20 digits with no leading zero, so one pass has one spelling and a revocation can't miss it by a zero. A pass with any other serial is `refused` `pass`. Revocation lists may hold any decimal: an entry no pass can match is harmless.
- **The hello.** A hello frame that isn't JSON, or of another `type`, closes the link without a reply; a hello whose pass is malformed is `refused` `pass`. `busy` is checked last, so only an authenticated home learns a node is full; a home linking again isn't refused `busy`, since its new link replaces its old. A node that is leaving (from `SIGTERM` on) refuses new links `busy`: it would tell them `draining` within seconds, which a home counts as a lost link. Clients are still taken in the grace period.
- **The link's own ALPN** is checked from the ClientHello before TLS: offering no ALPN, or not `althar-link/1`, is answered `no_application_protocol`.
- **Renewals** are checked as a hello's pass is, for the same home and key. One that fails is ignored, and the link ends with its old pass, except a revoked one, which ends it at once. One issued before the pass held is ignored. A renewed pass that also ends within six hours is announced `expiring` again. One that comes within 10 s of the last waits until they have passed, and a newer one replaces it while it waits.
- **A home ending its control stream** ends its link.
- **`displaced`'s `at`** is the newer link's epoch, written as a timestamp in `toISOString`'s form.
- **Epochs** are the node's clock in milliseconds, but never less than one past the last epoch it gave, so two links on one node are always ordered. Ties between nodes break on the link id.
- **The newest link wins whenever it comes up.** A link is weighed against this node's link for its home and every peer's claim, under one lock, when it registers. One that a newer link has beaten by then, because the newer one's control stream opened first or a peer announced it, is never routed to: it is told `displaced`, logged as a security event, and closed.
- **Displacement of a draining link** takes it out of the routes without telling the home `displaced`: it was told `draining`, so its home linking elsewhere is expected, and `displaced` would tell its person a key was copied. A link that was told `draining` is never told `displaced`.
- **Last words before the end.** `refused` and `displaced` go out on the control stream with `END_STREAM`, and the stream stays open, and the connection up, until the home ends the control stream or the connection, or a second passes: HTTP/2 drops queued data once no stream is left, and would let GOAWAY overtake it. Only then is the connection dropped. `draining` goes out on its own; the link stays up while its client streams finish and closes once the last has, or when its home leaves, held the same second for its home to hear. A link that comes up while its node drains is told `draining` at once.
- **`pingSeconds`** is the PING interval in whole seconds, kept within the 1 to 300 homes accept.
- **Forwarded streams** carry `althar-relay-node` naming the node the client reached, which the receiving node takes from the forwarding peer's certificate, since §7's `CONNECT` doesn't carry it.
- **Peers answer** look-ups from their own links only, and a draining node answers look-ups `404` and forwarded connections `503`.
- **Readiness** doesn't depend on trust: a node without a bundle still serves its links and forwards clients to peers.
- **The drain timeout** is counted from when the node stops taking connections, so a node stops at most `drain_grace` + `drain_timeout` after `SIGTERM`, sooner once no link, link still starting, or stream is left.
- **PROXY `LOCAL`**, a balancer's own connection, names no client, so there is no one to limit or to name to a home: it is closed.
- **The trust fetch** speaks TLS 1.3 only, follows no redirects and reads at most 4 MiB.

## Where this differs from the protocol, and why

- **GOAWAY when draining.** The `h2` crate can't send GOAWAY from the client side while streams are open, and the relay is the client. A draining node sends `draining`, opens no new streams on the link, and closes the link itself once its last client stream has ended. At `drain_timeout` whatever is left is closed.
- **Both addresses on displacement.** A node logs both links' addresses when both are its own. When the newer link is on a peer, the announcement names the node and link but not the address, so the log has this node's link's address and the peer's link id, which the peer logged with its address when the link came up.
- **Links going away aren't announced.** A peer's claim to a home stays until a forwarded connection gets `404`, the peer's connection it was announced on drops, or a newer announcement replaces it. A claim announced again on a newer connection, as a peer does when it reconnects, moves to that one, so an old connection closing late takes nothing current with it.

## Performance

A node does almost no work per byte: 16 KiB reads and writes, a token bucket, and an atomic add per piece. Per link: two Ed25519 checks at the hello and, on a new bundle, a hash look-up for revocation (the signature is checked again only if the bundle's key for its `kid` changed). Small-order checks are field arithmetic written for clarity, about a hundred microseconds a key, done once per key read. HTTP/2 windows are the protocol's: 1 MiB a stream carries 10 MB/s over a 100 ms round trip. The integration tests carry 32 MiB both ways through a node, debug build, in under two seconds.

## Checks

`.github/workflows/relay.yml` runs `cargo fmt`, `cargo clippy -p althar-relay --all-targets -D warnings`, and the tests under `cargo llvm-cov -p althar-relay --all-targets`, which builds the binary and example and fails under 90% of the crate's lines, on changes to this crate, the Cargo files, the toolchain or the workflow. The fuzz targets in `fuzz/` run by hand, on nightly.

**Gaps.** Branch coverage isn't measured: llvm-cov's needs a nightly compiler, so regions stand in for branches: the tests reach about 93% of the regions and 95% of the lines. What the tests don't reach is mostly what a peer's or a home's connection failing midway does, in `mesh.rs`, `link.rs` and `node.rs`. The fuzz targets don't run in CI. A load test of a node with thousands of links hasn't been written.

## Beside the worker relay

`packages/worker-protocol` has its own relay: a TypeScript WebSocket gateway that pairs a home's and a worker's connections by route id, for workers that can't reach their home directly. It is a different trust model (tokens per route, both ends dialling out) and a different transport. This relay carries a home's workers too, by the home's `w-` name (PROTOCOL.md §1 and §9): a worker reaches its home as a client does, with its mutual TLS running end to end to the home. Nothing here depends on that package.
