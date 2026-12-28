# althar-agents

How the runtime talks to coding agents in Rust: what `packages/provider-adapters` is to the TypeScript runtime ([the plan](../../../../docs/plans/native/runtime.md), 1.6 and 3). An agent is a process Althar owns, spoken to over the Agent Client Protocol; the two adapters that ship with Althar stay Node processes.

| Module | What it holds | From |
| --- | --- | --- |
| `registry` | Each agent's entry, as data written from the TypeScript's (`registry.json`), and the ways of working something out an entry may name; the agents a person connects themselves | `registry/*`, `servers/heldSkills.ts`, `ownTools.ts` |
| `programs` | Where an agent's program is, whether its adapter can drive it, and its version | `programs/*` |
| `processes` | An agent's process: its environment, a temporary folder of its own, its start in a tree Althar reaches whole, and its stop | `processes/*` |
| `connection` | The client: `Connector` connects, `Connection` starts sessions, `Session` runs turns, and `qualify` checks an agent of the person's own | `connection/*` |
| `failures` | What a failure is classed as, when a limit resets, and whether the reason is on this computer | `failures/*` |
| `servers` | The person's servers and skills: as an agent says them as it works, and as each keeps them on this computer, read, written (`keepers`, `edit_in_place`) and found | `servers/*`, and `editInPlace` of the runtime's `mcpSync.ts` |
| `usage` | What an account has left of its plan: as Claude Code says it while it works, as an agent's own channel answers (`channel`, `opencode`), and from a provider's address with the account's token (`reader`), which only `credentials` ever takes out of a file or the keychain | `usage/*` |
| `sign_in` | An account's sign-in: whether it is in, signing it in inside Althar by its agent's own login (`flow`, and `claude`, `codex` and `acp` for how each is spoken to), signing it out, and the way out of its own a login on a Mac needs (`proxy`, which finds addresses by `names` and `nameservers`) | `signIn/*` |
| `web`, `secret` | What Althar asks of the network itself, by the person's proxy and the certificates this computer trusts, and a token that prints as "a secret" | Node's `fetch` as the app starts it |
| `json`, `dates`, `paths`, `system` | JSON, dates and paths as JavaScript reads and writes them, and the computer that is asked of | |

The runtime asks an entry, never an agent's id.

## Where it isn't the TypeScript's shape

- **What a scope closes there is closed by hand or by a drop.** `Connection::close` and `Session::close` wait; one let go of is closed all the same, behind whoever let it go, and `Connector::close` waits for those as the runtime stops. A start cut short leaves nothing.
- **A session's closing is waited for two seconds.** The TypeScript waits for ever, so an agent that never answers keeps its process.
- **An update ACP's schema refuses is an `Other`,** with its raw payload. The TypeScript's SDK drops it, with a line in the log.
- **A batch of messages is answered as an invalid request.** ACP has none; the TypeScript's SDK closes the connection on one.
- **An agent's file is written whole or not at all,** beside itself and then in its place, through a link and with its mode; one that isn't JSON, or isn't text, is refused. The TypeScript writes over the file itself, whatever is in it, and its sync alone looks first.
- **Why a `config.toml` can't be read is said in the `toml` crate's words,** after the same opening.
- **A usage read outlasts whoever asked for it,** since others may be waiting on the same one; an agent's channel doesn't: let go of, its process is stopped.
- **A sign-in let go of is stopped,** as one cancelled is, and `SignIns::close` waits for each as the runtime stops. What an agent says that is no message, a `null` for one or for its error, says nothing; the TypeScript throws on it, outside anything that hears.
- **The nameservers are asked by a question of Althar's own,** the one kind a sign-in needs, since nothing else here speaks DNS.
- **A request asks for no packed answer.** Node's `fetch` says `accept-encoding`; every other header is the same, by name and value.
- **A proxy Althar can't use sends nothing.** One that isn't `http:` or `https:`, such as `socks5:`, is no reply, never a request past it.
- **`NODE_EXTRA_CA_CERTS` isn't read,** as it is Node's own: the computer's certificates are, and `SSL_CERT_FILE` and `SSL_CERT_DIR` on Linux.
- **Windows has no keeper.** A Job Object of the kit's holds each tree.

## Still the TypeScript's

| What | Where it goes |
| --- | --- |
| Native Copilot's loop (`native/*`) | `native`, at the other end of `Transport::InProcess` |

## Checks

From the repository root:

```sh
cargo test -p althar-agents
cargo clippy -p althar-agents --all-targets -- -D warnings
cargo fmt -p althar-agents -- --check
```

`tests/vectors`, and `registry.json`, `claudeWindows.json` and `usagePairs.json` in `src`, are what the TypeScript does, kept by `packages/provider-adapters/tests/vectors`; `heard.json` is whole conversations with the fake agent, each line that crossed and what was made of it. After a change to the TypeScript, in `packages/provider-adapters`:

```sh
ALTHAR_WRITE_VECTORS=1 bunx vitest run tests/vectors --maxWorkers=1
```

The two clients with the same agents, each a process, and with one server that plays a provider's answers, are compared there too:

```sh
cargo build -p althar-agents --example heard
cd packages/provider-adapters
ALTHAR_RUST_AGENT_CLIENT=$(git rev-parse --show-toplevel)/target/debug/examples/heard bunx vitest run tests/vectors/heardLive.test.ts tests/vectors/scriptedLive.test.ts tests/vectors/usageLive.test.ts tests/vectors/signInLive.test.ts --maxWorkers=1
```

`.github/workflows/runtime.yml` runs all of it.
