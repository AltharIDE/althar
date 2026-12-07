# Althar relay

The relay lets a phone, or another computer, reach an Althar home behind a router or a firewall, with no open port and no VPN. The home keeps one outbound connection to a relay node, its **link**. A client connects to the node with the home's name in TLS's server name, and the node joins the client's connection to a stream on that link. The client's TLS runs end to end to the home and is pinned to the home's certificate, so the relay carries bytes it can't read or change.

This crate is one relay node, `althar-relay`, in Rust. [PROTOCOL.md](PROTOCOL.md) is the contract it, the home and Althar Cloud are built against; [testdata/vectors.json](testdata/vectors.json) holds the keys and signed objects all three test with. How the node is put together, what it does when things fail, and the choices the protocol left open are in [ARCHITECTURE.md](ARCHITECTURE.md).

## Run one on this machine

You need the Rust toolchain the repository pins (`rust-toolchain.toml`). From the repository root:

```sh
cargo run -p althar-relay --example local -- /tmp/relay
cargo run -p althar-relay -- --config /tmp/relay/relay.toml
```

The example makes everything a node needs in `/tmp/relay`: a certificate authority and a certificate for `link.eu.relay.test`, a trust root and a pass-signing key, a trust bundle signed by that root, a pass for a new home with the home's relay key (`home.json`), and `relay.toml`, which listens on `127.0.0.1:4443` and puts the admin port on `127.0.0.1:9090`. Keys sit beside the configuration, so it's for trying things out only.

```sh
curl http://127.0.0.1:9090/readyz
curl http://127.0.0.1:9090/metrics
openssl s_client -connect 127.0.0.1:4443 -servername example.com   # tlsv1 unrecognized name
```

`Ctrl-C` drains the node as `SIGTERM` does; a second one stops it at once. `--check` reads the configuration and every file it names, then exits, so a deploy can test a new configuration before it restarts anything.

## Test it

```sh
cargo fmt --all -- --check
cargo clippy --locked -p althar-relay --all-targets -- -D warnings
cargo test --locked -p althar-relay
```

CI runs the tests under `cargo llvm-cov --locked -p althar-relay --all-targets --fail-under-lines 90` instead, which fails under 90% of the crate's lines (it needs cargo-llvm-cov and the toolchain's `llvm-tools`); `tests/binary.rs` runs the built binary, so `main.rs` counts too.

The unit tests sit beside the code and run against `testdata/vectors.json` where the protocol has vectors. `tests/` runs real nodes in-process on loopback, with certificates made for each test: a fake home that links with a pass signed by the vectors' key and serves its own TLS, and a client that reaches it through one node or two and checks the home's certificate by its pin. `RELAY_TEST_LOG=1` shows the nodes' logs when a test needs explaining. The whole suite takes about twelve seconds.

`fuzz/` holds cargo-fuzz targets for everything the node reads before anyone is authenticated: the ClientHello, the PROXY header, server names, and the link's frames and passes. It isn't in the workspace, as cargo-fuzz needs nightly:

```sh
cd apps/relay && cargo +nightly fuzz run client_hello
```

## Configure

One TOML file, read at start. A mistake stops the node with the setting named. Paths that aren't absolute are read from the file's folder.

```toml
domain = "althar-relay.net"          # the relay's own zone, never a name under althar.ai
region = "eu"                         # 2 to 8 lower-case letters
node = "eu-2"                         # this node's name: in welcome, to its peers, in its mesh certificate
proxy_protocol = "required"           # or "off" with no load balancer in front
proxy_protocol_from = ["10.0.0.0/8"]  # the balancer's addresses: required with "required"

[listen]
public = "[::]:443"                   # clients and links
mesh = "10.0.0.2:8443"                # other nodes; with a [mesh]
admin = "127.0.0.1:9090"              # metrics and health: keep it private

[tls]                                 # the public certificate for link.<region>.<domain>
certificate = "/etc/althar-relay/link.pem"
key = "/etc/althar-relay/link.key"

[trust]
root = "<the root's Ed25519 public key, base64url>"
url = "https://cloud.althar.ai/v1/relay/trust"   # optional: without it the stored bundle is all there is
state = "/var/lib/althar-relay/trust.json"        # where the newest bundle is kept
# ca = "..."                          # authorities for the URL in place of the public ones
# every_seconds = 30

[mesh]                                # optional: a region of more than one node
ca = "/etc/althar-relay/mesh-ca.pem"
certificate = "/etc/althar-relay/mesh.pem"       # for this node's name, for servers and clients
key = "/etc/althar-relay/mesh.key"
peers = [{ name = "eu-1", address = "10.0.0.1:8443" }, { name = "eu-3", address = "eu-3.internal:8443" }]

[limits]                              # every one optional; these are the defaults
client_per_home = { per_minute = 20, burst = 10 }
client = { per_minute = 120, burst = 120 }
unrecognized = { per_minute = 30, burst = 30 }
link_attempts = { per_minute = 30, burst = 10 }
streams_per_home = 255                # at most 255: a home's 256 streams include its control stream
handshakes_per_address = 16
stream_bytes_per_second = 8000000
stream_idle_seconds = 900
client_hello_seconds = 5
link_hello_seconds = 10
max_connections = 50000
max_links = 20000
limiter_keys = 100000

[drain]
grace_seconds = 20
timeout_seconds = 60

[log]
format = "json"                       # or "text"
level = "info"
client_addresses = false              # see "What the relay keeps" below
```

## Deploy

**DNS.** The zone is the relay's own registrable domain. Each region has one name, `<region>.<domain>`, with an A or AAAA record per node, a TTL of 30 seconds and health checks against `/readyz`. Nothing else is published: `link.<region>.<domain>`, `h-<home>.<region>.<domain>` (a home's API) and `w-<home>.<region>.<domain>` (the same home, for its workers) appear only in TLS, so a lookup tells a resolver nothing about which home a client wants.

**CAA.** Allow only `dns-01` validation by Althar's own ACME account (`0 issue "<ca>; accountUri=<account>; validationmethods=dns-01"`), so nothing the relay carries can obtain a certificate for the zone. The node also refuses ALPN `acme-tls/1` on passthrough, so it never answers a TLS-ALPN-01 challenge for a home.

**Certificates.** Each node holds a public certificate for `link.<region>.<domain>`; the node checks at start that the certificate names it. Renew it by replacing the files and restarting nodes one at a time. The mesh uses a private authority: every node's certificate is for its node name, with both server and client use, and nodes accept peers only by the names in their configuration.

**PROXY protocol.** Behind a TCP load balancer, use version 2 (AWS NLB and Google's TCP proxy both send it) and set `proxy_protocol = "required"` and `proxy_protocol_from` to the balancer's addresses, so no one who reaches a node directly can claim another client's address; the node won't start with one and not the other. The balancer's own health checks (`LOCAL`) name no client, and are closed. Without a balancer, use `"off"`.

**Draining.** On `SIGTERM` the node fails `/readyz` at once and keeps serving for `drain_grace` (20 s) while DNS and the balancer move on, then tells every link `draining`, stops listening, closes each link once its streams have ended, and closes what's left after `drain_timeout` (60 s more), or sooner once nothing is left. Give the process at least 90 seconds to stop.

**Sizing.** A link costs a TLS connection, an HTTP/2 connection and a task, and a client stream two 16 KiB buffers and its socket's. A home can have up to 16 MiB in flight towards its clients on one link (HTTP/2's connection window, which the protocol fixes), so plan memory for `max_links` with that in mind, or lower `max_links`. Raise the open-file limit above `max_connections` plus the links. The node is CPU-light: one Ed25519 check per link, and copying.

**What the relay keeps.** Per connection, logs say the home, when it closed and how many bytes passed. The client's address goes into logs only with `client_addresses = true`: keep those logs only as long as abuse handling needs them (PROTOCOL.md §10). Limits hold addresses in memory, a bounded number at a time, and forget them once they would allow a client its full burst again.

## Metrics

`/metrics` on the admin port, in Prometheus's text format, all under `althar_relay_`: connections by what became of them, link hellos by result, links by why they closed, links and client streams open now, bytes each way, the time from a ClientHello to the home's answer, trust fetches and the bundle held (`trust_seq`, `trust_lapses_at_seconds`), peers connected, look-ups and peers' requests, readiness, and the size of every bounded table. `/healthz` answers while the process runs; `/readyz` while the node takes new connections.
