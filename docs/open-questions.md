# Open questions

Things we have not decided yet. They came up while designing the shell and the
chat primitives. Tick one off when it is settled, and say where it was decided
(the [decision document](decisions/README.md) it went into, an architecture
doc, a prototype). Newest at the top of each section. Links to old ADRs lead
to the decision document and section that now hold them.

Leanings are only where we are now. None of them are decisions.

"The kit" is `@althar/ui` (`packages/ui`). "The prototype" is the shell
prototype in the `althar-designs` repository (`prototypes/shell`).

## Left open by compacting the decisions, 8 November

The [decision documents](decisions/README.md) record what's built and what
was decided. These are what they leave open.

**Tasks and the coordinator**

- [x] **Asides and presets.** Built: chats are asides, pills over the
  coordinator's conversation, the latest first, and presets name a task's
  starting parts ([tasks](decisions/tasks.md#asides)). Those untouched for a
  week fold into one "N older" pill, which clears them together.
- [x] **Moving a running task.** Built: it moves between a worktree and Local,
  and changes the branch it works toward, at any time
  ([workspaces and runs](decisions/workspaces-and-runs.md#moving-a-running-task)).
- [ ] **Keeping what agents hand back.** Nothing in the artifact store is
  swept yet. How long each kind is kept, and a mark-and-sweep, are open
  ([tasks](decisions/tasks.md#what-agents-hand-back)).
- [ ] **The coordinator off Claude Code.** OpenCode and Windows have no
  sandbox to hold it, so its copies and the reader rules are its boundary
  there ([the coordinator](decisions/coordinator.md#its-copies-of-the-repositories)).
- [x] **Helpers.** Built: handed a change or in a copy of their own, on any
  agent, their results coming back as turns ([tasks](decisions/tasks.md#helpers)).
  Kimi's, Qwen Code's and Junie's own background helpers stay on, as nothing
  Althar owns switches them off.

**What agents may do, and the person's setup**

- [x] **"Run it" for an outside author's review.** Built: Run safely (a
  lockfile install with scripts off, from the base branch's registries,
  commands offline) or Trust fully ([reviews](decisions/reviews.md#run-it)).
- [ ] **Claude Code's own memory.** ADR-097 turned it on; main still turns it
  off, because it writes into the person's `~/.claude`
  ([the person's setup](decisions/the-persons-setup.md#claude-codes-own-memory)).
- [ ] **A repository's own `.mcp.json`.** It loads nowhere yet. Should it
  load where the agent's own trust would load it?
- [ ] **The keychain on a Mac.** Should the bundled Claude Code be patched so
  its sandbox denies the keychain's service?
- [ ] **An MCP broker.** Build one only if MCP calls are seen slipping past
  the agents' own hooks.
- [ ] **Skills per project.** There is no per-project choice of skills, and
  Codex may drop skills over its budget without saying so.

**Code hosts and trackers**

- [x] **The gated host and tracker calls.** Built on 12 November:
  `code_host_api` and `tracker_api`, with parsed GraphQL, protected API
  families, asked-for writes, durable receipts and explicit pagination.
- [ ] **A red main.** Should a failing default branch start one fix task by
  itself? Today the coordinator is only woken to read it.
- [ ] **Deleting a branch as a tool.** `delete_branch` on the person's word,
  and declining on Bitbucket Cloud. `post_review` is built, bound to the
  commit actually read and refusing self-approval.
- [x] **A lead's tags.** Built on 28 November: a lead's `push_tag` goes
  ahead on the person's word in its thread, and a lead merges on it too.
- [x] **A contributor's fork.** Attaching a fork's pull request, and pushing
  to it where its author lets maintainers edit (DEV-170).
- [ ] **The coordinator on the web.** Should it read the web under the
  project's switch, as leads do?

**Workspaces, runs and reviews**

- [ ] **The setup line kept by hand.** A setup line kept with
  `set_run_command` is still read after a recorded setup. Drop it, so the
  recorded setup is the one way?
- [ ] **Handing a running task between Local and a worktree** isn't built.
- [ ] **Reviews of the team's own pull requests.** ADR-097 gives them a
  worktree with setup, their code run in the sandbox, and the network. On
  main their lead has every lead tool and the network, but still reads a
  read-only copy and runs nothing of it; the rest waits on the
  task-as-parts work
  ([reviews](decisions/reviews.md#reviewing-someone-elses-pull-request)).
- [ ] **Posting a review on the person's word in the thread.** Today it is
  posted from its card, or by the project's setting for the team's reviews.

**Foundations and agents**

- [ ] **Open at login.** Should it be on by default? ADR-048 leaned off. The
  local socket listens by default since 7 Dec 2026, unless the person turns it
  off ([foundations](decisions/foundations.md#where-the-runtime-runs-and-who-may-reach-it)).
- [ ] **A headless host's sign-ins** (DEV-119): share the desktop's sealed
  sign-ins or keep its own. [ADR-103](decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md)
  holds it now.
- [ ] **Outside reviews on more agents.** ADR-082 planned running offline
  reviews of outside authors' pull requests on agents beyond Claude Code and
  OpenCode. It fits keeping those reviews offline; it isn't planned now.

**Scheduling and packaging**

- [ ] **Agents' sign-in inside the Flatpak.** How the person's SSH agent,
  `gh` and `glab` reach agents there; `--socket=ssh-auth` is the likely way.
- [ ] **What starts an automation, and where it runs.** Events as triggers
  (a review asked for, red checks on main, a label), a run that carries on
  its open pull request, cost caps for models paid per use, and runs in the
  cloud.
- [ ] **Releases.** Windows signing, a beta channel, adapters that update
  without an app release, and the window's source maps uploaded so its
  stacks read by name.
- [ ] **The Flatpak's status.** It stays experimental until a whole task has
  run under GNOME and KDE; a restart with the Secret portal isn't checked
  on either.

**The desktop app**

- [ ] **Agents driving the page beside the conversation** (ADR-100's
  direction D), through the main process's page module.
- [ ] **Comments on diff lines** (DEV-175), gathered as a page's comments are.
- [ ] **Conflicts and fixing checks in the step graph.** The runtime would
  have to treat them as steps first.
- [ ] **Windows' own caption buttons** (`titleBarOverlay`), once a build is
  checked on a real Windows machine.

## Automations, 19 October

Decided with the person on 21 October: five calls were theirs, the rest
taken where Claude Code, Codex, Cursor, Orca and Superset agree. The build
plan is [plans/automations.md](plans/automations.md), What was decided. The
prototype picked the Automations tab, as cards, each automation on its own
page.

- [x] **While Althar is closed.** While Althar runs, windows or not, with an
  opt-in "Open Althar at login, in the background"; no daemon.
- [x] **A run the computer slept through.** Once on waking, within its window.
- [x] **What a fire does.** Althar starts the kept plan; the coordinator
  isn't asked.
- [x] **Each run: a new task, or the open one carried on.** A choice on the
  automation, a new task each time by default; carrying on a change's open
  pull request comes later. A review automation makes one review a pull
  request.
- [x] **What it may do with nobody there.** Mostly anything, signed with the
  automation's name, never a merge. Its first review waits; the person can
  let the next ones post by themselves.
- [x] **Permission asks at night.** They don't stop a run: its task allows
  everything, by default, and pushing to the default branch is never
  allowed.
- [x] **Events from outside the team.** They fire nothing, unless allowed,
  and then the run only reads.
- [x] **The limits by default.** One place; an hour apart at least; 45
  minutes of work a run, over all its steps; runs a day capped for all
  automations together; stop on a usage limit; at most five pull requests
  open.
- [x] **The coordinator's reach.** Pause in words; resume and Run now on a
  small card; any other change on a card.
- [x] **Where they live.** In Althar, the person's own, on the computer they were
  made on; no files in the repository.
- [x] **Rules or automations** for what needs no agent, such as closing an
  issue when its pull request merges. Rules.
- [x] **The cloud.** This computer only now; a webhook relay later; then runs in
  the cloud, a product of their own, paid per use.
- [x] **A run's worktree.** Its task's own, as any task's; the clean-up of
  finished task folders (DEV-143) removes them.
- [x] **9:00 where the person is, or where it was made.** Where the person
  is.
- [x] **What Pause all stops.** Only what would start.
- [x] **"Run" on screen.** It joins the glossary for automations when the
  tab ships.

## Failures kept where they belong, 18 October

- [x] **What one failure may take down.** Only what it belongs to; one item
  of many says so on its own, and a loop goes on (ARCHITECTURE.md;
  [ADR-047](decisions/foundations.md#failures-stay-with-what-they-belong-to)).
- [x] **Whether a failure the runtime catches is reported.** Yes, where it
  is kept, unless the person caused it or can put it right: as a handled
  crash report, ten a launch (ADR-047).
- [x] **The all-or-nothing places left.** A sweep on 18 October found four;
  each item is now its own. Conflict rounds still `resolving` at launch are
  settled one by one, and a repository whose worktree is gone or whose git
  fails is that round's reason, not a stop for the rest. The lead's read of
  a task's pull requests says of one it can't read why ("web#3: Althar
  couldn't read it (…)") and reads the others. The plans' countdown and the
  usage-limit holds read each row on its own, give an item that fails a
  backoff (`backoff` in `instance/failures.ts`: 10 seconds, doubling, at most 10
  minutes), and start again after a round that fails whole (`keptGoing`).
  One waiting conflict round that can't be read is left out, and the rest
  still wait (ADR-047).

## Crash reports, 17 October

- [x] **Where errors and crashes go.** PostHog's error tracking, from the
  main process, masked, behind a switch of their own; no Sentry for now, and
  native minidumps stay on the computer, only their occurrence sent
  ([ADR-046](decisions/packaging.md#crash-reports)).
- [x] **On or off at first, and where it is asked.** On, asked once as a
  quiet line with its switch on the first screen, and in Settings beside
  Usage data (DEV-66; ADR-046).
- [ ] **Source maps.** Uploading the window's maps to PostHog in the release
  workflow, with posthog-cli and a key that can write them (DEV-62).
- [x] **An agent's adapter that dies.** Reported from the runtime as a
  handled failure when its session is lost: its id and how its process
  ended, never what it wrote (ADR-047).

## The Flatpak's sign-in key, 15 October

- [x] **A sign-in whose key is lost asks to be made again.** When
  `safeStorage.decryptString` throws, main marks the answer `unreadable`
  (`sealFailure`), and the runtime puts the connection in `reauth_required`
  ("sign in again") rather than reporting the keychain away.
- [x] **Keep a sign-in key across restarts on GNOME and KDE.** Every Linux
  Flatpak prefers Chromium's app-specific Secret portal seal (`v12`), KDE
  included; direct KWallet access is removed from this branch so browser apps
  do not share the normal key. If the portal is missing, Althar keeps the
  former synchronous safeStorage behavior only when the selected backend passes
  `keyringIsSafe`, encryption is available, and the backend is the private
  sandbox-local `gnome_libsecret` file. This fallback can be session only and
  may prompt again after restart. The runtime still carries opaque
  sealed values and never receives the key. See
  [ADR-028](decisions/packaging.md#off-a-mac-windows-and-the-keyring).
- [ ] **Run the real GNOME restart test.** It has not been run in this task's
  KDE-only sandbox. Follow the exact GNOME session or VM steps in ADR-028;
  verify GitHub stays connected after `flatpak kill dev.althar.app` and the
  second launch has no `OSCrypt generated a new password` message. #207
  replaces the closed #201's KDE-specific path with the app-specific portal
  path on both desktops.

## Notifications, 12 October

- [ ] **What gets an OS prompt.** The draft in
  [the notifications plan](plans/notifications.md) keeps actionable requests
  and ready/stopped tasks immediate, puts step reports and review conclusions
  in cross-project Activity, and leaves progress quiet. Confirm the defaults,
  digest interval, and project-level mute behavior before implementation.
- [ ] **Usage warnings before a limit.** ACP's usage update is context-window
  use/cost, not a provider plan window. Claude and Codex status side channels
  are described in architecture 03 but are not wired in the provider adapters;
  OpenCode API-key use has no plan window. Decide the warning threshold and
  whether to add each documented provider signal as an adapter capability.
- [ ] **Activity history.** The plan proposes durable read state, grouped by
  project. Decide retention and whether that state belongs to this device or
  is shared across Althar instances.

## Usage data, 12 October

- [x] **Where usage data goes from, and what can.** The main process, with
  posthog-node: named events and properties only, never a name, a path or
  anything written; the window has no SDK
  ([ADR-036](decisions/packaging.md#usage-data)).
- [x] **On or off at first.** On, with the switch in Settings only, not on
  the first screen; `DO_NOT_TRACK` keeps it off (settled with the person,
  15 October; ADR-036).
- [x] **US or EU.** US (`us.i.posthog.com`), where the project already is;
  the ticket had leaned to the EU cloud (settled with the person, 12
  October; ADR-036).
- [ ] **Consent in the EU.** A random install id kept on the device may
  need an explicit yes under ePrivacy; look again before the public launch.
- [ ] **The dashboard.** The funnel from Althar opened to a task settled, and
  day-1 and day-7 retention, are made in PostHog, with discarding client IP
  addresses turned on in the project's settings.

## Questions agents ask, 10 October

- [x] **What a question waits on.** The thread, not the session: it outlives
  a restart, the agent going and a switch of agent, and its answer is told
  to the agent on the thread next ([ADR-021](decisions/tasks.md#questions-to-the-person)).
- [x] **Which steps may ask.** The lead and the coordinator; a reviewer is
  given no way to (ADR-021).
- [x] **Answering from the home or the edge.** Not on its line: the home
  stays calm, a question's line says what it asks and Answer takes the person
  to it in the task, its first choice focused so a key picks and Enter
  answers (settled with the person, 10 October).
- [ ] **Codex and OpenCode ask in words.** Codex offers request_user_input
  only in its Plan mode; told to use it in the default mode, it once ended
  its turn with nothing said. OpenCode keeps its question tool off over ACP.
  A lead that asks in words ends its turn, is reminded to report, and then
  its step needs the person. Should Althar turn Codex's tool on
  (`tools.experimental_request_user_input`), or read a question out of a
  lead's last words?
- [ ] **Writing while a question waits.** A message the person queues waits
  behind the question, since the turn is blocked on it. Should what they
  write answer it, in their own words?
- [ ] **An answer whose agent has gone, when Althar stops in between.** The
  answer is kept, then queued for the thread, then an agent is started for
  it: three steps, not one. Althar going down between them leaves the
  answer kept but untold until the person next writes in the thread.
  Should the answer and its telling be one record that recovery picks up?

## What runs behind a task, 10 October

- [x] **Showing what a lead left running, and the pull requests a task
  listens to.** Over the composer, as the kit's pills, each stoppable
  (ADR-022).
- [ ] **Claude Code's sandbox and dev servers.** Its sandbox refuses a
  server's port, so a lead's `bun dev` fails unless it asks to run outside
  the sandbox. `sandbox.network.allowLocalBinding` would let it listen on
  this machine's ports only (macOS).
- [ ] **Listening again.** A pull request stopped listening to stays quiet
  until it is published again. A way to listen again, from its outputs,
  may be wanted.
- [ ] **Where a server answers, for sure.** Read from what it prints, for
  two minutes; a server that holds its output back never says. Ports from
  the process tree would say for every agent, OpenCode too.
- [ ] **The lead, told.** Claude Code tells its model when the person stops
  something it left running; Codex doesn't say. Whether Althar should tell
  the lead itself.
- [ ] **A turn of the agent's own.** Claude Code starts a turn when
  something it left running ends, which costs usage and shows in the
  thread. Whether to say so, or to keep it quieter.

## Mini tasks, 11 October

- [x] **Starting a task without the countdown.** For something small, such as
  trying something out, the coordinator starts a mini task at once: one lead, no review, nothing outside the project when it is
  done (docs/architecture/04, `start_task`).
- [ ] **What a mini task looks like.** It shows as any task does, on its
  card and on the board. Whether it should look lighter, and settle by itself
  once nothing it started is left running.
- [ ] **Turning one into a full task.** One that ends up changing things is
  on its branch. Whether the person, or the coordinator, can give it a review
  and a pull request after the fact.
- [x] **Running the project without an agent.** Althar keeps how each
  repository runs, works it out until then, and runs it itself (ADR-023).
- [ ] **Several processes that run together.** A web app and its API, or a
  server and a worker, are one command line today.
- [ ] **Two runs on one port.** A task's run and the default branch's may
  want the same port; the second says so in what it prints. Whether Althar
  should give each its own port where the command takes one.
- [ ] **A run per repository in a project of several.** The first that says
  how it runs is run; others need naming, as the coordinator can.
- [ ] **A picture of what a run shows.** The run card has the address, not
  the page. Whether Althar should open it once it answers, take a picture,
  and keep it on the card.

## Dictation, 10 October

- [x] **Where speech is turned into text.** On this machine only, with a
  model downloaded on the first press; never a hosted service or the
  person's own key (ADR-017).
- [x] **Code words.** The project's names are spelt as its code spells
  them, from what the runtime reads in git; biasing the model itself broke
  more than it fixed (ADR-017).
- [ ] **Names the model mishears as other words.** "Althar" comes out as
  "Alpha", "Halyard" as "Halliod". Respelling only joins words into names.
  A sound-alike match against the project's and people's names could catch
  these, at the risk of changing real words.
- [x] **Words as you speak.** Written down about once a second while the
  person talks, settled at pauses, and all of it once more when they stop
  (ADR-017). A streaming model stays a later option.
- [ ] **Removing the model.** It stays in the profile once downloaded
  (670 MB). Settings has no way to see or remove it yet. Leaning: a line
  under a Dictation section, in the calm Settings style: its size, and
  Remove.
- [x] **A shortcut to dictate.** ⌘⇧D starts and stops it; held, letting go
  stops it (ADR-017).
- [x] **Dictating from anywhere in the window.** The shortcut works on every
  screen, with or without a composer: with none, it listens in the pill at
  the window's foot and the person places it afterwards (ADR-017).
- [ ] **Dictating from outside Althar.** A global shortcut, from another app
  into a task, would need the window to come forward first, or the island to
  take it.
- [ ] **Windows on Arm.** sherpa-onnx has no prebuilt binary for it yet;
  the microphone would not show there until it does.

## A project's menu, 8 October

- [ ] **A project's intent.** The older Rooms prototype's project menu had
  "Change the intent", and the prototype's project head shows an intent
  where the app shows the project's name. Does a project still have an
  intent, a sentence the coordinator works towards, beside its name? Not
  built until that is settled.
- [x] **Telling a fork from the host.** The host is asked where it is
  connected, the remotes' names the fallback
  ([code hosts](decisions/code-hosts.md#a-forks-branches)).
- [ ] **Where a fork's pull requests open by default.** Today, on the fork,
  as before, until the person chooses the repository it came from. The
  prototype suggests the repository it came from. Leaning: suggest it once
  the host can say the person can't push there.
- [ ] **Removing for good.** Removing a project hides it and keeps its
  record, and adding its folder again brings it back as it was
  ([desktop app § A new project](decisions/desktop-app.md#a-new-project)).
  Nothing deletes its worktrees. Is there a list of removed projects, or a
  way to delete what Althar made for it?

## Screens that don't flicker, 7 October

- [x] **Where the window keeps what it read.** Settled on 7 October 2026 in
  [ADR-014](decisions/desktop-app.md#how-the-window-reads): one cache for the
  window's life (TanStack Query), ended by the change feed, with each screen
  reading before it shows and the launch covering the first reads.
- [ ] **Keeping open tabs mounted.** React's `<Activity>` would make a tab
  switch draw nothing new and keep scroll positions and drafts. Leaning:
  only if switching still feels slow with the cache; the person said to add
  it on top if needed.
- [ ] **The runtime pushing what changed.** Instead of the window reading
  again on a change, the runtime could send the new snapshot or the rows
  that moved, a step towards a replica in the window. Not yet: reads are
  cheap while the runtime is on the same machine.

## Project rules, 4 October

Decided in [ADR-013](decisions/what-agents-may-do.md#the-persons-rules).

- [ ] **Rules the sandbox hides from Althar.** Codex's `workspace-write`
  and Claude Code's sandboxed commands run without asking, so a project's
  command rule for something that stays in the worktree never fires.
  - Leaning: give each agent the project's command rules in its own form
    (Claude Code's ask rules, OpenCode's bash patterns, Codex's rules), so
    it asks Althar.
- [ ] **Rules on paths.** Changes to CI config or migrations, say. Agents
  differ in whether an edit inside the worktree reaches Althar at all:
  Claude Code's do, Codex's don't.
  - Leaning: after the command rules reach the agents, since the same work
    is needed.
- [ ] **Rules in the repository.** Other tools keep a project's rules in
  the repository, shared with the team, applying them once the folder is
  trusted.
  - Leaning: with the cloud, alongside rules an organisation manages.
- [x] **An allowlist for "Ask me".** Asking about everything, a person will
  want some commands let through, as Cursor's and Roo's allowlists do.
  Settled on 10 October 2026 in
  [ADR-018](decisions/what-agents-may-do.md#the-persons-rules) (DEV-21): allow
  rules by kind, by how a command starts, or exactly, kept by Allow always
  on a call and said in the rules screen's "Go ahead" sentence, where each
  can be taken out. What always asks or is never allowed still wins, and
  an allow rule answers before the coordinator is asked to judge.
- [x] **Who judges permission requests.** The coordinator, using its agent
  and model in a fresh read-only session, with task context and human fallback.
  Decided in [ADR-019](decisions/what-agents-may-do.md#ask-about-more-and-the-coordinator-decides). It
  judges only what no rule answers: never, what always asks and the allow
  rules all come first (ADR-018).
- [ ] **The network.** Rules on domains, as Codex's network proxy and Claude
  Code's `WebFetch(domain:…)` have.
- [ ] **A kind on more than one list.** The rules screen reads the rules as
  sentences, and each kind of request sits in one: moving it writes it on
  one list and takes it off the others (11 October). The runtime still keeps
  what it is given, so a kind put on two lists some other way reads as the
  first of them a request meets, Never before Ask me before Go ahead.
  - Leaning: the runtime keeps a kind on one list as it saves, the screen's
    way, so the rules as kept and as read never differ.

## Several accounts, 3 October

Decided in [ADR-012](decisions/agents.md#accounts).

- [ ] **Providers' terms on moving between one person's plans.** Several
  accounts that are each the person's own (work and personal, a client's
  plan) are ordinary. Moving work to another personal plan because one ran
  out is the part terms may object to. Re-check Anthropic's and OpenAI's
  terms before launch.
  - Settled after review of #23: rotation is off by default and turned on
    per project, among the accounts the project allows (ADR-012). Still
    re-check the terms before launch, and before ever making it the default.
- [ ] **What a home Althar makes shares with the person's usual folder.**
  Linked: Claude Code's settings, `CLAUDE.md`, agents, commands and plugins,
  and Codex's `config.toml`, `AGENTS.md` and skills. OpenCode's config stays
  under the person's `XDG_CONFIG_HOME` anyway.
  - Leaning: link settings and instructions, never anything that holds a
    token. MCP servers' OAuth stores stay per home, so each account signs in
    to them itself.
- [ ] **Loading a session across accounts.** A move to another account of
  the same agent starts a new session from a brief. With a shared history,
  the new account might load the old session instead. But provider-held
  state, such as encrypted reasoning and signed thinking, is tied to the
  account.
  - Leaning: a brief for now. Try loading where an agent allows it, behind
    the contract suite.
- [ ] **OpenCode without `XDG_DATA_HOME`.** That variable reaches every
  program the session runs. Is there an OpenCode-only way, such as
  `OPENCODE_DB` and an auth path?
  - For now (#23): the rest of the usual data folder is linked into the
    home, again at each session start, so mise, fnm and pnpm find their
    data. A tool that makes a new folder there mid-session makes it in the
    home. An OpenCode-only way would still be better.
- [ ] **Models per account.** Plans offer different models, Plus against Pro
  for example.
  - Leaning: models stay per agent until an account says otherwise. The
    picker says when a model isn't on the account that would run it.
- [ ] **Pinning a conversation to an account.**
  - Leaning: later. For now the project's rules and the person's order
    decide.
- [ ] **Which switchers first.**
  - Leaning: those that give each account a home, which are adopted as they
    are: `codex-profiles`, `~/.claude-*` folders and JoRo-Code's
    codex-account-switcher. The swapping and rotating kinds need nothing
    from Althar.

## Code hosts and trackers, 1 October

- [ ] **Who moves an issue's status.** When a task starts, opens its pull
  request, or the pull request merges, the issue it came from could move
  (started, in review, done). Althar could move it; the tracker's own Git
  integration may already move it, by the key in the branch (Linear does,
  Jira's apps link it); or the person does. Two of them moving the same field
  fight. A product question to try out before deciding. Althar puts the key
  in the branch and the pull request's title. Since 12 October it moves the
  issue to In Progress as its task's first step starts, once, on Linear and
  Jira, and since 18 October on Trello, unless the project's rules turn it
  off; it never moves one back from
  further along. In review and done are still open.
- [ ] **What reaches the lead from a pull request.** Settled on 1 October,
  after review: failed checks, and what the person and the repository's own
  people (those who can write to it) say. Anyone else, as on a public
  repository, stays in the thread, marked, for the person to pass on; bots'
  comments and Althar's own replies (known by their receipts) don't
  reach it. Still open: whether the lead should start for them when none is
  running, how often a lead may be woken before it needs the person, and the
  write-access check on Jira, whose comments don't carry it as GitHub's do.
  GitLab's adapter asks the project's members: the Developer role and above
  can write. Bitbucket's adapters ask: Data Center searches its users by the
  repository's write permission; Cloud tells only an admin who can write, so
  a member of the repository's workspace counts.
  *Prototype:* task 431, "Listening".
- [x] **How agents reach the hosts.** Settled on 1 October 2026: only through
  Althar. Althar pushes and opens pull requests as steps of the plan;
  agents read and reply through Althar's tools; the rules refuse `gh` and
  `glab` commands that change a host, and agents run without the person's
  sign-ins for them. After review, the environment is the boundary: git's
  credential helpers reset, no SSH agent, Althar's tokens sealed by the
  app, and the rules refuse reading credentials.
  [ADR-011](decisions/code-hosts.md#connectors).
  Decided again on 6 November 2026 in [ADR-097](decisions/what-agents-may-do.md#what-asks): Althar's way
  stays the preferred and recorded one, and agents may use the person's own
  sign-in and MCP servers, with what can't be undone on the person's word.
- [x] **A lead that needs the person's git sign-in.** A project with private
  dependencies (a git URL in its lockfile, a private registry reached over
  SSH) can't install them while agents run without the person's credential
  helper and SSH agent. Leaning: a project setting that passes them to the
  lead, never to readers, off unless turned on, and said where the plan is.
  Until then such a project's setup command runs outside the agent.
  Settled on 6 November 2026 in ADR-097: agents keep the person's `gh`,
  `glab`, credential helpers and SSH agent where they have them set up,
  behind a project switch that is on by default.
- [ ] **A sandbox for agents' shells.** The environment keeps the person's
  ambient sign-ins from agents, and the rules refuse the keychain and git's
  helpers, and since DEV-69 any request that names where people keep keys
  and sign-ins (`~/.git-credentials`, `~/.ssh`, a cloud CLI's config), and
  Claude Code's sandbox is given those places as denied reads. But a command
  an agent's sandbox runs without asking never reaches the rules, Codex's
  sandbox reads anywhere, and a command can find such a file without naming
  it (DEV-69's safety pass). Only running agents in a
  sandbox of Althar's own closes that:
  macOS's sandbox profiles, a container, or a separate user. Also: agents'
  own API keys (03, "API keys and OAuth") should be sealed the way code hosts' tokens
  are, not kept where `security` reads them.

## The coordinator loop, 30 September

- [x] **How read-only the coordinator and reviewers are.** Settled on 30
  September 2026 in the review of #15: every reader reads a throwaway copy,
  its agent's sandbox is read-only where that still lets it call Althar's
  tools, and the reader rules, an allowlist of commands and flags, are the
  backstop. Plan modes stay out while they refuse MCP tools.
  [ADR-004](decisions/coordinator.md#always-on),
  [architecture 04](architecture/04-coordinator.md).
- [x] **What an agent's closing words are for, once a step reports.**
  Settled on 30 September 2026 in the review of #15: they fold with the work
  that led to the step's result.
- [x] **A ready task's header.** Settled on 30 September 2026 in the review of
  #15: the header reads the run, as the card does, and says Ready.

## Releases and updates, 11 October

Decided in ADR-024 for the first testers: Developer ID signing, notarytool,
one stable track from GitHub Releases, restart only at the person's word and
never under running work.

- [ ] **A beta channel.** Testers and everyone else share one track for now.
  Leaning: a `beta` channel (electron-updater's `latest`/`beta` files) once
  there are more than friends testing, chosen in Settings.
- [ ] **Rolling back.** An update that breaks something is fixed by the next;
  a migration can't be undone. Keep the previous app and a copy of the store
  before migrating, or make every migration reversible?
- [ ] **Adapters over the air** (DEV-46). Today a new adapter means an app
  release. Shipping adapter bundles alone needs them verified before they
  run as Althar's identity.
- [x] **One entitlements file for every helper.** electron-builder gives all
  of them the agents' entitlements (JIT, unsigned executable memory, no
  library validation). Decided in ADR-033: each executable is signed with
  its own, and only Claude Code's binary may load any library.
- [ ] **A download link that stays the same.** The site and the README link
  the Releases page. A fixed asset name (`Althar-arm64.dmg`) would let
  `releases/latest/download/…` start the download directly.

## The desktop app, 29 September

- [x] **Running the bundled adapters once the app is signed.** They run on
  Electron's own binary as Node (`ELECTRON_RUN_AS_NODE`), so the RunAsNode
  fuse has to stay on, and then anything can run Althar's signed binary as
  Node with the app's entitlements. Decided in ADR-033: the app ships Node
  for them and the fuse is off. A utility process per adapter was tried
  and can't own the adapter's process group.

- [ ] **Task numbers.** The kit's header and crumb show a task's number
  (#418); tasks have slugs, not numbers, so the app shows the title alone.
  Leaning: a number per project, given by the store when the task is made.
- [ ] **What an answered call leaves in the thread.** Today it disappears once
  the thread is read again. Leaning: it folds to the line the kit draws
  ("Allowed once"), kept as a thread item, so the thread says who allowed what.
- [ ] **The packaged app's `PATH`.** Started from the Finder, the app gets a
  short `PATH`, so agents installed on the user's own (OpenCode, the `claude`
  command Claude's status check runs) aren't found. Read the login shell's
  `PATH` once at start, as other Electron apps do, or ask for each agent's
  location? Leaning: the login shell's. A worktree's setup already runs in
  the person's login shell (ADR-023); a run of the project doesn't yet.

## The harness, 28 September

- [x] **How Althar reaches agents.** Settled: ACP for every agent, with
  Claude Code, Codex and OpenCode interchangeable in the MVP, and native side
  channels where ACP falls short.
  [ADR-002](decisions/agents.md#acp-for-every-agent).
- [x] **The shell.** Settled: Electron, with the runtime in a utility process.
  [ADR-003](decisions/foundations.md#the-shell-and-the-runtime).
- [x] **What the coordinator is.** Settled: an agent session with Althar's
  tools and read-only access; Althar keeps its conversation.
  [ADR-004](decisions/coordinator.md#always-on),
  [architecture 04](architecture/04-coordinator.md).
- [x] **Switching agent mid-task.** Settled for the MVP: the new agent takes
  over everything, from a brief, in the same workspace. Changing model within
  an agent keeps the session.
  [ADR-005](decisions/agents.md#briefs-and-switching-agent-or-model).
- [x] **Workspaces.** Settled: a git worktree per task, shared by its steps.
  [ADR-006](decisions/workspaces-and-runs.md#worktree).
- [x] **How much rigour the proof of concept gets.** Settled: shortcuts in
  behaviour, never in recorded facts or data shapes.
  [ADR-008](decisions/foundations.md#recorded-facts-are-complete-behaviour-may-start-simple).
- [ ] **Tuning a switch.** When you switch because you don't like the work,
  should the new agent get a fresh take without the old agent's reasoning,
  start from base rather than the current code, or get a generated handoff
  in Amp's style? How does the switch menu offer that?
- [x] **Changing model in OpenCode.** Settled by OpenCode itself: 1.18.31
  changes model and mode per session over ACP. Checked with the adapter's probe
  and the contract suite.
- [ ] **Claude Code starts in the user's own default mode.** On a machine where
  that is `bypassPermissions`, the Agent SDK approves every tool call itself.
  Althar sets the mode on every session and turns bypass off for the
  session's life, so this is handled, but should Althar also warn when the
  user's Claude Code defaults to bypass, since their own use of it skips every
  check?
- [ ] **Usage limits in ACP itself.** Researched 15 October 2026
  ([plan](plans/plan-usage.md#decision)). ACP has no plan windows yet: a
  quotas RFD is open as [PR #2316](https://github.com/agentclientprotocol/agent-client-protocol/pull/2316),
  and ACP v2 is a Draft that leaves usage unchanged. Settled with the person:
  usage data is required for every agent and every subscription account.
  The rule: ACP, then an adapter extension, then the agent's own channel,
  then the provider's usage endpoint (read-only, under a narrow exception to
  architecture 03 rule 3), errors only as the floor. Claude is the exception
  to the endpoint step (Anthropic's terms). Don't write our own ACP proposal
  unless #2316 is declined. Open until #2316 is accepted or declined.
- [ ] **Amend rule 3 for a usage read.** Agreed in outline on 15 October
  2026 with the person: a narrow exception, an account's token in memory for
  one call to a per-provider allowlisted usage URL, never written,
  refreshed, logged or sent elsewhere, no Claude endpoint. Taken out of
  #218 on review, since no source could run it yet; open until a spike shows
  a real one ([#221](https://github.com/AltharIDE/althar/issues/221); the
  draft is in [the plan](plans/plan-usage.md#the-exception-to-rule-3)).
- [ ] **OpenCode 2.x usage.** OpenCode Go is read from OpenCode's own
  `opencode api --standalone experimental.usage.limits`, through the
  account's OpenCode Console sign-in (3 November 2026, 2.2.5); an account
  with Go's key alone is connected, unread. Open for its other plan
  providers, kept in `opencode.db`, until OpenCode documents a way to read
  one account's usage
  ([research](plans/plan-usage.md#the-exception-to-rule-3)).
- [ ] **Claude accounts with no session.** Can the Agent SDK's
  `usage_EXPERIMENTAL…()` or a probe session read them within Anthropic's
  terms? If not, they stay uncovered until Anthropic allows a read.
- [x] **Usage warnings and the usage tab.** Settled on a prototype (22
  October 2026): no warnings at thresholds, no notices and no tab, but a plan
  gauge in the bar after CPU and memory that says who is nearly out beside
  it, its peek on Ctrl/Cmd+U, and each model's room in the pickers
  ([plan](plans/plan-usage.md#where-the-window-shows-it)). The coordinator
  sees each model's room in `list_models`. Still open: an operating-system
  notification, and the 1-month window (no source yet for Claude or Codex).
- [x] **Agent settings that approve before Althar sees.** Settled: every
  session gets settings that make the agent ask, and they win over the user's
  and the repository's own. Claude gets ask rules per session (ask beats allow
  in every settings file), Codex runs in `workspace-write` rather than its
  auto-review `agent` mode, and OpenCode gets inline config. Checked on 29
  September 2026 against a repository whose settings allow everything.
  [Architecture 03](architecture/03-agent-runtime-and-auth.md#permission-routing).
- [x] **What Claude's ask rules don't reach.** Settled on 29 September 2026:
  Claude sessions load only the MCP servers Althar gives them
  (`strictMcpConfig`), so the user's and the repository's own servers, whose
  tools the ask list doesn't cover, never load. A hook that approves can't
  get past an ask rule; checked with a repository whose hook approves every
  tool call. What stays open is below, under trusting a repository's agent
  settings. ADR-097 loads the person's own servers in every role, each with
  an ask rule, so their calls still reach Althar.
- [ ] **Trusting a repository's agent settings.** A repository's hooks
  (`.claude/settings.json`, `.codex/hooks.json`) and Codex project config run
  as code on the Mac whenever the agent uses a tool. Claude's SDK loads them
  without the trust prompt its app shows, and codex-acp marks every session
  folder trusted. Agent Orchestrator is criticised for exactly this
  ([AO#3280](https://github.com/Untrivial-ai/agent-orchestrator/issues/3280)).
  Leaning: opening a project is the trust step, and it says what the
  repository's agent settings will run; untrusted, Claude sessions get
  `disableAllHooks`. Codex can't be told not to trust a folder through
  codex-acp yet.
- [x] **Shell commands that write outside the worktree.** Settled on 29
  September 2026: each agent's own sandbox is the boundary where it has one.
  Codex's is on in `workspace-write`; Claude Code's is now switched on for
  every session, so a command that stays inside runs without asking and one
  that has to leave (the network, a write elsewhere) reaches Althar. The
  rules read commands as a shell would, for pushes and for the places they
  write, as a second line. Still to do: wrap OpenCode, which has no sandbox,
  in the same sandbox-runtime Claude uses. Dev containers stay a later,
  per-project option: isolation, setup and services per task, but Docker,
  sign-in inside the container and no macOS toolchains.
- [x] **Codex commits in a worktree.** Settled on 29 September 2026: the
  sandbox stays as it is, and the rules allow git's own writes for the task
  (`git add`, `git commit`), so Codex's requests are answered without the
  person, and each is recorded. Making the repository's `.git` writable was
  rejected: it would expose its hooks, config and every other branch. Codex's
  own users rejected it for the same reason
  ([openai/codex#48717](https://github.com/openai/codex/issues/48717)).
  Claude's sandbox already lets a worktree write the main `.git`, hooks and
  config excepted.
- [ ] **Reads and fetches outside the worktree.** The rules allow them, as
  the MVP plan says: agents read widely, and fetch docs. But reading a secret
  and then fetching is how data would leave. Claude's sandbox asks per host
  for the network; Codex's has the network off. Ask for reads of known secret
  places (`~/.ssh`, `.env` outside the worktree), limit hosts per project, or
  accept it for now?
- [ ] **The coordinator's defaults.** Settled on 30 September 2026: it starts
  on the agent and model you last used, and says so and offers the others
  when that one isn't signed in; it answers questions itself, and only changes
  become tasks; the countdown is 25 seconds and the runtime owns it
  ([MVP plan](plans/mvp.md)). Still open: whether task events prompt it, and
  whether it can skip the countdown when you asked for exactly that task. See
  [architecture 04](architecture/04-coordinator.md).
- [x] **Where worktrees live.** Settled: `~/Althar/<project>/<task>/<repository>`,
  with a root that can be changed per project.
  [ADR-006](decisions/workspaces-and-runs.md#worktree).
- [x] **How the lead, Verify and Review work together.** Settled: the lead's
  session spans its nodes, Verify runs the project's checks, review and
  settling loop for at most 3 rounds, reviewers are read-only, and the default
  reviewer is another provider's strongest model (since overtaken by the person's
  model preferences: [how models are picked](decisions/agents.md#how-models-are-picked)).
  [Architecture 05](architecture/05-workflow-engine.md). The demo runs them as
  one fixed graph ([MVP plan](plans/mvp.md)).
- [x] **Setup per worktree.** Settled on 11 October 2026: each repository's
  setup is the one a run of the project starts with, kept by agents with
  `set_run_command`, else the install its lockfile names; Althar runs it in
  each new worktree before the lead starts, outside the lead's sandbox.
  Files to copy in, such as `.env`, are still undeclared.
  [ADR-023](decisions/workspaces-and-runs.md#running-the-project). On 30 September 2026
  the user took Verify out of the plan, since it would rebuild CI; checking
  the work becomes a manual QA step later.
- [ ] **An acceptance-criteria checker.** A step type that checks the change
  against the task's acceptance criteria, beside Review. When, and what does
  it return?
- [ ] **"Strongest available model."** How Althar ranks models per provider
  for the default reviewer: a list it ships and updates, or something the
  agent reports?

## From the design review, 27 September

- [x] **Stop, interrupt and cancel are one square today.** Settled as the
  leaning: the composer's square interrupts the lead's turn and keeps the task
  ("Interrupted by you"); ⌘Enter or Send now interrupts and continues; the
  task menu offers, each only where it applies, Start now, Mark ready for
  review, Stop, Resume, Abandon (asked first) and Reopen (an abandoned task
  only, never a merged one), and only Stop sets "Stopped", drawn as a pause
  and never as a square. Decided in the kit (Composer, You, Furniture,
  TaskMenu, AbandonTask, TaskGlyph) and the prototype's task view; built on
  10 October (DEV-31), with what each does in
  [Architecture 05](architecture/05-workflow-engine.md#task-and-run-lifecycle).
  Supersede-pending has no control yet.
- [x] **What a stuck task looks like.** Settled: a violet call in the thread
  (kit `thread/Stuck`): what it tried, why as the lead reads it, the failing
  output, then Tell the lead, Try another agent or Abandon. On the board it is
  a CallCard with no choices. After a restart, a quiet line says Althar is
  checking where the lead had got to, then that nothing ran twice
  (`Restarted`). Prototype: the chat specimen's "When it can't finish".
  Still open: a "take it over yourself" choice, and what `uncertain` looks like
  when a side effect can't be confirmed.
- [x] **"Next step" means two things.** Settled as the leaning: "Enter queues
  it; the lead reads it next". Kit: Composer and You.
- [x] **One vocabulary.** Settled: [the glossary](glossary.md) lists the UI's
  words with the model's word beside each, and the words the UI doesn't use.
  The prototype's task data no longer says canonical, episodic or worker.
  "Agent" versus "runtime" is still to align (see the glossary).
- [ ] **Whose call is it?** "Needs you" assumes one person per project. Once a
  project is shared, a call needs an addressee, and someone else's call
  probably isn't violet for you.
- [ ] **Clocks only while visible, versus autonomy.** The principles say
  clocks run only while you can see them. A plan you never look at then never
  starts. Which wins?
- [x] **Decorative motion.** Settled as the leaning: the Linear card's squares
  hold a still frame until you point at or focus the card (kit `Pixels`,
  `playing`).

## Before a project: first run and sources

- [ ] **Repositories found twice off a Mac.** The first screen and a new
  project list each repository found once, by where it is on disk. On
  Windows one folder has more than one name (its case, a drive's letter),
  which that hasn't been tried against, so one may be listed twice. Left
  until Althar runs on Windows (DEV-71).
- [ ] **One way in, not two.** "Open a repository" and "New project" read as
  the same thing. Leaning, now in the kit and the prototype: one entrance,
  New project, which opens the folder picker (several folders, or cancel for
  none) and then the form with what was chosen. Dropping folders on the window
  does the same. This departs from the two entrances in architecture doc 01;
  if it holds, the doc should change.
- [x] **The welcome.** Settled in [ADR-083](decisions/desktop-app.md#the-welcome):
  the first screen is one card of steps, a tour of four scenes of the real
  components first (once on a computer, and skippable), then the agents, the
  first project, its code host and a tracker; a new project's empty
  conversation asks for the code host and tracker not connected. The
  drafting table's camera and opening went; its scenes stayed. Still open:
  replaying the tour from the Help menu, and whether a major update gets a
  page of its own.
- [ ] **Explaining "lead" before anyone has met one.** The new-project form now
  says "The agent in charge decides", with the note that each task has one
  agent in charge of it, its lead. ProjectRules uses the same title. Does
  "lead" need to be on screen at all before the first task?
- [ ] **The order of agents.** "Move the work to the next agent free" follows
  "the order of your connections", but nothing sets that order. Drag to order
  in the agents list, or a per-project order in the rules?
- [ ] **What an agent row offers once it is ready.** Today a ready row says who
  it is signed in as, and nothing else. Does it need "use for this project",
  a default model, or a sign-out that hands off to the agent's own?
- [ ] **API keys and local models.** Adding another agent (apps Althar can
  run but didn't find, APIs that take a key, model servers on this Mac, any
  agent that speaks ACP by its command) has no screen since the unused
  `ConnectAgent` panel was removed. Leaning: keys and local models run
  through OpenCode, so Althar still calls no model API itself
  ([ADR-002](decisions/agents.md#acp-for-every-agent)). Open: where adding one
  lives in Settings, which apps and APIs are listed at launch, and how a
  connected key shows in the agent list.
- [ ] **Choosing subpaths in a workspace.** The map offers "only these
  folders" as one suggested choice. Choosing folders freely needs a tree
  picker, which doesn't exist yet.
- [ ] **The Sources view.** Every repository's state on this device (ready,
  needs mapping, needs access, changed, unavailable) has vocabulary but no
  screen. It is probably SourceMap with a state per row, in project settings.

## Autonomy: how often Althar pulls you in

- [ ] **Review findings: when do they reach you?** The default is that the lead
  settles them (fixes, or sets aside with a reason), and you see only what it
  can't settle. That default is set per project, and can be changed from any
  review. We may only learn the right default from user testing.
  *Prototype:* chat workshop, Steps → "Review, settled by the lead", and the
  "Findings reach you" menu.
- [ ] **A learning period.** Could Althar start by asking about everything
  and ask less as you agree with the lead's calls? Open: what counts as
  agreement, whether it is per project or per kind of decision, and how you see
  where it stands ("6 of 10 so far"). We don't yet know how to build it.
- [x] **Permissions: who answers.** The coordinator answers requests outside
  explicit always-ask and never rules when its mode is selected. Its failures
  and uncertainty reach the person; readers remain read-only. See
  [ADR-019](decisions/what-agents-may-do.md#ask-about-more-and-the-coordinator-decides).
- [ ] **Project rules: when and where they are set.** Leaning: creating a
  project asks only its name, its colour and its folders, and every rule
  starts at its default; who answers when agents need a yes is the first a
  person changes, on the rules screen. Can a task tighten the rules but never loosen them? Where
  are they stored? (See Memory below.)
- [ ] **Kinds of permission.** Commands, web fetches, MCP tools, writes
  outside the workspace, spending, messages to people. Should each kind have
  its own rule, or should there be one list?
  Compared with Claude Code (allow, ask and deny rules per tool, with patterns
  like `Bash(git push:*)`, `Read(./.env)`, `WebFetch(domain:…)`), Codex (a
  sandbox for writes and network, plus an approval mode) and Cursor (command
  allow and deny lists, protection for dotfiles and deletions), Project rules
  covered who answers and what asks. It now also has a **Never** list: hard
  refusals that hold even with everything allowed. Still open:
  - ~~**Allow rules.** Under "Ask me", nothing is pre-approved, so `bun test`
    would ask every time.~~ Settled in
    [ADR-018](decisions/what-agents-may-do.md#the-persons-rules): command rules
    carry allow beside ask and never, and kinds can be always allowed;
    Allow always on a card writes one (Althar's own, never the agent's
    `allow_always`).
  - **Rules from the coordinator's answers.** Where the coordinator decides,
    an allow rule answers before it (ADR-018, ADR-019), but the coordinator
    keeps none itself and judges each request afresh. When it allows the same
    command again and again, should Althar offer the person the allow rule
    that would spare those judgments? Leaning: a quiet suggestion on the
    rules screen, kept only by the person.
  - **Patterns.** Rules are plain sentences now. Leaning: each rule has a
    kind and a pattern (command prefix, path glob, domain, MCP server and
    tool), with the sentence as its label.
  - **Reach, apart from who answers.** Where agents can write (the task's
    worktree, plus listed paths) and whether they have the network (off,
    listed domains, on). This is a sandbox, not a permission, so nothing
    asks. Does Althar enforce it, or pass it to each runtime's own sandbox?
  - **Scopes.** A personal layer (mine, on this machine) and an organisation
    layer that a project can't loosen.
  *Prototype:* none yet for allow rules, patterns or reach.

## Starting and finishing a task

- [ ] **When is a PR opened?** Settled for the MVP: when the graph finishes,
  a draft PR opens automatically. It's cheap and reversible, CI runs on it,
  and marking it ready and merging stay with you
  ([MVP plan](plans/mvp.md)). Later it becomes a project rule
  ("When a task is done"), shown as the last step of the plan. Still open:
  - Should a task that only answers a question, or makes no code change, skip
    it?
  - Does the lead mark the PR ready once review and checks pass?
  *Prototype:* Project rules, and the last step in "Task about to start".
- [ ] **The plan before a task starts.** The coordinator shows the task's
  steps once, with the agent for each (changeable), optional steps you can
  skip, and a 30 second countdown. Leaving it alone is a yes. Open:
  - The countdown only runs while the plan is on screen. What if you never
    look? Should it start after a longer limit, or wait?
  - Which steps can be skipped, and does a rule-required step ever become
    skippable?
  - Is 30 seconds right?
  *Prototype:* Coordinator → "Task about to start".
- [x] **The task card as status.** Settled: each status change is posted as
  a new card at that point in the coordinator's conversation, so the live card
  is always the latest. The card it replaces folds into one quiet line in its
  old place (what changed, the step it had reached, the time), and the most
  recent line links down to the live card. *Prototype:* Coordinator → "Task
  over time".
- [ ] **Which changes get a new card.** Every step move, or only status
  (running / waiting on you / done)? A long graph would post a lot of cards.
  Leaning: every step move for now, and see if it's noisy.
- [ ] **A plan step whose agent is out.** Leaning: the plan says the step
  waits for the reset, and the countdown still runs; changing the agent
  removes the wait. Open: should the coordinator move an optional step to a
  free agent by itself, and only leave rule-pinned steps waiting?
  *Prototype:* Coordinator → "Plan, an agent is out".
- [x] **Effort in the plan.** Each step carries its own model and effort,
  which the person sets on the plan's card. Does the coordinator recommend
  effort per step, or always start at the model's default?
  Settled on 12 October 2026: the coordinator may name an effort for each
  step, from the ones `list_models` gives for its model, by what the step
  needs and what the person has said they prefer; it shows on the card as
  the person's own would, and they can change it. Left out, which its brief
  asks when unsure, a step starts at the person's default for the model, or
  else the model's own (docs/architecture/04).
- [x] **Allow all, with always-ask items in the stack.** "Allow all 7"
  currently covers pushing to main too. Should items the rules keep for you
  be left out of Allow all?
  *Prototype:* Permissions → "Many at once".
  Settled for now on 10 October 2026 (DEV-21,
  [ADR-018](decisions/what-agents-may-do.md#the-persons-rules)): Allow all allows
  every card in the stack once, the always-ask ones too, since each was kept
  for the person and they see the count. It never keeps a rule.
- [x] **Pasted links.** Settled on 1 October 2026: issues and pull requests
  from the connected code hosts and trackers unfurl, through Althar's own
  connectors, not MCP servers
  ([ADR-011](decisions/code-hosts.md#connectors)). Other
  sources, such as Sentry and Notion, wait for the MCP broker.

## Steps, agents and the graph

- [ ] **Aggregating agents across layers.** There are four layers:
  coordinator → task lead → steps → sub-agents. How does the architecture keep
  one coherent picture across them (status, cost, limits, permissions,
  what is waiting on whom) without every layer reporting everything?
- [ ] **Talking to a parallel step.** The thread has a tab per reviewer, plus
  "Both". Open: does "Both" send to each reviewer separately, or to the
  combine step? Does a message to one reviewer restart only that one?
  *Prototype:* Parallel review → Thread.
- [ ] **Undo window for graph changes.** Currently 10 seconds; nodes the
  change adds are held until the window closes. Open:
  - Does a stop that is part of the change also wait, or happen at once?
  - Is the window per change or per project?
  - What happens if you are not looking during those 10 seconds?
- [ ] **When reviewers disagree.** Today the lead decides, and asks you
  ("Your call") only when nothing on the task settles it. Is "nothing settles
  it" something we can actually detect?

## Usage limits

- [ ] **Limits on steps, not just the lead.** A limit belongs to one of an
  agent's accounts ([ADR-012](decisions/agents.md#accounts)),
  so it pauses every agent on that account at once: the lead, its steps, and
  their sub-agents. Leaning: a project rule moves the work to the
  next free agent, which shows as a quiet line, and the card appears only when
  the rule says to ask. Confirmed limits are classified from errors today;
  pre-limit account-status side channels described in
  [architecture 03](architecture/03-agent-runtime-and-auth.md) are not yet
  read by the provider adapters
  ([gap list](../packages/provider-adapters/ARCHITECTURE.md)).
  Open:
  - Does paused work move back after the reset?
  - What if no other runtime is connected?
  - What about a step that must stay on one model, such as a review that
    specifically wants a different lab from the lead?

## Memory and where things live

- [x] **Where memory lives, including review instructions.** Settled on 6
  December 2026 as a mix. A team's instructions live in the repository:
  `REVIEW.md` and `.althar/review.md`, read from its default branch, go to
  every reviewer
  ([reviews](decisions/reviews.md#the-repositorys-review-instructions)).
  What Althar learns from the person lives in its store, as the project's
  notes ([the coordinator](decisions/coordinator.md#the-projects-notes)).
- [x] **The person's own instructions.** Settled on 7 December 2026: one set
  for every project and one for each, which the person writes in Settings and
  in the project's settings, given to the coordinator and every lead, never a
  reviewer ([the person's setup](decisions/the-persons-setup.md#the-persons-instructions)).
- [ ] **Instructions for a preset.** A third set, by the preset's id, which
  the storage leaves room for. Wanted once presets are renamed?
- [ ] **When a dismissal reaches `review.md`.** At dismissal, or once the
  knowledge candidate is accepted? Leaning: once accepted, with the line shown
  as pending until then.
- [ ] **Dismissing without a reason.** Allowed. It still goes to the lead,
  but nothing is kept for future reviews unless you add a reason. Is a bare
  dismissal worth learning from at all?

## Chat primitives

- [ ] **What agents can hand back.** Images, markdown documents, other files
  (the file card), tables and command output are built (ADR-020). Still
  open: screen recordings of a UI flow, and generated PDFs. Do those get the
  file card, or their own viewers?
- [ ] **How long what agents hand back is kept.** Pictures and command output
  are kept in the artifact store, by digest, with nothing swept yet (ADR-020),
  and so are the images the person sends with a message.
  How long does each kind stay: for the task's life, a set time, or until the
  profile is cleaned? Leaning: mark-and-sweep from the thread items, with
  logs going first, once a task is settled.
- [ ] **Which written files are handed back.** A markdown document a lead
  writes whole stands under its turn as a card; a file it points at gets the
  file card; other files it writes are the task's change, with no card.
  Should an edited document (a README) stand too? Leaning: no, it is part of
  the change.
- [ ] **Pictures outside the worktree.** A picture a link points at is read
  only from inside the folders the agent works in; a browser tool that saves
  its screenshots in a temporary folder hands back a link that isn't
  followed. Leaning: allow the system's temporary folder for pictures only,
  if it comes up.
- [ ] **"Every finding" mode.** Each open finding waits for you, with Have it
  fixed / Say what to do / Dismiss, plus "Leave them to the lead". Does the
  lead start on the findings you've answered, or wait for the whole list?
  *Prototype:* Review → "Waits for you".
- [ ] **Answering a finding.** The choices are have it fixed, say what to do
  instead, or dismiss, and each can be undone. Until when? Leaning: until the
  lead starts its next round.

- [ ] **MCP calls closed by default** in the thread. They're open in the
  catalogue only so the result shows.
- [ ] **Terminal finish.** Paper for now; Dark stays as a variant in the
  workshop. The command-to-copy snippet follows the same finish.
