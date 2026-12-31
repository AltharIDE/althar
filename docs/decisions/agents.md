# Agents

How Althar runs coding agents: the protocol it speaks to them, which agents join, the accounts they run on, how a session is briefed, how a model is picked, how context is kept small, how plan usage and a task's cost are read, and what agents may send their makers about their use.

**Replaces:** ADR-002, ADR-005, ADR-012, ADR-015, ADR-033, ADR-038, ADR-039, ADR-050, ADR-062, ADR-084

## ACP for every agent

Althar connects to every agent through the Agent Client Protocol (ACP), behind its own adapter interface (`AgentConnection`, in `@althar/provider-adapters`). External agents supply their own model loops. Native GitHub Copilot uses Althar's model loop and an in-process ACP transport, keeping the same sessions, permissions and events without another agent executable.

- **How each agent runs:** Claude Code through `claude-agent-acp` and Codex through `codex-acp`, both bundled at pinned versions; OpenCode through `opencode acp`; the others through their own ACP servers.
- **Where ACP falls short,** an agent gets a side channel, such as Codex's app-server, or a patch to its adapter. The domain stays the same either way.
- **Usage limits** are recognised from errors on every agent, and from account status where the agent gives it. Claude Code gives it through the Agent SDK's `rate_limit_event`, which Althar's patch to `claude-agent-acp` forwards (`patches/`). Codex gives it through its app-server.
- **ACP doesn't carry** plan windows, steering in the middle of a turn, or history moving between agents. The adapters for Claude Code and Codex are maintained outside their vendors.

How sessions, processes and sign-in work is in [architecture 03](../architecture/03-agent-runtime-and-auth.md).

## Steering a turn

What the person sends now while an agent works (Send now, or Enter where Settings › Tasks says to steer the agent) is said in the turn it is at, where its agent can take it: the turn goes on, and reads the words at its next step. Everywhere else the turn is stopped and the words go first in the next, as before. It is the same press and the same setting either way, so there is no new control: only how the words reach the agent differs.

- **Which agents:** Claude Code. Its adapter, claude-agent-acp, takes words into the turn running over `_session/steering` and holds the turn open until it has answered them. Asked never to start a turn of its own with them, it says so where no turn could take them.
- **Not Codex,** though its adapter advertises steering too. Over ACP v1, codex-acp's answer says only that Codex took the request: nothing says when the words reach the turn, and its own code says Codex can drop words a turn that is finishing never took. It stays on stop-and-resend until that changes. The other agents don't advertise steering.
- **Each agent's entry says it** (`strategy.steers`), and the connection must say so too. The runtime never asks by an agent's name.
- **Althar's queue still decides** ([01](../architecture/01-concepts-and-project-model.md)). The words go into the running turn's delivery, recorded as given before they are said, as a turn's prompt is, so a restart never says them twice. All that waits goes, in its order, as the next turn would take it.
- **Falling back:** where the agent says no turn could take the words, fails, or doesn't answer within ten seconds, they go back to wait in their place, and the turn is stopped and told them in the next. An answer that came too late may leave the agent reading them twice, never not at all.
- **Only what no turn was given before** is steered, with nothing held for the person, no goal round running, and no image or file the agent can't have. Otherwise the turn is stopped and the next turn says them, with its notes.
- **The thread shows the message where the agent read it,** and what the agent says next after it.

## Which agents join

An agent joins where Althar sees every command before it runs and can stop it. That is what keeps the irreversible list asking and the person's Never rules holding ([what-agents-may-do.md](what-agents-may-do.md)). In practice that means:

1. **It asks before it runs a command.** A mode or a session's `_meta` that Althar sets and checks keeps it asking. Edits inside the folder may go unasked, as Codex's do in its sandbox.
2. **It has a reading mode,** for a review: a mode keeps Althar's tools and takes the agent's edits away, or its edits ask, so the rules refuse them. One whose sandbox runs commands without asking, as Codex's does, still leads reviews: what it runs stays in its OS sandbox ([reviews.md](reviews.md)).
3. **It was read at the version the ACP registry lists,** with permission options of known kinds.
4. **Its vendor lets a third-party app use its sign-in,** or publishes it for any ACP client. Where the two disagree, the person is told before they sign in.

Eleven connections join: Claude Code, Codex, OpenCode, GitHub Copilot, GitHub Copilot CLI, Junie, Grok Build, Kimi Code, Mistral Vibe, Qwen Code and Google Antigravity. The person's own install normally runs where present; native Copilot runs inside Althar. Althar can download external engines whose licenses allow it. Each entry's `knownGaps` says what it does differently.

Settings also offers [external ACP connections](../plans/acp-catalog.md): registry discovery and custom commands, including twelve setup profiles. These are unavailable until a person runs a version-bound compatibility check. A profile's presence does not qualify its agent as a built-in adapter or waive the requirements above. Generic connections have one existing sign-in, no selected skills or permission-judge role, and cannot lead untrusted repository reviews.

- **Google Antigravity** runs Google's own ACP server (`agy_acp_server.par`, `agy_acp_server.exe` on Windows), as Orca runs it, never the Antigravity app. Althar downloads it from Google only when the person asks, pinned by sha256, on macOS, Linux and Windows alike. Google's terms may count signing in from a third-party app as a breach, while Google lists the server for other editors. The sign-in says so before the person picks it.
- **What holds an agent is data in its registry entry,** not code of its own. For example:
  - `options.held` keeps an option at a value for the session's life, such as Copilot's `allow_all` or Junie's `brave_mode`.
  - `modes` may be null for an agent that asks by `_meta` (Grok).
  - `workspace.accounts: 'one'` keeps an agent whose sign-in every folder shares to its usual account.
  - `permissions.questions` marks tool calls on which a permission request is the model asking the person.
  - `cli.download` pins a download from its maker.
  - `ownHelpers` says how its launch switches off its own helpers that would work in the background, and what it keeps within a turn, or why they stay on ([tasks § Helpers](tasks.md#helpers)).
- **Four agents wait,** each for a reason that can change:
  - Cursor: its current build hasn't been probed signed in.
  - Devin: no mode asks before an edit.
  - Factory Droid: its `Script` tool never asks over ACP.
  - Auggie: nothing asks unless each tool is named at launch, and its license forbids building it in without permission.

  `scripts/probe.ts` probes them.

Not built yet: a `/` command the person types goes to the agent as typed. Copilot's and Grok's entries still send such messages as plain words (`commands: 'althar'`), which keeps the person from typing `/yolo` or `/always-approve`. Althar's own `/compact` goes through as a command.

None of the six newer agents has run a signed-in contract run against its vendor's models yet (`bun run test:agents`).

## The Node the adapters run on

The packaged app ships the official Node build, at Electron's own Node version. It sits at `Contents/Resources/node/bin/node` (`resources/node/bin/node` on Linux, `node.exe` on Windows), and the bundled adapters run on it. `scripts/node.ts` pins it by SHA-256, and packaging refuses an archive that doesn't match.

- **Electron's `runAsNode` fuse is off,** so no process can run Althar's signed binary as Node, under Althar's identity and with the permissions the person gave Althar, such as the microphone.
- **Adapters still start as Althar's own processes:** detached in a process group of their own, so the staged stop, the survivors report and clean-up after a crash all work. Electron's utility processes can't lead a process group or take a piped stdin, which is why they aren't used here.
- **What the adapters start runs on the same Node.** Codex's sign-in, status and version run Codex's native binary where the person has no Codex of their own.
- **Each executable is signed with only the entitlements it needs** (`scripts/entitlements.ts`). The shipped Node gets only JIT, plus unsigned executable memory on Intel.
- **In dev and tests** the adapters run on Electron's binary as Node, with the fuse on there.

The cost is about 120 MB unpacked (about 40 MB to download), and one more runtime to patch. A Node security release means raising `NODE_VERSION` and its digests, and raising Electron means raising Node with it.

## Copilot without Copilot CLI

**Decision, 14 November 2026. Owner: repository maintainers. Supersedes the managed-engine decision below.** Althar owns the native Copilot connection (`copilot-direct`): OAuth device flow, encrypted per-account credentials, model discovery, streaming inference, tools and the agent loop. It has no OpenCode executable, package, credential or OAuth-application dependency, and no Copilot CLI or SDK runtime dependency. OpenCode remains a separate optional agent. The original `copilot` connection remains GitHub Copilot CLI.

- **Authorize Althar.** GitHub personal and work accounts use github.com. Enterprise-address sign-in targets that host throughout authorization and account discovery. Desktop builds bundle Althar's registered public OAuth application ID, with optional build and runtime overrides; replacement apps must enable device flow. Enterprise instances can supply their own registered IDs through `copilotEnterpriseClientIds`. No third-party client ID is substituted. The code is shown and copyable while the browser opens.
- **Keep credentials in Althar.** Each account uses the existing encrypted `Secrets` service. Removing an account deletes its local credential. Existing native account IDs and names survive the change, but need a fresh Althar authorization; no engine credentials are imported. A fresh installation has no default external Copilot account.
- **Ask GitHub what is available.** Sign-in checks Copilot entitlement and available coding models before saving credentials. Inference follows the account's validated endpoint and each model's advertised Chat Completions, Responses or Messages protocol. Signed reasoning is retained for tool continuations. Usage limits surface through request errors; plan windows are unavailable.
- **Own the work.** Althar supplies file, command and MCP tools, streams updates through its in-process ACP boundary, and applies the existing permission decisions before executing tools. Review writes are refused by the existing role permissions; offline reviews omit shell tools. The native read-only mode also removes writable tools. Commands and stdio MCP servers have owned process groups, durable process records and cancellation cleanup. This is not an OS sandbox. Context compaction and model changes belong to Althar too.

These Copilot account and inference endpoints are a compatibility integration, not a promise of a stable public API. GitHub's own-app OAuth setup is documented for its SDK, but direct inference with Althar's application still needs live validation. On 14 November 2026, GitHub accepted Althar's registered app ID and issued a device challenge. Completing sign-in and a prompt on a CLI-disabled enterprise account remains required before release. The connection respects organization restrictions on applications, Copilot Chat, models, SSO and network access; it cannot bypass a policy that rejects Althar's app or direct model access.

References: [GitHub's own-app OAuth setup](https://docs.github.com/en/copilot/how-tos/copilot-sdk/setup/github-oauth), [Copilot SDK authentication](https://github.com/github/copilot-sdk/blob/main/docs/auth/authenticate.md), and [OpenCode's provider](https://github.com/anomalyco/opencode/blob/dev/packages/core/src/plugin/provider/github-copilot.ts), used to investigate endpoint behavior rather than as a runtime dependency.

### Superseded: managed engine

**Decision, 13 November 2026. Owner: repository maintainers.** GitHub Copilot is a native connection in Althar, backed by a managed OpenCode engine. GitHub supplies the models; OpenCode supplies OAuth and the agent loop, over Althar's existing ACP boundary. It does not run GitHub Copilot CLI. The existing `copilot` connection stays as **GitHub Copilot CLI**, so existing accounts and work keep their identity. The new connection is `copilot-direct`.

- **Sign in inside Althar.** Continue with GitHub uses github.com for personal and work accounts alike. A separate enterprise-address field accepts a hostname or HTTPS origin only. OpenCode's own non-interactive `auth login github-copilot --standalone --method device --answer …` owns the device flow and credentials. The code is shown and copyable while the browser opens. The screen says GitHub will ask to authorize OpenCode.
- **Prepare it at the person's asking.** Continuing downloads a verified OpenCode 2.x engine where needed, through the existing installer. A personal OpenCode install never stands in for this engine. Cancelling during preparation prevents OAuth from starting afterwards; a failed preparation stays in the sign-in with a way to try again.
- **Keep accounts apart.** Its usual account is under Althar's accounts root, and additional accounts each have their own home. No OpenCode credential or configuration file is copied into them. Both OAuth and work use private engine processes. The engine's cache and ordinary global configuration still follow OpenCode's normal locations.
- **Offer only Copilot.** Inline `enabled_providers: ['github-copilot']` is preserved when adding skills, web permissions or review hardening. OpenCode turns this into provider-use policies, discovers the account's endpoint and allowed models, and applies GitHub's access decisions. Every command and edit still reaches Althar's normal permission handling.
- **Confirm completion.** A successful login process is followed by a fresh account status read before the screen says it is signed in. An unrelated provider's credential does not establish Copilot access.

This avoids a dependency on the enterprise's **Copilot CLI** permission. It does not override enterprise restrictions on OAuth applications, Copilot Chat, models, SSO or network access. Each organization may need to approve OpenCode's application. A live login and prompt on a CLI-disabled enterprise account remain a release validation step where no such account is available in development.

**Alternatives:** owning a model loop would duplicate OpenCode's tools and approval integration; using the Copilot SDK would retain its runtime and an unverified policy dependency. Revisit the managed engine when GitHub publishes a suitable standalone model integration or maintaining the engine costs more than a native runtime.

Reference: [OpenCode's Copilot provider](https://github.com/anomalyco/opencode/blob/f91b88efac039856f284979984ac43cd93bce8f5/packages/core/src/plugin/provider/github-copilot.ts), read against OpenCode 2.3.0's CLI and configuration. OpenCode is [MIT licensed](https://github.com/anomalyco/opencode/blob/f91b88efac039856f284979984ac43cd93bce8f5/LICENSE).

## Copilot CLI enterprise sign-in

The separate GitHub Copilot CLI connection also offers an enterprise-address choice. Althar passes that choice explicitly as `copilot login --host https://company.ghe.com`, rather than relying on the login command to honor `GH_HOST`. The selected hostname is kept per account in Althar's settings and passed as both `GH_HOST` and `COPILOT_GH_HOST` to CLI sessions and model discovery. A remembered choice takes precedence over shell defaults; choosing github.com resets it. Copilot CLI continues to own its credentials. See [GitHub's CLI authentication guide](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/authenticate-copilot-cli).

## Accounts

An **account** is one sign-in of an agent, in its own folder: its **workspace**. The agent's usual folder is its first account, so someone with one sign-in sees no change. Each session starts with its account's home in the agent's environment (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `XDG_DATA_HOME` for OpenCode), and records which account it ran on. Many people have a work and a personal plan, or a plan per client, and this lets several run at once without swapping one sign-in.

- **Adding an account** makes a workspace and runs the agent's own sign-in in it. Where the agent lets it, Althar runs the login and shows its steps in the window. Elsewhere, and always as a choice, it opens in a terminal. Either way the agent keeps the credential: a pasted code only passes through Althar, and Althar never reads the agent's credential store, with the one exception for usage reads ([below](#reading-plan-usage)).
- **What isn't the account's own is linked into its home** as each session starts: the person's settings, instructions and skills, and for OpenCode the rest of the data folder every program uses. That way every account works the same.
- **A workspace stays where it was made**, because Claude Code ties its Keychain item to the folder's path.
- **Removing an account** Althar made signs it out with the agent's own tool and deletes the folder. A workspace another tool made is adopted as it is, and left alone when removed.
- **Switchers that swap one live sign-in** are the person's to run. Whatever they made active is the first account, and the sign-in check records a swap. Switchers that rotate inside the agent or in front of it work unchanged, as one account.
- **Every account the person adds can run work. A project may narrow that** to some accounts per agent, such as a client's repository to the client's plan.
- **Automatic account switching starts with least depleted first.** The project's account rules can choose another strategy or stay on the first account explicitly. With it on, work moves to the same agent's next allowed account when one runs out, on the same model, in a new session from a brief. Then, or without rotation, it moves to the next agent. Failing over between someone's personal plans is something providers' terms tend to restrict, so Althar doesn't do it unasked.
- **Picking an account:** Settings → Tasks offers five strategies for new projects, with an action to apply a choice to existing projects: stay on the first account, least depleted first, most depleted first, random, or account order. Each project can choose its own strategy. Projects without an explicit account rule use least depleted first; an explicit first-account rule stays fixed. The other strategies skip accounts that are signed out or out of usage. Before automatically lowering a requested model at 10% remaining, Althar tries an allowed account with more room, respecting the selected strategy. Usage is measured by the model's tightest live window. Unread accounts remain usable. Settings order breaks quota ties. Random chooses once for a new conversation, not per message. A running conversation stays on its account while it has room.
- **Another agent takes work over unasked only on an account a plan pays for.** The same agent's other accounts take it over whatever pays for them, since the person added each one. The thread names the account on both sides of a move.

## Briefs, and switching agent or model

Every session starts from a brief Althar assembles and records. That covers the lead, every step, the coordinator's rebuilt session, retries and switches. Knowledge enters a session through the brief, and Althar never edits a repository's own instruction files (`CLAUDE.md`, `AGENTS.md`).

- **Changing model within an agent keeps the session,** through ACP's model option.
- **Changing agent starts a new session** on the new agent, in the same folder, as a new attempt of the same step. A task's lead and team can be changed at any time ([tasks.md](tasks.md)).
- **The new agent takes over everything.** The whole record goes into its first prompt as far as it fits, and the rest is readable through Althar's tools. No model call is needed to switch. A generated handoff summary is a candidate for later tuning.

## How models are picked

People choose who does work by model, not by the tool that runs it. The coordinator picks a model for each step, and an agent is only a route to it.

- **The person's preferences come first.** They are kept in the project's notes, and the coordinator reads them there:
  - Design and UI work is led by a Claude model.
  - Prototypes run on Claude Opus 5.5, at xhigh effort for anything medium-sized or larger and at medium only for a simple one.
  - Reviews go to GPT-6.1 Sol or Terra, with Sol at medium for large or risky changes.
  - DeepSeek V4.1 Flash on OpenCode Go is the backup for reviews and for design, UI and prototype work, for when Claude or GPT usage is tight or out. OpenCode Zen is only the backup for Go.
  - GPT Luna is never used.
- **Within those, the coordinator picks by what the step needs.** It uses the strongest models for large, risky or open-ended work and a quicker one for small, well-scoped work. It prefers a plan over a key where both would do, and a reviewer from a different maker than the lead where there is one.
- **`list_models` gives every model Althar can use now,** once each, grouped by maker: every model of every agent that is signed in and not out of usage, apart from the ones the person switched off. An agent's own default stands for the model it is. `propose_plan` names each step's model and effort.
- **What is known of models comes from OpenRouter's public list:** Artificial Analysis's indices, price and context size, matched by id or name. It is read at start and fetched again in the background, and nothing waits for it. The scores are for the coordinator, and the window doesn't show them.
- **Agents are routes.** Althar reaches a named model the best way there is: on an agent whose account a plan pays for before one on a key, then in the agents' order.
- **When a step's agent runs out,** or its plan runs low, the step stays on its model: the same model on another agent or account with room comes first. Only where none has room does it go to the strongest free model on a plan, where a different maker wins within five points of the strongest, and the thread says it is a different model. Althar never spends on a key unasked ([scheduling.md](scheduling.md)).
- **When the person turns a lead's model off for its agent,** the lead starts on the same model through another agent with room, as the task's lead rather than a stand-in, and the thread says so. Only where no agent with room offers it does it go to another model, and the thread says that plainly. A stand-in on the task's own model isn't one; one kept standing in for another model stands in for the task's lead, and a restart keeps it standing in. A step that ends twice without its report goes back to the task's own model first where a stand-in on another model was the one failing, and a review never goes to the lead itself, on its agent and model: where that is the only one free, the review waits (an agent's Default read as the model it names), and a reviewer whose model is turned off with only the lead's model left doesn't start but asks the person. A handover from a live thread goes the same way, and a stand-in returned to a task's lead it didn't stand in for is back once that lead's agent has usage and its plan's latest reading has room left on the model. A stand-in going back to a model turned off on its own agent goes to that model through another agent, said plainly; where none has it, the stand-in carries on.
- **When an agent stops listing a model it listed lately,** a start on it doesn't fail at once: an agent's list can come back short for a while (Codex's once left out GPT-6.2 Sol and GPT-6.1 Terra for minutes, and two reviews went straight to Stuck). Its thread says so, and it asks the agent again every 30 seconds for 6 minutes, a new process each time. The wait goes on what Althar knew of the model when it began, whatever the agent's list says meanwhile, and a stop calls it off at once. Still missing, the work goes to the same model through another agent with room, never one the person turned it off for, never another model unasked, and a review, after merge too, never to the lead it reviews; one that stopped listing it as well is passed for the next; only then does its step ask the person, saying it stopped listing the model and no other agent offers it. The pickers and list_models keep offering a model while its list is only short, its sessions of the day before included, and leave out one a start found gone from an account for an hour, or until that account lists it again. A model the agent never listed is said at once, as before.
- **The person can switch models off,** per agent, in Settings and from the model browser. A model switched off is never planned, and no picker offers it. Work that names no model, only its agent, never starts on one: where the agent's own default is a model switched off, its session starts on the agent's model a takeover would pick, or, before Althar has read the agent's models, the first other one it lists. With none left on, it doesn't start, and says why.
- **The person can turn an agent off as a whole,** with the switch in its panel's head in Settings › Agents, and on again the same way; the coordinator can too (`althar/agents`' `agentsOff`). Off, none of its models takes work, whatever its models' own switches say, which stay for when it is on: no picker offers it, `list_models` leaves it out, and it isn't started to ask what it offers. A plan or preset that names it takes the same model another way, a hand-on to it is refused, and a plan's reviewer on it is replaced. Work already planned on it goes, as it starts, to the same model through another agent with room, else to the next model a usage fallback would take, and the thread says so; with nothing free, it doesn't start and says so, never asking the person to sign in to an agent they turned off. No fallback, takeover, stand-in, review or Auto move goes to it, on this computer or a worker, and no step or message is held for its reset: one waiting on it when it is turned off goes on at once, where its work goes now, and one whose turn runs out on it moves on whatever the project's rule for usage limits says. A live session on it finishes the turn under way, then hands its thread on (as a lead the person changed does), saying so; where nothing else can take it, or the handover fails, what is said to it stays queued, and the thread says so once, never a turn to the agent; a lead or reviewer kept for its next step or round, or a session lost and started afresh, starts where its work goes now. Its sign-in ending warns of nothing, and the coordinator starts on the next agent that can run here.
- **Any account can be removed,** from its ⋯ menu: its line goes at once, with Undo in its place for a few seconds, and only then is it removed. The usual folder's account goes too: Althar stops using it and doesn't make it again, and the folder, with the agent's own sign-in, stays the agent's. Added back from that folder (it is among the folders found), it is the same account again; an agent that keeps one account offers Sign in once it has none, which brings it back. An agent left with no account is signed out: no picker offers it, and work planned on it goes to the next agent, the thread saying it has no account here.
- **The window names who works by model,** as people know it, such as "Claude Sonnet 5.5", with its maker's mark. The agent and account show on hover. Agent names appear only where the agent is what's meant, such as signing in.

## Keeping context small

A task's lead keeps its session as its context fills. At 200,000 tokens or
80% of its window, whichever comes first, it is eligible for the same
[idle compaction](coordinator.md#compaction-and-session-recovery) as the
coordinator. Althar sends `/compact` on Claude Code, Codex and OpenCode after
an hour of inactivity, using that delay to estimate prompt cache expiry.
A message or goal round can start on a full session. The agent can use its
own compaction when it needs more room, and reviewers manage their own
compaction. Althar makes one automatic attempt while usage remains above
the threshold.

The next ordinary turn after compaction gets the task brief, the lead's
standing instructions, current project notes and open errands, and the
person's local time. The coordinator gets its role and current project records.
The agent keeps its own summary and can read earlier messages in `read_thread`.

The person can press **Compact** in the context ring for either conversation.
It runs the agent's own command in queue order and does not wait for an agent
place. The thread shows what the agent reports, including how far usage fell
where both counts are available.

Althar starts the same agent afresh when it loses its session or the task
moves to another folder. The replacement receives the task's records and
earlier conversation before it carries on.

## Reading plan usage

Althar shows how much of each plan's windows is left, and steers new work away from an account that is nearly out. ACP doesn't carry plan windows, so Althar reads them from the agent first: Claude's live `_meta`, Codex's app-server, and OpenCode's own server for OpenCode Go. Where the agent says nothing, Althar may make one **usage read**. That is the single exception to the rule that Althar never reads an agent's credentials.

- **What a usage read may do:** read one account's access token into memory, from where its agent keeps it, and make one `GET` to that provider's usage URL with it. It then parses the answer into windows and drops the token.
- **What it may never do:**
  - write, refresh, copy, cache, log or show the token, or send it anywhere else;
  - follow a redirect;
  - read another field, apart from an account id the provider asks for;
  - change anything in the agent's home or keychain.
- **The URLs are fixed in the registry** (`usageSources.ts`), and a source off the list is refused. The list is Claude Code's `api.anthropic.com/api/oauth/usage` with Claude Code's own sign-in, Codex's `chatgpt.com/backend-api/wham/usage` (only where its app-server can't answer), Kimi Code's, and Grok Build's. The person decided Anthropic's endpoint may be read this way, as Orca reads it.
- **Rate:**
  - at most one call per account a minute, and one every five minutes for Anthropic's;
  - none for Claude Code while a session has reported its windows in the last five minutes;
  - a 429 waits as long as its `Retry-After` says.
- **Failures show as what they are:** "sign-in expired" (the agent renews it, never Althar), "the usage source changed", or "can't reach it". They never show as zeros or "no limits".
- **One module opens a credential store** (`credentialStore.ts`), imported only by the reader. A contract test (`usageSources.test.ts`) holds all of the above. Tests and the end-to-end app read no real sign-in.
- **Not read:** Copilot, Junie, Mistral Vibe, Qwen Code, Antigravity, and OpenCode's other plan sign-ins. Each says why in the registry, and their limits are still recognised when they hit.

## What a task used

People asked what a task cost. What they want to know is how much of each subscription it took and how much of each top-up it spent, so Althar shows that and no total. Adding a share of a week to dollars means nothing.

- **One line per account the task's agents ran on,** named as the plan gauge names it, with the models and their tokens under it (each model's own tokens where several ran, as a lead's helpers do), and its figure at the end. On a plan the figure is its share of the week ("~8% of week"). Paid per use, it is dollars. Nothing is shown per step or per round.
- **An agent that reaches several providers has a line for each** (OpenCode Zen, OpenCode Go), since each is paid its own way. ChatGPT through OpenCode shares Codex's week and is never counted twice.
- **A dash says why on hover** where a figure can't be known.
- **A task's line covers every thread of the task,** its reviews included, across handovers. The coordinator's covers its conversation since this computer's midnight.
- **It shows in the context ring** ("This task so far" or "Today") and as a Usage card in a task's Outputs. The card is closed by default, and remembers being opened or closed for every task.
- **The share of a week is an estimate.** Each time an account's week moves, the reading is kept (`plan_usage_weeks`). The rise between two readings is shared among the turns that ran between them, by their tokens. Only time the turns ran counts, where readings are far apart, and only a rise past the week's highest reading yet counts.
- **Dollars are what the agent reported** (`reported_cost`). Where it reported nothing, Althar prices the tokens at the model's list prices, shown as an estimate ("~$1.24").

## Agents' telemetry

Althar turns off the telemetry, error reports and surveys of every agent it runs. They are sent only where the person turns them on in Settings › Agents ("Let agents send usage data to their makers"). It is opt-in, never opt-out: off by default, in profiles from before the switch too.

- **Each agent's entry says how its own is turned off** (`strategy.telemetry`, `registry/telemetry.ts` in `@althar/provider-adapters`): by variables, by its config, that it sends none, or that Althar knows no way. The field is required, so an agent added later says which it is. The runtime never asks by an agent's name.
- **It holds at every start:** sessions in every role, the permission judge, model listings, usage reads, sign-in, sign-out, status and version, and Althar's own setup checks and sync, which keep it off whatever the switch says. The registry's `agents` are the quiet ones; only `agentsSending`, given the person's switch, can start one that sends. The switch is read at each start, so a change counts from each agent's next one.
- **One switch, not one per agent.** It is one decision, whether the use of these tools is reported to their makers, and a dozen switches would ask it a dozen times. Someone who wants one agent alone to stay quiet has that agent's own opt-out, which always holds.
- **The person's stricter choice always holds.** `DO_NOT_TRACK` set where Althar starts keeps it off, and the switch says so. Each agent's own opt-out variables are passed on, and those in Claude Code's `settings.json` are read for the sessions that load no settings file. Where the shell and that file disagree, the one that opts out holds. While the switch is off, nothing inherited turns telemetry on.
- **Turning it on is the person's.** An agent asking for it through `change_settings` loosens a rule: it needs the person's own words in that turn, or waits on a card. A window on another computer can't change it.
- **The switch doesn't reach a worker,** where it stays off for every agent Althar can turn it off for: the launches a worker keeps are written with it off, as a worker may be another person's computer and the switch is this one's. What whoever runs the worker sets there, `DO_NOT_TRACK` or an agent's own opt-out, wider ones too, reaches every agent it runs. A worker set up before this gets both with its next update. One with no known way, Antigravity, is only asked there too, with `DO_NOT_TRACK=1`. The switch says that it doesn't apply to workers or to Althar's own checks.

| Agent | How it is turned off |
| --- | --- |
| Claude Code | `DISABLE_TELEMETRY`, `DISABLE_ERROR_REPORTING`, `CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY` |
| Codex | `analytics.enabled = false`, as `-c` or in `CODEX_CONFIG` beside what that carries. Codex reads it from its process's config, never a session's, so Althar's patch to `codex-acp` passes it to the app-server as it starts |
| Copilot CLI | `COPILOT_TELEMETRY_DISABLED`, which it reads since 1.0.115. An older copy, or one that doesn't say its version, is named in Settings as one Althar can't turn it off for |
| Junie | `JUNIE_SHARE_ANONYMOUS_STATISTICS=false` |
| Grok Build | `GROK_TELEMETRY_ENABLED`, `GROK_TELEMETRY_TRACE_UPLOAD`, `GROK_ERROR_REPORTING`, each `false` |
| Kimi Code | `KIMI_DISABLE_TELEMETRY` |
| Mistral Vibe | `VIBE_ENABLE_TELEMETRY=false` |
| Qwen Code | `QWEN_USAGE_STATISTICS_ENABLED`, `QWEN_TELEMETRY_ENABLED`, each `false` |
| OpenCode, Copilot in Althar | They send none |
| Antigravity | No known way |

Of the agents a person connects, Goose, Pi, Cline, Kilo, Mastra Code and Letta have a variable of their own. Any other has no known way, Hermes among them: it sends its shared metrics only where its own config says so, and nothing in a launch overrides that. Those are given `DO_NOT_TRACK=1`, which they may not heed, and Settings names each that is here rather than imply it is quiet: one the person connects from when it is saved, before the check that first starts it.

**The narrowest set that does it.** `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` and `COPILOT_OFFLINE` would stop more than telemetry (updates, feedback the person sends, the sign-in itself), so neither is used for a session. What goes with it all the same: Claude Code also stops fetching its feature flags, so features its maker turns on by flag stay off; Vibe leaves its experiments; Qwen Code stops refreshing its model catalog from models.dev.

**What it doesn't cover:**

- **What the model is sent is not telemetry, and doesn't change:** the prompt, the files an agent reads, its folder's path and the repository's state go to the model's provider, as they must for it to work. How long the provider keeps them is between the person and it.
- Requests an agent needs to work, or that keep it safe: sign-in, usage limits, model listings, updates, Codex's feature gates, and Claude Code's check with Anthropic of a host's name before it fetches a page.
- A command the person runs in a terminal themselves, an agent's own login among them, and an OpenTelemetry export they set up to a collector of their own.
- Althar's own usage data and crash reports, which have switches of their own ([Packaging](packaging.md#usage-data)).

`packages/runtime/scripts/telemetryHosts.ts` shows it for an agent installed here: which hosts it asks for with the switch off and on, against a stand-in that answers for all of them, so nothing leaves the computer.

## Changes

- 8 Nov 2026: written from the ADRs under Replaces.
- 9 Nov 2026: breaks stopped replacing a lead's session. In-place compaction now keeps that session across full contexts too.
- 10 Nov 2026: a lead's helpers, on any model it picks with `list_models`, each handed one of its task's changes ([tasks](tasks.md#helpers)).
- 10 Nov 2026: each agent's own helpers that would work in the background are switched off at its launch, and a task's usage says each model's tokens (ADR-087, [tasks § Helpers](tasks.md#helpers)).

- 13 Nov 2026: account selection is a choice of strategies in Settings and project rules. Model pickers show models and effort; account quota stays in Plan usage. Keep model records its next-turn choice immediately; a work headline excludes queue and startup time and never joins separate model turns across an idle gap.
- 2 Dec 2026: an agent can be turned off as a whole, its work going to the next fallback and never to a sign-in; any account can be removed, the usual folder's too, with Undo.
- 19 Dec 2026: what is sent now is said in the turn running where its agent can take it (Claude Code), rather than the turn being stopped ([Steering a turn](#steering-a-turn), DEV-244).
- 30 Dec 2026: agents' telemetry, error reports and surveys are off unless the person turns them on ([Agents' telemetry](#agents-telemetry)).
