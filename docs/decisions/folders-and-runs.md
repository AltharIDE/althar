# Folders and runs

Where a task's work happens on disk, the branch it works toward, how its
folder is set up and cleaned away, and how Althar runs the project and
stops what was left running. How the pieces are built is in
[01](../architecture/01-concepts-and-project-model.md) and
[03](../architecture/03-agent-runtime-and-auth.md#setting-up-a-worktree).

**Replaces:** ADR-006,
ADR-022,
ADR-023,
ADR-044,
ADR-056,
ADR-066,
ADR-068,
ADR-080,
ADR-090,
ADR-091,
ADR-093,
ADR-096

## Where a task works

Each task works in one of two places, the same for all its repositories:
**Worktree**, a folder of its own, or **Local**, the person's own clone on
this computer. Worktree is the default. A project's General settings say
where new tasks start ("New tasks start in"), and the coordinator can choose
the other per task (`works_in` and `works_in_why` on `draft_task`,
`propose_plan` and `start_task`). The plan card shows the choice and why, and
the person can change it until the first step starts. Where the choice is
made, it says what Local gives up: one task at a time, beside the person's
own edits.

### Worktree

A task gets one git worktree per repository, shared by its lead, its steps
and any agent that takes over. Worktrees sit in a visible folder with
readable names and no spaces, `~/Althar/<project>/<task>/<repository>`
(`ALTHAR_WORKTREES` moves the root). "Open in editor" opens the task's
folder, so a task across several repositories opens as one folder.
Althar's own data stays in its profile folder.

The person can choose another root in Settings › Work on this computer
(DEV-145), on every platform. Althar makes a folder named Althar in the one
they pick, so a folder of their own is never taken as Althar's, and refuses
one in a git repository, in its profile, in a toolchain's folder or holding
what isn't Althar's. `ALTHAR_WORKTREES` still wins where it is set, and the
Flatpak keeps its root beside its profile (ADR-027). The choice is kept in
the profile's `desktop.json`, which the command line reads too. A new root
applies to new tasks at once, with no restart. Worktrees already made stay
where they are (the store holds their paths), and a task's later worktrees
sit beside its first. The runtime checks the chosen root itself each time it
makes a task's folder, whether or not Settings is open, and uses it only
where it holds Althar's marker file, so a drive that isn't connected, or the
empty mount point it leaves, is never used or created: new tasks go to the
default meanwhile, and back once it returns.

Why a folder of Althar's own: the person's checkout stays untouched, and
parallel tasks never collide. Inside the repository, editors, watchers and
test runners would see every worktree; in a hidden app folder they are hard
to find, and the macOS profile path has a space that some build tools
mishandle.

### Local

Some projects cost more in a worktree than they gain: an iOS app's caches
start cold in every new path, and local services are set up around the
person's checkout. So a task may work Local, in each repository's own clone
(`folders.kind = 'checkout'`).

- **One task holds a checkout at a time,** from when its work starts until it
  is settled and the checkout has gone back. A second task started Local
  waits, its first step held (`hold_reason = 'checkout'`), Up next, and
  starts as soon as the checkout frees. A draft holds nothing. A checkout is
  the folder itself, so the same folder in two projects is one checkout. The
  coordinator is told who works Local now and is asked to plan in a worktree
  meanwhile, saying why, unless the task can wait.
- **Althar never switches a checkout with uncommitted changes, and never
  stashes, resets or cleans it.** Uncommitted changes are files git tracks:
  changed, staged or deleted, or a merge, rebase, cherry-pick, revert or
  `git am` under way. Clean and on its default branch, Althar makes the
  task's branch, checks it out and remembers where it was (`returns_to`). With
  uncommitted changes it asks the person (wait until they're committed, or
  start in a worktree); its card lists them by name, and in the middle of a
  merge or a rebase it asks to wait for that to finish instead, and waiting
  says so ("Waits until app's rebase is finished"). On a branch of the
  person's own it asks: the task's branch from where tasks start, start
  from the person's branch, or a worktree. An answer holds only while the
  checkout stays as it was when asked.
- **Untracked files never hold a task** (DEV-322). A design export or a
  build's output that git doesn't track isn't the person's uncommitted
  work, and a switch leaves it as it is, so a checkout with only untracked
  files is clean: the task takes it without asking. Where the card asks
  about tracked changes, it counts the untracked files under them, by the
  top-level folders most are in ("412 untracked files, mostly in dist/ and
  build/, stay as they are"), and never asks for them to be committed. Git
  itself still refuses a switch that would overwrite an untracked file, or a
  folder of them, and Althar says so plainly, with the files and what to do,
  and waits rather than fail: the task's start takes no checkout until git
  would switch every one, and waits Up next ("Waits until app's untracked
  README.md is moved or removed"), its × holding it as any wait's does; a
  move to Local waits, its worktree kept; the checkout's way back waits,
  said once in the thread. Each starts or moves by itself once git would.
- **What a Local task made there is its own.** The untracked files of a
  checkout are noted as the task takes it, so those that appear while it
  works, and aren't committed, are the task's: a move to a worktree commits
  them on its branch, which takes them along, and tells the lead; the
  checkout's way back names them, left in the person's checkout; and
  publishing, attaching or moving the task toward another branch counts
  them with the tracked changes, never the person's own untracked files.
- **The checkout goes back when the task is settled,** once nothing of the
  task still runs: switched back to the branch it was on, if it is clean and
  still on the task's branch. With uncommitted changes it stays, says so,
  and goes back once they are committed. A checkout the person switched
  themselves stays where they put it. A settled task opened again carries on
  in a worktree, on its branch. Removing a project gives its checkouts back
  the same way.
- **A Local task waiting to start isn't thrown away with its card.** An
  aside the coordinator started Local whose pill's × is pressed before it
  began, its card asking about the checkout or its step waiting for it, is
  held rather than cleared: what it asked is withdrawn, and it goes to the
  board, Up next, where it starts when the person starts it, or is
  abandoned there. The coordinator's `read_task` says what a Local task
  waits for before it starts (the person's answer about their checkout, or
  the checkout itself), so it doesn't start another task for the same work
  meanwhile.
- **The person may edit while a task works there.** The lead is told the
  folder is the person's: commit only its own files, by name, and never
  switch branch, stash, reset, restore or clean. Git that would throw away
  uncommitted work there asks even with everything allowed
  ([what agents may do](what-agents-may-do.md)). The card reads
  "Change · Local".
- **A quick task in the checkout gets its branch from the start,** so the
  person's branch never takes its commits.
- **Althar's housekeeping leaves a checkout alone:** folder cleanup never
  removes it, nothing is brought back into it, and the recorded setup doesn't
  run there, since the person's environment is already set up. Run runs in it.

### Moving a running task

The Handoff: a running task moves between a worktree and Local, between its
lead's turns, with its branch and its conversation, from its folder's row
in the header or the lead's `change_part`. One change of a task is Local at
a time.

- **To Local:** what the worktree hadn't committed is committed on the
  task's branch first. Then, once the person's checkout is free (no other
  task holds it) and clean, the worktree lets go of the branch (detached at
  its head), the checkout switches to it, remembering where it was
  (`returns_to`), and only then does the worktree folder go; the branch
  stays. Where git won't switch, the worktree takes its branch back and the
  move waits, naming the files. On a branch of the person's own, it asks
  first ("switch it, or stay in the worktree"), and their answer holds while
  the checkout is as they saw it.
- **To a worktree:** clean and still on the task's branch, the checkout goes
  back where it was, the files the task made there committed on its branch
  first; already on another branch, the branch is free. Then a worktree
  takes the branch, set up as any is. With changes not committed,
  which are the person's, the move waits and the task carries on in Local.
- **What holds a move** is kept on the folder (`moving_to`), said once in
  the thread and on the folder's row ("Moves to a worktree once Board.tsx is
  committed"), and tried again every few seconds, the lead's turn ending
  first; the person can call it off.
- **The conversation carries on:** the lead's next turn starts a fresh
  session in the new folder, handed the work so far, since an agent's
  session can't follow its folder.

Every Local rule above stays: Althar never switches a checkout with
uncommitted changes, never off a branch of the person's own without asking,
and never stashes, resets or cleans it.

[ADR-103](proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md)
proposes pinning Local to a named computer's checkout and adding remote
worktrees.

## The branch a task works toward

Each task works toward a branch in each of its repositories
(`folders.toward`): it starts from it, its pull request goes into it, and
it is kept current with it. Null means the default branch.

- **The project's "Work toward"** is the default for new tasks, one branch
  per repository (`repository_bindings.work_toward`), chosen from the branches
  of the remote tasks start from (a fork's upstream, where its work goes
  there). It is picked beside Run at the top of the project: the branch
  picked there is Work toward, and Run's own copy runs it. It is in General
  settings too. The coordinator's brief names it, and its copies follow it.
- **A single task can point elsewhere** (`toward` on `draft_task`,
  `propose_plan` and `start_task`), until its first step starts. The plan
  card's last row says it ("Open a draft PR into release/0.8.0"), and the
  board's card shows "→ release/0.8.0" only where it isn't the default.
- **Everything follows the target:** the start, the pull request's base,
  bringing the branch up to date, `update_branch` and the merge line, the
  conflict check, the checks the lead compares against ("broken on
  release/0.8.0"), the done check of a task with no pull request, and the
  diff, Changes and Outputs' base.
- **A task's target is protected as the default branch is:** a push straight
  onto it is refused, saying it is the branch the work goes into.
- **A branch the remote lacks can be made from any branch list** by typing
  its name (`CreateBranch`): made on the remote tasks start from, from its
  default branch, pushed by Althar and never forced; one that exists already
  is left as it is. Made from a plan card, the plan is held first, so its
  countdown can't start it toward the old branch.
- **Local follows the same rules:** a Local task makes its branch from its
  target in the person's checkout, never over uncommitted changes.

**A task changes its target at any time, at any stage,** from its folder's
row or `work_toward`, to any branch its repository's host has, whether this
computer has fetched it or not: the branch is fetched by name into its
remote-tracking ref, whatever the clone's own fetch takes, and one named
whole (`refs/heads/origin/topic`) is that branch, never `topic`. The call
reads nothing of the remote and answers at once: the ask is kept on the
folder with an id of its own (`workspaces.toward_asked`,
`toward_asked_id`), a later ask taking its place, a plan's choice of target
too, even one the task already works toward, and moved behind the call. The
branch is fetched straight away, so a branch the host hasn't got is said at
once, and the task moves once its lead's turn ends, never under a turn: a turn
being handed to the lead counts as one, and the lead's next turn is held from
starting until the move is done, as a move to a worker holds it. The lead's
call made in its turn answers at once, the move following once the turn ends;
made with no turn running, it waits on the move fifteen seconds at most. The
thread says the rest. The move holds its checkouts as giving one
back does, from reading the folder to its last git write. A restart takes a
waiting ask up again, and a
pull request still to open into the new branch (`toward_opening`, marked
with the move). The task's thread says how it went, or why it stayed, in
plain words. Only a folder as the task left it moves: on its branch, or
detached where it started, never a checkout given back, and never over a
file git ignores there that the new branch tracks. What its branch hasn't
committed goes in a work-in-progress commit first, where its lead didn't
ask, said in the same line.

- **Not started yet,** drafted or planned, its worktree is made from the new
  target.
- **A copy with no branch yet,** a quick task's or a prototype's, moves to
  the new target, detached there, what git ignores staying as it is.

- **Nothing pushed yet,** its branch is rebased onto the new target. A
  conflict stops the rebase, names the files and hands it to the lead.
- **Pushed,** the open pull request can't change its history: its own
  commits are cherry-picked onto a fresh branch from the new target, named
  with `-2`, whose pull request opens into it. The old one is left open,
  followed no more, for the person to close; its branch isn't touched. A
  conflict leaves everything as it was, and says which files.
- **Held for Ship,** the fresh branch stays on this computer, held as the
  old one was, and only Ship pushes it and opens its pull request.
- **The review's mark moves with the commits:** each commit a move rewrites
  is kept beside its copy, so the next review reads only what came since the
  last.

Putting a merged fix on another branch is a task toward that branch. Release branches the coordinator makes are in
[code hosts](code-hosts.md).

## Setting up a task's folder

A fresh worktree has nothing installed. Nobody writes setup config: the
first lead in a repository works it out, and Althar replays it.

- **The first lead records the setup.** Where a repository has no setup
  recorded, the lead's brief asks it to get the folder ready first (its
  dependencies, what its tools download, the ignored files it needs from the
  person's checkout, such as `.env`) and to record what worked with
  `record_setup`: the files to copy and the commands to run. Althar copies
  the files in at once and keeps the setup on the repository
  (`recorded_setup`). Every later lead is asked the same until one records
  it.
- **Althar replays it in every later task's folder,** itself, outside any
  sandbox, as the folder is made and before the lead's first turn. It copies
  the files from the person's checkout, never over what the worktree has,
  then runs the commands one after another until one fails. It runs in the
  person's login shell, as Althar's own process, for ten minutes at most,
  once per worktree. The card says "Installing dependencies" while it runs,
  and the thread keeps what it printed, folded.
- **Where none is recorded yet,** Althar runs the lockfile's install
  (`bun install --frozen-lockfile`, `pnpm` and `yarn` alike, `npm ci`), which
  never changes the lockfile. A setup line kept earlier with
  `set_run_command` is still read, after a recorded one.
- **What it takes from the person's checkout is a clone where the disk can
  make one** (APFS on a Mac, Btrfs or XFS on Linux): it takes no room until
  one side changes it, and a big folder copies in moments. Where the disk
  can't, a file is copied byte by byte, as before. Before an install (the
  lockfile's, or a recorded setup's commands), where the task's lockfile is
  the checkout's byte for byte, the packages the checkout has installed are
  cloned into the task's folder first: the `node_modules` beside the
  lockfile, and beside each workspace its package.json names. The install
  runs over them all the same, finds what it would install there already,
  and checks it, so it finishes at once. Only where the disk clones, since a
  copy of the packages for every task would fill it; where the lockfiles
  differ, or the task's folder is the checkout (Local), it installs as
  before. Not before `npm ci`, which removes `node_modules` first, nor a line
  kept with `set_run_command`, which skips its install where `node_modules`
  is there, so nothing would check the clone; never a Python environment
  (`.venv`), whose scripts name the folder it was made in. Node can't ask
  Windows for a clone, so there files are copied as Windows copies them and
  no packages are cloned; a worker has no checkout of the person's, so its
  setup runs as before. The thread's line says what was cloned and what was
  copied as soon as it is ("Installing dependencies in kestrel… · cloned
  node_modules and .env from your checkout"), so a slow start says why.
- **A setup that fails never holds the task up.** The lead starts, told what
  failed and the end of what it printed, and is asked to get the folder ready
  and record the setup that works, which replaces the old one, unless the
  person edited it: then `record_setup` has Althar ask the person (a question
  in the lead's thread, showing both setups), waits for their answer, and
  replaces it only if they say so; it also tells them in the thread that it did.
  `install_dependencies` runs the setup again on the lead's request, never a
  command it names. A Local task's lead runs it in the person's checkout,
  which Althar never sets up by itself and keeps no record of; there is no
  setup to record from it.
- **Secret files are copied** like any other file the setup names, because
  the person asked for it. The lead can read the checkout already.
- **A teardown is recorded beside it** where the setup starts something
  outside the folder that would outlive it, such as a Compose stack and its
  volumes: `record_setup`'s `teardown`, the commands that undo it
  (`docker compose down --volumes`). Althar offers none of its own, whatever
  the folder holds; a teardown is only what a lead or the person recorded.
  It runs in each task's folder just before the folder goes: its finished
  folder removed, a change of it joined or dropped, or the task moved to the
  person's checkout. It runs as the setup does (the repository's folder,
  the person's login shell, outside any sandbox, as Althar's own process),
  with the teardown recorded then, for two minutes at most, and never holds
  the folder up: one that fails, runs out of time or can't start is logged
  and said in the task's thread ("kestrel-api's teardown failed with exit
  code 1, so what its setup started may still be running."), what it printed
  folded under it, and the folder goes all the same. One that went through
  says nothing. Never in a folder nothing set up (an aside's), another
  tool's, or the person's checkout. On a worker that keeps each task's
  folder, the worker runs it, as it lets the folder go: each start there
  carries the teardown recorded then (the one a lead recorded on a worker,
  else the repository's), which the worker keeps beside the folder, out of
  reach of the agents at work in it, and runs as this computer does, for two
  minutes at most, before the folder goes. One that didn't go through is said
  in the task's thread the same way, naming the worker ("kestrel-api's
  teardown on Hermes failed with exit code 1, so what its setup started there
  may still be running."). An older worker, and a run's own folder there,
  close without one. A teardown
  that reaches past this computer (`terraform destroy`, `kubectl delete`, a
  publish) is refused as it is recorded: those always ask
  ([what agents may do](what-agents-may-do.md)).
- **Each task's folder names its own Compose stack.** Everything Althar
  starts for a task's worktree (its setup and teardown, its runs, its
  agents, a terminal there) has `COMPOSE_PROJECT_NAME` set to the project's
  and the task's folder names (`kestrel-api-retry-checkout`), so two tasks of
  one repository, and the person's own checkout, which Compose names after
  its folder, never take each other's containers. A Local task, and a run's
  own folder on a worker, are left as they are. A task's folder a worker
  keeps names its stack after the folder's ID there (`ws_…`), unique on the
  worker, for its setup, agent, commands, terminals and teardown alike.
- **The person can see and change it** in the project's settings, under
  Running, "Setup and teardown": a tab per repository, its commands, the
  files copied and its teardown ("Teardown, as each task's folder goes",
  "Nothing to undo." where there is none), as numbered lines typed in place.
  A window that doesn't show the teardown leaves it as it is. A change there replaces what the lead
  recorded and is the person's: it is kept with no task id, and a lead's
  `record_setup` asks the person before replacing it, and never takes the
  lead's word that they agreed. Clearing it (after a confirm) keeps nothing, so the next lead records it again. Nothing has
  to be written there.
- **A lead's sandbox writes to its tools' caches,** so Electron's build,
  Playwright's browsers and Bun's packages download inside it. One list
  (`toolPlaces.ts`) holds each tool's caches on a Mac and on Linux, never
  where keys and sign-ins are kept.

No host list limits where a lead's commands reach: Claude Code's and
Codex's sandboxes reach every host. Not built yet: Codex's leads don't get
the tools' caches as places to write.

A setup runs repository code unasked, outside any sandbox, as a run of the
project does. That is the trade for a folder that gets ready with nobody
over it.

## Finished tasks' folders

A worktree of a JavaScript project can take 2 GB or more, so finished
tasks' folders go as their tasks finish, and come back when the task needs
them.

- **A task is finished once it is in Settled:** merged, done or abandoned. A
  merged task with commits after its pull request isn't.
- **When is the person's choice** (`folder_wait`), in Settings › Work on this
  computer, "Remove finished tasks' folders". **Smart** is the default: each
  folder goes as its task finishes, unless something still needs it (below).
  Or one wait for all (a day, a week, a month), sooner, oldest first, while
  less than 10% of the disk is free, until 15% is; or only on Clean up. A
  wait runs from the latest of: when it settled, when its screen was last
  opened, and when its folder was last opened from Althar. A sweep runs two
  minutes after Althar starts and every five minutes after, so a folder goes
  within minutes of its task's agents stopping.
- **What goes:** the folder, its review copy (`.review/<task>`), and the
  task's folder once nothing is left in it but what agents' tools keep there
  as they start in it (`.claude`, `.codex`, `.playwright-mcp` and the like)
  and the empty folders and files an agent's sandbox puts at the names it
  guards (`.git`, `.aws`, `.agents`), taken an empty file and an empty
  folder at a time, so what was written into one meanwhile stays. An empty
  file or folder at any other name is someone's. A task's folder is its own
  only where every folder in it, under it or around it is its own worktree,
  gone or one cleanup asks as it goes (its repository found here): one
  with another task's, another tool's, one not ready or one whose
  repository isn't here is never counted or erased.
  The branch stays, and the folder's last commit is kept under
  `refs/althar/kept/<folder>`. The thread says so in a line ("Folder
  removed as the task finished · 2.3 GB"); a folder someone deleted by hand
  is only marked gone, with no line. A task's folder left behind before, its
  worktrees gone, is listed and goes as a finished task's folder does, on
  the same wait, checks and lock; so do the records of folders deleted by
  hand. Placeholders and tools' state go only so, as their folder goes,
  with its task's agents, runs and terminals stopped.
- **A folder another tool made never goes** ([bringing in other tools'
  work](#bringing-in-other-tools-work)): it is that tool's to remove.
- **A removed project's tasks' folders** are held back from the sweep
  while it is gone, as it comes back as it was, but Settings lists them,
  and Clean up and Remove take them: a removed project may never come
  back, as where another project has its folder now. Those of its tasks it
  left at work are listed with them, as abandoned, held for their
  uncommitted changes as any are; each comes back from its branch if its
  project and task do.
- **What holds a folder back:** uncommitted changes that never left it (a
  picture its lead handed as evidence, or showed, did: Althar keeps its own
  copy), files its agents wrote in the task's folder beside its worktrees
  (a report, an export, a build of their own) counted among them, and a
  review's read-only copy asked the same as a worktree; something
  running from it or setting it up; being opened from
  Althar today; or git not being able to say what's in it. Its commits never
  do: they stay on its branch, and the last under its kept ref. An
  artifact's own chat keeps its folder while the artifact is there, as its
  canvas's files are drawn there. This is asked again just before it goes,
  under the same lock that bringing it back, opening it and running take.
- **Room first.** Before a task's folder is made or put back, the disk it
  goes on is asked for room: the commit's files and 1 GB beside them for its
  setup, builds and agent. Without it, the task isn't made, and the person
  reads what is free and about what it needs (`NoRoom`), never git's "No
  space left on device" from halfway through a checkout. A worker asks the
  same before it takes in a run's files from its home, and before it checks
  them out, and says so in its own words; a run's checkout there goes once
  the run's end is recorded.
- **Coming back.** A task whose folder went still shows its diff, commits and
  committed documents from the kept commit, and its screenshots from the
  artifact store. Its folder comes back at the same path before anything
  needs it: an agent starting, opening in an editor, a run, a file the
  person sends its lead, or reopening. It is set up again, which costs about
  a minute, and its header says "Bringing its folder back" until it is
  ready, and nothing removes it meanwhile. A file sent to its lead keeps
  it as opened, as opening it does; a file that can't be sent brings
  nothing back. Something else at that path is never taken or removed. A
  worktree the person deleted by hand comes back the same way, header and
  hold too; its branch gone as well, it can't. Moving a task between a
  worktree and its checkout holds the same lock, so a worktree removed for
  the move is never taken for one deleted by hand. A Local task's checkout
  never comes back, and its lead that can't start says the folder is gone,
  not that the agent isn't installed.
- **The Settings row** shows the disk as one bar, with what's held back and
  what could go now. Its list says why each folder is held, and offers
  Remove. Clean up takes what nothing holds, and says what it freed.
- **It is housekeeping:** nothing in Needs you, no notifications.

Off by default was turned down because nobody would turn it on. Waiting
days by how a task ended was the first default, as a merged task is often
run or followed up in the next days; it filled a disk of 460 GB (2 December
2026), mostly with folders held back for their commits or screenshots, and
gave way to removal as each task finishes, since a folder comes back by
itself in about a minute when it is needed.

## A worktree whose link broke

A worktree and its repository name each other: the worktree's `.git` file
names its git directory under the repository's `.git/worktrees/`, and that
directory's `gitdir` file names the worktree back. Moving either side, as a
profile moved from the Flatpak to a native build does, breaks the link, and
every git command in the folder fails with `fatal: gitfile does not point to
a valid repository` while `git worktree list` still shows it healthy.

- **Althar repairs it by itself**, for a task's worktree or its review copy
  (`.review/<task>/<repository>`) whose `.git` file names no git directory,
  one that isn't there, or whose record names another place. It runs `git
  worktree repair <folder>` from the main checkout of the repository the
  worktree was made from.
- **When:** as Althar starts, for every worktree it keeps that isn't
  cleaned, and the first time git's own `fatal:`/`error:` line in a worktree
  says its link broke. That command runs once more, only after a repair that
  finished while it ran. A repository's broken worktrees are repaired and
  recorded together, as git repairs them together.
- **Judged by the link, not git's exit code:** git can exit 1 having
  repaired it; what counts is whether the link reads right afterwards.
- **Never another worktree's record.** Records are named by folder name
  (`<name>`, `<name>1`, …), and a prune frees a moved folder's name for the
  next worktree, so a moved folder's `.git` can name another task's record.
  Before running git, Althar finds the record the repair would join the
  folder to, and repairs only where it names this folder or one that isn't
  there, and isn't on a branch other than the task's (for a review copy, on
  no branch). Otherwise it changes nothing and says why.
- **What it records:** a `folder.repaired` or `folder.repair_failed`
  fact, one line in the task's thread ("Folder link repaired", "…, and its
  review copy's"), and an INFO line in the log.
- **What it never does:** move, remove, reset or prune anything. Where git
  can't repair a folder, or the repair would take another's record, the
  folder stays as it is and the thread says so with a way out: the task's
  commits are on its branch and the folder can be moved aside and added back;
  a review copy can be removed, as the next review makes it again; an old
  profile's copy can be removed. Git's line comes after, redacted, and goes
  to the log. A failure is recorded, said and logged once, not at each
  start. A worktree whose folder is missing is left to "its folder isn't on
  this computer".

Asking first was turned down: the repair only rewrites two pointer files to
what they must be, and the task can't work until it's done. `git worktree
prune` and adding again was turned down, as prune drops what the worktree
held but hadn't committed.

## Running the project

Althar runs the project itself, with no agent: running it needs no model,
and a lead's sandbox would get in the way.

### What a project runs

A project keeps a list of things to run, in the person's order, the first as
its default. Each runs in one of its repositories and has a name and a
command. One with no command of its own is the repository's own way to run,
worked out from the repository until one is kept: its package.json's dev
script, else start or serve, with the package manager its lockfile names;
else a Procfile's web process; else a Makefile's dev, run or serve target.

Agents keep it current, since they make the changes that move it:
`set_run_command` keeps a repository's own way, `keep_run` adds or drops one
by name, and `run_project` runs one by name, or the default without one. The
list shows who said how: worked out, the person, the coordinator, or an
agent. It is kept in the store (`runnables`).

**What a task kept goes with its worktree.** One a task's lead keeps is that
task's: what it runs, such as a prototype's lab, mostly lives only on the
task's branch. Once every worktree of the task is cleaned up, it is dropped,
with a `project.runnable_dropped` line in the project's record naming the
task. Three kinds stay. One the person kept, or changed after, is theirs,
whoever changes it later. One whose command names files that are all on its
repository's default branch (its config merged, say) still runs as kept
there, and belongs to the project from then on; so does one whose files can't
be told for sure, read as the shell reads it (what the shell works out, such
as `"$CONFIG"`, or a `cd` out of the repository). A command that names no file,
only a port or a script's name, is taken as the task's own and goes: the
person keeps it back by hand. Where its repository, its branch or a folder
it runs in can't be read on this device now, or git fails reading it, it
waits for the next look, as Althar starts: only a file the branch, read, lacks
drops it. Only a run still as
it was read goes, so one the person changes meanwhile stays, and two sweeps
at once drop it, and say so, once. Runs kept before a run remembered its task
are linked to it only on evidence of that run: each `project.runnable_kept`
line that set its name, command and repository, paired with the leads'
`keep_run` calls it answered, all of one task; else the run its task started,
by its id, as it was kept. A command kept in two repositories isn't taken for
the other's. Those of tasks already cleaned up go as Althar starts.

Before a run, a copy with nothing installed is set up first.

### Run and where it runs

- **A press on Run opens its list.** Nothing runs until a line is picked.
  The button always says **Run**, then, behind a thin rule, how many failed
  (red), else how many run, else a spinner while one starts or fetches.
- **Each line keeps its state in place:** Run at rest; starting or fetching;
  running, with where it answers, how long it has run, and Stop; "Exited 1"
  in red with Run again and Clear; or why a fetch failed, with Try again.
  What runs comes first, in an order fixed as the list opens. A list longer
  than eight opens on a field to search. Adding something to run (typing a
  command, picking a package.json script, or asking the coordinator) and
  editing the list sit at its foot.
- **In a task, Run runs in the task's worktree.** There is nowhere to pick.
- **On the project, where Run runs is picked beside it,** as a branch
  switcher: the default branch (Work toward), a task's worktree, or a pull
  request or branch the remote has. It stays picked, per project, on this
  computer. In its list, each place names what runs there, and what failed in
  red.
- **Several run at once, one of each in a place.** Runs of Work toward share
  their repository's copy, beside the coordinator's, made fresh as a run
  starts where nothing of that repository runs from it.
- **Althar owns the process:** its own (purpose `run`), in a process group of
  its own, with the Linux session's display and bus where a desktop app
  needs them. It stops when the person stops it or Althar quits. Runs are
  kept in memory, and none outlives Althar.
- **A run's address opens beside the conversation,** where it has one
  ([desktop app](desktop-app.md)), else in the person's browser.

### Running a branch or a pull request

A branch or pull request picked beside Run is fetched as something runs on
it, not as it is picked. Althar fetches it with its own sign-in (`fetches.ts`)
and makes a copy of its own, detached at that commit, in the project's
`.runs/<run>`, and runs there. There's no task, no agent and no local
branch, and the person's checkout is untouched. The copy goes when the run
does.

- A pull request from the repository's own branch is fetched into
  `origin/<branch>`. A fork's comes from the host's ref (`refs/pull/N/head`,
  `refs/merge-requests/N/head`) into `refs/althar/pull/N`.
- A fork's own pull requests open on the repository it was forked from, so
  they are listed and fetched there, by the remote that has it. Where none
  does, Althar reaches it at its address through its host's connection and
  fetches into `refs/althar/pull/N`, or says to add it as a remote
  ([code hosts](code-hosts.md#a-forks-branches)).
- The picker lists the remote's open pull requests (the newest fifty, and a
  search beyond that), then its branches. A number it didn't list still runs
  that pull request. An unknown branch is refused with the names like it.
- The pill and card name it ("PR #12 · feature/x"). Run again fetches afresh.

A worktree per run was turned down because it writes the person's
`.git/worktrees`, which outlives a crash. A task per run was turned down
because it puts a card on the board for what is only a look.

### Where runs show

A run is said in four places that share one state, so they agree:

- **Run's list,** above.
- **The status line** along the foot of the project's screen and its
  tasks': there once the project runs something or a terminal is open, so a
  screen where nothing runs is as it was, for a designer as for anyone. Each
  of the project's runs, its tasks' too, by its mark, its name and how it
  stands (Starting…, its address, Exited 1), and each terminal (below). A
  press raises a drawer over the screen's lower part, which moves nothing
  under it: a run's output, following the end, with Open, Stop or Run again,
  Help me fix it where it failed, and a terminal where it ran. Its top edge
  drags it taller; Escape, outside a terminal, lowers it. Pointed at, each
  has an X in its mark's place: a run that ended goes at once; one still
  running asks first, since closing it stops it.
- **The pill over the composer.** A task's lists what its lead left running
  and the task's runs, one row each: name, address, how long it has been up,
  and Stop. The coordinator's lists the project's runs of no task ("Run on
  main", a branch or a pull request). A run and a process a lead left running
  are never merged into one row, even on the same address. The running time
  is the whole reminder; the pill doesn't nag.
- **The run's card** in the thread it was asked for in: what runs, its
  address as a link, and Stop, with where it runs only outside its own task's
  thread, whose header says it; once over, how it ended, with the line that
  says why, and Run again. A run that Althar's restart ended is marked
  stopped. Its output lives here, a press away: a console over the card, the
  command at its head, read for a person, and what it printed under it,
  following the end. Althar keeps what a run printed while it runs and for its
  last few runs after, never past a restart. `run_project` waits up to 30
  seconds for the address, so the coordinator's reply can link it, or say how
  it ended.

Where a run answers is read from the first local address it prints. One that
answers nowhere (an app's window, a watcher) is taken as starting for ten
seconds, then as running with no address.

**A run that stopped comes back in one press.** No run outlives Althar, so
once it restarts a prototype's link in its lead's message, or its page beside
the conversation, points at nothing. Althar knows the run by its own record,
never a port probed: the conversation's runs and its thread's run cards, by
the port it answered at on this computer (not a branch's or a pull request's
run, which fetches afresh). The link pressed opens the page beside the
conversation and runs it again where it ran, with no agent, its card in the
thread; the page that doesn't answer says "This run has stopped, so
localhost:5173 doesn't answer." with Run again, as a worker's run already
did; and `p` brings back the task's last run. From the press the page says
"Starting the run again…", then goes on to the new run at the path, query and
fragment it was at, so a prototype's direction picked in its address comes
back, and one in the page's storage too where the run gets its port back.
Where it can't (refused, or ended before it answered) the page says "The run
didn't start again." and a task's offers Ask the lead to start it, which
sends the lead as the person's message "The page at localhost:5173 has
stopped. Start it again and send me its link."; a page on this computer that
none of the conversation's runs answered at, one the lead served some other
way, offers it beside Reload. Model usage is spent only on that press.

### Terminals

The person's own shell, in a pseudo-terminal, as an editor's terminal is:
opened from the status line's end, from Run's list (Open a terminal), with
Ctrl+` (again: the last one, then lowered; with Shift, a new one), or from a
run in the drawer, in the folder it ran in. Otherwise a terminal opens where
the screen is: a task's worktree on a task's screen, the project's
repository on the project's. It is the person's login shell, with their
PATH, as an xterm-256color terminal with true colour.

- **It shows at once.** The window gives it its id and draws it in the
  frame it is asked for; the runtime starts the shell behind it at the size
  it was drawn, and what was typed meanwhile goes as it starts. A shell that
  can't start says why in the terminal, which stays to close.
- **The runtime owns it** (node-pty, in the runtime's process, so a workspace on
  another machine runs it where its files are). What it prints goes to each
  window attached as it comes, a few milliseconds' worth at a time; its end
  (about a million characters) is kept, so a window that attaches again, after
  a reload or another project, shows it as it was. A window that can't keep
  up holds the shell rather than Althar keeping all it printed.
- **What runs in front** of the shell is read every second: the status line
  names it (a terminal with `bun` running in it), and closing that terminal
  asks first, since it stops it. A shell that ends well (`exit`) closes its
  terminal; one that ends badly stays to say how. None outlives Althar, so
  Quit counts those running something among what it would stop and asks
  first (an idle shell holds nothing to lose); removing the project, or a
  finished task's folder going, closes its terminals.
- **An editor's keys:** copy (with a selection), paste, select all, clear
  and find, on each system's keys; a word and a line at a time on a Mac;
  links open with the primary key held; a dropped file types its path. The
  window never reads the clipboard itself: paste goes through the Edit
  menu's own. What a shell prints never reaches the clipboard (no OSC 52):
  copy is only ever the person's selection.
- **The person's windows** open one: this computer's own, and a workspace's
  window, over SSH or paired, which opens it on the home, where the
  project's folders are. The workspace's status line shows its runs too.

## Fetching for leads

A lead asks Althar to fetch a branch, a tag or a pull request
(`fetch_from_remote`) into its task's repository, whose refs its worktree
shares. Althar fetches with its own sign-in, says the commit it got, never
pushes, never moves a lead's branch, and never hands over a credential. A
lead with the person's own code-host sign-in may fetch with that instead
([what agents may do](what-agents-may-do.md)), but `fetch_from_remote` is
the preferred way when a fetch fails for credentials.

A branch an agent makes from a remote's tracks nothing
(`branch.autoSetupMerge=false`), so `git switch -c x origin/x` never writes
`.git/config`.

## What agents leave running

A lead starts things that outlive the tool call: a dev server, a test
watcher. Althar asks agents for them (the `asyncTasks` capability, which
Claude Code and Codex report) and keeps only commands, in memory, for as
long as the session lives.

- **A row says what it is and where it answers:** its name, its address,
  the last meaningful part of its command (`vp dev`), and how long it has
  run. The whole command shows on hover, and what it printed is one click
  away.
- **Where one answers** is read for its first ten minutes from the first
  local address its output prints, and from the TCP ports its processes
  listen on (`lsof`, `ss` or `netstat`). An address from a port stands until
  the output says one.
- **Stop asks the agent to stop it;** Clear removes one that ended. Ended by
  itself, it stays, saying how, until cleared.
- **The task shows them over its composer,** beside the pull requests it
  listens to (Running and Listening). Stopping Listening means nothing said
  on that pull request reaches the thread after.
- **Closing a session stops everything it left running first.**

OpenCode reports none of this, so its leads show nothing they leave running.

## Settling stops everything

Every way a task settles goes through one place (`LeftBehind.settled`): a
merge, marking done, abandoning, leaving out commits after a merge, a review
posted. In the background, for at most four minutes, it stops:

- every agent on the task (lead, steps, reviewer) once its turn ends, and
  what each left in the background first;
- the task's runs;
- every process outside Althar's own tree whose environment carries the
  task's mark (`ALTHAR_WORK`), with all it started: TERM to it and its group,
  then a kill three seconds later.

What wouldn't stop is one line in the thread. Marking done never waits on
any of it.

**A command an agent left running stops with everything it started**
(`stopping.ts`), however it is stopped: the shell that holds the command's
output file is found with `lsof`, and its tree and group are stopped with
it. A dev server or Storybook no longer outlives its command.

**What Althar lost track of is swept by its mark,** twenty seconds after it
starts and every five minutes after: a process carrying a settled task's or
a removed project's mark stops, and so does an agent left idle a minute on a
settled task. A process with no mark, or a mark this store doesn't know,
such as another Althar's, is never touched.

Reopened, a task's agents start again on demand. A run started on it after
it reopened stays. A settled task's folder is held only by what was started
from it after it settled.

On Windows there are no marks to read, no process groups and no `lsof`, so
settling stops the agents and runs Althar tracks. Codex gives no output file
for a command, so what it left running is stopped through it alone, and the
sweep finds the rest.

## Bringing in other tools' work

Moving to Althar from another tool should feel like a move, not a fresh
start (DEV-211, DEV-37). As a project is made, on the welcome's step for it
and beside a new project's folders, Althar lists what other tools left for
its repositories on this computer, a tile a tool: their worktrees, the setup
they keep, and Claude Code's and Codex's conversations there. Nothing is
taken at first: a press takes all of a tool, its chevron opens what's in it
to pick one by one (`OtherTools` in the kit). What was picked comes in
behind the window, which moves on at once.

**Read only, to the byte.** Nothing of another tool's is written: its
stores are copied, with their write-ahead logs, into a folder of Althar's
own and read there, so not even SQLite's shared-memory index of their files
is touched, and git reads a worktree's state with its optional locks off,
so it neither takes the index's lock nor writes a refreshed index back.

**Found through git, named by the tools.** `git worktree list` names every
worktree of a repository, whoever made it, so one made by a tool Althar
doesn't know, or by hand, is found too. Each tool's own records only say
whose it is and what it's called, as its code writes them: Orca's profile
store (its `worktreeMeta`, split into parts), T3 Code's threads' projection,
Paradev's host store (Superset's before it), Codex's mark in the worktree's
git folder; Conductor's store isn't documented, so its worktrees are known
by where Conductor makes them. Each is read on its own: a store that can't
be read finds nothing, and the rest are read. Althar's own worktrees, review
copies and its agents' sessions are never offered.

**What each becomes, in the task model:**

| Brought in | Becomes |
|---|---|
| A worktree on a branch | A change in place: the task's folder is that folder, on its branch, with what it holds (`folders.made_by` names the tool). Its plan, on the person's lead, is held, so it waits Up next until they start it; its thread opens with where it came from. Its pull request, opened from its branch, is its own as any is |
| A detached worktree (Codex makes them) | A quick task's, whose branch is made where its lead first writes |
| A worktree on the default branch | Not offered: it can't be a task's branch |
| A conversation that ran in a worktree brought in | That task's history, whether picked or not: its person's words and the agent's replies, at their own times, after a line saying where it came from |
| Any other conversation | An aside on Scratch, its history the same, its copy of the default branch made only once the person writes to it |
| A setup (`conductor.json`, `orca.yaml`, `t3.json`, `.paradev/config.toml`, `.cursor/worktrees.json`) | Its repository's recorded setup, one per repository; a command that reads the tool's variables for where the checkout is (`$CONDUCTOR_ROOT_PATH` and the like) has them set first, and Conductor's `.worktreeinclude` names the files to copy in |

**A folder another tool made stays that tool's.** Althar never sets it up
(the tool did), never commits in it to leave it, never rewinds, moves or
switches it, and never removes it: finished, it isn't cleaned up; a change
in one can't be dropped or joined into another; it can't move to Local. Where
its tool removed it, the work comes back from its branch in a folder of
Althar's own, never in the tool's place, and is Althar's from then on. A
detached one, on no branch, has its commit kept as it comes in, under
`refs/althar/kept/<folder>` as a removed folder's last commit is, so it
comes back at that commit rather than where it branched off.

**Carrying a conversation on** is how any thread carries on: the next
session's brief has the thread so far, the conversation brought in with it,
an aside's first one too. Claude Code's own `--resume` of a copied session
was turned down for now: it would carry one agent's session only, where the
brief carries any conversation to any agent.

**A conversation still open in its tool waits** (DEV-264). People who
switch often still have the conversation open in a terminal, or in an app
running Claude Code or Codex for them. Carried on in both, it splits, each
missing the other's turns. So before a send to a thread with a conversation
brought in, the runtime asks whether another process has it open, and while
one does the send is refused in the composer's words ("Claude Code still has
this conversation open in another window. Close it there and send again."):
the window puts the message back in the composer, and the same send goes
once it is closed. Reading it is never held back, and nothing of the tool's
is written, taken or stopped. The press shows at once; the check runs behind
it, its processes listed through the runner (`elsewhere/open.ts`). Each sign
is named by the versions it was read from, as the readers are:

| Sign | Read from | Where |
|---|---|---|
| Claude Code's `sessions/<pid>.json`, naming the session a process has open, whatever opened it | 2.1.309 | Every platform; counted only while its pid is a Claude Code process, since a crash leaves the record and its pid may be another's |
| Codex's `thread-writer-locks/<thread>.lock`, held exclusively by whatever writes the thread | 0.167.0 | Linux (`/proc/locks`) and macOS (`lsof`), never by taking it |
| A Claude Code or Codex process whose arguments name the id (`claude --resume <id>`, `codex resume <id>`) | any | Every platform: `ps`, and on Windows PowerShell's `Win32_Process`, which shows command lines where Git for Windows' `ps` can't |

On Windows a Codex lock can't be read without taking it, which Althar
doesn't do to another tool's file, so there a Codex thread waits only when
its process names it, as `codex resume <id>` does; one opened from inside
Codex isn't seen, and the send goes. Where nothing can be told, as where
the processes can't be listed or Althar runs in a Flatpak that can't see
them, the send goes too: a check that fails never holds the person's work.

**Twice is once.** What came in is kept by its key (a worktree's folder, a
setup's tool and checkout, a conversation's agent and id, in `brought_in`),
so bringing it in again finds it, and listing again says what it became.
Each thing comes in in a transaction of its own (an aside together with its
history): one that can't come in says why, and the rest come in. The window
has moved on by then, so what didn't come in, or a bringing in that failed as
a whole, is said in the project's conversation, where it stays: each by name
and why, with Try again for what another try could bring in. One the runtime
never got (refused before it answered) it can't say, so the window keeps what
was picked, by project and past a reload, and says it there the same way
until another try goes through.

Not built yet: offering what's new since from a project's settings, for a
project made before this, or one still worked on in another tool; the board
card saying where a task came from; and Cursor's own chats, which it keeps
in its editor's storage.

## Changes

- 8 Nov 2026: written from the ADRs under Replaces.
- 8 Nov 2026: the limits sweep (#696) opened every sandbox's network.
- 8 Nov 2026: Althar repairs a worktree whose link to its repository broke (#654).
- 10 Nov 2026: a running task moves between a worktree and Local, and changes the branch it works toward at any time (a task is a conversation plus parts, [tasks](tasks.md#changing-parts)).
- 17 Nov 2026: bringing in other tools' worktrees, setups and conversations (DEV-211, DEV-37): each worktree a task in place, which Althar never sets up, moves or removes.
- 19 Nov 2026: the status line along the foot, and terminals: picked from a prototype of five places for runs and a terminal (beside the conversation, along the foot, in the thread, a tab of its own, and three spin-offs of the foot).
- 19 Nov 2026: a send to a conversation brought in waits while Claude Code or Codex still has it open (DEV-264).
- 28 Nov 2026: a workspace's window opens terminals on the workspace and sees its runs; only this computer's own window could, so the status line never showed there.
- 10 Dec 2026: pointing a task at another branch answers at once and moves it behind the call, at any stage, to any branch its host has: the coordinator's `work_toward` on a prototype whose lead was mid-turn had waited for the turn to end, past its own five minutes, twice, and said nothing.
- 15 Dec 2026: what an agent wrote in a task's folder beside its worktrees holds the task's folders as uncommitted files, listed and removed by hand, rather than staying unseen after a line said the folder was removed; a sandbox's empty placeholders don't; and a removed project's tasks' folders, finished or left at work, are listed, and go on Clean up, rather than staying for good, unseen, where the project can't come back.
- 18 Dec 2026: a worker that keeps each task's folder tears it down as it lets it go, and names its Compose stack (DEV-226): its teardown had been kept with the worker's setup but never run, so a stack started on a worker outlived its task.
- 19 Dec 2026: a task's folder takes what its setup copies from the person's checkout as a clone where the disk can make one, and, where its lockfile is the checkout's, starts from a clone of the checkout's installed packages, which its install then only checks (DEV-349): in a large repository the copy and the full install held the lead up, and every task's folder kept its own copy of the packages.
- 19 Dec 2026: a run that stopped, as a prototype's is once Althar restarts, comes back in one press of its link or its page's Run again, with no agent, the page going back where it was on it; where Althar can't run it, the page asks the lead to, on the person's press ([Where runs show](#where-runs-show), DEV-190).
