# @althar/provider-adapters — Architecture

The agent adapter of [docs/architecture/03](../../docs/architecture/03-agent-runtime-and-auth.md): one ACP implementation, the agent registry, and the contract every agent passes. The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target.

- **Owner:** Repository maintainers
- **Consumers:** the runtime, which owns sessions, records what happens, and answers permissions from the project's rules.
- **Dependency direction:** depends on `@althar/domain`, `effect`, the ACP TypeScript SDK, and the two bundled adapters (`claude-agent-acp`, `codex-acp`) at pinned versions. It records nothing itself; persistence is the runtime's.

## What it holds

`src/` holds the package's entry, `index.ts`, and its code in folders ([structure.js](structure.js) names them), from the bottom: why things fail (`failures/`) and the person's own MCP servers and skills (`servers/`); the processes Althar owns (`processes/`); an agent's program (`programs/`) and its sign-in (`signIn/`); plan usage (`usage/`); the registry of agents over them (`registry/`); and the connection over ACP (`connection/`) and Althar's own agent (`native/`), which read the registry. The fake agent is in `testing/`, the `./testing` entry.

| Module | What it does |
| --- | --- |
| `processes/process.ts` | Starts an agent as a process Althar owns, in its own group, with an allowlisted environment; captures the raw protocol; hands on its stderr as it comes, for the app's log, keeping the last few kilobytes for errors; stops it in stages and reports survivors |
| `failures/failures.ts` | Classifies what went wrong, and reads when a usage limit resets |
| `signIn/signIn.ts` | Checks sign-in with each agent's documented status command |
| `servers/agentServers.ts`, `servers/serverKeepers.ts` | The person's own agents' MCP servers (ADR-097): each one's file read into one shape, and its keeper, how it writes, takes out, lists and signs in a server, shows it in its file, and where it reads skills |
| `servers/setupNames.ts` | What of Claude Code and Codex the rest of the person's setup is read against without them: the tools a hook matcher can name, the events that name one, and whether a `config.toml` reads |
| `registry/registry.ts` | One entry per agent: how to launch it, its asking and read-only modes, its option ids and what its permission options mean, what keeps it asking, its sign-in commands, how it is given a session's skills (`skills.via`, ADR-094) and whether it can be counted on for subagents, its known gaps, and its `strategy`: what the runtime asks where agents differ |
| `registry/telemetry.ts` | How each agent's telemetry is turned off, and every launch its entry makes with it off unless the person's switch says otherwise ([Agents' telemetry](../../docs/decisions/agents.md#agents-telemetry)) |
| `connection/agentConnection.ts` | Connects over a process or in this process; starts and closes sessions; runs turns one at a time; answers permissions and questions; sets options; cancels |
| `connection/events.ts` | Normalizes the agent's updates into Althar's events: words, what a message or a tool call hands back (pictures, links, resources), the files a call writes (a path, and whether it is new, never the text), and a command's output and exit from `_meta` |
| `native/agent.ts`, `native/tools.ts` | Althar's in-process agent loop, bounded context and compaction, file/command tools and MCP clients; tools use the existing ACP permission boundary and owned processes |
| `native/copilot.ts` | Copilot model catalog and streaming inference compatibility for Chat Completions, Responses and Messages; credentials and authenticated HTTP remain in the runtime |
| `testing/` | The fake agent, in process and as a process: the turns a test scripts for it (`script.ts`), and the scenarios and role markers the person's words carry |

## Background resource scheduling

`processes/process.ts` groups commands by the provider session's `ALTHAR_WORKER` identity. `processes/resourceGroups.ts` uses optional delegated Linux CPU groups; `processes/processTrees.ts` applies Unix exec wrappers and macOS background policy; the Windows keeper shares an optional CPU-weight job between a worker's commands while preserving each command's lifetime job. All retain inherited background priority when stronger controls are unavailable. Resource controls do not change command authorization or require a toolchain adapter. Native checks and the bounded CPU-share experiment run in `resource-controls.yml`.

## Principles

- **ACP is the transport; the domain never sees it.** Agent updates become normalized events, and SDK errors become tagged failures. A native side channel or a full native adapter can later replace ACP for one agent without the callers changing (ADR-002).
- **What differs between agents is said here, not told by the runtime by id.** Each entry's `strategy` holds what the runtime asks where agents differ, each agent's whole, and each of the person's agents' keeper how it keeps its servers and skills; the runtime asks those and lint refuses an agent's id decided by there (`althar/no-agent-ids`). A new difference is a field every entry says, or a keeper's; a new agent says them all.
- **The registry is data, read from the agents.** Modes and option ids come from `scripts/probe.ts`, run against the real agents; each entry records when, and which versions. Probe again after an upgrade.
- **Sessions start in a mode Althar chose** (ADR-007). A session never runs in the agent's default mode: on some machines Claude Code defaults to `bypassPermissions`, which approves every tool call without asking. The mode is set before anything else and checked; an agent with no way to set one is refused.
- **Answers are the narrowest that carry the decision out.** Allow is for this action, or for the rest of the turn where the agent offers nothing narrower. Reject skips the action and lets the agent carry on; where the only rejection stops the turn, the adapter resumes it with the reason. Never an "always" option. What each option id means is the registry's, since agents give the same ACP kind to options that do different things.
- **Coordinator refusals carry their reason.** Because ACP has no portable denial-reason field, these are explained at the next turn boundary even when the agent's rejection carries on, with the coordinator named as the decider. A person's cancellation suppresses continuation; explanations retain the existing three-resume bound.
- **Judges require a separate tool-free capability.** `permissionJudge.sessionMeta` is present only where the pinned adapter can remove built-in tools, exclude own MCP servers and disable user hooks. Claude Code uses `tools: []`; Codex and OpenCode are not enabled. A read-only mode or an empty cwd alone cannot prevent a model from reading files elsewhere (ADR-019).
- **Every agent is made to ask, whatever its own settings say.** Claude gets ask rules, has bypass turned off, loads only the MCP servers Althar gives it, and runs its shell in its sandbox, per session; Codex runs in `workspace-write`, never its auto-review `agent` mode; OpenCode gets inline config (`OPENCODE_CONFIG_CONTENT`). `test:agents` checks each against a repository whose settings allow everything and whose hook approves every tool call.
- **One inbox per session.** Updates, permission answers and prompt endings go into it the moment they arrive, and one reader takes from it, so events keep the order the agent sent them in.
- **Images go only to an agent that takes them.** A prompt is its text, then any images as ACP image blocks, in order, where the agent's `initialize` says `promptCapabilities.image` (`AgentInfo.images`); to any other the text goes alone, and the caller says what became of the images. The fake agent takes images unless told not to, and says first what it was sent.
- **Files go to every agent as links** (`promptBlocks`, ADR-064). A file or folder sent in a prompt, after its text, is a `resource_link` to its `file://` address (a folder's type `inode/directory`), which ACP has every agent take and open with its own tools; a small text file whose words the caller read goes as a `resource` with them instead, to an agent that says `promptCapabilities.embeddedContext` (`AgentInfo.embeddedContext`). Never a `blob`: claude-agent-acp drops one, codex-acp pastes it in as base64. The fake agent opens each link by its path and says its first line, or a folder's files (`saw files: …`); it takes embedded context only when told to.
- **Althar asks for command output** (`terminal_output_delta` in its client capabilities, beside the AIR failure extension that makes both bundled adapters treat it as JetBrains AIR, which hears no output unless it asks): Codex streams it in chunks, Claude Code sends it whole when the command ends, each with its exit code; OpenCode says it as the tool's own text content (ADR-020).
- **Althar hears what an agent leaves running** (`connection/background.ts`, ADR-022): `asyncTasks` beside `sessionFailure` in its AIR capabilities, and the `async_task_*` updates taken off the stream before the SDK, whose schema doesn't have them and drops them. Only commands are heard, as `BackgroundStarted`, `BackgroundOutput` and `BackgroundEnded`, in the session's order; a session stops one with `stopBackground`, and closing it stops every one it left running first, since they sit outside the agent's process group. Althar also declares that it shows notices, so what an agent says of itself is a `Notice`.
- **Never fatal on the unknown.** An update type or field this version doesn't know is kept as `Other`, with its raw payload.
- **External agents own their sign-in.** Status comes from documented commands (`claude auth status`, `codex login status`, `opencode auth list`), never from reading their credential stores. Native Copilot is Althar-owned: the runtime supplies a credential-free provider interface and owns its OAuth and encrypted account storage. It launches no external agent or sign-in process.
- **Processes are owned.** Each agent runs in its own process group, with only an allowlist of Althar's environment; provider API keys are not on it. Stopping always signals the group, even after the agent has exited: TERM, a grace period, then KILL, and survivors are reported. A process is never found by name; its OS start time is recorded to tell it from a later process with the same pid.

## Checks

- `bun run check`: format, type-aware lint and type checks.
- `bun run test:coverage`: the contract (`tests/contract.ts`) against the fake agent, plus scenario and unit tests, gated at 90% of lines and branches. `src/testing` is test tooling and not counted. The process tests run the fake agent with Bun.
- `bun run test:agents`: the same contract against the real agents. It never runs in CI, because it needs sign-in and costs usage.

## Gaps

- **Account status side channels** (ADR-002): Claude's `rate_limit_event` and Codex's app-server rate limits are not read yet. Usage limits are recognised only from errors.
- **Loading and resuming sessions** are advertised by all three agents but not used yet.
- **Steering a turn in progress** is sent only into a turn of Althar's, over the adapters' `_session/steering` (`connection/steering.ts`), and used only where the agent's entry says it steers (`strategy.steers`): Claude Code. Codex advertises it, but over ACP v1 never says when the words reach its turn, so it is stopped and given a new prompt, as every other agent is.
- **A turn is said to have started only once it can be stopped.** `prompt` runs what the caller gives it to run at the start once the turn is the session's and its prompt is sent, so a stop that follows at once (a spent budget of turns) reaches the turn rather than finding none; a prompt refused because a turn is running runs nothing.
- **Raw protocol capture** is handed to the caller frame by frame; writing it to its own bounded file (docs/architecture/07) is the runtime's.
- **Claude hooks** in the user's or repository's settings can decide a tool call; that path is not checked yet.
