# Aligning with T3 Code and Orca

8 December 2026. Read from the source of
[T3 Code](https://github.com/pingdotgg/t3code) (commit `2a3ba0c7`) and
[Orca](https://github.com/stablyai/orca) (commit `6f7c38fe`), and from what
GitHub and git do themselves. The question for each piece of Althar's own
machinery: is it worse than what already works there? Where it is, Althar
follows them and drops its own. Where it isn't, it stays, and the line says
why.

One line per piece, worst first. **Align** means Althar does what they do
and its own version goes; **keep** means it stays custom, for the reason
given; **remove** means nothing replaces it.

| Piece | Althar | T3 Code | Orca | Verdict |
| --- | --- | --- | --- | --- |
| Where a worker's work lives | The Mac's copy was the task's; the worker's changes came back as a patch every 15 s, at each turn's end and before each lead tool, under a 60 s deadline | The remote server owns the worktree; git, commits and pushes run there with its own credentials (`GitManager.runStackedAction`) | The host owns the worktree; git and `gh` run there with the host's login | **Align, built here.** The worker's checkout is the task's copy, and the Mac takes its work as git commits, never a patch: before Ship, Merge, a move, a conflict round or an automatic push, the worker sends the commits the Mac hasn't as a git bundle over its own connection, and the Mac fetches from it. The task is the worker's, as the remote's is theirs: it keeps one folder for each task, which every run opens and only the Mac's word removes, and the branch a pull request follows goes up from there, with the sign-in the Mac lends (9 Dec). Where Althar differs from them, on purpose: it goes up only after Althar's own gates (Held for Ship, the person's word, a fork's source), so nothing the person hasn't let go up reaches the code host, not even a ref no pull request follows, which a public repository would show; and the Mac has the commits first, so where the worker can't push, the Mac pushes the same ones. The patch, its deadline, the checkpoints and "hasn't sent its last work back yet" are gone ([ADR-103](../decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md), 8 and 9 Dec) |
| A worker said gone | The pool said a worker disconnected the moment its last stream ended, so one run's stream timing out marked hermes-box disconnected | Liveness is the connection's: a ping after 20 s idle, one supervisor that retries; nothing per run | WebSocket ping every 10 s, dead after 25 s silent, an app heartbeat every 30 s; nothing per run | **Align, built here.** A worker is gone only once no stream of it has come back within a lease's time |
| Who owns a run | Each run is its own gRPC stream with an 8 s lease, a fence and heartbeats; a stream that ends ends or strands the run ("lease expired") | Turns run in the server; a dropped client never ends one; reconnect resubscribes from a cursor | Agents run in the host's daemon; reconnect reattaches and replays scrollback; "losing contact is not evidence that its work stopped" | **Align, built here.** A worker's streams share one connection, which one heartbeat on the stream that waits for work keeps; a run is the worker's, and a stream ending or a connection quiet for 15 s ends none, nor its commands, helpers and terminals: the workspace asks the next connection for each run it holds as away, the worker's answer the last word, and takes each up where it was; nothing on the worker ends a run for its home's absence. The per-run lease, its renewals and its fence are gone; a worker of the protocol before is served as it was, and shown behind. Diagnostics and project commands keep theirs ([ADR-103](../decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md), 9 Dec) |
| Updating a worker | The worker's own hourly systemd timer pulls a release feed, refuses one past its home's protocol, and waits on a lock any run holds, so it waited behind tasks that kept starting (0.3.4) | The desktop pins an SSH host to its own version and installs it into an immutable versioned folder on connect | Checked on every connect; the bundle ships inside the app; versioned folders; deferred while terminals run, with Update anyway | **Align, built** ("The workspace updates a worker as it connects"): the workspace brings a worker to its own release when it connects, in a versioned folder, never behind a lock work keeps taking; while work runs it waits, with Update anyway; no hourly timer, no feed, no version skew |
| How a worker gets the code | The Mac streams the workspace's bytes to the worker over the run's stream | `git worktree add` on the server, from a fetched `origin` | `git worktree add` on the host after `git fetch origin` | **Align, built here.** A worker of its next release fetches from the code host and makes the task's worktree there, with the sign-in the workspace lends it for each fetch (its connection's or its own git's), so it needs none set up; the workspace sends only what the host hasn't (what isn't published, or nothing), and the worker's check (`git ls-remote`) says where it can't fetch, with the commands that sign its git in |
| "Merged" for a task with no pull request | Its head in the Mac's own `main`, which is behind whenever the person hasn't pulled: "Merge althar-mobile into main on this Mac" was offered for work that changed nothing, and its task never settled | The remote's default branch, fetched (`merge-base --is-ancestor`, or the PR merged at that head) | The host's PR state, or the head in the fetched default | **Align, built here.** Merged in `main` here or as its remote has it, as last fetched |
| Merge when green on GitHub without a queue | Althar's line judged green itself from the checks reported so far, then merged plainly; GitHub's auto-merge was refused on purpose | `enablePullRequestAutoMerge` at `expectedHeadOid`, or a direct merge where GitHub would merge now (`gh pr merge --auto`'s rule) | The same mutation through `gh api graphql`, `--match-head-commit` for a direct merge | **Align, built here.** Where the repository allows auto-merge, the line's merge is GitHub's, by that rule: GitHub's own rules, required checks that haven't reported included, have the last word, and it merges while the Mac sleeps. The person's own press merges plainly at the head they saw, as GitHub's auto-merge stays on through a later push |
| A merge queue | Into the host's queue where the branch has one | Always through it | `enqueuePullRequest` or `gh pr merge --auto` | **Keep:** already the host's |
| Althar's one-slot line where there's no queue | One merge at a time per branch, each brought up to date (GitHub's update-branch) and green there first | None: auto-merge merges each as soon as it's green | None | **Keep:** two pull requests green against the same `main` can turn it red together, which only a queue or this prevents; its merge is now the host's auto-merge, so the line only orders |
| Green where the host requires nothing | Every check reported at the head, with a 5-minute wait for checks to appear after a push | Required checks if any, else every check, nothing pending | Every check, at least one, nothing pending | **Keep, the same rule.** althar-mobile #24's native build runs only on a label, so no rule could have waited for it: GitHub's answer is a ruleset that requires it, which this organisation's Team plan allows (althar-mobile and althar-cloud have none today) |
| Errands: a later step kept on the person's word | Steps and waits in the store, reads of each step's outcome, receipts | A PR watch that wakes the agent ("a wake is not a merge decision"), scheduled tasks, durable workflows for "merge once green, then tag" | One-shot automations on `ci_passed`, `pr_conflicted`, a deadline | **Keep:** the same thing as their watches and workflows; going stale on 0.10 and 0.11 was waiting on an event without reading the outcome, which [#1396](https://github.com/AltharIDE/althar/pull/1396) changed. Merging moved to the host above |
| Tagging a release | An agent pushes the tag on the person's word once the version bump has merged and post-merge passed: an errand step, forgotten once (host 0.3.4) | Not in its scope | Not in its scope | **Align, its own task** ("A merged version bump tags itself"): CI tags the version once post-merge passes on it, as release-please and changesets do; no errand step |
| Updating the workspace | Signed releases, staged, a database snapshot, a trial start, rollback | The same shape: a launcher that starts the new server as a trial, commits once it reports ready, restores the snapshot otherwise | Updates the remote daemon with a fence and a journal; a server install isn't updated | **Keep:** it is what T3 Code does |
| A new task's base | `origin`'s branch, fetched first, falling back to the local one | The same (`startFromOrigin`) | The same, with a warning when the fetch fails | **Keep:** already theirs |
| Pull request state | Polled from the host's API | 60 s cache | 60 s for the open one, 15 min with none | **Keep:** the same |
| Reaching a computer from anywhere | Althar's own relay, end to end encrypted | T3 Connect over a cloudflared tunnel | Orca Relay, for the phone | **Keep:** Orca's shape; a worker behind NAT dials its home, which SSH alone can't do |
| A worker dials its home | The worker connects in (mutual TLS, or the relay) | The laptop dials the box over an SSH tunnel | The laptop dials over SSH port forwarding | **Keep:** a worker without an address the Mac can reach still works; its liveness now follows theirs (above) |
| Talking to agents | ACP for every agent | Provider adapters, ACP for several, Codex's app-server | The agent's CLI in a terminal by default | **Keep:** ACP is the shared protocol T3 Code uses too |
| Plan usage | Anthropic's OAuth usage endpoint with Claude Code's sign-in | Not in its scope | The same endpoint | **Keep:** already Orca's (note of 21 Oct) |

## What stays custom, and why

- **The one-slot line** where a branch has no queue: neither T3 Code nor Orca
  orders merges, and without a queue two green pull requests can break
  `main` together. It now orders only: GitHub merges.
- **When a worker's work goes up**: only at Althar's gates. The worker
  pushes the task's branch from its folder, as T3 Code's and Orca's do, but
  only when Ship, the person's word or a fork's source lets it, since Althar
  holds work for the person's word and for review before it goes up (Held
  for Ship), and a ref on the host, even one no pull request follows, is
  readable on a public repository. Before it does, the worker's commits come
  to the Mac as a bundle over the worker's own connection, git's own
  transport, so the Mac reviews and merges from them, and pushes them itself
  where the worker can't.
- **A worker dials its home**, rather than the Mac dialling the worker: a
  box behind NAT, or a Mac that isn't reachable, still works, through the
  relay where needed.
- **Errands** keep the person's word for a later step, as T3 Code's watches
  and workflows and Orca's one-shot automations do.
- **The workspace's updater** is T3 Code's design already.

## Split into tasks of their own

Each changes the Rust worker and both ends of the versioned worker protocol,
or the release workflows, so each is a pull request of its own to review,
after this one, in this order (the first and third change the same files):

1. Runs belong to their worker: one heartbeat, no run leases. Built (9 Dec).
2. The workspace updates a worker as it connects.
3. A worker gets a task's code from its code host. It also has the
   worker's check of a project prove it can fetch and push there.
4. A merged version bump tags itself: proposed, not started yet.

Outside the code: requiring checks on althar-mobile and althar-cloud with a
ruleset, and allowing auto-merge there, is what would have held #24 for its
native build. That is a setting on GitHub, the person's to turn on.
