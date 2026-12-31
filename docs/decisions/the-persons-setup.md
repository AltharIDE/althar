# The person's setup

What of the person's own setup an agent Althar starts gets: their MCP
servers, their skills, their code host sign-in, and their own instructions. Althar ships no skills
of its own. What these may then do, and what asks, is in
[what agents may do](what-agents-may-do.md).

**Replaces:** ADR-094,
ADR-095,
and the MCP servers, skills and sign-in parts of
ADR-097.

## In every role

Every role gets the person's setup: a task's lead, the reviewer of a task's
change, a review's lead, the coordinator and a lead's helpers. The exceptions
are the permission judge, which stays tool-free, and model probes. Leads and
the coordinator share one pool of tools, MCP servers and skills.

Althar's own path is preferred, never imposed. Every brief says what Althar's
tools give that another way doesn't: a push Althar makes is recorded, held
where someone else pushed, and goes where the project sends it. A pull
request, review or issue made through Althar's tools gets a receipt and a line
in the thread. An agent that uses the person's server or `gh` instead isn't
refused for it. What it does is read against the irreversible list.

## MCP servers

Each session is given the servers found in Claude Code's, Codex's or
OpenCode's own settings that are on there and ticked for its role in Settings
› MCP servers, for every project or one, beside Althar's own server, which is
always there. Roles are a task's lead, the reviewer and the coordinator
(`ToolRole`). A session gets exactly those, whichever agent runs it: Claude
Code takes only what it is given (`strictMcpConfig`), and Codex and OpenCode
have their own switched off by name and the chosen ones passed in. The
runtime reads the person's agents only where the desktop app gives it their
home (`agentConfigs`), so a test's runtime reads none.

An outside author's repository never loads its MCP config.

**A repository's own `.mcp.json`** is listed as tiles in Settings, under the
project it is in. Its servers run commands the person hasn't chosen, so each
is off until they turn it on, for the roles they choose, and it is given only
to sessions of that project; a server of the person's own with the same name
wins. An outside author's review never gets one (`serversFor`'s
`ownRepository`). Turning one on is a choice of what it runs then: its
whole set-up (command, arguments, environment, address, headers) is
kept by a hash with the choice, and one that changed since is
given to no session, and shows as off, until the person turns it on again.
What is turned on is the set-up the tile showed: where the file says another
by the press, it is refused and the tiles are read again.
The thread says so once for each set-up, with what it runs now.

**Each server's tile** shows what waits on the person first: why its last
start failed, then that it runs two ways or isn't signed in. Opened, it shows
who gets it (Leads, Reviewers, the coordinator), the projects whose marks are
pressed out, and each agent's own file with the server's lines as that agent
keeps them (values of env and headers that aren't references are masked).
The person adds a server to the agents they choose, or to all three while sync
is on, writing into each one's own file as theirs, and removes it from every
file that has it. A project pressed out, or a role left off, holds a server
back in a session (`rolesOf`, `serversFor`).

**Calls are read against the irreversible list** (`mcpActs.ts`,
`irreversible.ts`). Each call reaches Althar as a permission request, as a
command does. Althar reads it by the server and tool the agent's bridge
names, then by what the tool's name says, and, for a general `graphql` or
`api` tool, by its mutation or method. A merge or a release is publishing.
A post, review or message is speaking for the person. Deleting a branch, tag
or file, or pushing to the default branch, is lost history. Each of these
asks, on a card, with everything allowed too. What widens what agents may do
on the host is refused. Every other call goes ahead. Each call's row in the
thread names its server. One that acted on the outside world stands out under
the round's work, with what it did and the words it posted (cut at 600
characters).

What reading by name and arguments can't catch:

- a tool whose name and arguments don't say what it does (a shell or browser
  server, a general `execute`, a `sync` that force-pushes);
- speaking for the person on a service Althar doesn't know;
- calls the agent doesn't send through Althar (each agent's case goes in its
  registry entry's `knownGaps`);
- steering, where a page or a comment takes the agent to a call the person
  didn't mean.

What slips past goes ahead, as an unreadable command does. An MCP broker of
Althar's own, which starts and relays the person's servers, would close it.
It isn't built, because it would have to carry each server's own sign-in.

**A server that fails mid-task.** Claude Code reports a server that failed to
start or needs signing in. A call to it that then fails says so under the
call, such as "Claude Code isn't signed in to Linear, so this didn't go
through.", with Sign in.

**A task on a worker gets the same servers.** One at an address is reached
through the workspace, which keeps its credential and gives the worker a key
for that session alone. One that starts as a command is given with its
arguments and environment, its secrets among them, on the agent's own input,
which reaches the worker only over its authenticated connection: no file of
the worker's, its log, the protocol's trace or the thread holds them. As the
workspace asks with its heartbeats, naming only the programs, the worker
finds the program each starts (by name on its PATH, and a path of the
person's computer by its name), installs a package runner it lacks (`npx`,
`uvx`, `bunx`, `pnpx`, with Node, uv, Bun or pnpm) into its own folder
without root, and says where each is with its check (`checkPrograms`). A
server whose program isn't there is left out, and the task's thread says so
once, with why, such as "playwright starts docker, which isn't installed on
hermes-box." Its lead may install it into its own folders, and the worker
looks again within minutes, for the next start; what needs `sudo` asks the
person first, as on a worker it always does, and nothing of Althar's runs
`sudo` for it. A server the worker's operator registered there by name runs
as they set it up, with none of the home's; a worker set up by hand is given
each as it is, its programs its operator's; and a release from before this is
given only those registered ("Update hermes-box to give its leads
playwright.").

## Keeping the agents' servers the same

One switch in Settings keeps the person's agents' servers the same across
Claude Code, Codex and OpenCode (`mcpSync.ts`). A dialog comes before it
starts. It writes through `claude mcp add-json --scope user` and
`codex mcp add`, and edits OpenCode's JSON in place with its comments kept.

- A copy of each file is kept before Althar first writes to it, with a record
  of what it added. Taking back removes only that, and only while it is still
  as Althar wrote it. A server the person changed is theirs, and stays.
- What it can't copy waits under To settle: a token written out in a file,
  Codex's `--env` values, an SSE server to Codex. A token goes across as its
  variable's name.
- It brings the agents in step as Settings reads them and as each session
  starts, rather than watching the files.
- Sign-ins open each agent's own `mcp login` in a terminal.
- **How each server stands is read** from each agent's own command, not from
  its credentials: `claude mcp list`, `codex mcp list --json` and
  `opencode mcp list` (`mcpHealth.ts`), as Settings opens and at most every five
  minutes, and kept in Althar's own folder. Claude Code and OpenCode say
  connected, needs sign-in or failed (with their words for why); Codex's list
  doesn't start a server, so it says only whether one needs a sign-in. Anything
  a command says that isn't recognised is unknown, never guessed. What a
  session reports of a server's status is kept too.
- **A server's tool count** is Althar's own check (`mcpProbe.ts`): it starts
  the server, or calls its address, asks for its tools and stops it, as the
  person opens the server. A server that needs a sign-in, doesn't start or
  can't be asked says so in place of a count.

## Skills

**One store, outside every repository** (`@althar/skills`, in the profile's
`skills/`). A skill's files are kept by content hash and never change.
`installs.json` says which versions are installed, where each came from
(GitHub at a commit, or local) and which is active.

**The same skills for every agent.** For each session, Althar lays out
read-only copies of the active set and hands them over the way the agent's
registry entry says: Claude Code as a session plugin, Codex as an added
skills folder, OpenCode in `skills.paths`. The copies go when the session
ends. The account's home, the person's own folders and the repository are
never written. The set is fixed for the session and recorded with it, and a
change reaches each lead the next time it starts. A skill that needs
subagents is left out for an agent that can't be counted on to have them.

**Althar ships no skills of its own.** An earlier version carried a curated
catalog of 32 skills copied from agent-skills and superpowers and installed
them, off, as `althar-default`. The person decided against it on 8 Nov 2026: a
default set is Althar choosing how every lead works, and the person's agents
already load the skills they chose. The catalog, its packaging and its
install are gone. What the person has is in their agents' own skill folders
and plugins, the repository's `.claude/skills`, and what they add from
GitHub. On the first start after the update the runtime takes the installs
the older Althar made out of the store, with the stored versions nothing else
points at, and leaves what was added from GitHub
(`removeBundledSkills`).

**Installs from GitHub are reviewed.** A ref is resolved once to a commit, and
only the skill's own folder is fetched, each file checked against the
commit's tree. The review card shows the source, commit, licence, findings
(scripts, links, frontmatter that grants something), the files and the diff;
only approving it installs. A skill's `hooks` frontmatter is refused, since it
runs code as the skill loads. Updates are checked when the person asks, and
the replaced version is kept to roll back to. Althar runs nothing a skill
carries.

**The person's own skills.** A second switch (`skillSync.ts`) links each skill
into Claude Code's and Codex's folders (OpenCode reads both). It never moves
or copies one, and takes out only its own links. One name with two versions
waits under To settle.

**Skills by role and project.** Settings › Skills lists every skill the
person has as one list (`agentTools.ts`): those in the agents' own folders,
those of Claude Code's plugins that are on, those in Althar's store, and each
project's repositories' own `.claude/skills`. One in the store and in an
agent's folder under one name is one, the store's. Each loads in every role
and every project until the person turns it off for a role, or presses a
project out. A store skill is on while any role gets it: turning its last
role off turns it off in the store. A session holds back each one its role or
project doesn't get (`heldSkillsFor`). A store skill is left out of the run's
copies and its brief. One the agent loads itself is held back in the agent,
the way each documents (`provider-adapters/src/servers/heldSkills.ts`, read against
Claude Code 2.1.318, codex-acp 2.5.0 with Codex 0.165.0, and OpenCode 2.2.6):

- Claude Code: a `Skill(<name>)` deny rule, a plugin's skill as
  `<plugin>:<skill>`, and `skillOverrides` off, which takes its own folders'
  skills off the list the model reads.
- Codex: `skills.config` entries `{ name, enabled = false }`.
- OpenCode: `permission.skill` `{ "<id>": "deny" }`.

What isn't verified yet:

- A plugin's skill held back in Claude Code is refused when loaded, but may
  still be named in its list.
- OpenCode 2.x's list may still name a denied skill. Only its `policies`
  take one off the list, and Althar doesn't set them, since 1.x may refuse
  a setting it doesn't know.
- No logged-in session has run any of the three end to end.
- Codex doesn't read a repository's `.claude/skills`, so it has nothing to
  hold back there.

**Skill text is not a boundary.** A person's own skill may tell an agent to
push or merge. The irreversible list and git's guard are what hold.

**Not built yet:**

- The skills the person turns on already load in every ordinary role, the
  coordinator included; an outside author's review loads no skill plugin that
  runs code.
- `allowed-tools` frontmatter is refused at install (`skills/src/skill/validate.ts`).
  It should be accepted, since nothing it would allow asks now.
- Too many skills on is more than Codex may list in its fallback budget, and
  nothing checks or reports that.
- Codex's own plugins' skills aren't listed, nor a Claude Code plugin's
  skills kept anywhere but its `skills/` folder.

## When part of it doesn't load

Every role gets the person's Claude Code settings, agents, commands, output
styles and plugins, and Codex's `config.toml` and skills, linked into the
folder its agent reads them from. A broken file makes the agent skip it, or
skip what it sets, and carry on, so nobody hears why a lead never used the
reviewer agent the person wrote. Althar says so in Settings, in the agent's
own words where it gives any (`agents/tools/setupHealth.ts`). It only reads
the person's files. It never changes them, and never holds a task for them.

**Settings.** Each agent's tab in Settings › Agents lists, under its accounts,
each part of the person's own setup it doesn't load as written: a settings
file, a hook, an agent, a command, an output style, a plugin, a `config.toml`.
Each row has the file and why. Nothing shows while everything loads. A skill an
agent leaves out is marked on its own tile in Settings › Skills, as Didn't load;
one Claude Code loads without the frontmatter it can't read, as Frontmatter
ignored. Its sheet says why. One broken file marks that file only. A tile is
of the one file it shows (its home, in an agent's own folder), so a healthy
skill is never marked for a broken copy of its name elsewhere. Any other
failure keeps its own row with its file in the rest of the list: one of a copy
in another agent's folder, in Codex's home's own `skills`, or under a tile of
Althar's store, and a second agent's failure of the same file.

**When it is read.** Each time the skills or the agents open, the runtime reads
the files again, and asks the agents themselves at most every five minutes.
Both happen in a round of the runtime's background work by name
(`SetupHealth.ask`), which the command Settings sends (`CheckSetup`) wakes and
waits for, with the file system's asynchronous reads; a workspace of a release
before it is sent none. Nothing else wakes it: no agent is started for this
while Settings stays closed, so the check costs nothing to someone who never
opens it. Openings that come while a round waits share it.
Parsing stays short on the runtime's thread: of an agent, a command, an output
style or a skill only the first 64 KB are read, where its frontmatter is, and
a settings file, a `plugin.json` or a `config.toml` longer than 512 KB isn't
parsed. What can't be told from that much isn't judged. What was found is kept
in Althar's own folder (`setup-health.json`) beside what the agents said, and
Settings reads that record. No folder is walked as the window asks for the
tools. What an agent said is kept for a day where it can't be asked again, and
stands for a file only while that file hasn't changed since. An answer is kept
only once it has come whole: a check stopped halfway keeps what the agent said
before.

Each agent is asked in the copy its sessions run (`Installs`): the person's
own, else the copy Althar downloaded or ships. In the Flatpak, Codex's is the
person's own on the device, run there as its sessions are (`flatpak-spawn`), in
a folder under Althar's own, which the device sees too. Claude Code's sessions
never run a copy out there, only the one beside their adapter, in the sandbox,
so that is the one asked. Each is started in an empty folder of its own, which
goes once it has answered.

- Claude Code (read against 2.1.326 and 2.1.309): in print mode, sent only
  `initialize` and `get_settings`. No turn runs and no model is called.
  `--strict-mcp-config` starts none of the person's servers, and
  `disableAllHooks` runs none of their hooks, which would otherwise run
  SessionStart's as it starts. It answers with the agents it loaded and each
  settings file it skipped, with the field and why ("Claude Code skips the
  whole file: permissions.defaultMode: Invalid value…"). An agent file whose
  name isn't among those it loaded is one it left out.
- Codex (read against 0.167): `codex app-server`, sent `initialize` and
  `skills/list`. The Flatpak doesn't show Althar the device's `config.toml`,
  so a warning of it stands for as long as the ask it came with, five minutes
  at most. Its `configWarning` says a `config.toml` it can't read
  ("Invalid configuration; using defaults." with the line), and `skills/list`
  says each skill it leaves out ("missing field `description`"). Where its
  `config.toml` can't be read it lists no skill at all, and Althar reads the
  skills itself.

**What Althar reads itself**, each time, where the agent says nothing:

- Frontmatter as Claude Code reads it: YAML, then again with each value taken
  as written (`description: [x` loads). Claude Code leaves out an agent
  without frontmatter, a name or a description, or whose frontmatter can't be
  read. It loads a command, an output style or a skill whose frontmatter
  can't be read, but ignores what that frontmatter sets. Codex leaves out a
  skill without a name or a description.
- A settings file that isn't JSON, which Claude Code skips whole.
- A file that is there but can't be opened, such as one without read
  permission. What an agent said of it still stands, but an agent that said
  nothing of it doesn't hide it: a change of who may read a file leaves its
  time as it was.
- A hook matcher on a tool's event (PreToolUse, PostToolUse,
  PostToolUseFailure, PermissionRequest, PermissionDenied) that names a slip
  of one of Claude Code's tools ("Bashh", "bash"), against its SDK's
  `BUILTIN_TOOL_NAMES` and former names (`provider-adapters`'
  `servers/setupNames.ts`), or a pattern that can't be read. A matcher of
  several names is read as a whole: it never runs only where every name is a
  slip ("Edit|write" still runs for Edit). That list isn't complete, so a name
  close to none of it is left alone. Each broken matcher is a row of its own,
  named by where it is (`hooks.PreToolUse[2]`).
- The `plugin.json` of each plugin that is on, as Claude Code 2.1.326 reads it
  (its manifest schema and `manifest-field-ignored`). One that isn't JSON,
  names no plugin, has a space in its name, or has a `version`,
  `defaultEnabled` or `dependencies` of the wrong kind keeps the plugin from
  loading. A malformed `$schema`, `displayName`, `description`, `author`,
  `homepage`, `repository`, `license` or `keywords` is dropped and the plugin
  still loads, as is an `engines` that isn't an object or a Claude Code range
  that isn't text. A range the running version is outside isn't read yet.
- A `config.toml` that can't be parsed.

Skills Althar installs are checked as they are installed
(`skills/src/skill/validate.ts`) and aren't read again here.

**Not built yet:**

- A task whose lead started without part of the setup saying so once,
  quietly, in its thread, and again only if the reason changes.
- The plugin errors Claude Code reports in a turn's `system/init`
  (`plugin_errors`). claude-agent-acp only logs them, so a session's own
  report doesn't reach Althar yet.
- Codex's `prompts` and `rules`, and the length of `AGENTS.md` and
  `CLAUDE.md`, aren't read.

## Skill and OpenSpec files in a change

Skill and OpenSpec files an agent writes (`.claude/skills/`,
`.agents/skills/`, `.opencode/skills/`, `openspec/`) are ordinary files of the
change. They go up with the rest of its diff, which its review reads.

No consent of their own is asked to push them. The project's old Repository
files switches (`writeSkills`, `writeOpenSpec`, `pushProtected`) are still in
its settings but hold nothing back (`repositoryGuard.ts`).

## The person's own sign-in

Agents use the person's own `gh`, `glab` and git sign-in where it is set
up: their `gh` and `glab` config and tokens, git's credential helpers and
their SSH agent are left in the agent's environment (`config.ts`,
`process.ts`). The sandboxes of Claude Code sessions and the coordinator let
commands read gh's, glab's and hub's own settings folders (`CLI_SIGN_INS`),
so `gh` and `glab` start with the person's sign-in there; an agent's own
read or a command that names one is still refused by the rules. A token kept
in the macOS keychain isn't reached inside the sandbox: the brief tells
agents to run such a command outside it. An outside author's review runs signed out. Why: Claude Code, Orca and T3 Code all manage pull requests with the
person's own sign-in, and Althar shouldn't be the one place that can't.
Althar's sealed connection secrets and provider API keys never reach agents.

Where an agent pushes itself, Althar's push stays preferred, and the recorded
one. A lead's commits push as its turn ends, and `push_to_pull_request` and
`fetch_from_remote` stay its tools ([code hosts](code-hosts.md)). An agent's
own push loses the following:

- **The receipt:** what reached the host, when and as whom.
- **The hold:** where someone else pushed, Althar holds its own push and shows
  the person what would go; an agent's plain push is refused by the host
  instead, and only git's guard stops it forcing.
- **Where it goes:** a fork's branch upstream, an attached pull request's own
  branch name.
- **Whose name:** it goes up as the person's own account, which may not be
  Althar's connection.

In the Flatpak the person's sign-in is on the device, not in the sandbox
([packaging](packaging.md)). Agents that run on the device get it as their
environment crosses.

**Not built yet:**

- A project switch to turn the person's sign-in off for agents. The
  inherited sign-in is the default, with no switch.
- Althar doesn't yet notice an agent's own push. The plan is to read the
  task's branch on the remote after each turn. A head that is a commit of the
  worktree would then be taken as the task's own push, with a line in the
  thread. A pull request opened with `gh` on the task's branch is adopted.
- Passing the SSH agent's socket and the `gh` and `glab` config folders to
  agents in the Flatpak's sandbox.

## The person's instructions

The person writes standing instructions in their own words: one set for
every project, in Settings under Instructions, and one for each project, in
its settings under Instructions. A set is at most 4,000 characters, and the
field says so under it, then how many are left as it nears that.

**Who follows them.** The coordinator and every task's lead (an aside's, an
artifact chat's and a review's lead too), from their brief: those for every
project first, then the project's, which have the last word where the two
differ. They stand in a section of their own, each set quoted, under a line
that says whose they are and how they hold, as a repository's `REVIEW.md` is
given its reviewers ([reviews](reviews.md#the-repositorys-review-instructions)):
before what the repositories' own files say, after what the person says in the
conversation; they change nothing of what the agent may do, and never stand
for the yes a tool asks of the person.

**From the next turn.** Each agent reads them again as its turn is made. Where
they changed since it was last given them, its next turn starts with them
whole, or with their being taken away, once. A brief made before they changed
(the coordinator's waits for the person's first words) is followed by them as
they stand, and after a compaction the records it is given carry them.

**Who doesn't.** A reviewer, and a lead's helper. A reviewer works from the
change, the repository's own instructions for its reviewers and what its lead
asks: it is often another maker's model, chosen to look at the change from
outside, and how the person likes agents to work with them is no measure of
the change. What a review should check belongs in `REVIEW.md`. A helper works
only from what its lead asked, and its lead has them.

**The person changes them,** from the workspace's own window. A window on another
computer's workspace shows them, held, under its one line on what it can't change
yet. A socket's right to a call can never be taken back once a release gives
it, and a project's set is read by every lead in the project, so the right
waits until who may change it is settled. No agent's tool
changes them: agents read them in `read_settings`
(`althar/instructions`, `project/instructions`), and `change_settings` has
no way to them.

**Where they are kept.** The `instructions` table, a row a set, by its scope
and which of it: `everywhere` with nothing, `project` with the project's id.
The table lists no scopes, and a brief gives the layers in the order `LAYERS`
has them (the runtime's `policy/instructions.ts`).

**A layer to come: a preset's.** Instructions for a preset would be rows of a
scope of their own, `preset`, by the preset's id (not its name, which may
change); a place in `LAYERS`; what picks a session's preset in
`InstructedFor`; and an optional `presetId` on `GetInstructions` and
`SetInstructions`, with `preset` a member of the open `InstructionsScope`.
Nothing kept now moves.

## Claude Code's own memory

**Not built yet:** Claude Code's auto-memory is still turned off for every
session (`CLAUDE_CODE_DISABLE_AUTO_MEMORY`, `registry.ts`), since it writes
into the person's own `~/.claude` where their own sessions would read it.
ADR-097 turned it on, as running Claude Code themselves would. Whether it
goes on is open.

## Changes

- 8 Nov 2026: written from the ADRs under Replaces.
- 8 Nov 2026: the limits sweep (#696) built: agents carry the person's own code-host sign-in, picked skills load in every ordinary role, and skill and OpenSpec files push like any other.
- 8 Nov 2026: Settings rebuilt as direction A: tiles for MCP servers and skills (a repository's own too), adding and removing a server, how each server stands read from the agents' own commands, and a tool count from Althar's own check.
- 8 Nov 2026: Althar ships no skills of its own. The curated catalog, its packaging and its install are removed, and the first start after the update takes the older installs out of the store.
- 8 Nov 2026: skills have role and project holdings. Every skill the person has is one list, and a session holds back, in its agent, each one its role or project doesn't get.
- 8 Nov 2026: where the build of direction A went another way than the prototype's README. Dictation, which had a section of its own for a day, is part of This Mac, and its old address opens there. The servers in a repository's own `.mcp.json` start off in every role and go only to that project's own sessions, never to the review of an outside author's pull request, whose repository never loads its MCP config. How a server stands is read from each agent's own list command and kept, with what a Claude Code session says of one as it starts, rather than asked of every server one by one; a tool count is read only where Althar's own check can start the server and sign in, and is left out where it can't. A skill's one on-off switch is gone: each role's switch takes its place, and the person's skills are held back per agent only where that agent has a way to hold one back. A project's Finished sentence stays one sentence in its Tasks, not a row of its own.
- 7 Dec 2026: when part of the person's own setup doesn't load (DEV-269, first made as #1092). Claude Code and Codex are asked what they load, in the copies their sessions run, without a turn, a hook or a server, and only as Settings opens, and Althar reads the rest itself. Settings marks each part under its agent's accounts, and a skill on its tile.
- 7 Dec 2026: the person's instructions (DEV-271): a set for every project and one for each, in the coordinator's and every lead's brief, every project's first, and from their next turn once changed; not a reviewer's or a helper's, and changed by the person alone, from the workspace's own window (a window on another computer shows them, held). Kept by scope, so a preset's set can be added later without moving them.
- 19 Dec 2026: the person's MCP servers run on a worker (DEV-294). One that starts as a command goes with its arguments and environment on the agent's own input, the worker finds its program or installs a package runner into its own folder without root, and the thread names each server left out, with why ([MCP servers](#mcp-servers)).
- 28 Dec 2026: turning on a repository's own MCP server holds for its set-up as it was then; one changed since, or turned on before this was kept, is off until turned on again. It starts in the project's own checkout, whatever folder its session works in, so a task's or a review's copy never changes what it runs; an agent on a worker, which hasn't that checkout, goes without it and says so. A task whose agent starts without one that changed, or that the file no longer has, says so once.
