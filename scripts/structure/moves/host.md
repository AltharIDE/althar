# @althar/host after the move

The standalone home, in folders from the bottom up: its configuration and private files, the system service and vault, the network and the stdio bridge, the home as it serves, a worker's own commands, the home's worker port, updates (unchanged), setting up another computer, and the command line over all of them. `src/` keeps its two entries, `main.ts` (the home's release) and `worker.ts` (a worker's). Tests mirror the folders; `support.ts`, `edges.test.ts` and `process.test.ts` stay at the root of `tests/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/config/` | What the host is told and keeps: its options, read only (`options.ts`), its configured paths (`configuration.ts`), files only this account reads (`privateFiles.ts`), the release it is (`version.ts`), and how it fails (`errors.ts`) |
| `src/service/` | The home as a system service: its systemd user unit (`service.ts`), its vault's keys (`vault.ts`), and its status (`status.ts`) |
| `src/network/` | Reaching the home: its listener and certificates (`network.ts`), pairing a device (`pairing.ts`), approval keys (`approvalKeys.ts`), phones let in through Althar's relay (`relay.ts`), and the stdio bridge an SSH account comes in by (`stdioBridge.ts`) |
| `src/home/` | Serving the home: started with what it is given (`home.ts`, with the build's public ids, `build.d.ts`), its agents' stderr in its journal (`agentLog.ts`), how its agents run (`agentExecution.ts`), and the environment its terminals have (`loginEnvironment.ts`) |
| `src/worker/` | What a worker does for itself: checks itself (`workerCheck.ts`), reaches its home (`workerReach.ts`), installs a project's tools (`workerTools.ts`), and runs its agents (`workerAgents.ts`) |
| `src/workerPort/` | The home's side of its workers: opening its worker port (`workers.ts`) and its ledger (`workerStore.ts`) |
| `src/updates/` | Unchanged: a release staged, checked, published, run and kept |
| `src/setup/` | Setting another computer up: a home over SSH (`sshSetup.ts`), and a worker from a signed release, published beside the home's (`workerSetup.ts`) |
| `src/commands/` | The command line: each command and what it runs (`commands.ts`) |

From the bottom: `config` and `worker`; `service` and `network` read `config`; `updates` reads `config`, `service` and `worker`; `workerPort` reads `updates`; `home` reads `workerPort`, `network` and `service`; `setup` reads `updates`, `worker` and `home` (`sshSetup.ts` initializes the home it sets up); `commands` reads everything.

## Renames

The two build scripts, to camelCase as the rule takes `scripts/` too: `scripts/release-licenses.ts` → `scripts/releaseLicenses.ts`, `scripts/release-smoke.ts` → `scripts/releaseSmoke.ts`.

## Judgment calls

- Today `src/` and `src/updates/` import each other: the updates read the vault, the service and a worker's check, and the home's worker port reads the updates' store. The folders are cut so each sits wholly under or over `updates/`: `service/` (vault, unit, status) and `worker/` under it; `home/`, `workerPort/` and `setup/` over it. That is why `workerSetup.ts`, which publishes a worker release with the updates' machinery, is not with the other worker modules: there it would make `worker/` and `updates/` import each other through `workerCheck.ts`, which `updates/preflight.ts` reads.
- `worker/` is what runs on a worker, `workerPort/` the home's side; the names keep the two apart.
- `build.d.ts`, the build's defines, goes with `home.ts`, which reads them, rather than staying at the root, which holds only entries.
- `errors.ts` (`HostError`) sits in `config/` beside the private files: it is the lowest thing every folder reads.
- `commands/` holds one file, the command table; a later split of its 467 lines would go by command family inside it.
- `relay.ts`, added after the plan was first written, is the network's: `network.ts` reads its files as it configures the listener, and `home.ts` reads the pass again for each renewal, as it reads the rest of `network/`. Its test mirrors `network/`.
- `edges.test.ts` checks small edges of three folders at once, and `process.test.ts` runs the built home as a process; both stay at the root of `tests/`. `updateCommands.test.ts` runs the update commands through the command table and mirrors `commands/`; `ssh.test.ts` runs real OpenSSH through the stdio bridge and mirrors `network/`; `updateFixture.ts`, the update tests' fixture, moves with them to `tests/updates/`.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has. Folder cycles: one today (`src` ⇄ `src/updates`), none after.

## Paths named elsewhere

- `vite.config.ts` names `src/home.ts` in a comment; its entries `src/main.ts` and `src/worker.ts` stay.
- `bootstrap/ssh.sh`, `.github/workflows/host-release.yml`, `apps/worker/src/update.rs`, `apps/worker/src/uninstall.rs`, `apps/desktop/src/workers.ts`, `apps/desktop/src/main/homes/release.ts` and `packages/runtime/src/toolNeeds.ts` name `src/workerCheck.ts`, `workerReach.ts`, `workerSetup.ts`, `workerAgents.ts` or `workerTools.ts` (comments: kept in step with them).
- Files that find something by their own place: `tests/commands.test.ts` (`../src/main.ts`), `tests/bundle.test.ts` and `tests/updateProcess.test.ts` (`../dist/althar-host.js`), `tests/network.test.ts` and `tests/relay.test.ts` (`../../../packages/transport-node/tests/fixtures/tls/`), `tests/workerCheck.test.ts` (`../bootstrap/ssh.sh`).
- `packages/testing/durations.json` keys the tests by their paths.
- README and `docs/decisions/foundations.md`.
