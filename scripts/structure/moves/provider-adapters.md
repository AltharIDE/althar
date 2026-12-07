# @althar/provider-adapters after the move

The agent adapters in folders from the bottom up: the processes Althar owns, why things fail, an agent's program, the registry of agents, sign-in, plan usage, the person's MCP servers and skills, and the connection over ACP; Althar's own agent in `native/` and the fake agent in `testing/` stay. `src/` keeps `index.ts`. Tests mirror the folders; `contract.ts`, `contract.fake.test.ts` and `ownTemp.ts` stay at the root of `tests/`, and `tests/agents/` (real agents, run by hand) stays as it is.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/processes/` | An agent process Althar owns, in its own group, with an allowlisted environment (`process.ts`); reaching every process it started (`processTrees.ts`), the keeper that owns a tree on Windows (`keeper.ts`) and a worker's Linux scheduling group (`resourceGroups.ts`); removing files and folders (`removal.ts`) |
| `src/failures/` | Why a request failed, in the failure table's classes, and when a usage limit resets (`failures.ts`); why an agent couldn't start or carry on on this computer (`localCause.ts`) or at all (`startFailure.ts`); and the start errors (`errors.ts`) |
| `src/programs/` | An agent's program: found on a Mac, Windows or Linux (`installs.ts`), bundled with Althar (`bundledPrograms.ts`) and pinned by the lockfile (`pinnedLock.ts`, `pinnedPrograms.ts`), and its version (`version.ts`) |
| `src/registry/` | Each agent as an entry: how to launch it, its modes, options, sign-in commands and skills (`registry.ts`); a connection the person chose (`catalog.ts`); Copilot's account (`copilot.ts`); where its shell is (`shellFolder.ts`); where people keep keys and sign-ins (`secrets.ts`) |
| `src/signIn/` | Checking sign-in (`signIn.ts`), an agent's own sign-in run by Althar (`signInFlow.ts`), and its way out through a proxy on macOS (`signInProxy.ts`) |
| `src/usage/` | How much of a plan is left (`usage.ts`), where each agent's usage comes from (`usageSources.ts`), the usage read (`usageRead.ts`), and the one place that opens an agent's credential store (`credentialStore.ts`) |
| `src/servers/` | The person's own MCP servers and skills (ADR-097): each agent's file read into one shape (`agentServers.ts`) and its keeper (`serverKeepers.ts`), servers kept out of sessions (`ownTools.ts`), skills a session isn't given (`heldSkills.ts`) or passes through (`skills.ts`), which server a call goes to (`mcpCalls.ts`) and whether it is up (`serverStatus.ts`) |
| `src/connection/` | One connection to one agent over ACP (`agentConnection.ts`); what its updates become (`events.ts`): what it does beyond the repository (`activity.ts`), what it leaves running (`background.ts`), the questions it asks (`questions.ts`); and a short live contract the person starts (`qualification.ts`) |
| `src/native/` | Unchanged: Althar's in-process agent loop, its tools, and Copilot's inference |
| `src/testing/` | Unchanged but for a case: the fake agent (`fakeAgent.ts`), in process and as a process, and its scripts and recordings |

From the bottom: `failures` and `servers`; `processes` reads `failures`; `programs` and `signIn` read `processes`; `usage` reads `signIn`; `registry` reads `programs`, `servers` and `usage`; `connection` and `native` read `registry`.

## Renames

Case changes only: `AgentConnection.ts` → `connection/agentConnection.ts`, `testing/FakeAgent.ts` → `testing/fakeAgent.ts`.

## Judgment calls

- The registry's folder is `registry/`, not `agents/`: `tests/agents/` is the real agents' suite, which its own Vitest config runs and lint lets take its time, and a mirror of `agents/` would land in it.
- `registry.ts` imports what it is made of (bundled and pinned programs, held skills, own tools, usage sources, local causes), so each of those folders sits under `registry/`.
- `errors.ts` sits with the failures: `process.ts` and the connection fail through it, and nothing in it reads them.
- `version.ts` goes with the programs (an agent's own version, from its CLI), not the registry.
- Tests named for a behaviour rather than a file are placed by their subject: `adapterPins`, `locateDefaults`, `outOnDevice` and `programFits` mirror `programs/`; `backgroundUpdates`, `questionWords`, `sparseAgent` and `sparseAnswers` mirror `connection/`; `codexNetwork`, `copilot` and `strategy` mirror `registry/`; `startAnswers` mirrors `failures/`; `resourceScheduling` mirrors `processes/`; `serverLists` mirrors `servers/`; the `native*` tests mirror `native/`.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has. Folder cycles: one today (`src` ⇄ `src/native`), none after.

## Paths named elsewhere

- `vite.config.ts` takes `tests/*.test.ts`: it becomes `tests/**/*.test.ts`, leaving out `tests/agents/**`, which `vite.agents.config.ts` runs.
- The root's `vite.config.ts` lints `packages/provider-adapters/src/removal.ts` apart (`althar/one-removal` off): it becomes `src/processes/removal.ts`. `lint/removal.js` names it too, and `lint/agents.js` names `src/registry.ts`.
- `.github/workflows/resource-controls.yml` names `src/keeper.ts`, `src/resourceGroups.ts`, `tests/keeper.test.ts` and `tests/nativeTools.test.ts`; `.github/workflows/desktop.yml` and `.github/scripts/test_measures.py` name `src/testing/FakeAgent.ts`; `.github/scripts/measures.py` names `src/registry.ts` in a comment.
- `scripts/pinPrograms.ts` names `src/pinnedPrograms.ts`.
- Files that find something by their own place: `tests/process.test.ts` (`../src/process.ts`), `tests/usageSources.test.ts` (`__dirname + '../src'`), `tests/adapterPins.test.ts` and `tests/programFits.test.ts` (the repository at `../../..`), `tests/strategy.test.ts` (`../../../lint/agents.js`).
- `packages/testing/durations.json` keys the tests by their paths.
- ARCHITECTURE.md's table, AGENTS.md, `docs/plans/plan-usage.md`, `docs/plans/refactor.md`, `docs/architecture/02-desktop-runtime.md` and `docs/research/agent-starts-internal-error.md`.
