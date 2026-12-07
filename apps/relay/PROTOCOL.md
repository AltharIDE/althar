# Althar relay protocol, version 1

The relay lets a phone, or another computer, reach a home behind a router or a
firewall without an open port or a VPN. It is a blind pipe: the client's TLS
session runs end to end to the home and is pinned to the home's key, so the
relay never holds a key that can read or change what it carries. This file is
the contract the relay (`apps/relay`, Rust), the home's link (`@althar/transport-node`
and the runtime) and Althar Cloud (which signs passes and trust bundles) are
built and tested against. `MUST`, `MUST NOT` and `SHOULD` are as in RFC 2119.

## 1. Names

The relay serves one DNS zone, `<domain>`: `althar-relay.net` in production, a
registrable domain of its own and never a name under `althar.ai`, so nothing
reached through it can obtain a certificate or set a cookie for Althar's own
sites. The zone carries CAA records allowing only `dns-01` validation by
Althar's own ACME account.

| Name | What it is | Resolved by |
| --- | --- | --- |
| `<region>.<domain>` | The region's nodes (one A/AAAA record each, TTL 30 s, health-checked) | Phones and homes |
| `link.<region>.<domain>` | The name a home's link uses in TLS (SNI); the relay holds a public certificate for it | Never resolved: SNI only |
| `h-<home>.<region>.<domain>` | One home's name, in TLS (SNI) only: its API, for phones and windows | Never resolved: SNI only |
| `w-<home>.<region>.<domain>` | The same home's name for its workers, in TLS (SNI) only | Never resolved: SNI only |

- `<region>` is `eu` or `na` (lower-case letters, 2 to 8).
- `<home>` is the home id's 32 lower-case hex digits: home `home_0f3a…` is
  `h-0f3a…`, and `w-0f3a…` for its workers. The home's own id is the one used
  everywhere; Althar Cloud adopts it when the home registers.
- The two names are two doors on the same home, behind the same link and the
  same pass: `h-` for its API (section 9), `w-` for its workers, which reach
  it over gRPC with mutual TLS. The relay treats them alike but for the name it
  passes on (section 3.5); the home decides which door a stream is for.
- A client MUST connect to `<region>.<domain>` and put the home's name only in
  the TLS server name. Per-home names never appear in DNS, so a resolver or a
  network learns no home id from a lookup.
- A self-hosted relay uses its own `<domain>` and its own trust root (section 6).

## 2. The listener

A node listens on TCP 443 for both clients and links.

1. **PROXY protocol.** With `proxy_protocol = "required"`, every connection
   MUST start with a PROXY protocol v2 header, which gives the client's
   address, and come from one of the balancer's addresses the operator lists
   (`proxy_protocol_from`, which `"required"` can't go without); anything else
   is closed, a `LOCAL` header too. With `"off"` (no load balancer in front),
   none is read and the socket's peer address is the client's.
2. **ClientHello.** The node reads TLS records until it holds the whole
   ClientHello: at most 16 KiB of handshake message, within 5 seconds. It
   parses the record and handshake layers strictly (RFC 8446 §4.1.2) and
   extracts the server name (exactly one `host_name`) and the ALPN list.
   Anything malformed is closed without a reply.
3. **Routing by name.**
   - `link.<region>.<domain>`, with this node's region: the node terminates TLS
     (section 3).
   - `h-<home>.<region>.<domain>` or `w-<home>.<region>.<domain>`, with this
     node's region: passthrough (section 4).
   - Anything else, or a name in another region: the node answers with a fatal
     TLS alert `unrecognized_name` (112) and closes.
4. **ALPN on passthrough.** A client MAY offer no ALPN, or any of `http/1.1`
   and `h2`. Any other protocol (for example `acme-tls/1`) is refused with a
   fatal alert `no_application_protocol` (120). This keeps the relay from
   carrying anything but the home's HTTPS, and from answering a certificate
   authority's TLS-ALPN-01 challenge. A home serves HTTP/1.1 only, so a client
   that offers ALPN MUST include `http/1.1`; the relay lets `h2` through for a
   later home.

Clients MUST NOT read meaning into an alert: it is unauthenticated and
anyone on the path could forge it. Every relay failure reads as "can't be
reached right now".

## 3. The link

A home that may be reached holds one link: TLS 1.3 to `link.<region>.<domain>`
with ALPN `althar-link/1`, which the relay terminates with its public
certificate. Anything but TLS 1.3 or that ALPN is refused.

### 3.1 Frames

Before HTTP/2 starts, and on the control stream, both sides speak in frames:
a four-byte big-endian length, then that many bytes of UTF-8 JSON. A frame
MUST be at most 65,536 bytes. A frame that's too long, malformed or of an
unknown `type` closes the link (on the control stream, unknown types are
ignored, so either side can add messages). Unknown fields are ignored in
frames and in trust bundles, so either can grow. A pass is the exception: one
with a field the relay doesn't know is refused (`pass`), because a new field
could narrow what the pass allows. A field is added to passes with a new `v`,
or once every relay reads it.

Fields have one form wherever they appear, and anything else makes its frame
malformed:

| Field | Form |
| --- | --- |
| An instant (`notAfter`, `at`, a pass's or a bundle's times) | `YYYY-MM-DDTHH:MM:SSZ` or `YYYY-MM-DDTHH:MM:SS.sssZ`, in UTC |
| A node (`node`, `althar-relay-node`) | `[A-Za-z0-9._-]{1,64}` |
| A pass's `serial` | Decimal, no leading zero, at most 20 digits |
| `pingSeconds` | An integer from 1 to 300 |
| `software` | Optional. The relay keeps at most 64 printable characters of it, for logs |

HTTP/2 header lists on the link stay under 16 KiB (`MAX_HEADER_LIST_SIZE`).

### 3.2 Hello and welcome

Immediately after the TLS handshake, the home sends the 14 bytes
`ALTHAR-LINK/1\n` and one frame:

```json
{ "type": "hello", "protocols": [1], "pass": { … }, "proof": "<base64url>", "software": "althar 0.11.0" }
```

- `pass` is the home's signed relay pass (section 5).
- `proof` is the unpadded base64url Ed25519 signature, by the pass's key, over
  the bytes `althar.relay-link.v1\n` followed by 32 bytes of TLS keying
  material exported with label `EXPORTER-althar-relay-link` and no context
  (RFC 8446 §7.5). In TLS 1.3 no context and an empty context are the same
  value, so a library that insists on a context is given an empty one. The
  proof is bound to this TLS session: it can't be replayed on another
  connection, and no challenge round trip is needed.

The relay checks, in order: the protocol range includes 1; the pass's
signature, `kid` and window against its trust bundle (section 5); the pass
isn't revoked; this node's region is in `pass.regions`; the proof. It answers
with one frame:

```json
{ "type": "welcome", "protocol": 1, "link": "lnk_<32 hex>", "node": "eu-2", "pingSeconds": 15 }
```

or `{ "type": "refused", "reason": "<reason>" }` and closes. Reasons:
`protocol`, `pass`, `expired`, `revoked`, `region`, `proof`, `trust`
(this node's trust bundle has lapsed), `busy` (the node is full or leaving).
A pass not valid yet is refused as `pass`. A home SHOULD NOT relink
sooner than its backoff after a refusal. After `pass`, `expired` or `revoked`
it asks Althar Cloud for a new pass at once, and it MUST NOT link with the
refused pass again.

### 3.3 HTTP/2, with the roles turned round

After the welcome, the link carries HTTP/2 (RFC 9113) with the **relay as
the client** (it sends the connection preface and opens every stream) and the
**home as the server**. Settings: the home sends `ENABLE_PUSH = 0`,
`MAX_CONCURRENT_STREAMS = 256`, `INITIAL_WINDOW_SIZE = 1 MiB`; both sides
raise the connection window to 16 MiB. A stream's window is sized for a home
far from its region: 1 MiB over a 100 ms round trip carries 10 MB/s. The
control stream counts among the 256, so a link carries at most 255 clients.

### 3.4 The control stream

The relay's first stream, opened at once after the welcome, is `CONNECT` with
`:authority` `control.althar-link:0`. The home answers `200`, and drops a link
that has no control stream 10 seconds after its welcome. Then both sides send
frames on it:

| From | `type` | Fields | Meaning |
| --- | --- | --- | --- |
| home | `pass` | `pass` | A renewed pass for the same home and key; the relay replaces the one it holds |
| relay | `expiring` | `notAfter` | The pass ends within 6 hours and no renewal has arrived |
| relay | `draining` | | This node is going away: link again elsewhere now |
| relay | `displaced` | `at`: the newer link's epoch, as an instant | A newer link for this home has authenticated; this one closes |
| relay | `refused` | `reason` | The link closes, for a reason of section 3.2 (`expired`, `revoked`, `pass`) |

`draining`, `displaced` and `refused` end a link. The relay sends the message
on the control stream and keeps the connection open until the home has had it:
until the home ends the control stream, or a second has passed. It never ends
a link with an HTTP/2 `GOAWAY` or a closed connection alone. HTTP/2 can put
its own frames ahead of queued data, so a home reads no reason into `GOAWAY`
or a close: it waits up to 2 seconds for the message, then treats the link as
lost. A link's first ending stands: a node doesn't send `displaced` on a link
it has told `draining`, and a home ignores one that comes. A home that ends
its control stream ends its link.

### 3.5 Client streams

For each client connection, the relay opens `CONNECT` with `:authority`
`h-<home>.<region>.<domain>:443` or `w-<home>.<region>.<domain>:443`, the name
the client asked for (its door), in the link's region, and
these headers, both required:

- `althar-client`: the client's address, IPv4 dotted or IPv6, as the relay
  sees it. The home treats it as asserted by the relay, for limits and logs,
  never as proof of anything.
- `althar-relay-node`: the node the client reached.

The home answers `200` to take the connection, `429` when this client is over
its limits, `503` when it is full, `400` when a header is missing or
malformed, or `404` for any other authority. The relay treats every answer
but `200` alike. After `200`, DATA frames carry the
client's TLS bytes both ways, starting with the ClientHello the relay already
read. `END_STREAM` half-closes a direction; `RST_STREAM` (`CANCEL`) aborts.
When the home refuses, the relay closes the client's TCP connection.

### 3.6 Liveness

Each side sends an HTTP/2 PING every `pingSeconds` (15). A side that has
seen no PING acknowledgement for two intervals (30 seconds) treats the link as
dead and closes it. The relay then routes no client to it; a client that was
mid-connect fails and retries.

### 3.7 Passes on a live link

The relay checks the pass's `notAfter` while the link is up. Six hours
before it, it sends `expiring`; at it, unless a `pass` message has arrived,
it closes the link with the `refused` reason `expired`, sent as a final
control frame. When a new trust bundle refuses a live link's pass (section
6), the node closes that link at once with `refused`: `revoked` for a home or
serial listed as revoked, `pass` for a signing key no longer listed.

### 3.8 One link per home

The newest authenticated link wins. When a link authenticates, its node
records `(home, link, epoch)` with the epoch in milliseconds, and announces it
to its peers (section 7); any node holding an older link for that home sends
`displaced` and closes it. Equal epochs are ordered by link id, the greater
winning, and nodes keep their clocks with NTP, since a node whose clock runs
behind could let an older link win. A displaced home MUST NOT relink for 60
seconds and SHOULD tell its person: two homes holding one relay key means the
key was copied. The node that closes the older link logs it as a security
event: that link, its address, and the newer link's id and node.

### 3.9 Backoff and draining

A home relinks after a lost link with full-jitter backoff: a random delay up
to 1 s, doubling to at most 60 s. The backoff resets after a link has been up
for 60 seconds, and on `draining`. A draining node first fails its readiness
check and, after `drain_grace` (20 s, so DNS and any balancer have stopped
sending to it), stops taking connections and sends `draining` on every link.
It opens no new streams on a drained link, refuses new links (`busy`), and
closes each link once its streams have ended or its home has left. At
`drain_timeout` (60 s from when it stopped taking connections, so 80 s at
most in all) it closes what's left.
A home that was told `draining` avoids that node's address for 5 minutes, and
keeps the drained link open for the clients still on it until the node closes
it (a home keeps at most 4 such links). A link told `draining` within 10
seconds of its welcome counts as lost for backoff, so a node that drains every
link at once can't hold its homes in a tight loop.

## 4. Passthrough

A client's connection to `h-<home>…` or `w-<home>…` is joined to a stream on that home's
link: the node opens the stream on its own link if it holds one, or forwards
the connection to the node that does (section 7). If no node holds a link for
the home, the node answers `unrecognized_name`, like an unknown name, so an
absent home and a home that never existed look the same. Bytes are copied
both ways until either side closes. Nothing is decrypted, recorded or
inspected past the ClientHello.

## 5. The relay pass

A pass is Althar Cloud's statement that a home may hold its relay name.

```json
{
  "pass": {
    "v": 1,
    "home": "home_<32 hex>",
    "key": "<base64url of the 32-byte Ed25519 public key>",
    "owner": { "kind": "organization", "id": "org_<32 hex>" },
    "regions": ["eu"],
    "serial": "<decimal, unique per pass>",
    "issuedAt": "2026-11-30T14:20:00.000Z",
    "notBefore": "2026-11-30T14:15:00.000Z",
    "notAfter": "2026-12-03T14:20:00.000Z"
  },
  "kid": "rk_<32 hex>",
  "sig": "<base64url>"
}
```

- `sig` is the unpadded base64url Ed25519 signature, by the signing key `kid`
  names, over the UTF-8 bytes `althar.relay-pass.v1\n` followed by
  `canonical(pass)`: JSON with object keys sorted by UTF-16 code unit, no
  whitespace, strings and numbers as `JSON.stringify` writes them (the same
  encoding as `@althar/access`'s signed access lists).
- `owner.kind` is `organization` or `person` (`act_` id).
- `regions` lists where the home may link, in the order its clients try them:
  the organization's region, then the other one, unless the organization keeps
  its traffic in its region and lists one alone. Choosing that revokes the
  passes that name another region, so its homes relink in its region.
- A pass is valid from `notBefore` up to, not including, `notAfter`. Every
  window in this protocol includes its start and excludes its end.
- `kid` is opaque: a relay compares it for equality and reads nothing into its
  form (`rk_<32 hex>` is Althar Cloud's choice). The key it names must have
  been valid when the pass was issued: `from <= issuedAt < until`, as in
  section 6.
- A pass lasts 72 hours and the home renews it every 12 hours, when the relay
  says `expiring`, and when a relay refuses it. It renews with its own Althar
  Cloud credential, never with the relay key, so a copied relay key can't
  renew itself. The 72 hours let links survive a long outage of Althar Cloud;
  revocation (section 6) is what removes a home quickly.
- The relay key's private half stays on the home, in the system's keychain
  where there is one.

**Ed25519, strictly.** Every signature in this protocol (passes, bundles, the
link's proof) is verified as RFC 8032 §5.1.7 says, with `S` below the group
order and both encodings canonical, and refused when the public key or `R` is
a point of small order. Althar Cloud refuses such a key when a home registers
it, and the home refuses it as a relay key.

## 6. Trust

A node trusts exactly one **root key**, configured by its operator (Althar's
production root, or a self-hosted relay's own). The root signs **trust
bundles**:

```json
{
  "bundle": {
    "v": 1,
    "seq": 1842,
    "issuedAt": "…", "expiresAt": "…",
    "keys": [{ "kid": "rk_…", "key": "<base64url>", "from": "…", "until": "…" }],
    "revoked": { "homes": ["home_…"], "serials": ["…"] }
  },
  "sig": "<base64url>"
}
```

- `sig` is the root's Ed25519 signature over `althar.relay-trust.v1\n`
  followed by `canonical(bundle)`.
- `keys` are the pass-signing keys a pass's `kid` may name, each valid for
  passes issued in its window, `from <= issuedAt < until`. A rotation lists
  the old and new keys together for at least 72 hours, the passes' lifetime. A
  key that may have leaked is left out of the next bundle at once, so every
  pass it signed is refused and its homes renew under another.
- `revoked.homes` refuses every pass for a home: a removed computer, or a plan
  that lapsed. `revoked.serials` refuses single passes: a key rotation on the
  home. Each stays listed for as long as a pass it refuses could still be
  taken (its `notAfter`, plus a few minutes for clocks), then drops out.
- A bundle is in force from `issuedAt` up to, not including, `expiresAt`, and
  for 7 days from `issuedAt` at most, whatever `expiresAt` says.
- A node fetches the bundle from its configured URL every 30 seconds, accepts
  only a higher `seq` with a valid signature that is in force now (one issued
  ahead of its clock is left until it is), and writes it atomically to disk
  before using it. It loads the stored bundle on start, so a restart never
  forgets a revocation. With no bundle in force, a node refuses new links
  (`trust`) and keeps serving the links it has.
- `seq` only grows. Bundles are numbered one at a time, and a bundle lists
  every change made before it was numbered. If Althar Cloud's database is ever
  restored from a backup, its head is first set above the highest `seq` any
  relay may hold (the highest published, plus a margin), or nodes refuse every
  bundle until the count catches up.

## 7. Between nodes

Nodes of a region reach each other on a private port (8443) over TLS 1.3 with
both sides presenting certificates from the relay's private certificate
authority. Over HTTP/2:

| Request | Meaning |
| --- | --- |
| `POST /v1/links` `{home, link, node, epoch}` | A link authenticated here; displace older ones |
| `GET /v1/homes/<hex>` → `200 {node, link, epoch}` or `404` | Who holds this home |
| `CONNECT h-<home>.<region>.<domain>:443` (or `w-<home>…`) with `althar-client` | Carry a client connection to the node that holds the home, for the door it asked for; the first DATA is the ClientHello |

A node looks a home up in its own links first, then in what peers announced,
then asks every peer at once and caches the answer for 10 seconds. Peers come
from configuration. A region of a few nodes needs no database.

- A forwarded `CONNECT` carries no `althar-relay-node`: the node that takes it
  names the forwarding peer, by its certificate, to the home.
- A link's end isn't announced. A peer's claim to a home lasts until a
  connection forwarded on it is answered `404` (the asking node then forgets
  the claim and answers the client `unrecognized_name`), or until the
  connection to that peer drops.

## 8. Limits

All are configuration, with these defaults. Limits that apply before the home
has authenticated anyone are keyed by the client's address, so one stranger
can't lock a home's own devices out. A client's address is its IPv4 address,
or its IPv6 address's /64.

| Limit | Default |
| --- | --- |
| New client connections per (home, client address) | 20 a minute, bursts of 10 |
| New client connections per client address, all homes | 120 a minute, bursts of 120 |
| `unrecognized_name` answers per client address | 30 a minute, bursts of 30, then silence |
| Link attempts per address | 30 a minute, bursts of 10 |
| Connections from one client address not yet past their ClientHello, or a link's hello | 16 at once |
| Control messages from a home | 120 a minute |
| Open client streams per home | 255 (the control stream is the 256th) |
| Throughput per client stream | 8 MB/s each way |
| A client stream with no bytes either way | closed after 15 minutes |
| ClientHello | 5 s |
| Link hello and welcome | 10 s |

A node also caps its connections, its links, the addresses its limiters
remember and the mesh's connections and streams, so no amount of traffic grows
its memory without bound. Its README lists them. A limiter that is full forgets
the address it heard from longest ago, rather than refusing new ones: a full
table never locks out a home's own devices.

## 9. What the home does with a relayed connection

The home runs relayed connections through the same TLS key and the same
authentication as its own listener, but they are not the same door:

- Only `POST /v1/connections/challenge` and the `GET /v1/api` WebSocket upgrade
  are served. Pairing, the approval pages, `/v1/info` and everything else
  answer `404`. Pairing happens on the home's own network, or later through a
  confirmation on a device already trusted; the relay never introduces a
  device.
- The TLS server name and `Host` must be one of the home's relay names.
- Limits are keyed by `althar-client`, an IPv6 address by its /64.
- The home tells its authenticated clients its relay names, in order, in
  `ConnectionInfo` and in new pairing codes, so devices paired before the
  relay was on learn them too.

A connection costs a client two TLS connections through the relay (the
challenge, then the WebSocket), each a TCP and TLS 1.3 handshake through it:
about six round trips, each over phone → node → home.

A stream for a `w-` name goes to the home's door for its workers instead, which
is its worker listener's own, unchanged:

- TLS is mutual, as on the home's worker port: the home presents its worker
  certificate, from its worker authority, and admits only a worker's
  certificate that authority issued. The TLS server name routes the stream and
  nothing more: a worker checks the home's certificate against the home's
  authority by the name it was enrolled with, not the relay name. ALPN is `h2`.
- Limits are keyed by `althar-client`, as for the API door, and count
  together with it against the home.
- A home that takes no workers answers a `w-` stream `404`.
- The home tells its connected workers its `w-` names, in order, so a worker
  away from the home's network tries them after the home's own addresses. A
  worker reached through the relay keeps its previews to a fraction of the
  stream's throughput, so a dev server's traffic can't crowd out its run.

## 10. What the relay keeps

Per connection it sees the home's name, the client's address, when it opened
and closed, and how many bytes passed. Logs keep the home id and byte counts
for 7 days and the client's address only while needed for abuse handling,
then drop it. The relay can tell whether a home is linked: anyone who knows a
home's id can learn whether its computer is online, at the rate the limits
allow.
