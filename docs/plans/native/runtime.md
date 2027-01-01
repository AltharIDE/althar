# The runtime in Rust: a plan

Proposed 20 December 2026, from a read-only survey of `/home/user/althar`. Paths in the plan are relative to the repository root, the way a plan file cites them. The last section gives the critical files as absolute paths.

## In short

1. **Rewrite the whole runtime, but don't use a strangler for the writer.** The store has one writer, holding the `.owner` lock. The runtime keeps state in memory: sessions, Busy's places, Live, presence and git caches. Phase 0 counted five things screens read that the log doesn't hold. Because of that, Rust can only ever serve reads beside a TypeScript (TS) writer. Moving the writer means moving every work layer at once, in one cut per profile, at a launch boundary. Switching runtimes is a restart, and the other runtime reconciles what the first left. Real things still run early: Rust reads a real profile in R1, and the Rust runtime serves the existing Electron e2e specs through a bridge long before the switch.
2. **The runtime is a separate process, `althar-runtime`.** The shell already supervises it over fd 3 (`apps/native/crates/shell/src/runtime/`). The CLI links the same library. The host becomes the same binary with host subcommands. Running it in-process would save a few MiB. A separate process keeps crash isolation, lets the runtime restart without the window, keeps file descriptors clean for agents, and gives desktop, headless host and CLI one shape.
3. **Use tokio.** `apps/worker` and `apps/relay` are already on tokio 1.54.1, tonic and hyper, and rmcp (MCP's Rust SDK) needs it. GPUI's executor never meets it, because the runtime runs in its own process. SQLite uses rusqlite: one writer thread whose transaction bodies are synchronous closures, so "no I/O inside a transaction" becomes a compile-time property, plus two reader threads.
4. **One schema, both ways.** Every migration is already a list of plain SQL strings (`packages/persistence-sqlite/src/migrations/index.ts`). Generate them into `.sql` files that Rust embeds, recorded in the same `schema_migrations` table. TypeScript stays the only place a migration is written until the switch is over. JSON columns must be written byte-identically. That is the hard part of "both ways".
5. **Agents.** No runtime code needs Node in-process. The two bundled adapters, `claude-agent-acp` and `codex-acp` (both patched), already run as separate processes on the Node the app ships, and keep doing so. Rust speaks ACP to them, and to every other agent, using `agent-client-protocol-schema` types with its own ndjson JSON-RPC loop. The MCP tool server moves to `rmcp`. Native Copilot's in-process agent loop is ported. Only the adapters and the test fake agent need Node.
6. **Conformance comes from one harness that drives both runtimes as processes.** Both get the same seed, the same fake-agent script (served over a socket from the test), a stepped clock and seeded ids. The harness compares every answer, the feed per log at each settle point, the prompts the fake agent received, and every database row. It is first proven A/A (TS against TS). The contract's existing conformance cases (`packages/contracts/src/conformance`, 1,037 lines) are the first cases it runs.
7. **The shape changes where the product is going.** Build on objects first (sync Phase 1.2): cards are worked out in parallel off the writer, which is the cost Phase 0 found at 8 agents, not the language. Keep the record and protocol crates free of work logic, so the cloud's sync service can reuse them. Every write carries its actor and scope, with `althar-access` linked natively. Work runs in a lane per project. External effects pass through a durability gate. Local and worker execution sit behind one execution port.
8. **Size.** The runtime and the packages it uses come to about 228k lines of TypeScript, plus about 250k lines of tests. Expect 1.2 to 1.5 times the window's port in agent time. On a 4-core machine the two compete for cores. Start R0 now, run the bulk after the window's kit waves, and switch after the window's wave 6.

---

## Where it stands, 28 December 2026

Paused by the owner on 21 December so the window could be finished first, and taken up again on 28 December, while the native app waits for the
owner's own checks. It is worked on in the native app's branch and comes to main with it, but nothing that ships runs any of
it, but for the wire's types the native app stands on, and the merge queue doesn't wait for its workflow
([`runtime.yml`](../../../.github/workflows/runtime.yml)).

| Part of R0 | State |
|---|---|
| The wire, shared and served (task 2) | Done: `packages/contracts/rust` (`althar-wire`), which the native app's client stands on too, and `apps/runtime/crates/protocol`. Held to Effect's server frame by frame; the TypeScript client and the native one both pass against it. |
| Migrations as SQL, and a store that opens both ways (task 1) | Done: `apps/runtime/crates/record`, at migration 0130. |
| Domain and kit (task 4) | Done: `apps/runtime/crates/{domain,kit}`. macOS's and Windows' process readers are tested in CI alone. |
| Git (task 7, ahead of its wave) | `apps/runtime/crates/git` is done: `kit/git` and the push guard's hooks folder, each command held to the TypeScript's by a `git` that writes down how it was started. A task's worktree is read, compared, taken and removed by `apps/runtime/crates/place`, which makes the coordinator's copies too, repairs a worktree whose link broke, brings a removed folder back, makes a quick task's branch as its lead first writes, makes a task's worktree or takes the person's checkout for it, gives that back and moves a task between the two, and keeps each in the record; what writes a guard's environment and passes comes with the rules. |
| Agents (task 8, ahead of its wave) | `apps/runtime/crates/agents` has the registry, programs and processes, the ACP client with the check of an agent of the person's own, and failures: whole conversations with the fake agent are said and heard as the TypeScript's are. The servers' keepers, the skills found on disk and every source of usage are done too, a provider's answers played to both clients by one server, and so are sign-in, each agent's login run by both, and native Copilot's loop, the same conversations had with both in the same folders. What is left is a run against the real agents, once a session can be started whole ([its README](../../../apps/runtime/crates/agents/README.md)). |
| Agents' tools (task 9, ahead of its wave) | `apps/runtime/crates/tools` has the catalog, generated as [`tools.json`](../../../packages/runtime/tools.json), what each session is offered, every input read or refused in the TypeScript's words, and the server, whose answers are the TypeScript's byte for byte. Ten tools that only read are served (`apps/runtime/crates/read/src/tools`), forty-two of the coordinator's and a lead's (`apps/runtime/crates/coordinator/src/tools`), six of a lead's step (`apps/runtime/crates/workflow/src/runs/tools`), thirty-three that read pull requests, link them, act on them, push to them, merge them or see a release through (`apps/runtime/crates/workflow/src/pull_requests/tools.rs`), five that keep the person's errands (`crates/workflow/src/errands/tools.rs`), beside `Errands::execute`, which every tool the person asks for goes through, seven that read issues, change them and draft them (`crates/workflow/src/drafts/tools.rs`), and eighteen that reach the connected services past what Althar models of one (`crates/workflow/src/integrations`); none is left in [`owedTools.json`](../../../apps/runtime/owedTools.json), which only shrinks. `althar-runtime` serves them to the agents it runs (`crates/runtime/src/tools.rs`), each call kept on its agent's own in the thread and each it doesn't have yet refused by its name: a coordinator reads its project, its notes, automations and canvases, its tasks (where each stands and what it waits for, its thread and its change) and what can lead one, keeps and drops notes, drafts, plans and starts tasks and artifacts, tunes the built-in presets, gives a task another title, and tells its lead things, sets its goal, tries its failed turn again and has it compact its context, as a lead does from its own; both change who leads and reviews a task, from the lead's next turn (`change_lead`). Both read the settings and change them (`crates/coordinator/src/settings`): whatever lets agents do more, spend more or reach further waits for the person on a card that says it first and whole, checked again as it is made, whatever they said in the turn. Both steer tasks too (`crates/coordinator/src/moving`): one is held, moved to the front, started anyway, is stopped at work or has its lead's turn stopped, is carried on, waits for others or no more, and is settled and opened again; its stuck step is answered as its card does; its review is skipped, or kept for after the merge, and what one after a merge found is answered, as its card does; and it is accepted by merging it here, and pushed, only on the person's own message in that turn, asked again once nothing else moves its branches. Both propose automations, change, pause and ask to resume them (`crates/coordinator/src/tools/automations.rs`), and the person makes, changes, turns on, pauses, deletes and puts back theirs (`crates/workflow/src/automations`): one an agent proposes, or changes to reach further, is on only once the person turns it on from its card as they saw it, whatever they said in the turn; a card asks to resume only one they approved as it is, and an undo goes only from what its change made (`automations/approval.rs`). What starts one whose work is a task is `automations/running`: its time, once, on the computer's clock and in its zone, the last of those a computer slept through within its hours and the others missed; or "Run now", from the page, its card or `run_automation_now`, which runs only what the person approved or asks them. Each start is checked again against the automation as it stands in the transaction that keeps its run. One that runs on something that happens looks every five minutes at the project's code hosts or trackers (`automations/events`), starts a task on each thing it hasn't seen, and never on what its own runs did. One whose work is a review starts one on each pull request open that it hasn't, in the order they came, up to a number at once, and again on what was pushed since where it is told to. A lead makes its quick task a change (`make_it_a_change`), which its run, or a round of work opened for it, ends as asked; a planned one takes its review and its ending where it stands. A lead reads its task's pull requests, their checks and logs, and links them to the task's issues; a coordinator lists, reads and follows any of the project's. Both run checks again, reply and edit, and a coordinator brings a branch up to date, marks one ready, closes and reopens it, someone else's on the person's word alone; an answer that was lost is said as not known. |
| The harness, A/A (task 3) | Done: [`packages/runtime-conformance`](../../../packages/runtime-conformance), and the test control it asks (`packages/contracts/src/testing/control.ts`). The contract's 15 cases pass against the TypeScript runtime as a process, and against the Rust the same, its agents the one scripted agent both runtimes start as a process. Four scenarios give no difference in ten runs each. The Rust answers the control too, behind the cargo feature `testing`, which no build for people has; the recorded end-to-end transcripts are still to come. CI runs it (`runtime.yml`, `compared`), the Rust on the cases and scenarios whose calls it serves. |
| The write path (task 6) | Done, but for what sessions, runs and git do on it: the ledger with receipts and digests, `move` and the modules that alone write a state, FollowUps, and the card watcher. What either runtime left owed the other does, once (`apps/runtime/compare/switch.test.ts`). |
| Agents’ accounts, models and installs | `crates/place/src/agents` is done but for what sessions and workers give it, and its calls are served, `Status` with every agent and the plans' usage on the live lane among them. `ALTHAR_PACKAGES` names the folder the adapters' packages are found from; without it, the program's own. `ALTHAR_LANGUAGE` is the person's language and country ("en-GB"), which says how a time is written: the shell must set both, as an app opened from a Mac's Finder has no `LANG`, and a time is then written as in the United States. In a Flatpak the person's own agents and editors are found and run out on the device (`crates/runtime/src/on_device.rs`). The workers connected are told which agents are installed here (`Execution::wants_installed`). |
| Sessions and turns | `crates/sessions` starts an agent on a thread, records its connection and what it says, gives it what waits a turn at a time, stops it, and carries on after a crash or a quit. A stop of the person's calls off a turn its agent has yet to have, whose words wait for their next (`delivering/ending.rs`), and what they say as an agent stops, or just before a crash, starts one (`supervising.rs`, `recovering.rs`, `Coordinator::carry_on`). A session its agent lost is started afresh, or said to be lost and stopped. A chat's agent started again waits for what is asked next, unless a turn of it was cut short, and is told the thread so far as its first turn is made (`briefs/opening.rs`, `delivering/briefing.rs`), which no chat of a task's can show until one runs. The answer to a question whose agent has gone is owed until it is told, once, and named on its question, so a brief leaves it to what waits (`crates/place/src/policy/answers.rs`). `althar-runtime` runs every thread: a project's coordinator, a task's lead, its reviewers, before it ships and after it merges, and its helpers. A coordinator starts as it is spoken to (`crates/coordinator/src/saying.rs`), with the person's servers and skills ticked for it; `StartSession`, `Send`, `TakeBack`, `Interrupt`, `StopSession`, `TryAgain`, `CompactContext`, `SetThreadGoal`, `Answer`, `AnswerQuestion`, `SwitchAgent`, `SetAgent`, `SetModel` and `SetEffort` are served for it, and `SayPresence`. Who leads a thread changes as the TypeScript has it (`sessions/{switching,handing_over,leading,leaving}.rs`): the new agent is started first and the one before stopped only then, with the work so far and what was said; one picked takes over between turns; one turned off hands its thread on; one whose folder moved starts afresh there; and a coordinator out of usage is stood in for until its reset where the project moves its work on, or waits for it (`crates/sessions/src/out_of_usage.rs`). A session at rest is asked to compact a full context, and a coordinator with nothing to do for half an hour is let go of, what is said to it next starting it again (`sessions/resting.rs`). What an agent leaves running in the background is kept with its session, with where it answers, by its port where it prints nothing (`sessions/left_commands.rs`, `crates/kit/src/machine/ports.rs`): the person reads what it prints, stops it, whether or not the agent answers, and clears one that ended. A coordinator's conversation is forgotten with its session (`sessions/forgetting.rs`). The person's answer to its card asking to move a task is taken once (`crates/coordinator/src/moving/answering.rs`): on yes the move is made as the task's own button makes it, or the card says why it no longer applies. "Stop running it" of a reviewed pull request takes its trust back and stops what runs of it (`crates/workflow/src/reviews/stop_running.rs`); its lead is told once a lead runs here. A turn that shows no sign of work is stopped and told to carry on, then started afresh, then stopped for good (`stalls`, `sessions/stalling.rs`). A turn of a task's is undone from its message (`sessions/undoing.rs`): its agent stopped first, its goal paused, and the thread holding what is said to it meanwhile, what was said is given back, with what was accepted as the files went back, and an ignored file such as `.env` is never deleted. A thread's goal is set, changed, paused, resumed and cleared (`goals`, `sessions/pursuing.rs`), its lead woken or started to work toward it turn after turn, and paused as the person stops or interrupts that lead; only a task has one, so one to be worked toward is refused as `NotYetServed` until a lead runs. A task's thread says what its session holds and who takes it over (`crates/read/src/thread/held.rs`), once a lead runs. A message with comments on lines of a task’s diff keeps each with its worktree’s files as they were (`crates/place/src/worktrees/line_comments.rs`). What the coordinator would decide of a call it judges in a turn of its own, with no tools, two at once and each at most a minute (`crates/place/src/agents/judging.rs`); whatever goes wrong with it asks the person. Owed: a helper's idle session let go of for what waits (`retireIdle`, with its runs); a lead out of usage in a run, and one changed by its plan or for a small change (`team_lead.rs`, the runs); what a stalled step needs of the person (`NoSteps`, with the runs); a call left while the person was away (`Situations`); and what a settled task's programs left running, found by their marks (`crates/runtime/src/going.rs`). |
| Connections to code hosts and trackers | `crates/place/src/connections` is done: signing in by a code, in the browser, by a token and by gh or glab, renewing, checking, disconnecting, and which connection a remote, a repository or a link is reached through. Its calls are served, with what is read through one: repositories, their owners, where issues are filed, and the person's issues. Althar's own apps' ids are baked in as Electron's build bakes them: a release build of `althar-runtime` must set `ALTHAR_GITHUB_CLIENT_ID`, `ALTHAR_GITHUB_APP`, `ALTHAR_GITLAB_CLIENT_ID`, `ALTHAR_LINEAR_CLIENT_ID` and `ALTHAR_TRELLO_CLIENT_ID` from the repository's variables (`release.yml`). Copilot's is in the repository, for both runtimes (`packages/runtime/bundledApps.json`), and `ALTHAR_COPILOT_CLIENT_ID` replaces it. One it leaves out offers no sign-in in the browser there, and one set as the program starts goes over the one baked in. Owed: cloning and publishing (projects); issues past listing them, and pull requests (R4); a workspace offering only the sign-ins by a code (`deviceSignInsOnly`, with workspaces); and what the desktop's end-to-end tests set of the fake GitHub beyond its one repository and where a push to it goes. |
| A task's pull requests, heard | `crates/workflow/src/changes` is under way: a pull request a task follows is listened to as the TypeScript listens (its checks, run again once and seen through; what people and bots say; its queue; its merge, with what is stacked on it pointed on and its task settled), and what is done on a code host goes through `outward.rs`, once by its key. A look that a stop cuts short is taken up whole by the next: how it stands, what was heard and its lines are kept in one transaction, and it is over only once its lead was told and what follows a merge is done. An action a stop cut short is uncertain, where the TypeScript may take it as failed and do it again. `RefreshTask` and `StopListening` are served. So are the person's own acts on one: `Push`, `ReplacePullRequest`, `MergeNote`, `PushBranch`, `MarkReady` and `ClosePullRequest`. A push sends the commit they saw by its id, never forced but by `ReplacePullRequest` and then only over the commit they saw there; what the person's turns committed is held for Ship first; and one a stop cut short is kept by the same press again, which finds it there. `OpenChange` opens a pull request of what a task committed, one for each repository, or its next one after the last merged or closed, on a branch with only what came after: never what isn't committed, what the person left out, or a repository in the middle of a rebase. A stop between its push, its opening and its record ends in the one pull request. The next branch is made off to the side, in a worktree of Althar's own with nothing written out in it, and the folder goes to it in one step of git's once all its commits are there: a conflict, a key that can't sign or a stop leaves the folder and its branch as they were. A stop after that step and before the record is taken up as Althar next starts, or at the next press, which records it. What a merge settled by hand is never left out unsaid. A change's folder on another branch than its own sends nothing, and the refusal names the branch. As a lead's turn ends and it is done (`changes/after_end.rs`), a branch it switched to is a change of its own, what the turn committed goes up or, where the person's words began it, waits for Ship, and checks it was told of and did nothing with are asked about once. As one begins (`runs/beginning.rs`), what the person committed by hand is held first. A pull request that closed on the task's fork is looked for in the repository the fork came from (`changes/upstream.rs`), and followed where one alone is open there from its branch. `Merge` merges one at the head the person saw, a draft marked ready first, with those beneath it in its stack from the bottom, each at the head Althar showed; through its target's queue, or past it where they say and may; and never past commits of its own that wait for Ship or that Althar would have sent. Its host is asked once for a head: a stop before its answer is kept leaves it uncertain, and the next look hears whether it merged. With `how`, it is a Ship's: what waits here goes up first. `MergeHere` merges what has no pull request into each repository's default branch on this computer, all of them or none, at the heads the person saw and never over their own work there: it is marked in git before a branch moves, so a stop on the way is put back, or kept where it was made in all. `PushHere` sends those branches where they go. `MergeWhenGreen` keeps a merge until its checks pass and its turn in its branch's line comes (`line/`), at the head the person saw: brought up to date by a push Althar can tell for its own, put in its host's queue or auto-merge where it has one, sent back to the person with why where it can't go on, and asked of its host once for a press; `LeaveMergeLine` takes it out, of its host's queue too. A press or a Don't merge a stop cut short is said or finished as Althar next starts, where the TypeScript forgets it. An agent's own merges in the line come with its tools, and what its thread is told waits on a port (`Hears`). `Ship` (`changes/ship/`) sends what waits on a task's branches: up to the commit the person pressed on, to its open pull request or a next one, each of several changes in turn, as far as its route goes (`RouteShip`): sent up, ready, or merged at the commit it shipped once the checks its target requires pass. One that couldn't go up is the person's (`AnswerStuck`), one a stop cut short carries on as Althar starts with nothing sent twice, and one left with nothing to carry it on ends. Its lead is behind a port (`changes/lead.rs`) that this runtime’s sessions answer (`crates/runtime/src/leads.rs`), and hears nothing until a task’s lead runs here: what was said waits on its host until one does. A task renamed gives its title to the open pull requests Althar opened for it, by the project's naming, and says in its thread which its host kept (`changes/retitling.rs`). `PostScreenshots` puts a task's screenshots in one comment on its pull request, which follows them from then on, and the project's rules may have Althar post them (`changes/screenshots.rs`): each picture goes up once, made smaller where the host asks (`crates/kit/src/files/fit_picture.rs`), and a comment whose answer was lost is found again by its mark. `AttachPullRequest` (`changes/attach/`) has a task follow one it didn't open, as `draft_task` does with a pull request: at once where its branch is on that one's head, and else only as the person says it starts there, its own commits made off to the side first and its branch as it was kept at `refs/althar/before-attach/`. A stop before the record is kept by the next press. What a plan ends in (`changes/plan_ending.rs`) goes to the one attached, never opening another nor forcing it. What a task's branches conflict with is found by merging them here with nothing moved, as the person asks (`ResolveConflictsNow`, `LookForConflicts`), as each pull request is listened to and every two minutes, and its card says why its lead isn't asked (`changes/conflicts.rs`, `changes/look_here.rs`). Where it is its lead's to resolve, a round asks it once it has a place among the agents at work (`changes/resolving/`), and once its lead is done looks at the branch: not resolved, it is asked once more with why, and then it is the person's; resolved on a pull request, Althar pushes the merge and at most one fix on top of it, only where nothing else was committed or said meanwhile, then waits for the checks and has the lead fix those that fail within the round. A stop on the way is taken up by what the branch and its host hold, so nothing is pushed twice. Owed: pushing from a worker and a round of a task on one, and a linked issue moved with its pull request. |
| How other devices reach it (R5) | `crates/reach` is under way. The HTTPS listener phones come in by is done, with its certificate, made again from the same key before it ends; the codes that pair a device, and what one whose leave is taken loses at once: its connections, its challenges and its next call. What is kept for phones in the profile (`phones.json`, `phones-tls.json`) is the TypeScript's, so a phone paired with either runtime comes back to the other. Each call of a device is checked again before it is made (`Authority`, `crates/protocol`). The relay is done too (`relay/`): its link, held with the pass the cloud signs and given each renewal as it comes, the door phones come in by over it, and the person's switch, its key and what stands in its way (`relay.json`, `relay-key.json`, the TypeScript's as well). It asks the cloud through the person's Althar account. A phone's approvals are done (`approvals/`; ADR-119): its key, enrolled by its platform's attestation, read here to Google's and Apple's own roots, and the one-use challenge it signs for each call, checked by the protocol before the call's rules refuse it (`Authority::admit`) and used up as the call is admitted. So is what tells the person outside the window (`WatchAttention`; `crates/read/src/nudges.rs`, `crates/api/src/attention.rs`): each new thing that needs them once, how many wait, and whether work runs. The command line's private socket is done (`local.rs`; ADR-048), open while the app says the person lets it in (`command-line`): a socket and a secret of its own each time, said in the profile's `api/endpoint.json`, a file the person's alone; a pipe on Windows. Nothing the person alone may do is taken on it. The workspace on a server (`apps/host`) is under way, as `althar-runtime` started with a command (`crates/host`, and `crates/runtime/src/standalone`): its options, its profile, its master key and the vault that seals its secrets, `init`, `serve`, `status` and `install-service`; its own listener and the relay as its operator sets them up, with the security keys its administrator installed, each of which confirms one answer to a permission (`approvals/security_keys`); the devices it pairs, the window that owns it, and the bridge a window over SSH comes in by. All of it says, does and leaves what `althar-host` does (`apps/runtime/compare/host.test.ts`), so each serves a workspace the other made. Its workers' port is done, and setting up a computer as a worker, by the window over SSH or by a code (`crates/host/src/worker`): its key, its agents, its check and its own update (`compare/worker.test.ts`). So are its updates and its setup over SSH (`crates/host/src/updates`, `crates/host/src/setup.rs`): an installation either host made is moved to the other's release and back, with what fails on the way put back (`compare/updates.test.ts`). Every release is started alike, as `node/bin/node dist/althar-host.js` (`althar-worker.js` in a worker's), so the release before knows how to start the next: in a Rust one that file becomes `bin/althar-runtime` (`crates/host/release`). Nothing that ships changed: `host-release.yml` packages the TypeScript, and making a release (`package-release`) stays a command of its build. Owed before it packages this one: its assembly (`apps/host/src/updates/bundle.ts`) putting the program and these two files in place of the JavaScript, `node-pty` and `sharp`; the program built for both processors against a C library as old as the servers it runs on, with Althar's own app ids; and both tests run on the release itself. Owed: workers, begun in `crates/workers`: the workspace's authority for them, the one-time codes one joins by, its ledger, in the TypeScript's own files (`workers/authority.json`, `workers/ledger.sqlite`), the port they come in by, over TLS both ways or through the relay, the runs given to those connected, and what goes to a task's folder there and comes back. The calls that list, add, change, update and remove them are served, and the queue gives each worker its own places, by its own number (`crates/read/src/workers.rs`, `crates/workflow/src/busy`). A task's folder there is held open as the TypeScript holds it, its repositories brought in and its setup run (`crates/workers/src/execution`, `crates/place/src/workers`), and a run and a terminal in it work as they do here (`launches/there.rs`, `launches/terminals/there.rs`). The task's work comes back from there and goes up from there (`crates/place/src/workers/back.rs`): before a push, a Ship, a merge or the end of its lead's turn, by itself once a worker that was away is back, and as its card's Try again asks; its files are read there, and a device downloads a verified copy of its folder (`snapshots.rs`). A lead, a reviewer and a helper start on it (`crates/sessions/src/sessions/{on_worker,worker_waits}.rs`): a lead waits for its worker to connect, or for a place on it (`crates/workflow/src/busy/starting.rs`), and reaches Althar's tools and the person's servers through the workspace (`/mounted-mcp`, `crates/tools/src/server/mounts.rs`). A merge here that conflicts is resolved there and comes back. A lead goes only to an agent and a model its worker has (`crates/place/src/workers/choice.rs`): as it is asked for or picked, as its model is turned off or gone, and as its usage runs out, each thing there that can take it tried in turn, and its step held for the reset where nothing can. A task under way moves between the workspace and its workers, and between workers (`crates/workflow/src/runs/task_places.rs`), between its lead's turns, as the person asks or an agent does by the worker's name (`crates/coordinator/src/tools/whereabouts.rs`): its work is brought back first, what runs there stops, and it stays where it is unless all of its work came. A canvas its lead gets goes to its folder there too, and comes back before each tool, from one checkout as from above several (`Execution::canvases_home`). A lead's step is judged by what it did there, brought back first; its reviewer starts afresh each round, as a session kept there would read its old copy; and a helper that writes works in a copy of its own there, kept as a commit for its lead. An agent reads the workers in the settings, and how many agents work at once on each. The person's Althar account is done (`crates/place/src/cloud/`): signing in by a code the browser confirms, each poll and renewal signed by this computer's device key, which is kept as Node keeps one, so a computer signed in on either runtime is on the other; and the account itself, its name, picture, ways in, places and deletion, each change held to the account it was asked of. |
| The command line (R5) | `crates/cli` is done: `althar` in Rust, with apps/cli's commands, options, words, exit codes and signals. `inspect` and `attach` reach a workspace that runs with the native app's own client (`apps/native/crates/contract`); a task of its own runs on the runtime in its process (`crates/runtime/src/within.rs`); `workers` configures, enrolls, revokes, and brings a task's files. Each is held to apps/cli on the same folders, the same workspace and the same fake agents (`apps/runtime/compare/commandLine*.test.ts`). Nothing takes it yet: `apps/cli` is what the releases' checks build and ask the app by (`release.yml`, `native-package.yml`, `apps/native/scripts/package/smoke.ts`). To turn it they build `althar-cli` instead, with the ids a release build of `althar-runtime` is given, and where people are given it, it needs Node and the adapters' packages beside it (`ALTHAR_NODE`, `ALTHAR_PACKAGES`) for a task of its own, which `inspect`, `attach` and `workers` don't. |
| The person's own servers and skills | `crates/place/src/agents/tools` and `crates/skills` are done, and their calls served: servers and skills read from each agent's own files, added, removed, given to roles, kept the same in every agent and undone, checked through the agents' own commands, and a skill from GitHub reviewed, installed, updated and rolled back. What a session is given is worked out for it (`AgentTools`: its role's servers, the skills laid out for its run, those held back in its agent), for `crates/sessions` to ask through its `Outfit`. The Rust takes more care than the TypeScript of a few things (`crates/place/tests/agents/tool_faults.rs`, `crates/skills/tests/store.rs`): a server removed says each agent whose file can't be read, and stays out of it; a skill's link to a disk that is away is left; adding a damaged skill again puts it right, and it costs a run no other; OpenCode's file is looked at once more just before it is written; Althar stopping begins no other write; a name that begins with a hyphen is passed to no command; and the skills laid out for runs that are over go as Althar starts. An agent's own command takes a server's variables and headers as arguments, a token written out among them, so another program of the person's could read them while it runs, in both runtimes. A session on a worker reaches them too (`/mounted-mcp`). |

**R1, the reads of a real profile, is under way** (task 5). `althar-runtime` starts as the app starts it and serves every call of the contract
but those `apps/runtime/owed.json` lists. The reads among them: the home, the board, a thread's items and its code, the collections a window keeps, what a project's screens show, its
rules, repositories and folders, finished tasks' folders, the settings, the agents' accounts and models, search, and the change feed, each
held to the TypeScript's answers on seeded stores (`apps/runtime/compare`, run by CI) or by a scenario. The rest are nearly all commands: most only write
rows, a project's rules, a plan held and a draft discarded among them; a project's open, make and change folders and repositories, and a task
is made with its worktrees, settled, opened again, moved to the person's checkout and back, and its folders cleaned up
(`apps/runtime/crates/workflow`). A command that would set a task's agent to work now is refused whole, by name, rather than kept half done.
Each is held by a scenario of the harness: answers, refusals, commands sent again, the feed, every table and
what is on the disk after. What isn't served is
refused by name, and listed in [`owed.json`](../../../apps/runtime/owed.json), which only shrinks; what is served but for a part is
listed in [Served in part](#served-in-part). The other reads that need git, sessions
or the agents' settings come with those. A task's card is worked out whole, git asked, and no read is refused for one, however far behind the
cards are written.

Measured on a copy of the start-up profile, in medians of five, the Rust serving only these reads and the TypeScript everything, so it is this
slice's cost and not yet the rewrite's saving: ready in 27 ms against 701 ms, and 15 MB at rest against 173 MB.

### Served in part

`owed.json` names only the calls the router doesn't serve at all, so it isn't enough to say when we may switch. What a served call still
refuses as `NotYetServed`, and what it answers as done with something left out, is in
[`owedParts.json`](../../../apps/runtime/owedParts.json), each with what it waits for: **both files must be empty first.** A test holds the
parts refused to the code (`crates/api/tests/owed_parts.rs`); those left out are kept by hand.

### Plans and runs, in order

What was left of R4 before the reviews of other people's pull requests, the coordinator's tools and automations. All of it is in
`crates/workflow`, above `crates/sessions`, which it stands on as it is.

**(a) Plans, up to a run in the record** (`workflow/plans`, `runs.ts`'s `run`, `unstart` and `changeWaiting`)

| Module | What |
|---|---|
| `plans/{record,proposing,starting,holding,placing,changing}.rs` | One plan's row and its parameters, and each thing done to it: one transaction, from where it was read. The plan's parameters stay ordered JSON, as fields this doesn't know must outlive a change. |
| `plans/countdown.rs` | The loop that starts what is due, and at a launch holds what came due while Althar was closed, and a plan accepted whose run was never made. |
| `busy/{mod,look}.rs` | What waits for a place, looked at. |
| `runs/{record,admission,untouched}.rs` | A run's rows, a step admitted or waiting, and a run taken back or changed while nothing of it has begun. |
| `api/{plans,starting}.rs` | `StartPlan`, `HoldPlan`, `PlacePlan`, `ChangePlan`, `ApplyPreset`, `StartTask`. |

What waits stands in one order (`read/standing/line/queue.rs`). A run and its first step are one write here, where the TypeScript makes three.
A launch says again only the cards of plans that changed in it, where the TypeScript says every one that counts down once more, so the
harness lets that one difference be (`accepted.json`): a client that comes back reads them all anew either way.

A plan of a review of someone's pull request starts it through `reviews/of_others`. A plan placed on a worker is judged as
Runs on judges it, over the same list (`crates/read/src/placement.rs`), as it starts, as it is placed and as it changes, and one whose first
step still waits here starts there instead (`crates/workflow/src/plans/placing.rs`). `Connectivity` (`crates/place`) says whether the computer is online; the harness sets it, and what the computer itself says comes with (b).

**(b) The run**, each a commit or more of its own, in this order:

1. Done: the rest of `busy/` (`busy.ts`), who is at work, a turn's and a step's place, what the line starts and what moves in it. Which of what
   waits has a place is decided on a reader, or in the transaction a step is taken in, one at a time under one lock, and a place is held until what it
   is for is under way. What a look places in Local is placed in the order of the line, so the first of two tasks has the checkout.
   How hard the computer works is read as the system says it (`kit/machine/reading`), and the number lowered by it (`kit/machine/pressure.rs`),
   held by vectors of the TypeScript's (`pressure.json`) and by a scenario on a computer short of memory (a scenario's `pressure`). The line is first
   looked at once the launch is up (`Busy::launched`), when what a restart stopped waits again.
2. `runs/{starting,leading,steps,capacity,checkouts}.rs`: the lead on its step, its checkout taken first (`runCheckouts.ts`), and what a
   usage limit does as it starts. Done: a run's first step is given its place and its lead started, on another agent where its own is off or
   out of usage, held for the checkout or a reset, or left to the person. The issues a task comes from move to
   their tracker's In Progress as its run starts (`changes/issue_ties.rs`). A step whose run was never given a place is placed before it is carried on. A checkout is the
   task's only while it is on the task's branch, and giving it back is written before anything of git is done.
   What waits goes on once it can (`runs/{holding,resuming}.rs`): a step held for a reset, or on a cause on this computer another task's card asks
   about, and a card about such a cause once the disk shows it gone. A step held for something outside comes with 4.
3. `runs/{ends/,connection,moving_on,quiet,stuck}.rs`: what follows a turn or a session that ended without a report, and what the person is
   asked. Done for a task's lead: it is told to carry on where its own limit on a turn cut it off or its turn did nothing, reminded once, handed
   to another agent, held for its service or its connection, moved on where it is out of usage, and started again where it is gone, once in a
   while. A round of work after the plan that made nothing new ends quietly, and one whose agent only restated its report is over; `runs/rounds.rs`
   opens one, its run and first step in one transaction, where a quick task whose run is over is made a change. One stopped as it ends opens no pull request by itself, only the person's
   own press does (`changes/open_change.rs`, `Asks`). An aside its lead asked to make a task carries on once it is one (`runs/made_task.rs`). `Runs.followUp` hears both ends (`runs/follow.rs`); the other reactions to them aren't all here.
4. `runs/tools/`: `finish_step`, `wait_for_person`, `wait_for`, `show_pictures` and the rest of `runTools.ts`, with evidence; then
   `runs/concluding.rs`, whose ending is the Ship's where it publishes (`changes/ship/ending.rs`). Done: a lead's
   `finish_step` ends its step, keeps its evidence and descriptions, and ends its run as the plan says: ready on its branch, or its pull request
   opened, and where it can't be, the person tries it again or goes on without it (`letting_go.rs`).
   With `wait_for` the lead's step waits on a pull request, a commit's checks or a time with no agent at work (`runs/outside/`): looked at every
   half minute, later each time where its host can't be read, and carried on as it is over, or the person asked where it can't be.
   Only the person takes it back: by words of their own (`wordsRead`), or by stopping its turn, its session or its task. A turn that a client of the
   API's words began, or that Althar or the agent ended, leaves it as it is, and so does a session let go at rest, or one Althar stopped as it
   stalled: a session's end says who stopped it (`stoppedBy`). Its deadline is said to have passed only once what it waits for was looked at
   and hadn't come. Where that can't be read, it is looked at for an hour more, from the first look past the deadline (a computer that just woke
   has no network yet), and then the person is asked, told so. The pull request of work cut short opens on the person's word alone
   (`Asks::Person`): `open_task_pull_request`, once it is here, asks for it as `Asks::Itself` in a turn their message didn't start.
5. `runs/reviewing/`: a run's own review rounds. Done: the reviewer's session on a copy of the work with the lead's evidence beside it, its
   verdict and findings (`tools/reporting.rs`), the lead settling them (`tools/settling.rs`), a check of the fixes unless they are too small for
   one, and the person asked where the rounds are out. A Ship's work is read so before it goes up (`changes/ship/reviewing.rs`): the review
   begins once the task's lock is let go, as its end takes it again. A reviewer that starts is given what the round reads with its brief. The
   other two kinds of review are no part of a run, in `workflow/src/reviews`: `of_others/`, of someone's pull request, asked of the
   coordinator or by an automation, its head fetched and copied to read and its lead's words kept as a draft the person posts
   (`drafts/reviewing.rs`); and `after_merge/`, of what a task merged with no review. What a merge owes is decided in the transaction that
   hears it, so a stop leaves none forgotten; its reviewer starts once, and again after a longer wait each time it couldn't or its agent
   went; and the fix the person asks its lead for ships as that turn ends (`FixAfterMerge`), however long it takes, where the TypeScript
   waits two hours.
6. `runs/{answering,stopping,resuming}.rs`: `StopTask`, `ResumeTask`, `StartAnyway`, `HandOverHeld`, `AnswerCheckout`, and every answer of
   `AnswerStuck` but a Ship's, which `changes/ship` has. Done: `AnswerStuck`, `AnswerCheckout`, `StopTask`
   (`course/stopping.rs`: its run suspended first, then every agent on it stopped, one still starting too) and `ResumeTask`
   (`after_stop.rs`): the run on a new attempt, from the step it was cut short in, on its last lead or the one the person picks, with what they
   said meanwhile; its place or its checkout waited for again; a publish cut short taken up by its Ship. It holds
   the task's turn only until its step is admitted, so a stop never waits for its lead to start, or for its work to go up. One whose review was cut short is read
   again, and one being settled is told what is open. What the person answers stays with its step
   until its agent has started with it (`kept_answers.rs`), so an agent that can't start loses no words, and the new card is about who was
   picked. `HandOverHeld` (`handing.rs`): a step held for a usage limit goes to who the person, or `change_lead`, names, before its reset.
   `AnswerQuestion` (`asked.rs`): an agent's question answered goes back to it once it has a place, kept until then, and is told to the one
   on its thread next, or one started for it, where it has gone. Then `ChangeTeam` and `ShapeTask` (`team.rs`,
   `reshaping.rs`; the coordinator's `shaping.rs`), `SkipReview`, and a review taken out of a Ship's route as it reads, stopped behind the press as
   `SkipReview` stops it. Owed until 5: a review put on a task whose pull request is open, which reads the pull request's head.

Ports: `Lead` (`changes/lead.rs`) and `Steps` (`sessions/stalls`) get their real implementations here. `AroundTurns` has a turn's place already.
The coordinator hears of a run through FollowUps, never by a call down.

**(c) After a restart** (`recovery.ts`), done: `runs/recovering.rs` marks each step the stop cut short before anything is given a place, one
at a time, so one that can't be marked keeps none of the others. A lead's waits for its place again, since when it was first let in, and
goes on as it last was, with a line in its thread; one let in with the person's answer goes on with that; one that asked them something
waits on them; a review's round is read again by the reviewer it was on; a round whose lead's last turn was over ends where it made nothing
new; and one Althar crashed on twice, soon after it was carried on, asks. A run's own publishing carries on once the first screen is there,
as a Ship's does (`changes/ship/recovery.rs`). As Althar quits, what follows from ends stops first (`FollowUps::close`), so nothing takes
its own stop of an agent for one of the agent's; what a reaction was cut off in is given again by the next launch. What a step waits for
otherwise (a limit, the connection, a cause here, something outside) is read from the store by its own loop, and needs no marking. Held by
`scenarios/recovering.ts`, which quits and crashes in each. What Althar carries on
by itself is ended by Althar in the record, where the TypeScript names the person, who did nothing (`Carrying::itself`; `accepted.json`).
An agent started to be told something takes no turn before it is (`Sessions::starting_told`): beside other work, its first turn could go
on its brief alone.

Owed before R6, beside what the parts below say:

- The tests of `crates/place` need a run as an ordinary user as well as root's, since root is refused no folder. CI does that; a run here as root
  passes over them.
- A Ship's events compared (13 below), the workers' (14), the app's own specs on the Rust runtime, and `GetThread` on a long thread measured in a
  release build: 180 ms unoptimized to the TypeScript's 76 ms at 5,000 items.

A wait for a time on the clock goes by the clock (`kit/time/wallWait.ts`, `Loop::take_until`), as a timer stands still while the computer sleeps:
plans' countdown, what is held for a reset, and a settled task's card. Four waits of the TypeScript's are let be, each late by as long as the
computer slept, and go by the clock in Rust as each is ported: a draft's deadline (`workflow/plans/draftDeadlines.ts`), a card that couldn't be
worked out, before it is tried again (`read/queries/cardWatcher.ts`), a change to an issue its tracker asked to wait with
(`workflow/tasks/issueChanges.ts`), and Copilot's sign-in (`agents/accounts/copilot.ts`).

Owed after (c): the tools `owedTools.json` lists, and a task on a worker (R5).

Where the Rust differs from the TypeScript on purpose:

- **A setup a lead records waits for the person** (`record_setup`, `crates/coordinator/src/tools/setups.rs`): its lines run outside any sandbox in every later
  worktree, so one that gives a folder more than the last did, or replaces the person's own, waits on the card a change to the project's settings waits on. The
  call answers at once, and the files it names come to the lead's folder with the yes, as reading the person's `.env` always asks. One that gives no more is kept
  as the TypeScript keeps it. The TypeScript asks only before it replaces the person's own, and holds the call until they answer.
- **An outside author's code is trusted fully on the person's press alone** (`run_it`, `crates/coordinator/src/tools/reviewing.rs`): its lead runs it in a turn
  a message of the person's started, and safely, unless their own setting says fully. The TypeScript lets the lead say how far by itself, having read that author's words.
- **A pull request's packages are installed with what could reach past it gone first** (`crates/place/src/setups/safely.rs`): links that lead out of the copy, a
  `.pnpmfile.cjs`, and a yarn or plugins of its own. The TypeScript writes main's registries through a link the pull request brought, and runs the rest.
- **What a turn held of this computer's apps goes as another turn of its task asks for them** (`crates/coordinator/src/tools/computer.rs`), where the TypeScript
  forgets the turn before if the next asks within a second of its end, and never tells the app it is over.
- **The person's editors are found outside a Flatpak's sandbox** (`crates/runtime/src/on_device.rs`): the TypeScript asks the device for the
  agents' commands alone (`apps/desktop/src/runtime/onDevice.ts`, `HOST_COMMANDS`), so there it finds no editor.
- **Copilot is signed in to by its own app alone:** built with no `ALTHAR_COPILOT_CLIENT_ID`, the Rust has no sign-in for it, where the
  TypeScript takes GitHub's app (`packages/runtime/src/runtime.ts`), whose tokens Copilot doesn't take. And no id is in the repository: a
  build says which it lacks, and so does the runtime's log.
- **A card a read showed just so is no news** (`read/src/card_watcher.rs`): the TypeScript says once more, as it was, a card first looked at in this run.
- **A person's pattern has steps, not milliseconds** (`kit/src/js/given.rs`): what an automation's filter matches by regular expression is given
  up after so many steps back, the same on every computer, where the TypeScript gives it 50 ms on a thread of its own. Two rare forms read otherwise,
  each named there.
- **An agent's own skills are read where its variable says it keeps them** (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`).
- **A coordinator's screen doesn't wait for a sign-in check** (`GetCoordinator`): `suggested.available` is answered as it was last known, one never
  checked taken to be signed in, and the check comes after the first screen; where it says otherwise, the windows are told to read the project
  again. The TypeScript waits for the first screen and then for the agent's own command. What is about to run on it waits in both.
- **How hard the computer works is asked of the system itself** (`kit/machine/reading`), with no `vm_stat`, `ps`, PowerShell or reader built with
  Xcode's compiler. Windows' page files are read each time, not kept for half a minute. Windows lists no process, as in the TypeScript.

What the TypeScript gained since the plan, which the Rust owes:

- **A phone's approval of one call** (ADR-119, `packages/runtime/src/api/clients/approvals.ts`): it lifts the refusal of a socket or of an
  administrator's call, for that call alone. The Rust protocol refuses such a call flatly (`apps/runtime/crates/protocol/src/rules.rs`), and
  needs the same way in before R5.

What the harness doesn't hold yet (`packages/runtime-conformance`):

- **Digests are compared by their shape alone** (`request_digest`, `payload_digest`, `environment_digest`), since what they are made of
  holds each run's own paths. Vectors of fixed payloads hold the Rust's
  (`apps/runtime/crates/record/tests/vectors`, and `requestDigests.json` in the API's).
- **What of a task's card comes from its agents at work** is held for a lead mid-turn alone (`scenarios/steps.ts`): what is on its way
  or wasn't pushed, a merge that couldn't be looked at, and a worker's word. Its pictures on a pull request are left out too. All else of a
  card is worked out whole, git asked (`apps/runtime/compare/cards.test.ts`).
- **What a turn's end on a task's thread owes** isn't compared (`owed` in `accepted.json`), as not every reaction to one is in the Rust. The line
  goes once they are.
- **A card's `turnsAt`** isn't asked of a runtime run as a process.
- **The end-to-end specs' calls aren't recorded yet** (`ALTHAR_RECORD_WIRE`), which is where most scenarios are to come from.
- **A TypeScript runtime once didn't stop** after a lead's script went wrong. It wasn't seen again, and why isn't known.

The counts below are of 20 December. Today the runtime is 171,000 lines, the contract has 361 calls, and there are 130 migrations.

---

## Decided by the owner, 20 December 2026

- **The runtime is rewritten in Rust**, as this plan says; `docs/plans/shape.md`, `docs/decisions/foundations.md` and `docs/decisions/agents.md` are amended with it.
- **Capacity:** the runtime's waves run in separate cloud sessions, each on its own machine and its own branch, merged back into the native branch after review, so they don't take this machine's cores from the window's port.
- **Agents' adapters stay on Node** (open question 2): the bundled `claude-agent-acp` and `codex-acp`, and the fake agent, run as separate processes on the Node the app ships.
- **Windows switches with the others** (open question 3): no platform switches to the Rust runtime until it holds on macOS, Linux and Windows alike, so ConPTY, Job Objects and named pipes are in R2's scope, and a Windows runner is a gate of R6.

## 1. Shape

### 1.1 What there is

**The runtime** (`packages/runtime`): 168,188 lines in 467 files, and 578 test files (220,379 lines, of which 2,589 are support). The layers come from `packages/runtime/layers.js`.

| Layer · area | Src lines | Test files / lines | Biggest modules |
|---|---:|---:|---|
| **api** | 12,355 | 44 / 22.0k | |
| · area handlers + `api.ts`, `kit.ts` (27 areas) | 4,237 | | `projects.ts` 638, `workspace.ts` 413 |
| · `clients/` (socket, network ingress, relay door, identities, pairings, WebAuthn approvals) | 2,805 | 15 / 4.3k | |
| · `workerWorkspace/` (workers' home side, own `node:sqlite` ledger) | 5,313 | 16 / 7.1k | `execution.ts` 2,505 |
| **read** | 10,394 | 30 / 8.8k | |
| · `queries/` (each screen's reads, card watcher, standing, graph) | 7,947 | 19 / 5.1k | `thread.ts` 1,244, `standing.ts` 1,177 |
| · `usage/`, `host/`, `finder/` | 2,447 | 11 / 3.6k | |
| **coordinator · tools** | 17,426 | 37 / 20.9k | `coordinator.ts` 3,992, `taskActions.ts` 2,647, `mergeLine.ts` 2,489 |
| · `tools/`, `canvases/` | 5,696 | 13 / 6.2k | `settingsTools.ts` 1,732 |
| **workflow** | 45,464 | 122 / 56.9k | |
| · `changes/` | 12,666 | 34 / 15.0k | `changePublishing` 2,330, `changeHost` 2,222, `changes` 2,076 |
| · `runs/` | 12,648 | 21 / 10.4k | `runs.ts` 3,860, `recovery.ts` 1,988 |
| · `tasks/` (course, automations, left behind, elsewhere) | 7,725 | 15 / 10.2k | `automations.ts` 1,977 |
| · `reviews/`, `pullRequests/`, `busy/`, `conflicts/`, `plans/` | 12,425 | 52 / 21.3k | `reviews.ts` 2,054, `busy.ts` 1,955 |
| **sessions** | 12,831 | 55 / 17.1k | `sessions.ts` 3,974, `sessionConnections.ts` 1,640 |
| **agents · policy · connections · workspace** | 50,591 | 189 / 69.3k | |
| · agents (`accounts`, `models`, `tools` incl. tool server, `installs`) | 11,867 | 59 / 20.7k | `limits.ts` 1,173 |
| · policy (`rules/` 6,645: shell commands, reader rules; `permissions/`) | 10,532 | 26 / 10.5k | `readerRules` 1,662, `rules` 1,624 |
| · connections (`codeHosts/`, `errands/`, `issues/`, connections, cloud account, secrets) | 11,247 | 36 / 15.0k | `connections.ts` 2,030 |
| · workspace (`launches/` incl. PTY terminals, `worktrees/`, `projects/`, `workers/`, `elsewhere/`) | 16,945 | 68 / 23.1k | `launches.ts` 2,085, `projects.ts` 1,844 |
| **store** (records and `move`, instance and reconcile, threads and items, tool definitions, artifacts) | 10,336 | 39 / 9.0k | `threads.ts` 1,511 |
| **kit** (git 2,600; machine 2,166; files 1,482; errors 875; background 613; time 200) | 8,234 | 45 / 7.6k | `git.ts` 1,299 |
| root (`host.ts`, `index.ts`, `runtime.ts`) | 557 | 2 | |
| `tests/real` (responsiveness, budgets, real agents), `tests/relay` | | 15 | |

**What Effect is used for, counted over `src/`:** 79 services, 88 layers, about 2,000 SQL statements (shape.md counted 1,734), 1,857 `Schema.` references, 111 `forkScoped`/`forkIn` sites plus 161 uses of the background registry, 171 tools (`defineTool`, written out in `tools.md`, 7,539 lines), 323 git call sites, 217 `JSON.parse`, 368 regular expressions (10 with lookbehind), and 30 uses of `localeCompare` or `Intl`.

**The packages it stands on:**

| Package | Lines / tests | Notes for the port |
|---|---|---|
| `connectors` | 20,427 / 34 | Code hosts: GitHub 2,919, GitLab 1,899, Bitbucket Cloud and Data Center. Trackers: Linear, Jira (with `jiraText` ADF, 905), Trello, ClickUp. A model-level fake (`testing/fakeService.ts`, 1,680). A contract every adapter passes (`tests/contract.ts`). |
| `provider-adapters` | 17,612 / 60 | Registry 2,280, ACP connection 1,347, fake agent 3,362, native Copilot loop (`native/`, 1,374), processes and the Windows keeper. |
| `worker-protocol` | 10,280 / 21 | Protobuf (`proto/althar/worker/v1/control.proto`, 1,050), gRPC, agent runs, relay client. |
| `persistence-sqlite` | 5,647 / 16 | 127 migrations (`schema_migrations`), `database/` and `writes/` together 1,439. |
| `transport-node` | 3,020 / 17 | Stream port, local socket, SSH, HTTPS/WSS, relay link (760). |
| `skills` 1,517 / 7; `domain` 916 / 4 (lifecycles as data); `access` 869 TS over 4,446 Rust that is already Rust (`althar-access`) | | |
| `documents` 6,870 | | **Not the runtime's.** Only `apps/desktop` and `packages/ui` depend on it. It stays with the window's web content helper. |
| `words` | | The runtime reaches it only through the contract's `codeWords`, for error messages. Its own prose (notices, briefs, tool descriptions) is written inline. |

**Its hosts:** `apps/desktop/src/runtime` (3,290 lines; `parent/pipeParent.ts` already speaks the native shell's fd-3 channel), `apps/host` (8,312 lines of TypeScript: service, vault, updater, network, worker port, SSH setup), `apps/cli` (1,960 lines; runs the runtime in-process with `startHost`, or attaches). The worker (`apps/worker`, 18,788 lines) and the relay (`apps/relay`, 11,184 lines) are already Rust on tokio.

### 1.2 What each part becomes

Put the runtime's crates in the **root** Cargo workspace (`Cargo.toml`, beside `apps/worker`, `apps/relay` and `packages/access/core`), under `apps/runtime/crates/*`. That way they share the pins of tokio 1.54.1, tonic 0.14.9, prost, rustls 0.23.46, ring and hyper. The native app stays a workspace of its own and reaches the shared crates by path.

| Crate | From | What it holds |
|---|---|---|
| `althar-wire` (`packages/contracts/rust`, shared) | `apps/native/crates/contract/src/{generated,wire,rpc.rs,macros.rs}` | Every call's types and the wire's JSON. Adds what a server needs: payload validation (patterns, lengths and ranges, which `apps/native/scripts/contract.ts` drops today), one trait per area, server-side bounds on `Call`. The native `althar-contract` keeps its client transport on top of it. |
| `althar-domain` | `packages/domain` | Ids, time format, vocabularies, lifecycles. Generated from the TypeScript (`scripts/rust.ts --check`). |
| `althar-record` | `persistence-sqlite` and the core of `store/records` | Writer thread, reader lanes, migrations (embedded generated SQL), backups, `.owner` lock, maintenance marker, ledger, logs and positions, receipts, revisions, canonical JSON, `move` and `make`, and the FollowUps outbox tables. **No work logic**, so the cloud's sync service can link it. |
| `althar-protocol` | `api/api.ts`, `api/kit.ts`, `api/clients/`, `store/instance/live.ts` and `presence.ts`, `transport-node` | The Effect RPC server protocol, call rules (`socket`, `admin`, `here`), version refusal, `ApiCommands` receipts, lanes. `WatchFrom`, `Watch` and `WatchLive` with fan-out by access (`althar-access` linked natively). Transports: the fd-3 multiplexed channel (`channels.ts`'s framing), the local socket or named pipe with its descriptor, HTTPS/WSS (hyper, tokio-tungstenite), the relay door. |
| `althar-kit` | `kit/` (not git) | Clock, background registry, spawner lanes, process groups and staged stop, process reader, machine load, files, artifact files, log file, errors and codes, time slots. |
| `althar-web` | what `fetch` does for the TypeScript | The network as Althar itself asks it: the person's proxy, the certificates this computer trusts, one pool of connections; and `Secret`, a token that prints as nothing. Under `althar-agents` and `althar-connectors`. |
| `althar-git` | `kit/git` | The git command-line runner (hooks off, `untouched` index copies), forks, ssh hosts, push-guard hooks, `merge-tree`, ref stamps. |
| `althar-rules` | `policy/rules` | The pure rules: shell command splitting, reader rules, decisions, `lastingOf`, the tally kinds. Held by vectors. |
| `althar-agents` | `provider-adapters` | ACP client, event normalization, registry (data), processes, sign-in, usage sources, servers and keepers, skills handover, native Copilot loop, failure classification. |
| `althar-tools` | `agents/tools/toolServer.ts`, `store/tools/*` | The MCP tool server (streamable HTTP on 127.0.0.1, a token for each session and role), the `defineTool` equivalent, and the catalog generated from `tools.json` and held to `tools.md`. |
| `althar-connectors` | `connectors` | The model's traits, every host and tracker, `http` (redirect-safe sign-in), and the fake. |
| `althar-skills` | `packages/skills` | Skills from GitHub: found, fetched at one commit, read for review, and kept in the store with the version before. No SQLite and no agents. |
| `althar-worker-proto` (shared with `apps/worker`) | `apps/worker/build.rs`'s prost and tonic output | One generated copy of `control.proto`. |
| `althar-workers-home` | `api/workerWorkspace`, `worker-protocol`'s home side | The tonic server, the worker ledger (its own SQLite file, `ledgerStates.ts` lifecycles), relay routes. |
| `althar-rt-store`, `-place` (agents, policy, connections, workspace as one crate, since they import each other), `-sessions`, `-workflow`, `-coordinator`, `-read`, `-api` | the runtime's layers | **One crate per layer**, so cargo enforces "imports point down" and "no cycles across layers" (`althar/layers`, `import/no-cycle`). `-workflow` (about 45k lines) splits by area later if its compile time says so. |
| `althar-runtime` (`apps/runtime`) | `runtime.ts`, `host.ts`, `read/host/hostReads.ts` | Composition root and Host port, as a library plus the binary `althar-runtime`. Later it also carries the host's subcommands. |

The relay's home-side link (`transport-node/src/relay/relayLink.ts`, 760 lines) is written against `apps/relay`'s library modules (`frames`, `keys`, `canonical`), which the crate already exports.

### 1.3 The async runtime and threads

**Use tokio.** The worker and the relay already use it with tonic, hyper and tokio-tungstenite. rmcp requires it. `tokio-util` gives `CancellationToken` and `TaskTracker`. GPUI's executor is never involved, because the runtime is its own process (§2). If it were ever in-process, tokio would run on its own threads anyway, since the contract client is executor-agnostic. smol would be leaner but would cut the runtime off from tonic, hyper and rmcp.

The thread layout follows "Nothing heavy on a thread that answers the person":

- **A multi-thread tokio runtime with 2 to 4 workers** for handlers, loops and agents' pipes.
- **CPU work goes to a bounded blocking pool with two lanes**, interactive and background, as `spawner.ts`'s `Foreground` does. That covers working cards out, diffs, redaction scans and search indexing.
- **Process starts run on dedicated spawner threads** in three lanes (foreground, background, remote). Each lane allows half the cores, from 2 to 8, as `kit/machine/spawner.ts` does. A process start can block for 5 to 30 ms under load and must never sit on a tokio worker.
- **SQLite runs on one writer thread** that takes `FnOnce(&Transaction) -> R` jobs, **plus two reader threads** (interactive and background). Each reader has up to 8 statements in flight, 32 queued, and its own statement cache, mirroring `readLane.ts`.
- **A lag watchdog** measures scheduling delay every 100 ms and logs any 5-second window more than 100 ms late, like `lag.ts`.

### 1.4 How Effect's structure maps

| Effect | Rust |
|---|---|
| A service (`Context.Service`, 79 of them) | A struct behind `Arc`. Only ports with fakes are traits: `Agents`, `Connectors`, `Secrets`, `Clock`, `Spawner`, `Pty`, `Fetch`, `Durability`, `Place`. |
| Layers and the composition root (`runtime.ts`) | `Runtime::build(options)`: constructors in dependency order. A failure is a typed start error (`BackupFailed`, `MigrationFailed`, `ForeignKeyViolations`, `DatabaseInUse`, `DatabaseSchemaTooNew`). |
| `Scope` | A `Scope` per launch, connection, session and turn: a `CancellationToken` plus a `TaskTracker`. `Drop` handles synchronous cleanup; `close().await` handles staged stops. |
| Fibers, `forkScoped`, `forkIn` | Only through `Background` (`every`, `run`, `fork`), by name, keeping rounds, `take`/`listen`/`stream`, `claim`/`rest`, and `settle`/`tick` for tests. Clippy's `disallowed-methods` refuses `tokio::spawn` anywhere else, so `runtime-unnamed-forks` is 0 by construction. |
| Interruption, uninterruptible regions | Cancellation at await points through the token. Anything that must not be cut short runs synchronously (transactions on the writer) or as a finalizer tracked by the scope. A rule enforced in review: no `select!` over futures that aren't cancel-safe. |
| `Queue`, `Deferred`, `Ref`, `Semaphore` | `tokio::sync` mpsc, oneshot, Mutex and Semaphore. Live's listeners keep **a queue each**, never a broadcast, so the registry sees every wake ("never a PubSub"). |
| `Stream` | `futures::Stream`. The feed per connection uses the RPC's `Ack` for backpressure. |
| `Schema` at every boundary | serde types generated from `api.schema.json` (the wire), from a new `store.schema.json` (every JSON column: item content, cards, plan parameters, settings), and from `tools.json` (tool inputs), with validators generated alongside. Where the TypeScript keeps unknown fields, Rust keeps them too (`#[serde(flatten)] extra`), which is the "kept as it is" rule of `itemContent.ts`. |
| Tagged errors | A `thiserror` enum per area. `ErrorCode` generated from `packages/contracts/src/versions/errorCodes.ts`. `ApiError` is made in one place. |
| `SqlClient` | `db.write(\|tx\| …)` with synchronous closures, and `db.read(Lane::Interactive, \|c\| …)`. |
| `TestClock`, `@effect/vitest` fakes | A stepped `Clock`, tokio's paused time in unit tests, and each crate's `testing` feature. |

Several of `.github/measures.json`'s counts become structural. Each lifecycle's state column gets a type that only its module can write, covering `runtime-task-writers`, `-run-writers`, `-plan-writers` and the like. Forks are named. Layers are crates.

### 1.5 SQLite: rusqlite, the same schema file, both ways

- **Use rusqlite, not sqlx.** It is synchronous, which fits a writer thread whose transactions can't await. It has the backup API, `data_version` and `locking_mode`, and costs no macros or offline query cache. Bundle a SQLite at least as new as the one Node 24.21 ships, with FTS5 and JSON.
- **Migrations.** All 127 are `{ statements: string[] }`. A generator (`packages/persistence-sqlite/scripts/sql.ts --check`) writes `packages/persistence-sqlite/sql/NNNN_name.sql`. The `numbers` check holds those files as it holds the `.ts`. Rust embeds them and records each in `schema_migrations` the way `@effect/sql`'s migrator does. Ordering is kept: foreign keys off, then `foreign_key_check`, then on, a backup first, and `DatabaseSchemaTooNew` refusing a newer store. During the switch **TypeScript stays the only place a migration is written**. A test compares a Rust-migrated store's schema dump with `schema.sql`, byte for byte.
- **Locking.** Both runtimes take SQLite's exclusive lock on the same `.owner` file, so neither can open a profile the other holds. `DatabaseInUse` holds across languages.
- **"Both ways" means more than the schema.** Rust must write what TypeScript reads byte for byte, and the reverse:
  - Canonical JSON with sorted keys.
  - Item content in the order its schema encodes it (`storedOf` compares as text).
  - Numbers formatted as JavaScript formats them (`ryu-js`, as `althar-access` already does).
  - Ids as prefix plus 32 hex digits; timestamps in UTC with milliseconds.
  - The same `work_items` kinds and reaction names, so FollowUps one runtime owes are done by the other after a switch.
  - Copies of branches run from are set aside as `.runs-<launch>` and cleared as either runtime starts. The TypeScript clears those only since `rt-fixes-0.13.1`, so a switch back finds them cleared only in a release that has it, out before the switch.
  - Process records (pid, OS start time, environment digest) in the same form, so reconcile recognises the other runtime's processes.
  - The same sealed-secrets files (sealed through the shell's `seal`/`open`), artifact layout, `api/endpoint.json`, `workers/authority.json`, the worker ledger, and log lines.

  The database differ (§4b) holds all of this.
- **Scope cut.** The Rust runtime opens only profiles the current TypeScript release has already opened and finished backfilling: feed history (0112), search rows, the finder index. That lets it leave out first-start compatibility paths such as removing skills an older Althar shipped. An older profile is opened once by TypeScript first. Both ship in the app during the switch.

### 1.6 The API server on the contract's wire

- The 352 calls come from `api.schema.json` (1 MB, 428 types). `bun run snapshot` gains each call's **area**. The generator writes a trait per area with one method per call, so a missing, extra or doubly answered handler doesn't compile, as `api/api.ts` holds today.
- The server speaks Effect RPC's protocol over the stream port's frames (`transport/frames.rs`: 4-byte length, wire JSON, `MAX_FRAME` 96 MiB, `AUTH_FRAME_LIMIT` 16 KiB): Request, Chunk/Ack, Interrupt, Exit (an `ApiError` cause), Ping, Eof. The Rust client in `apps/native/crates/contract/src/transport/connection.rs` already implements the other end.
- Middleware is generated from the rules: refuse by `socket`, `admin` or `here` (`PersonRequired`, `WorkspaceKeeps`, `Forbidden`), refuse a wrong `API_VERSION_HEADER` (`ApiVersionMismatch`), run background-lane calls a few at a time, answer receipts for commands (`ApiCommands`). `tests/api/clients/callAuthority.test.ts`'s table becomes a vector.
- Encoding stays strict and payloads closed. Validation the native client skips (patterns, lengths, ranges) is the server's job.

### 1.7 Processes, PTYs, git, file watching

- **Agents' processes.** Each runs in a process group of its own, started with an allowlisted environment, stopped in stages (TERM, a grace period, then KILL on the group), and recorded as `launching` before the spawn. On Windows, Job Objects come straight from `windows-sys`, which **drops the C# keeper** that `provider-adapters/src/processes/keeper.ts` compiles at first use. macOS's process reader uses libproc rather than the small reader built at first use. Linux CPU groups and background priority port as they are (`processTrees.ts`, `resourceGroups.ts`).
- **PTYs.** Terminals move from `node-pty` 1.1.0 to a small module of our own, `apps/runtime/crates/kit/src/machine/terminal`: `rustix` on Linux and macOS, ConPTY through `windows-sys` on Windows. The plan was `portable-pty`, set aside for three reasons. Its reads and writes block, so each terminal would hold threads on every system, and on Unix a thread held in a read keeps the terminal open past its closing, and its shell with it; ours is read without a thread there, and only Windows, whose pipes can't be waited on otherwise, has threads. How a terminal starts out, how its shell is told and stopped, and which program is in front are kept as `node-pty` has them, which we would write ourselves beside the crate anyway. And both crates are in the runtime already, so nothing new is trusted. What it costs is about 600 lines of ours, with the `unsafe` ConPTY needs. A program in front that minds no hang-up (`nohup`, a server that reads its settings again on one) goes with its terminal: the group in front is read as the shell is hung up, and killed after three seconds where any of it still runs in the shell's session. The TypeScript leaves such a program running, as `node-pty` says only the name of what is in front, never its group. The worker's `rustix` PTY code (`apps/worker/src/agent_terminal.rs`) is Linux-only and was the reference for Linux behaviour.
- **git.** Keep running the git command-line program, as now: hooks off, credential helpers, worktrees, `merge-tree`, LFS, and the guard hooks folder. gix might later serve hot reads, such as refs and `cat-file`, behind the same kit.
- **File watching.** **The runtime watches no files today**: there is no `fs.watch`, chokidar or `@parcel/watcher` anywhere in it. It polls instead: output every half second for what an agent left running, index stamps for `refStamps`. Nothing to port. Keep polling.
- **Other native dependencies:**
  - `sharp`, used in `kit/files/fitPicture.ts` to shrink JPEGs for uploads, becomes `image`.
  - `@simplewebauthn/server` becomes `webauthn-rs` (MPL-2.0) or our own verification on `p256`. The licence is a decision.
  - `fflate` becomes `zip`.
  - `js-yaml` becomes a maintained YAML crate (serde_yaml is archived).
  - `jsonc-parser` keeps its Rust namesake.
  - `smol-toml` becomes `toml`, with `toml_edit` where a keeper rewrites Codex's `config.toml` as the person wrote it.
  - `ws` becomes tokio-tungstenite.
  - `@grpc/grpc-js` and `@bufbuild/protobuf` become tonic and prost, shared with the worker.
  - `node:sqlite` also reads other tools' stores (`workspace/elsewhere/stores.ts`) and Claude Code's log (`failures/localCause.ts`); both move to rusqlite.
  - `worker_threads` become threads.

### 1.8 The MCP server and what agents read

- **Generate `tools.json` from the TypeScript.** A snapshot test beside `tests/agents/tools/toolListing.test.ts` exports every `defineTool`: name, description, input schema as listed, and who may use it (`roles`, `inReview`, `inHelper`). `althar-tools` generates its catalog from that file, and Rust's listing per role must equal both `tools.md` and `tools.json`.
- **Serve it on hyper, and hold it with `rmcp`'s client.** Streamable HTTP on 127.0.0.1, a token for each session and role that stops working when the session ends, decoding before the call, and failures worded as the runtime's (`failed`) with credentials taken out. rmcp's own HTTP service answers otherwise than the TypeScript's (no GET stream where it keeps no session, errors as plain text, a later version of the protocol) and starts tasks of its own outside the kit's registry, so it isn't used; its client is, in tests, beside the TypeScript SDK's.
- **The tool calls are ported area by area,** with their areas (coordinator tools in R4, run tools with runs, and so on).

### 1.9 The worker protocol and the relay

- The proto and its version negotiation don't change. The home's side moves from `@grpc/grpc-js` to tonic on `althar-worker-proto`, one generated copy shared with `apps/worker`. That keeps mutual TLS, the workspace as its workers' certificate authority, heartbeats, `resume`, and frames of 64 commands out and 32 back.
- The worker ledger stays a separate SQLite file, with its lifecycles drawn in `ledgerStates.ts`.
- The relay link moves to `apps/relay`'s Rust modules. Relay nodes don't change.

### 1.10 What should change shape for multiplayer, sync and the cloud

1. **Objects first.** Phase 0 (`docs/research/shape-phase-0.md`) found the TypeScript runtime misses its budgets at 8 agents on 4 cores, because it works cards out again on its one thread. Rust alone doesn't fix that. Build the read layer as the sync plan's Phase 1.2: each object made once per revision, cards worked out in parallel on the reader lanes, and 1.6 ("an object equals its read") as a standing test. Port today's reads first so they can be compared, then make objects in Rust. Phase 1.2 should already be in TypeScript by then, so the oracle has it.
2. **The record and the protocol as crates with no work in them** (`althar-record`, `althar-protocol`), in one process with one writer. shape.md's review rejected splitting record from work across processes. Splitting them into crates inside one process is fine, and it makes the same server code usable by the cloud's sync service ("one conformance suite against both").
3. **A lane per project** for its work decisions, so one busy project doesn't hold the others. This prepares for "a project moving by its log". Messages between projects go through an outbox and an inbox (shape 3.2).
4. **Actor and scope on every change and every watch** (sync 1.1, 3.1), with `althar-access` linked natively instead of through WebAssembly.
5. **A durability gate.** External effects (errands, pushes, posts) leave only after their intent is "kept": committed locally, or committed and shipped in the cloud. This is a `Durability` port from the start, as shape.md says the cloud needs.
6. **One execution port** (`Place`: this machine, a worker, later a cloud sandbox) instead of `api/workerWorkspace`'s separate path. Local execution can borrow `apps/worker`'s supervision code as it becomes cross-platform.
7. **Prose as data where it is cheap.** Tool definitions go to `tools.json` now. Notices and briefs are copied and held by the harness: it compares the prompts the fake agent received. They move to `@althar/words` later.

---

## 2. Process model

**Recommendation: a separate process, `althar-runtime`, which the shell supervises.**

| | In-process (a library on its own threads) | Separate process (recommended) |
|---|---|---|
| Memory | Saves one process's baseline (libc, allocator arenas, stacks, page tables), roughly 3 to 8 MiB. Avoids encoding the window's frames as JSON. | Costs that baseline. Measure both in R1: the native app gets a test-only `in-process` feature. |
| A crash | A runtime panic, out-of-memory or deadlock takes the window down with it. | The window stays up. The shell restarts the runtime (3 a minute, `runtime/restarts.rs`) and shows the store-failure and profile-in-use views it already has. |
| Agents' processes | Children of the GUI process: its GPU, Wayland and X11 descriptors need close-on-exec discipline everywhere. | Children of a process with no GUI descriptors. The fd-3 channel is close-on-exec, as `pipeParent.ts` relies on. |
| CLI, host, worker | The host still needs a headless binary, so two shapes. | One binary for the desktop and `apps/host`. The CLI links the library in-process, as today, or attaches. |
| Profile locking | The same `.owner` lock. | The same `.owner` lock, and `DatabaseInUse` keeps working. |
| The window as a client | The local workspace becomes special. | The local runtime is one more workspace on the same channel, as remote ones are (the native plan's store). |
| Signing, keychain | One identity. | One more signed binary. Secrets stay sealed by the shell over the existing `seal`/`open` control messages, so the runtime never touches the keychain. |

The shell change is made. `apps/native/crates/shell/src/runtime/launch.rs` starts the Rust program where it is told one: `RuntimeOptions.program`, or in development `ALTHAR_RUNTIME_PROGRAM`, which a packaged app never reads. The fd-3 framing and the control messages, specified by `apps/desktop/src/runtime/parent/pipeParent.ts` and `channels.ts`, stay, and it answers what the app asks for itself (`crates/runtime/src/host_answers.rs`). On Windows it finds its pipe as Node does, in the `lpReserved2` it is started with. `apps/native/crates/shell/tests/rust_runtime.rs` hosts it on each system, through a crash to a clean stop. Owed at R6: the app's own specs run on it.

**Packaged.** `ALTHAR_PACKAGE_RUNTIME` says which runtime the native app's packages carry (`apps/native/scripts/package/runtimes.ts`): `rust`, where nothing is asked, in the bundle's place, which the app then runs, the bundle, what it alone loads and `node-pty` left out; `node`, the bundle alone; or `both`, where the bundle runs. It is built with the repository's `dist` profile, signed and notarized with the app's other programs, its symbols kept beside theirs, its crates' licences in the notices, and held to the feed's oldest glibc. It goes in `resources/runtime`, from where the adapters' packages are found as the bundle's were (`ALTHAR_PACKAGES`), and Node stays for them, dictation and the computer. `native-package.yml` takes the same by hand: `-f 'inputs[runtime]=node' -f 'inputs[systems]=["ubuntu-24.04"]'`. A workspace whose person's browser is on another computer starts it with `ALTHAR_LOOPBACK_SIGN_IN=0`, and only the sign-ins by a code are offered.

**The build people have** (`[profile.dist]`, the root `Cargo.toml`), measured on 31 December 2026 on Linux, 4 cores, with
`apps/runtime/compare/measure.test.ts`: medians of 30 by turns, 4 s at rest on the start-up profile. A `GetThread` of 5,000 items afresh is said as a
share of the TypeScript's in the same run, as the machine's own pace moved between runs.

| Build | Program | Built in | Ready | First `GetHome` | PSS at rest | `GetThread` |
|---|---:|---:|---:|---:|---:|---:|
| A plain release, stripped | 209 MB | 21 min | 45 ms | 71 ms | 81 MB | 0.89 |
| Thin LTO, one unit | 137 MB | 24 min | 45 ms | 71 ms | 68 MB | 0.90 |
| Fat LTO, one unit | 128 MB | 34 min | 43 ms | 67 ms | 69 MB | 0.87 |
| Thin, all for size | 89 MB | 9 min | 49 ms | 77 ms | 62 MB | 1.06 |
| Fat, all for size | 76 MB | 17 min | 47 ms | 74 ms | 60 MB | 1.01 |
| Thin, commands for size | 141 MB | 10 min | 51 ms | 78 ms | 74 MB | 0.87 |
| **Fat, commands for size** | **109 MB** | 18 min | 47 ms | 74 ms | 62 MB | 0.92 |
| The TypeScript, on Node | | | 592 ms | 700 ms | 156 MB | 1 |

The first three were built beside other work, so their minutes are rough. The last three rows are of a second run, where a thin build was ready in 49 ms and answered in 76 ms. Built for size throughout it is 33 MB smaller
still, and slower than the TypeScript on a long thread. No other allocator was tried: 24 MB of what it holds is its own data, the rest the program. The app
gives it Node's glibc tunable (`mmap_threshold`, `launch.rs`) too, which saves 3 MB at rest and costs 3 ms of a start and up to 8 ms of a long thread's work.

**From the app's start to its first screen**, the packaged app on GitHub's runners, 1 January 2027: medians of ten launches by turns (least to most), in ms, on the
start-up profile, each app opened once before, not counted. The very same app both times, the packages of run 53046899797 with the Rust alone, and a copy with the
bundle in its place (`apps/native/scripts/package/launchTimes.ts`; by hand, `native-package.yml` with `-f 'inputs[launch]=<a run of rust packages>'`).

| System | Ready, Rust | Ready, TypeScript | First screen, Rust | First screen, TypeScript |
|---|---:|---:|---:|---:|
| Linux, x64 | 81 (70–95) | 533 (527–595) | **293** (284–301) | 856 (826–911) |
| Windows, x64 | 151 (118–310) | 691 (508–760) | **228** (211–377) | 920 (774–1012) |
| macOS, Apple silicon | 412 (321–648) | 983 (777–1260) | **802** (697–1163) | 1326 (1020–1532) |

Ready is the app's word that the runtime is, from the app's own start; a Mac takes some 300 ms of it before the app starts either.

**The first launch on a Mac** was slower still, and it is one command. On a new profile the runtime makes the repository of the place for chats with no project
before it says it is ready (`Chats::begin`, `computerChats.ts`), and `/usr/bin/git` is Apple's stand-in there, which first finds the developer tools: watched on
a fresh runner, that `git init` took 2.0 s with the Rust opened first (ready after 4.1 s), and 3.6 s with the TypeScript opened first (6.4 s). Whichever is opened
second pays none of it. It is the first launch of a new person, not of a new version, and the same in both runtimes. It isn't the system's check of a new program:
signed anew, the Rust's of 107 MB starts alone in 12 ms against 6 the next time, one of 144 MB in 12 to 14, and Node in 32 against 17. In the app, a copy signed
anew was ready in 510 to 580 ms on the Rust and 1,060 to 1,240 on the TypeScript (medians of four, in three runs). So neither a smaller program nor an earlier start of it gains
anything to speak of. What would is to say ready first and make the place after: not done, as the window would then have to show Home before the place is there.

**A Mac's is built with thin LTO** (`apps/native/scripts/package/program.ts`). Fat took 85 and 75 min there, once for each processor, 74 of the 85 putting the program together on
one thread, and a Mac's whole job 3 h 45 min, unsigned. Thin takes 23 min built by itself, and 41 in a package, which keeps its symbols: the whole job then took 2 h 27 min (run
53091203871). Side by side on Apple silicon (run 53081888762, 30 launches each):

| Build | Program | Ready | First screen | At rest |
|---|---:|---:|---:|---:|
| Fat | 107 MB | 369 (269–677) | 740 (406–1250) | 23 MB |
| Thin | 144 MB | 376 (276–699) | 639 (394–1607) | 23 MB |
| The TypeScript, on Node | | 863 (593–1550) | 1234 (807–2340) | 136 MB |

At rest is what the system counts as the process's own, 30 s after the first screen. Linux and Windows keep fat LTO, at 21 and 43 min.

**Both apps as they ship**, native on the Rust and Electron on the TypeScript's, on GitHub's runners on 1 January (run 53110733691): medians in ms from the app's start, warm, to the first
screen and to a press answered.

| | Electron, screen | Native, screen | Electron, press | Native, press |
|---|---:|---:|---:|---:|
| Home, macOS | 2263 | 1856 | 3099 | 2075 |
| Home, Windows | 1877 | 535 | 2813 | 1045 |
| Home, Linux | 1466 | 368 | 2183 | 681 |
| A project, macOS | 3245 | 1666 | 3286 | 1831 |
| A project, Windows | 2465 | 472 | 2663 | 891 |
| A project, Linux | 1998 | 449 | 2041 | 780 |

Cold, Home's first screen took 2750 and 1686 on macOS, 2290 and 514 on Windows, and 1780 and 841 on Linux. What both hold in memory is in [the handoff](handoff.md#memory).

For scale: the runtime's own memory is 127 MiB in Electron's utility process, 268 MiB under plain Node 24, and 137 to 141 MiB after an hour on a Mac (`docs/research/idle-memory.md`). Expect tens of MiB in Rust, to be measured in R1. The process model is worth well under 5% of the app's total. Agents' process trees dominate once work runs: one warm coordinator was 216 MiB across three processes, and the adapter on Node is one of them. The next memory lever after this rewrite is the adapters (§3).

### 2.1 Work that outlives the app

The owner raised it on 29 December 2026 and left it to this plan: should agents' sessions go on when the app isn't there, as a daemon's do? **Yes, after the switch, by letting the runtime outlive the window's process. Not a daemon for each session, and not one that is always there.**

Closing the last window already leaves work running wherever Althar stays in reach. What still ends or holds work is the app's own process: a crash of it, Quit, and an update, which waits today until nothing runs.

- **What outlives it is the whole runtime.** The store has one writer, and a session alone couldn't have a permission answered, a tool served or a follow-up run. The agents stay the runtime's children, so a crash of the runtime itself still ends their turns, as now.
- **The app attaches.** It finds a running runtime by its profile's private endpoint, as the command line does, and proves it is the person's own window with a secret from the keychain. The pipe it starts the runtime with can't be taken up again by a second app. An agent's script running as the person must not be able to pass for the window: this is the part to get right first.
- **Quit still means quit.** With work under way it asks, as now, and "Keep working" becomes a real answer on every edge. The runtime left behind ends by itself once nothing runs and no automation is due, and says so in a notification where it waits on the person. Nothing spends tokens where the person can't see it.
- **Updates** need a path of their own, below.
- **What the app lends the runtime** goes missing while it is away: sealing secrets, the page beside a conversation, the computer's apps, notifications. Each says it waits for the app, or is refused by name.
- **By system.** macOS ties folder permissions to the app that started a process, so the runtime needs its own identity there. Windows' job object must let it go. A Flatpak ends what it started unless the portal keeps it in the background.

**How an update goes in while work runs.** Read on 29 December 2026:

| | What outlives the app | An update |
|---|---|---|
| Orca | A daemon that owns the terminals; Quit leaves them running, and [Quit and Stop All Sessions](https://github.com/stablyai/orca/pull/32153) was added since | The old daemon is kept beside the new one for the terminals it has. Several generations at once have a cost: [terminals froze](https://github.com/stablyai/orca/pull/59275) on a kept one |
| Paradev (Superset before) | [A daemon that owns the terminals](https://paradev.com/blog/terminal-daemon-deep-dive), the app its client | A daemon of another protocol is shut down and started anew |
| T3 Code | Its server only where it is installed as [a background service](https://github.com/pingdotgg/t3code/blob/main/docs/user/background-service.md) | [A restart can interrupt work](https://github.com/pingdotgg/t3code/blob/main/docs/user/updating.md), and active threads go on by themselves after it |

Theirs hold terminals, whose process is the session. An agent's session here is its conversation, which the agent loads again, so it needn't keep one process to go on. And the store has one writer, so two runtimes can't work side by side as Orca's daemons do. So:

1. **The window updates at once,** whatever runs. It attaches to the runtime there is, one release older at most; past that, the runtime goes first.
2. **The runtime gives way between turns.** Told of its new version, it starts no turn, lets those running end, and keeps what is said meanwhile, which the new one gives. Each session then goes on where it was. Runs and terminals end with it, so the person is told which, and asked first.
3. **"Update now"** is always there, where a turn is long: it interrupts the turns, and the new runtime carries them on as a launch after a crash does.
4. **A failed start goes back.** The store is copied before a migration, as the workspace's updater does, and the old runtime starts again on the copy only where the new one took no work.
5. **Each version has a folder of its own,** with its Node, adapters and tools, outside the app: a running program isn't replaced under itself, least of all in a signed Mac bundle. The last one is removed once nothing runs from it.

**Where the code stands**, read on 31 December 2026 (`shell` is `apps/native/crates/shell/src`, `program` is `apps/runtime/crates/runtime/src`):

| | Today | What stands in the way |
|---|---|---|
| Who starts it | The app alone, as its child: `supervise` in `shell/runtime/host.rs`, again after a crash, three times a minute at most | The app hears the end of a child only. One it found has no exit code to give it on Unix |
| How they speak | A socket pair the child is given as fd 3 (`launch.rs`, `program/parent.rs`), one pipe for the control messages and every window (`shell/runtime/frames.rs`) | Nothing else can take that end up |
| When the app goes | The pipe ends, and the program stops, or is ended after 20 s (`main.rs`, `Pipe.gone`; `host::run`) | That is the rule to change, and the only place it is written |
| What it knows of the app | The environment at its start (`launching`), then what the app says of how things stand, the last of each kept and said again to each launch (`ToRuntime::is_state`) | Already right for an app that attaches: it says the same to a runtime it found. The version, the worktrees' place and the paths of Node and the adapters are in the environment alone |
| Its log | stdout and stderr, which the app writes in runtime.log | With the app gone nobody reads them |
| Who is the window | Whoever has the pipe: `Role::Window` | The private socket's secret (`api/endpoint.json`) can be read by anything running as the person, so it gives a socket's authority and never the window's |
| Two at once | `<store>.owner` lets one runtime have a store, and `shell/runtime/host.rs` keeps its process in `runtime.pid`; `app/instance.rs` lets one app have a profile | Nothing: both stay as they are |
| Where it runs from | `resources/runtime` in the app, its Node and adapters beside it | Windows' installer ends every process whose program is in the folder it replaces, silently, without asking. An AppImage's files go with its process, and a Mac's bundle is moved away under it |
| What a stop loses | Nothing recorded: each turn ends and the next launch carries it on (`Runtime::quit`, `crates/sessions`) | It ends turns at once. Letting them run out first is new |

**The steps,** each a change of its own that ships unseen until the last ones turn it on, in this order:

*The program can be alone.*

1. **It writes its own runtime.log** where it is told a folder (`ALTHAR_LOGS`), in the shell's format and with its turning over, and the shell stops writing what it hears. stdout stays for a start that fails before that.
2. **It listens for its app** beside the pipe: a second private endpoint in the profile, `app/`, a Unix socket in a folder of the person's alone, a named pipe with their own access on Windows, speaking the pipe's very frames. One app at a time: a second is refused while the first is there. The command line's socket is another, and keeps a socket's authority.
3. **The app proves itself** before any frame is heard, and the runtime to it. A key made for the profile, sealed by the shell as the runtime's other secrets are, signs each side's challenge, and never crosses. The system is asked who connected too (`SO_PEERCRED`, the audit token, `GetNamedPipeClientProcessId`): nothing the runtime started may be it, however far down, and on a Mac it must be signed by Althar's own maker. **What that is worth differs.** A Mac's keychain gives the key to Althar alone. On Linux and Windows any program of the person's can ask for it, so there it is as strong as the sandbox round the agent, and Windows has none: whether that is enough is the owner's to say, before step 7.
4. **The runtime says who it is** as an app attaches: its version, the control messages' version, `API_VERSION`, how it stands (starting and how far, ready, its store failed, giving way) and what it listens on. An app that attaches late hears what one that started it heard.

*The app finds it.*

5. **`supervise` attaches before it starts.** It looks at `app/`, proves itself, and takes the runtime that answers as its launch. With nobody there it starts one, apart from itself: a session of its own on Unix, no console and none of the app's job on Windows. Two that start at once are settled by the store's lock: the one refused ends, and its app attaches to the other. The pipe on fd 3 goes once every start is by the endpoint, so there is one way in.
6. **An end it can't wait for** is the connection's end, and the process gone (`pidfd`, `kqueue`, a handle on Windows). The program writes how it ended beside `runtime.pid`, and one that wrote nothing crashed. The counting of crashes stays as it is.

*It stays.*

7. **The app going is no longer the end.** In `host::run` the end of a connection means the app is away. It goes on while anything is at work, by the count Quit asks for (`work` in `host_answers.rs`), or an automation is due within the hour, and then ends as it does when told to. Only `shutdown` stops it at once. After a crash of the app it stays the same way, and the next app finds it.
8. **What the app lends it is said to be away.** `Sealing` and `Asking` have the one place where each is asked: a secret already opened is kept for the runtime's life, a new one waits for the app, and the page, the computer and a screenshot are refused by name, in words the agent can act on. What waits on the person waits as it does with no window open. A notification without the app is a step of its own, by system.
9. **Quit's question gets its third answer** everywhere (`shell/quit`): it says goodbye rather than `shutdown`, and the app ends. Opening Althar again attaches, and says what went on.

*Versions beside each other.*

10. **A version's folder.** The app copies what the runtime runs from, itself, Node, the adapters and their packages, to `<data>/runtimes/<version>` the first time it runs, whole or not at all, by a rename; on a Mac as a bundle of its own, signed with the app, which is also the identity its folder permissions are asked under. It starts from there. A folder goes once no `runtime.pid` names a process in it and it is neither the newest nor the one before. It is some 300 MB, so the packages that differ alone are copied where the system can share files.
11. **The window speaks to one version back.** The control messages get a number and are only added to, held by a test of the last release's program with this app, as the wire is held. `API_VERSION` must be equal today: the app attaches to any it can read, and past one release the runtime gives way first, before a window opens.
12. **Giving way between turns.** A message, `give-way`: no turn starts, no run, no automation; what is said is kept as it is for an agent that is stopping; and it says what is left as each ends. Runs and terminals are named to the person first. At the end it stops as told to, and the app starts the new one. "Update now" is today's stop, and today's carrying on.

*Going back.*

13. **Before a migration,** the store's copy is there already (`backups.rs`), and a new version that moves nothing needs none. The app keeps the old version's folder and the copy until the new runtime has said it is ready and has taken a first command.
14. **A start that fails** (no `runtime-ready` in the time given, or three crashes in a minute) before that first command: the store is put back from the copy, the old folder's runtime starts, the window says so, and that version isn't tried again by itself. After a command was taken nothing goes back by itself, since work would be lost: the window shows why it doesn't open, as now. Without a migration the old one starts on the store as it is, whenever.

**Turned on** last: a switch in Settings, off, with steps 1 to 9; then 10 to 14 with the update that waits for nothing. Until 10 is there, an update still waits for the work to end, and a runtime left behind is stopped first, or the installer would end it unasked.

**Tried by,** at each step: the shell's `rust_runtime.rs` on the three systems, with the app killed, quit and opened again at a turn, at a permission asked and at a migration; two apps opened at once; a program that knows the endpoint and isn't the app; a full disk as a version is copied; and the update itself in `native-package.yml`, from the last release, with a scripted agent at work through it. A Flatpak and a Mac's folder permissions need a person at a machine.

**The owner's to decide:** whether the proof on Linux and Windows is enough for work that goes on without a window (step 3); how long a runtime with nothing at work stays for an automation (step 7); and whether 300 MB for a version kept beside is acceptable (step 10).

**When.** After R6, on all three systems together, since the switch is judged by the runtime doing as today's does. Until then one rule keeps it cheap: only the runtime's `host.rs` and `parent.rs` may know that an app started it, and what it needs of the app it asks through the control messages, ready for no answer.

---

## 3. The agents' SDKs

| Agent or SDK | Used in-process from npm today | Rust route |
|---|---|---|
| Claude Code | None in the runtime. `@agentclientprotocol/claude-agent-acp` 0.118.1, patched (`patches/`), runs as a process on the shipped Node (`registry.ts`: `launch: (node) => …dist/index.js`). It drives Claude Code's own program through `@anthropic-ai/claude-agent-sdk`, finding the program from the SDK's platform package (`programs/bundledPrograms.ts`). | **Keep the adapter as a process.** Rust spawns `node …/claude-agent-acp/dist/index.js` and speaks ACP over stdio. The Agent SDK is TypeScript and Python only; there is no Rust Agent SDK. Later options: the adapter compiled to one binary (it has a `build:binary` script), or Althar's own adapter talking to the `claude` program directly. ADR-002 allows that, but it binds Althar to the SDK's private, version-tied surface. |
| Codex | `codex-acp` 2.16.1, patched, as a process on Node, driving `codex`. `codex app-server` serves sign-in and usage reads, already as a process. | Keep the adapter as a process. Rust speaks `codex app-server` JSON-RPC directly for usage. |
| OpenCode, Copilot CLI, Junie, Grok, Kimi, Mistral Vibe, Qwen, Antigravity, custom ACP | Their own executables. | The Rust ACP client with the same launch data (the registry ported as data). |
| Native Copilot (`copilot-direct`) | **In-process:** `native/agent.ts`, `copilot.ts`, `tools.ts` on the MCP SDK's client, through an in-process ACP transport. | Port it: streaming Chat Completions, Responses and Messages over hyper or reqwest with rustls; an `rmcp` client for the person's MCP servers; the in-process ACP boundary as a Rust channel. |
| `@agentclientprotocol/sdk` 1.5.1 | The client side, in-process. | Types from `agent-client-protocol-schema`, with **our own ndjson JSON-RPC loop** (about 1k lines). It keeps "never fatal on the unknown" (`Other` with its raw payload), the `async_task_*` updates the TypeScript SDK drops, `_session/steering`, the AIR capabilities and `terminal_output_delta`. Use the `agent-client-protocol` crate's connection only if it passes unknown methods and notifications through untouched. |
| `@modelcontextprotocol/sdk` | The tool server, `connection/qualification.ts`, and the native agent's client. | `rmcp`, as server and client. |
| The fake agent (tests) | In-process for e2e (`apps/desktop/src/runtime/fakeAgents.ts`); also a process (`testing/fakeAgentMain.ts`). | **Stays TypeScript, always as a process,** for both runtimes, so the comparison is fair. Its script comes from the test over a socket (§4). |

**Only the two bundled adapters, and the fake agent in tests, still need Node.** The app keeps shipping Node (about 120 MB unpacked, `docs/decisions/agents.md` "The Node the adapters run on"), and so does a worker's release, as now.

---

## 4. Conformance

The TypeScript runtime is the oracle. Everything runs on both and is compared, in the spirit of the native plan's C0 to C5.

### Harness pieces, built first (R0)

1. **Test control on fd 3, in test builds only** (`__ALTHAR_TEST_HOOKS__` / Cargo feature `test-hooks`):
   - `settle` (the background registry's `settled`, as `tests/support/support.ts` uses it), `tick {loop}`, `advance {ms}`
   - `trim {log}`, `jump {log}`, `project` (the conformance `Server` adapter's operations)
   - `ids {seed}` (seeded ids from `packages/domain/src/values/ids.ts`), `refused-moves`

   The TypeScript side is a small addition to `pipeParent.ts`'s host. Both runtimes read time only through their Clock, so timestamps match exactly.
2. **`packages/runtime-conformance`** (TypeScript, Vitest):
   - `processRuntime.ts`: starts either runtime on a copy of a seed, opens window, socket and device connections over the channel.
   - `processServer.ts`: `@althar/contracts/conformance`'s `Server` over a process, so `conformance` runs against both.
   - `scriptServer.ts`: `fakeAgentMain.ts` with `ALTHAR_FAKE_SCRIPT=<socket>` asks the test for each act. A script's function inputs (`input: (given) => …`) run in the test, so `script({...})` works unchanged for both.
   - `transcript.ts`, `normalize.ts`: ids mapped by first appearance per prefix, cursors and checkpoints normalized, durations (`turn_deliveries.timings`) left out.
   - `dbDiff.ts`: every table, rows sorted by their normalized key. JSON columns compared as text and as values. FTS shadow tables and `schema_migrations.created_at` left out. Exceptions live in `apps/runtime/accepted.json`, each with its reason; the list may only shrink.
3. **A/A before A/B.** Two TypeScript runtimes on the same seed and script give empty diffs over 10 runs. Only then is Rust compared.

### (a) The API, differentially

- **What is compared:**
  - Each call's answer, exact after normalization. Errors compare by code, reason, `why` and `message`.
  - The feed per log between settle points: the changes as a multiset, plus positions and objects at each settle point. Concurrent background work may order changes differently within a window.
  - The live lane's final text. Chunk boundaries are not compared.
  - **The prompts and tool answers the fake agent received**, byte for byte, from what `script` keeps of each turn. That checks briefs, reminders and every ported sentence.
  - Tool listings per role.
  - Optionally, the mutating git commands each runtime ran, through `ALTHAR_SPAWN_LOG`.
- **Where scenarios come from:**
  - The contract's conformance cases (1,037 lines).
  - The runtime's API tests (`tests/api/**`, 44 files, 22k lines), moved onto `processServer`.
  - **Recorded e2e transcripts.** With `ALTHAR_RECORD_WIRE`, the e2e build records every call, answer and feed event on the window's connection across the 151 specs (243 tests). Each recording is replayed against both runtimes with a `settle` between calls. This is the bulk of the corpus, and nobody writes it by hand.
  - The seeds: `startupProfile` (1,200 tasks), `earlierTurns` (400 turns), the responsiveness store (400 tasks, a 5,000-item thread, a million changes) and the 282-item seed.
  - Later, command sequences generated from the contract's schemas, run against both.

### (b) The database

The same rows after the same flows, from `dbDiff.ts` after every scenario. JSON columns must be byte-equal unless an exception is accepted, because that is what lets a person switch back. A round trip holds it: a profile driven by Rust is then driven by TypeScript, and the reverse, and the flows still pass.

### (c) The runtime's own tests

Sort the 578 files into three kinds and keep a ledger, `apps/runtime/ported.json`, mapping each TypeScript test file to its Rust tests, vectors or scenarios. A measure of test files not yet held may only fall.

- **Pure modules, by vectors.** A `vector(name, input, output)` helper writes JSON when `ALTHAR_WRITE_VECTORS=1`, and Rust tests read it. Candidates:
  - policy/rules (6.6k lines, 6.7k of tests)
  - slots and daylight saving, `diagnostics` redaction, `toolCalls` essentials
  - `limits` ranking, `standing` (cards from fixture states), briefs
  - `jiraText` ADF, connectors' request building, lifecycles, call authority
- **Behaviour seen through the API:** scenarios, as in (a).
- **Behaviour inside the runtime:** ported by hand on the same fixtures. That covers reconcile after a crash, stalls, the background registry's `settle`/`tick`/`late`, FollowUps after a restart, staged stops and the readers. The connectors' contract (`tests/contract.ts`) becomes data cases run against both fakes and every Rust adapter. Each Rust HTTP adapter is held to recorded request and response pairs taken from the TypeScript adapter's stubbed tests (`tests/stub.ts`).

### (d) e2e specs against both

- **Electron hosting the Rust runtime, before the native app is ready.** `apps/desktop/src/runtime/rustBridge.ts`, a test-build utility process, spawns `althar-runtime` with fd 3 and maps parentPort messages and MessagePorts onto the channel, the reverse of `pipeParent.ts`. All 151 specs then run unchanged with `ALTHAR_RUNTIME=rust`. The runtime-side hooks (`ALTHAR_FAKE_*`, `ALTHAR_REFUSE_FORBIDDEN_MOVES`, `docs/plans/native/tests.md` §4) are implemented behind the `test-hooks` feature. The fake agents run as processes in marker mode. The fake GitHub is a Rust port of `fakeService.ts`, held to the TypeScript one by the connectors' contract cases.
- **The native app with both runtimes,** through C3's driver, once its specs pass: nightly as a matrix of window and runtime.

### (e) Memory and latency budgets

`packages/runtime-conformance/budgets.ts` builds on `tests/real/` (the `ALTHAR_RAMP` steps 8, 20, 40, 80, 160 and the counters).

| Measure | Budget |
|---|---|
| Memory, idle, on the 282-item seed (PSS on Linux, `phys_footprint` on a Mac, private working set on Windows) | Recorded in R1, then gated at measured + 20%. Expect at most a quarter of the TypeScript runtime's on the same platform. |
| Memory per watching window, and after 8 hours with agents | Flat after the first hour. |
| A window's call at 8 scripted agents on 4 cores | Within the 100 ms budget at p95. TypeScript misses this today. |
| Progress past 80 agents | Commits a second keep rising. TypeScript flattens at 140 to 210 a second. |
| A change to the window | At most 26 ms; objects arrive with no read again. |
| Cold start to `runtime-ready`, and a migration on a 1-million-change store | Reported. |

Memory is a gate. Times are reported nightly, as the repository keeps durations out of tests.

---

## 5. Order and waves

### Is a strangler workable?

**For writes, no. For reads, only as a stepping stone.**

- With TypeScript as the writer, a Rust process can open the WAL file read-only and serve the reads. But the reads depend on the writer's memory (Phase 0's five sources), and `WatchFrom` merges the log with the live lane under ordering rules the conformance cases hold. TypeScript would have to forward the lane anyway.
- Commands, receipts and FollowUps must live in the process that owns the transactions. The work layers can't be split across two writers without becoming the distributed system shape.md's review rejected.
- Bottom-up exposure through N-API was also weighed and turned down: it adds a native module and bindings that would be thrown away.

What works instead: build the whole Rust runtime behind the same wire, compare it continuously, and **switch per profile at a launch boundary**, with TypeScript shipped alongside as the way back.

### Waves

| Wave | What | Accepted when |
|---|---|---|
| **R0 Foundations and the harness** | `althar-wire` shared and served; migrations as SQL and `althar-record`; `althar-domain`; `althar-kit`; the harness and A/A; the workspace's dependency pins | A Rust-migrated schema equals `schema.sql`; profiles open both ways; the TypeScript runtime passes the conformance cases as a process; A/A is clean |
| **R1 Reads of a real profile** | `althar-protocol` (channel, local socket, rules, versions, `WatchFrom`/`WatchLive`), the read layer on reader lanes, a read-only mode | Every read answer equals TypeScript's on the seeds; the read conformance cases pass; **memory measured**; the native window and Electron (through the bridge) browse a real profile served by Rust |
| **R2 Commands without agents** | Receipts, FollowUps, `move`, projects, folders and grants, tasks, settings and policies, notes, automations' definitions, accounts lists, secrets, connections' records; `althar-git`, worktrees and diffs; launches, setups and PTY terminals | API tests and e2e transcripts for these areas are clean; database diffs are clean; the e2e specs that need no agent pass on Rust through the bridge |
| **R3 Agents** | `althar-agents` (ACP, registry, processes, sign-in, usage, keepers, skills, native Copilot); `althar-tools` (rmcp, 171 tools as their areas land); sessions, turns, deliveries, briefs, stalls; permissions and questions; thread items | A task's conversation with the fake agent and then with real Claude Code and Codex end to end; prompts equal byte for byte; `test:agents` passes against real agents |
| **R4 Workflow** | Plans, runs, busy, reviews, changes, conflicts, pull requests, coordinator, helpers, merge line, canvases, issue drafts, errands; `althar-connectors` (all hosts and trackers, plus the fake) | Every scenario and transcript is clean; e2e T1 and T2 pass on Rust; **TypeScript runtime feature freeze** |
| **R5 Reach** | HTTPS/WSS listener, pairing, device keys, approvals; relay link; the workers' home side; the CLI on the Rust runtime; `apps/host` in Rust (service, vault, updater, network, worker setup) | All 151 specs on Rust through Electron, and on the native app; host and worker release tests pass |
| **R6 Switch** | Dogfooding behind `ALTHAR_RUNTIME=rust`, then a setting, then the default; both runtimes shipped; the bridge release; then the TypeScript runtime and its packages removed | Budgets hold on Mac, Windows and Linux; profiles round-trip; a release with nothing owed |

**The oracle moves.** Until R4, a change to `packages/runtime/src` lands in TypeScript with its tests first. The harness runs the scenarios it reaches against Rust, for areas already ported, and anything not yet done goes in `apps/runtime/owed.json`, which may only shrink, as the kit's C1 rule works. After R4's freeze, TypeScript takes fixes only, mirrored in Rust.

### The switch, file by file (R6)

Made on 1 January 2027, as a commit of its own ("The native app's packages carry the runtime in Rust"), which reaches nobody before the native app ships. The app runs the Rust wherever its package carries it alone (`program_alone`, `shell/src/resources.rs`), so
nothing of the app, the runtime or the store changes: only what a package carries, and what checks it.

**What made the switch:**

| File | What changed |
|---|---|
| `apps/native/scripts/package/runtimes.ts` | `carriedIn`: a build that is asked for nothing carries `rust`, not `node`. This is the switch. Its comment with it, and `package.ts`'s |
| `apps/desktop/tests/scripts/nativeRuntimes.test.ts` | The first test: nothing asked is `rust` |
| `.github/workflows/native-package.yml` | `inputs.runtime`'s default, and `rust` for `node` wherever it asks whether a run is the release's own (`order`, `package`'s minutes, its environment and its artifact's name, `installer`, `whole`, the rehearsal and the move): else no run would count as evidence for `release.yml`. The weekly run makes them too |
| `.github/workflows/release.yml` | Nothing by the switch: it asks for no runtime, so it takes the default, and gives the ids already. With the Rust a check's whole job took 39 min on Linux, which has 150 in a release, 105 on Windows (75 of them the runtime), which has 240, and 54 on a Mac, which has 300, after its runtimes' own jobs of 37 and 45 min side by side (`runtimeApart.ts`, runs 53110731425 and 53126578902). A release restores none of the app's crates, as a check does, so takes longer |
| `apps/native/scripts/package/smoke.ts` | Its `OWED` check went, as the Rust listens on the profile's private socket: `althar` on the command line is asked as the bundle was |

**What goes with it,** in a commit beside it: `native.yml`'s specs and the weekly memory budget run on the Rust, and on the TypeScript where asked (`inputs.runtime`, `node`). On a pull
request `runtime.yml` alone runs the specs, on Linux. Still to come: the merge queue doesn't wait for `runtime.yml`, which now guards what does. `apps/host`, `apps/cli` and the
workers keep the TypeScript, in packages of their own (`host-release.yml`), and so do Electron's releases: the TypeScript runtime can't be removed with this.

**Before a release** with it: two of the repository's ids, in [what the owner decides](handoff.md#the-owners-to-decide). What was owed is served (`owed.json`, `owedParts.json` and
`owedTools.json` are empty).

**Taking it back** is the same line again, or `ALTHAR_PACKAGE_RUNTIME=node` where the package is built, and a release. The profile goes back with nothing done to it, since both take the same migrations, as rehearsed below. A person can't
choose between the two in one release: `both` packages carry the Rust but run the TypeScript, and a setting to choose would be a few lines in `find_program`, and some 110 to
145 MB more in each app.

**Rehearsed** on 1 January 2027 with the programs as they are packaged, and all of it passes on Linux, macOS and Windows (the packages of run 53091203871;
`apps/runtime/compare/rehearsal.test.ts`; `native-package.yml` runs it after packages made with
`rust`, or alone with `-f 'inputs[rehearse]=<their run>'`). An agent of the person's stands on the PATH, scripted:

- A profile used on the TypeScript runtime, with a project, a coordinator's chat, a task at work in its worktree, one held whole while offline, an automation that is on and a
  second Codex account with its sign-in as a file, quit in the middle of the turn. The Rust has all of it, carries the turn on, starts the held task and runs the automation.
  Quit again in the middle of a turn, the TypeScript has all that the Rust made besides, and carries that on. Every project, task, thread, message, run, account and event of
  before is there after each, by its id, and the store passes SQLite's own checks.
- The app, opened with a turn under way, brings its update down; quit with the work going on, it installs it, and the version on the Rust carries the turn on: from the
  TypeScript, and from the Rust.
- One of each on a profile at once, either first: the second says another copy of Althar is using the profile, opens nothing, and the first goes on. It opens it once the
  first has gone.

What a 0.13.1 app as published made is opened by the package's own check (`moveOver.ts`), with its one newer migration, and gone back from. What else is held, and where: a
restart or a crash at each step of a run (`scenarios/recovering.ts`), what one runtime owed done by the other (`compare/switch.test.ts`), and the app's `restarts`,
`strandedShip`, `profileInUse` and `update` specs on the Rust, on Linux (`specs.json`).

### Splitting the work on a 4-core, 15 GB machine

- **Ownership by crate.** The shared crates (`althar-wire`, `-domain`, `-record`, `-kit`) each have one owner and are frozen at the end of R0 after an API review. Generated code is changed only by its generator's owner. All expected dependencies are pinned in R0 in `[workspace.dependencies]`, so later agents rarely touch the root `Cargo.lock`, which the worker, relay and access share.
- **Builds.**
  - A worktree, and so a target directory, per agent, with a **shared local `sccache`**, so tokio, tonic, ring and the bundled SQLite compile once.
  - `CARGO_BUILD_JOBS=2`, `debug = "line-tables-only"` in dev, mold or lld on Linux.
  - `cargo check` while writing; `cargo nextest -p <crate> -j 2` for the crate changed and those that depend on it, never the whole workspace (AGENTS.md).
- **How many at once.** At most **three runtime agents compiling Rust** while the window's port runs one or two of its own; GPUI builds are heavier. A fourth agent can do work on the TypeScript side: vector export, transcript recording, `store.schema.json`, `tools.json`. rustc peaks at about 1.5 GB per job, so two agents at two jobs each, plus runtimes under test, fit in 15 GB beside one GPUI build.
- **No collisions on migrations or the wire.** Rust adds neither. TypeScript owns both until R6.

### How long, against the window's port

- The window's port is about 216k lines of TypeScript and CSS, expected to become 300k+ lines of Rust.
- The runtime is about 228k lines of denser logic (runtime 168k, connectors 20k, adapters 18k, worker-protocol 10k, persistence 6k, transport 3k, skills, domain), plus about 250k lines of tests behind it.
- Assuming 4k lines ported a week by one agent, with its tests and conformance, plus harness and stabilization: **roughly 100 to 120 agent-weeks, about 1.2 to 1.5 times the window's.** The visual side is easier (no pixels); the semantic side is harder (concurrency, recovery, processes).
- At three agents that is about 35 calendar weeks: R0 3, R1 4, R2 5, R3 6, R4 10, R5 4, R6 3 to 4.
- Start R0 now, since it is small and settles the riskiest parts. Run R1 and R2 beside the window's waves 1 and 2, R3 and R4 once the kit's waves free agents, and switch after the window's wave 6, so the window's oracle (Electron with the TypeScript runtime) stays still while the window is checked.

---

## 6. The first five agent tasks

Tasks 1 to 4 run in parallel. Task 5 needs 1 and 2, and task 4's clock and registry.

**1. Migrations as SQL, and a store that opens both ways.** About 2k lines of Rust and 200 of TypeScript.
- **TypeScript:** `packages/persistence-sqlite/scripts/sql.ts` writes `sql/NNNN_name.sql` from `src/migrations` (with `--check` in `bun run check`); `.github/scripts/numbers.py` holds the `.sql` files.
- **Rust:** `apps/runtime/crates/record` (`althar-record`):
  - Opening: the `.owner` exclusive lock (`DatabaseInUse`), refusing hard links, the maintenance marker, `DatabaseSchemaTooNew`.
  - Backups through SQLite's backup API (`althar-<n>-<utc>.sqlite`, newest three kept).
  - Migrations with foreign keys off, then `foreign_key_check`, then on, recorded in `schema_migrations` as `@effect/sql` records them; WAL with `synchronous = NORMAL`.
  - The writer thread with synchronous transaction closures; two reader lanes (8 in flight, 32 queued, `data_version`).
- This task also pins the workspace's dependencies.
- **Done when:** a Rust-migrated schema dump equals `schema.sql`; a TypeScript-made `startupProfile` store at 0127 opens in Rust with nothing pending; a Rust-made store opens in TypeScript (`packages/persistence-sqlite/tests/database/rustMade.test.ts` runs the crate's example); a second open from either language fails with `DatabaseInUse`.

**2. The wire, shared and served.**
- Move `apps/native/crates/contract/src/{generated,wire,rpc.rs,macros.rs}` into `packages/contracts/rust` (`althar-wire`, a root workspace member). Native's `althar-contract` depends on it by path and re-exports it.
- `bun run snapshot` records each call's `area`. `apps/native/scripts/contract.ts` also writes payload validation from the schema's patterns, lengths and ranges, a trait per area, and server bounds on `Call`.
- First slice of `apps/runtime/crates/protocol`: the Effect RPC server over frames (Request, Chunk/Ack, Interrupt, Exit with an `ApiError` cause, Ping, Eof), the version refusal, rules middleware, lanes.
- **Done when:** `apps/native/crates/contract/tests/server.rs`, pointed at a Rust server instead of `scripts/contractServer.ts`, passes; the TypeScript client (`clientProtocol` over `streamPort`) passes against it; the call-authority table runs as vectors.

**3. The harness's two ends, held A/A.**
- Test control on fd 3 in the TypeScript runtime's host (`apps/desktop/src/runtime/parent/`): `settle`, `tick`, `advance`, `trim`, `jump`, `project`, `ids`.
- `packages/runtime-conformance` with `processRuntime`, `processServer`, `scriptServer` (the fake agent as a process with its script over a socket: `packages/provider-adapters/src/testing/fakeAgentMain.ts`, `script.ts`), `transcript`, `normalize` and `dbDiff`.
- **Done when:** `@althar/contracts/conformance` passes against the TypeScript runtime as a process, and two TypeScript runtimes on the same seed and script give empty diffs in 10 of 10 runs.

**4. Domain and kit.**
- `althar-domain`, generated from `packages/domain/src` by `packages/domain/scripts/rust.ts --check`: vocabularies, lifecycles, id format, time format, and the edge checks of `move` and `make`, refusing under tests and logging in a release.
- `althar-kit`:
  - Clock: system and stepped.
  - The background registry, with clippy `disallowed-methods` on `tokio::spawn`.
  - Spawner lanes: foreground, background and remote, with output capped (`over`).
  - Process groups and the staged stop: Unix `setsid`/`killpg`, Windows Job Objects.
  - The process reader (`/proc`, libproc, Toolhelp), writing start times in the TypeScript form.
  - Error codes generated from `packages/contracts/src/versions/errorCodes.ts` and `packages/runtime/src/kit/errors/errorCodes.ts`.
- **Done when:** vectors from `kit/time/slots.ts` (daylight saving) and the lifecycles pass, and the tests of `tests/kit/background/*` and `tests/kit/machine/stopping*` are ported and green.

**5. Reads of a real profile, served by Rust.**
- `apps/runtime`'s binary `althar-runtime`: the fd-3 channel (`channels.ts` framing; `open-window`, `close-window`; control messages `shutdown`, `first-screen`, `language`, `online`, and `seal`/`open` passed through), a skeleton composition root, read-only mode.
- `GetConnectionInfo`, `Status`, `ListProjects`, `GetHome`, the board's and a thread's reads (`GetThread`, `GetThreadItem`), and `Watch`/`WatchFrom`/`WatchLive`: the feed from `change_log`, positions, `SnapshotRequired`, an empty lane, kept cards from `board_card_views`.
- The shell gains `ALTHAR_RUNTIME_PROGRAM`.
- **Done when:** on `startupProfile`, `earlierTurns` and the 282-item seed every answer equals the TypeScript runtime's at the same position (task 3's harness); the read and subscribing conformance cases pass; memory and time to first answer are recorded on Linux and a Mac.

**Next, in order:**
6. Commands, receipts, FollowUps and `move`.
7. `althar-git` and worktrees.
8. The ACP client and the registry.
9. `althar-tools` on rmcp, with `tools.json`.
10. Sessions and turns.

---

## 7. Risks and open questions for the owner

1. **It reverses written decisions.**
   - shape.md, "Where Rust goes": the runtime stays TypeScript, and a thin Rust writer comes later only by measurement. Phase 0 also said nothing measured shows the language is the limit.
   - foundations.md, "Remote connections and native workers": keep the TypeScript workspace as the authority.
   - foundations.md, "Effect on the runtime side", and agents.md, "The Node the adapters run on".

   Agree the reasons (memory, multi-threading, one language with the worker, relay, native app and a cloud sync service), and amend those documents in the same change that accepts this plan. The latency gain depends on objects-first and parallel cards (§1.10), not on Rust alone.
2. **Node stays for the adapters** (about 120 MB unpacked). Options: accept it; compile the adapters with Bun, with our patches; or, later, our own adapters for Claude Code and Codex. Is the third worth the dependence on private protocols?
3. **Platforms.**
   - Windows: the shell's runtime host is Unix-only today; ConPTY, Job Objects and named pipes are needed, and the TypeScript runtime runs on Windows now. Do we ship Rust on Windows at R6, or keep TypeScript there longer?
   - Mac: libproc, Claude Code's sandbox probe, and one more signed binary (with fewer entitlements than Node's JIT).
   - Linux: the Flatpak's `flatpak-spawn` bridges (`onDevice`, `CODEX_PATH`) and CPU group delegation.
4. **Today's native dependencies:**
   - `node:sqlite` → rusqlite: pin SQLite at least at Node 24's version, with FTS5.
   - `node-pty` → our own on `rustix` and `windows-sys` (1.7); `sharp` → `image`; `worker_threads` → threads.
   - `@simplewebauthn` → `webauthn-rs` (MPL-2.0) or our own: the licence is a decision.
   - The keychain stays the shell's.
   - File watching: there is none to port.
5. **Data both ways.**
   - Byte-identical JSON: field order, JavaScript number formatting.
   - **Lone UTF-16 surrogates**, which JavaScript strings can hold and Rust strings can't. Reading must mend them; writing then changes bytes.
   - **Limits counted in UTF-16 units**: 4,000 characters of a command, the 1,000/3,000 cut, a save every 2,000 characters.
   - JavaScript regular expressions in Rust (10 lookbehinds: `fancy-regex` or rewrites held by vectors; the patterns people write are `fancy-regex`'s, held by vectors).
   - `localeCompare` and `Intl` (ICU4X, as the native store already uses), automations' time zones (jiff).
   - Is a switch back after a Rust-only release ever supported? The plan assumes back and forth only within one release that ships both.
6. **The CLI, host and worker during the switch.**
   - The CLI keeps its in-process TypeScript runtime until R5, gains `--runtime rust`, then links the Rust library.
   - `apps/host` stays TypeScript until R5. Its updater must carry both runtimes during the switch, so its release archive grows.
   - Workers don't change: they are already Rust, the proto is unchanged, and their Node stays for adapters.
   - The relay and the phone don't change; the wire check still guards them.
7. **The cloud.** Should `althar-record` and `althar-protocol` be the base of the cloud's sync service? If yes, design for several workspaces in one process and the durability gate now.
8. **The moving oracle.** Agree the R4 freeze of TypeScript runtime features, and the `owed.json` rule until then.
9. **Capacity.** One 4-core machine carrying both ports at once roughly doubles calendar time. Are more machines possible, or can the runtime's bulk wait for the window's kit waves?
10. **Effect's guarantees in Rust.** Cancellation safety at await points, panics (abort or catch per task), and allocator fragmentation in a long-lived process (mimalloc or jemalloc, measured in R1). Each needs a written rule in `apps/runtime/ARCHITECTURE.md` and a review owner.
11. **Replace past a hold.** `ReplacePullRequest` sends what the person saw though the task's work waits for Ship, where `Push` refuses. Both runtimes do as the TypeScript does. Should it wait for Ship too?
12. **When a merge waits for checks, decided 29 December 2026.**
    - A second press on the same head, once checks have had time to start, merges without those that never did: it is the person's word.
    - The first head of a pull request that requires no check, with none before it to go by, merges on what has run.
13. **The events of a Ship are compared** each object's in their order and the objects in any, as two writers of a runtime record theirs in no fixed order between them. What the record says of the looks at its pull requests is left out (`looksInOwnTime`).
14. **Owed with the workers (R5): what a run on a worker was to send.** A run on a worker, stuck before its publishing kept what it was to send, doesn't know that:
    its work isn't here yet to be kept (`keepSends`, `stepPublishing.ts`), so gone on without, nothing is held for Ship, and tried again, the branch goes as it is
    by then. The same in both runtimes; to be kept as the work is brought back (`crates/place/src/workers/back.rs`).
15. **A call that waits while the person is away is never set aside, in either runtime.** ADR-097 has its lead go on without the answer three minutes after the call
    reached one of the person's devices (`away`, `packages/runtime/src/workflow/tasks/situations.ts`). That it did is kept by `Permissions.reached`, which nothing but
    tests calls, so the look never finds one, and the lead waits for as long as the person is away. The app lacks what tells the runtime that a device was reached.

### Critical files for implementation

- /home/user/althar/packages/persistence-sqlite/src/migrations/index.ts
- /home/user/althar/apps/native/crates/contract/src/wire/mod.rs (with `generated/` and `/home/user/althar/apps/native/scripts/contract.ts`)
- /home/user/althar/packages/contracts/src/conformance/server.ts (with `/home/user/althar/packages/runtime/tests/support/protocolServer.ts`)
- /home/user/althar/apps/desktop/src/runtime/parent/pipeParent.ts (with `/home/user/althar/apps/native/crates/shell/src/runtime/launch.rs`)
- /home/user/althar/packages/provider-adapters/src/testing/script.ts (with `fakeAgentMain.ts` and `/home/user/althar/packages/provider-adapters/src/registry/registry.ts`)

Further, for scope: `/home/user/althar/packages/runtime/layers.js`, `/home/user/althar/packages/runtime/src/kit/background/background.ts`, `/home/user/althar/packages/runtime/src/store/records/followUps.ts`, `/home/user/althar/packages/runtime/tools.md`, `/home/user/althar/docs/plans/shape.md`, `/home/user/althar/docs/research/shape-phase-0.md`, `/home/user/althar/Cargo.toml`.