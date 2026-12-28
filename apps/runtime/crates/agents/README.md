# althar-agents

How the runtime talks to coding agents in Rust: what `packages/provider-adapters` is to the TypeScript runtime ([the plan](../../../../docs/plans/native/runtime.md), 1.6 and 3). An agent is a process Althar owns, spoken to over the Agent Client Protocol; the two adapters that ship with Althar stay Node processes.

| Module | What it holds | From |
| --- | --- | --- |
| `registry` | Each agent's entry, as data written from the TypeScript's (`registry.json`), and the ways of working something out an entry may name; the agents a person connects themselves | `registry/*`, `servers/heldSkills.ts`, `ownTools.ts` |
| `programs` | Where an agent's program is, whether its adapter can drive it, and its version | `programs/*` |
| `processes` | An agent's process: its environment, a temporary folder of its own, its start in a tree Althar reaches whole, and its stop | `processes/*` |
| `connection` | The client: `Connector` connects, `Connection` starts sessions, `Session` runs turns, and `qualify` checks an agent of the person's own | `connection/*` |
| `failures` | What a failure is classed as, when a limit resets, and whether the reason is on this computer | `failures/*` |
| `servers`, `usage` | What an agent says of the person's servers and skills, and Claude Code of its plan, as they work | `servers/serverStatus.ts`, `skills.ts`, `usage/usage.ts` |
| `json`, `dates`, `paths`, `system` | JSON, dates and paths as JavaScript reads and writes them, and the computer that is asked of | |

The runtime asks an entry, never an agent's id.

## Where it isn't the TypeScript's shape

- **What a scope closes there is closed by hand or by a drop.** `Connection::close` and `Session::close` wait; one let go of is closed all the same, behind whoever let it go, and `Connector::close` waits for those as the runtime stops. A start cut short leaves nothing.
- **A session's closing is waited for two seconds.** The TypeScript waits for ever, so an agent that never answers keeps its process.
- **An update ACP's schema refuses is an `Other`,** with its raw payload. The TypeScript's SDK drops it, with a line in the log.
- **A batch of messages is answered as an invalid request.** ACP has none; the TypeScript's SDK closes the connection on one.
- **Windows has no keeper.** A Job Object of the kit's holds each tree.

## Still the TypeScript's

| What | Where it goes |
| --- | --- |
| Running a sign-in, its proxy and an account's home (`signIn/*`) | `sign_in`, beside `registry/sign_in.rs`, which reads what the commands print |
| Asking for usage (`usage/usageSources.ts`, Codex's app-server) | `usage`, a module for each source |
| Keeping an agent's servers (`servers/serverKeepers.ts` and what it stands on) | `servers/keepers` |
| Finding skills on disk (`servers/skills.ts`) | `servers/skills.rs` |
| Native Copilot's loop (`native/*`) | `native`, at the other end of `Transport::InProcess` |

## Checks

From the repository root:

```sh
cargo test -p althar-agents
cargo clippy -p althar-agents --all-targets -- -D warnings
cargo fmt -p althar-agents -- --check
```

`tests/vectors`, and `registry.json` and `claudeWindows.json` in `src`, are what the TypeScript does, kept by `packages/provider-adapters/tests/vectors`; `heard.json` is whole conversations with the fake agent, each line that crossed and what was made of it. After a change to the TypeScript, in `packages/provider-adapters`:

```sh
ALTHAR_WRITE_VECTORS=1 bunx vitest run tests/vectors --maxWorkers=1
```

The two clients with the same agents, each a process, are compared there too:

```sh
cargo build -p althar-agents --example heard
cd packages/provider-adapters
ALTHAR_RUST_AGENT_CLIENT=$(git rev-parse --show-toplevel)/target/debug/examples/heard bunx vitest run tests/vectors/heardLive.test.ts tests/vectors/scriptedLive.test.ts --maxWorkers=1
```

`.github/workflows/runtime.yml` runs all of it.
