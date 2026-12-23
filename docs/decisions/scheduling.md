# Scheduling

This document covers when Althar's work runs on this computer: how many
agents work at once, what goes first, how the board's Running and Up next
lanes read, what happens when the connection or a service fails, the
automations that start work on a schedule, and how the window shows Althar's
share of the computer's load.

**Replaces:** ADR-029,
ADR-032,
ADR-037,
ADR-049,
ADR-060,
ADR-061,
ADR-063,
ADR-065

## How many agents work at once

A computer runs as many tasks' agents at once as its cores and memory allow.
The rest wait their turn and start on their own when a place frees. The number
exists because six full test runs at once once rebooted a laptop. A lead with
its installs, builds and tests easily takes several GB and many cores.

- **The default is worked out at each launch, from this computer,** and isn't
  stored. Each task counts 2.5 cores and 3 GB, and 4 GB are left for the
  system, the person's own apps and Althar itself. The number is the lower of
  the two figures, at least 1 and at most 16. So 16 GB and 10 cores give 4.
  The formula is one pure function, `packages/runtime/src/kit/machine/atOnce.ts`. A
  computer that gains memory, or a profile moved to another one, gets a
  number that fits.
- **The person can set their own number,** from 1 to 16, in Settings, which
  says the number and why ("4: this Mac has 16 GB and 10 cores"). It is kept
  per computer, not per project, since the computer is what runs out. It takes
  effect at once. When it is lowered, what is at work carries on and nothing
  new starts until there is room. When it is raised, what waits starts.
- **The number limits what Althar starts by itself.** It is not a hard
  ceiling. What the person does can take the computer past it for a while (see
  [What goes first](#what-goes-first)), and the small-task lane adds one place
  (see [The quick lane](#the-quick-lane)). Cards then say "4 of 4 agents busy,
  and 1 more".

### On the workspace's workers

A task whose accepted plan placed it on one of the workspace's workers (ADR-103)
runs its lead there, and its lead's helpers with it. They take none of this
computer's places, and neither this computer's number nor its memory or CPU
holds them back. Its review runs here and takes a place here as any does. So
capacity adds up: this computer's number, plus each worker's own.

- **Each worker has its own Agents at once,** in Settings › Computers, as this
  computer has: the person's number where they set one (kept per worker, under
  `agents_at_once:<worker id>`), else a default worked out from the worker's
  own cores and memory by the same formula (`workerAtOnce.ts`). A worker says
  its cores and all the memory its runs may use (`total_memory_mib`). An older
  one says only what memory is free, so its default is worked out from that,
  with what its tasks at work there take added back.
- **A worker counts tasks, by their agents at work there,** as this computer
  counts agents: a task whose lead or helper is starting or in a turn there,
  or whose leftovers are at work. A folder a task still keeps open on the
  worker takes no place, nor does a finished, kept, stopped or abandoned task's.
  A lead placed there waits only while as many other tasks are at work there as
  the worker's number, or while the worker updates, and Up next says "Waits for
  hermes-box · 3 of 3 at work". What the person says to a task at rest there
  takes a place as its fresh start would, so it waits too while the worker is
  full, whether its lead's session is still open or not.
- **A worker of an older release runs one task at a time** (its agent stream
  holds one run). A lead placed on it waits while another task's agent is at
  work there, or while it still holds another task's folder, and Settings
  says to update it to run several.
- **Runs on, the plan card, the load popover and Settings › Computers say the
  same thing.** Each shows how busy a worker is against its number ("2 of 3 at
  work"), never one task as if it were the worker's. A worker is busy, so that
  "Any free worker" passes over it, only once it is full.

### What counts as an agent at work

- **These count:** a task's lead or reviewer while starting or in a turn,
  including turns to resolve conflicts or fix checks. A step reserves its place
  until its first turn takes over.
  Each of a lead's helpers takes a place of its own while it starts or is in
  a turn, apart from its lead's and its reviewer's: four of a task's at
  once, the rest waiting their turn whatever is free ([tasks §
  Helpers](tasks.md#helpers)).
- **These don't count:** the coordinator, the permission judge, and the runs
  Althar makes itself (`run_project`). They are light or the person's own, and
  counting the coordinator would let a task waiting on its plan deadlock the
  line.
- **An agent waiting on the person releases its place immediately.** The
  person's answer can start its next turn even if all places are in use.
- **What an agent left running counts only while it works.** A test run in
  the background counts. A dev server waiting for a browser does not. Every 2
  seconds, while anything is left running, Althar reads the process tree with
  its CPU time (`processTree.ts`). The tree is at work if a process started or
  ended, or if its CPU grew by at least 5% of one core. It stops counting after
  30 seconds with no work (`busy.quiet`), so a pause in a test run doesn't
  flip it back and forth. Where the CPU can't be read, as on Windows, it
  counts, because when in doubt Althar protects the computer.
- **A finished task keeps no place through background commands.** Once its
  latest run succeeds, fails, is cancelled or is suspended, or the task is
  done or abandoned, anything it left running takes no place. A preview stays
  available to click around without reserving an agent. CPU accounting above
  still applies to unfinished work. A live turn always counts, including on
  a done or suspended task and on a helper whose lead has finished its turn.
  Stale step and starting records on a done, abandoned or suspended task do
  not count; the helper's own session decides whether it is working.
- **One task, one place.** What a task's agents left running is part of the
  task's place, never a second one, so a task never waits behind its own
  server.
- **What was left running counts only beside an agent at work.** With no
  agent starting or in a turn on this computer, the first task that waits has
  a place, whatever was left running and whatever memory or the CPU says, so
  what was left running never takes the last place, which is an agent's
  (DEV-323, DEV-326). A place so lent is no longer its task's: that task's
  next work, a review or what Althar tells its lead, waits as work under way
  for the next place to free, rather than going on beside what took it, so
  no more agents work than the number. A waiting task's card and `read_task`
  name what holds each place, and what a task kept only by what it left
  running left there.

## What goes first

What waits stands in one of four orders (`Order` in `busy.ts`). Within each,
what waited longest goes first.

1. **What the person did:** their answer to a question or a stuck step, what
   they say to an agent, an agent they start or switch to, a task they resume.
   It never waits. It starts even if every place is taken, and new work then
   waits until the computer is back under the number. The person can only act
   so fast, so this can't run away.
2. **The work of a task already under way:** the step after another, a step
   carried on after a restart or back from a usage limit, a conflict or check
   round, and what Althar tells an agent, such as a failed check or a nudge to
   carry on.
3. **New work:** a plan's first step, as the coordinator files it or the
   person starts it, and the first turn of a review's lead. The person can put
   this and the work under way in an order of their own (see
   [Running and Up next](#running-and-up-next)), which then goes before both.
4. **An automation's run** goes after everything else. Only one
   automation's task is at work at a time.

The order decides whose work waits, and it should be the work nobody is
looking at yet. A lead that waits behind new work also reads its whole
context again when it goes on.

### A task keeps its place between its steps

The step after another on the same task takes the place of the agent before
it, ahead of anything that waits. This covers the review after the lead's step,
the lead settling after a review, and a follow-up's review. Servers that agent
left running go on without reserving a place once the task finishes. Work of a task that has to wait while
another of its agents is at work gets the task's place first once it frees.
What the person said to an agent, and hasn't been delivered yet, counts as that
agent's next turn on its way, so the place isn't given away between turns.

### Waiting is kept

A waiting step is written in the store as held for a busy computer, and a
waiting round keeps what it will ask its lead. After a restart they wait on in
the same order. A waiting task can be stopped, and resumed it waits again.
While its first step waits, its plan can still be changed. Its card and view
say what it waits for, such as "Waiting: 4 of 4 agents busy on this Mac". The
count and the tasks named on hover are every agent at work on this computer,
the task's own among them, so every card and the load meter say the same
number. A task with an agent of its own starting or in a turn doesn't say it
waits, and the load meter doesn't count it among those that do: it is at work,
and what else of it waits, such as a helper, goes on beside that.
Up next keeps no line of the computer's places: the load meter's popover shows
Agents beside CPU and memory, how many are at work of the number and how many
tasks wait, and it and the Agents at once slider say when host pressure lets
fewer work for now, and whether memory or the CPU is why. While it does, the
tasks it holds back are said where the person waits for them: Busy marks each
waiting task that would have a place with the person's number (`Queued.held`,
with why), Up next heads those rows "Held back until memory frees up", with how
many may work of the number, which opens the popover, and the rows past them
"Waiting for an agent to finish"; the task's header and the chip over its
composer say the same. Start anyway, on a held row or the chip, starts it now
as what the person did, which never waits (`StartAnyway`).

## The quick lane

A task planned small has one place beyond the number, so a one-line fix never
waits behind long tasks. Before this lane, waiting for a place was the largest
part of a small task's time ([small-task-timeline.md](../research/small-task-timeline.md)).

- **Planned small is read from the plan:** the lead runs at a light effort
  (`low`, or Codex's `minimal`), with the Small change marker or no active
  review. The marker keeps review timing independent of size; reviewers use
  ordinary places. A harder lead effort takes the task out of the lane.
  `quickLane.ts` holds the rule.
- **The lead takes a place of the number where one is free, and the lane's
  otherwise.** Past both, it waits as any task does. Only other small tasks
  stand before it in the lane.
- The fast lane for small changes starts its lead this way; its configured
  review runs before Ship unless another timing is explicitly chosen. It is described in [tasks.md](tasks.md).

## Running and Up next

The board's Running lane is what an agent works on now. Up next is everything
that goes on by itself, in the order it will.

- **Running** holds a task with an agent at work (in a turn, starting, or on
  its step), or with checks Althar is watching. Its count counts only those. A
  task whose lead stopped with no agent on it waits on the person, in Needs
  you, and the home and the edge list and count it there too.
- **Up next** is one order, the one places are given in. Every row in it can
  be dragged anywhere in it, or moved from its menu, and Move to front works
  on any of them (`MoveInLine`, `move_to_front`). A row that can't be ordered
  for a place isn't in that order. By default it reads:
  1. **What continues:** a task already under way whose next work waits for a
     place, with none of its agents at work. Its row says what continues and
     why it waits ("Continues · Review", "6 of 6 agents busy on this Mac"). It
     goes first unless the person moves it: its agent's cache is warm and its
     work half done. Where what waits is a turn Althar asked of its agent, the
     person can cancel it from the row's menu (or `stop_task` with `turn`):
     what it would have said is read with the agent's next turn.
  2. **The line:** new work no agent has worked on yet, oldest first.
  3. **Plans** on their countdown, then plans held, under Planned. A plan moved
     among what waits, or to the head of the plans, starts there, as its Start
     would, at the place it was put. Every row above one that waits waits
     too: a row put below plans starts them, each at its place ahead of it, so
     the order shown is the one places are given in. A plan isn't moved down
     among the plans: they stand by when they start, and hold no place until
     then.
  4. **What is paused:** a step held for a usage limit or for the connection,
     under its own divider, saying what it waits for ("Codex is out of usage
     until 13:40", "Waiting for the connection"). It waits for no place now,
     so it isn't in the order. Once it can go on, it asks for a place as work
     under way.

  Once the person moves a row, each task in the order up to the last one not
  where it would stand by default takes one of the times it stood at, kept on
  the task (`line_at`); those after it, an automation's run nobody moved
  among them, keep none, and a move back to the default order keeps nothing.
  So the order survives a restart, a task that joins later goes after what
  the person ordered (an automation's run nobody moved still after it), and
  work under way and new work stand by those times rather than in their
  default ranks. "Back to oldest
  first" (`LineOldestFirst`) clears it. The order is kept within a project; it
  doesn't reorder other projects' work: the project's rows take, in the
  person's order, the places among everything that waits they stood at, so
  an automation's run moved up still waits for the one at work. A task loses
  its place once an agent of it is at work. Up next says "In your order" only
  while it differs from the default.
- **Althar's notes start no turn.** What Althar tells a lead that needs
  nothing done now is noted rather than queued: it waits for no place, shows
  nowhere in Up next, and the lead reads it with its next turn, whatever
  starts that. That covers the heads-up of another task changing the same
  files, what became of a pull request it follows or a change of its task,
  and anything said to a task that is merged or settled, or of a pull request
  merged or closed. A merge-queue send-back starts its lead's turn only where
  Althar knows the reason is the pull request's own: a job the queue's build
  failed that the default branch's latest commit reports passing (not one it
  fails too, still runs, or hasn't reported), or a conflict with what is
  ahead.
  Otherwise the person is told nothing names it, and its lead hears with its
  next turn.
- **The lanes follow admission immediately.** A task that starts moves
  from Up next to Running, including while the pointer rests on the board.
  The card travels to its new lane ([desktop-app.md](desktop-app.md) covers motion).

## A lost connection and a failing service

A step survives a lost connection of any length, and a short outage of its
agent's service, without the person.

- **A turn that failed on its connection or service is not a missing
  report.** The adapter reads the failure from the prompt's response as well
  as from session updates. Such a turn is never reminded, and doesn't count
  toward a step getting stuck for no report.
- **The step is held the way a usage limit holds one,** with the same record
  and the same loop bringing it back, after a restart too. It gives up its
  place and asks for one again as work under way.
- **Offline, it waits for the connection, however long.** The main process
  reads Electron's `net.isOnline()` and tells the runtime. The runtime also
  checks the agent's service with a light request. Once both answer, the turn
  goes again in the session it was in, told quietly that it stopped on the
  connection. An agent that says it is reconnecting while its service doesn't
  answer has that turn stopped and held at once.
- **Online, a failing service is tried again** after 15 seconds, a minute,
  then four minutes (`connectivity.ts`). A fourth failure in a row makes the
  step Stuck, naming the service and what it said. A turn that goes through
  resets the count. The agents' own retries come first.
- **While the computer is offline, no new work starts.** Only what the person
  did takes a place. One word in the window's bar says "Offline", never a
  card per task.
- **Every Stuck card can be tried again,** on the same agent in the same
  session. Where the connection or session failed rather than the work, Try
  again is the card's main button. The coordinator's chat offers Try again
  under a turn that ended in an error.

## Automations

An automation is a kept request and a schedule. Each time it fires, Althar
keeps an occurrence and starts an ordinary task for it. The person uses this
for a morning review of new pull requests, weekly release notes, or a nightly
dependency bump.

- **Three records, three lifetimes.** The automation itself (`automations`)
  belongs to the person, on the computer it was made on. Its definitions are
  kept one per change and never edited (`automation_definitions`). An
  occurrence is one time it was due, run or not (`automation_occurrences`). An
  occurrence is unique for its slot, so a day's 9:00 runs once however often
  the clock is read. It names its task in the same transaction that makes the
  task, so a restart never makes a second.
- **A slot is a local time** in the computer's zone, never more often than
  once an hour (`slots.ts`). A time that daylight saving skips runs an hour
  later; a repeated time runs the first time. Each automation starts a fixed
  few minutes after its time.
- **One that runs once** is a local date and time, for work that belongs at
  one later time ("tonight at 1:00, bump the dependencies"). It can't be set,
  or turned on, for a time that has passed. It fires through the same
  occurrence and task as any run, with the same limits and skips, and a slept
  through one has the whole 12 hours, having no next slot. Once its time has
  come, run, missed or skipped, the automation is **finished** (a state of its
  own, written with the occurrence): it never fires again. The person can run
  it again or delete it, and another time given to it turns it on again. A
  client from before this reads a finished one as paused, since a new state
  would break it, with `finished` beside it for the ones that know.
- **The clock is the runtime's.** It looks every 30 seconds while Althar
  runs, with or without a window open. A slot the computer slept through, or
  Althar was closed for, runs once when it is back, if it is within half the
  time to the next slot (at most 12 hours). A slot past that is missed, and
  says so. Missed slots are never replayed as a backlog. Nothing runs after
  Quit or while the computer is asleep, and the screen says so. Open at login
  covers a restart.
- **What a run does is fixed when it fires,** never asked of the
  coordinator. It starts a task from its prompt, which ends in a report, a
  draft pull request or a ready one. Or it reviews pull requests that someone
  other than the person opened and no task reviews yet: up to five a run,
  oldest first, one review task each. By default it takes every eligible open
  pull request ready for review. It can take only those the host says ask
  the connected account or its team for review. A review run is an ordinary review
  ([reviews.md](reviews.md)).
- **It waits its turn and keeps small.** A run's work goes after everything
  else, one automation's task at a time. It is skipped, and says why, in these
  cases:
  - its last run still goes;
  - every automation is paused ("Pause all automations" in Settings);
  - it has five pull requests open;
  - it is past 24 runs a day across automations;
  - its agent is signed out, out of usage or refused by its model's provider,
    and no other agent on a plan could take its place.

  A skipped run says which, and what would make it run ("OpenCode Go refused
  its sign-in, and no other plan had room. Sign in to OpenCode Go in
  Settings."). A second such skip in a row is one call in Needs you, not one a
  night; its "Run it now" runs the automation. Where another plan could take
  the run, it starts there, its line saying so. Out of usage, that holds only
  where the project's rule is `move`: under `wait` or `ask` the run starts on
  its own agent and holds for the reset or asks, as any task does. A run picks
  its agent, account and model as any step does, per use included, under the
  caps any task has. It works at most its minutes, and three failures in a row
  pause the automation, saying why.
- **With nobody there, it goes ahead.** Its task allows everything where the
  automation says, which is the default. An unattended run can never push to
  the default branch (`runRules` in `automated.ts`), because nobody is there
  to answer that ask. What it posts is signed with its name ("From Althar's
  morning review, by Claude Code"). Its first review waits for the person,
  whose "Post this automation's reviews from now on" lets the next ones post
  themselves. A review of a pull request from outside the team always waits.
- **Agents write them, and the person turns them on.** The tools to propose
  and change an automation are in the one pool the coordinator and leads
  share ([coordinator.md](coordinator.md)). Each puts a card in the thread. A
  change that reaches further than before needs the person to turn the
  automation on again, and the card has Undo. Pausing goes ahead on the
  agent's word. **Resuming and Run now always go on a card the person
  presses,** because both spend their plan while they may be away. This is one
  of the limits kept by name in
  [what-agents-may-do.md](what-agents-may-do.md).

- **On an event.** An automation can run when something happens, not at a
  time, found within a few minutes while Althar runs. The events: a pull
  request opens, asks the person's review, gets new commits, has its checks
  fail, comes to conflict, is approved, has changes asked for, is commented
  on, mentions the person, merges, or closes unmerged; the default branch
  gets new commits, or its checks fail; an issue opens, is assigned to the
  person, or is labelled with a label it names. Each is a kind of schedule on
  the wire (`{ every: 'checksFailed' }`, `{ every: 'issueLabeled', label }`),
  so an older client says a newer one as a newer kind. It looks every five
  minutes, reading the project's repositories on their hosts or its trackers
  as they are now (`workflow/tasks/automationEvents.ts`), each thing an event
  is so of a sighting keyed by what it happened to and, where it can happen
  to it again, its version: a pull request at its head, a branch's head, a
  comment. What was so when it was turned on, or turned back on, is kept as
  seen (`automation_seen`), and each it runs on after; one that no longer
  holds, where a look read everything, is let go, so it runs again once it
  holds again. Each look that finds some is a run of its own, a task or a
  review of each, a few a run, the rest waiting for the next; Run now takes
  the latest it hasn't run on. A task's brief says what happened, its
  author's words quoted as theirs. A review follows only a pull request's
  event; an open pull request Althar's own task opened is that task's to
  watch. A listing the network stopped waits for the next look, saying
  nothing; one the host refused is said once an hour, and three such hours
  pause it. Reviewing pull requests as they open reads them as a review at a
  time does.
- **An event is narrowed by filters, not by more events.** Each event's
  schedule may hold filters (`only`), all of which must hold: a field of what
  it happened to, how it is compared, and with what
  (`packages/contracts/src/automations/filters.ts`). What they leave out
  isn't sighted, so a pull request retitled to pass is one the event comes to
  be so of. One the person writes as a regular expression is matched in a
  script of its own, stopped after a moment: anyone can write the title it
  reads, so a careless pattern could otherwise hold the runtime for hours. A
  look with such a pattern fails, saying which. Changing the event or its
  filters while it is on starts it over as turning it on does: what is so by
  then is seen, and only what comes after runs.
- **When is two short picks, not one long menu.** What starts it (a schedule,
  a pull request, the default branch, an issue), then which of its times or
  events, read as a sentence, with a label beside the event that asks for one
  and each filter a line under it. The picks say what was picked last, though
  a label not named yet isn't kept, and picking anything else drops it.
- **New pushes.** A review automation can review a pull request again once
  commits are pushed to it (`newPushes`), at a time or as pull requests open. Each
  review keeps the head it saw (`automation_occurrences.head`). A pull
  request it reviewed is reviewed again at another head only once that
  review is over, its run ended and its task settled, and nothing else is
  reviewing it, so there is one review of a pull request at a time. The new
  review is told the head the last one saw and asked for what changed since.
  One it never reviewed (open before, or reviewed by hand) it leaves alone,
  as it does Althar's own. The reviews it starts from takes only pull
  requests that ask for the person's review.

Not built yet: Althar's own record as a trigger (a task finished), a label's
timeline (who put it on, and when), a run that carries on its open pull
request instead of opening another, runs in the cloud, and webhooks in place
of looking once a workspace in the cloud takes them.

## Althar's share of the load

Two short meters in the window's bar show CPU and memory, with Althar's part
of each drawn in its own colour. They open a peek with the last two minutes
and each piece of work's share. When the computer slows, this says whether
Althar's work is the cause, and which task.

- **The runtime reads the computer** (`machineLoad.ts`), because only it
  knows which process is whose. The window asks for a reading (`GetLoad`)
  every three seconds while the meter is on and the window is in view, and
  never otherwise. While the meter is on the runtime also reads on its own
  every three seconds, whenever no window has just asked, so the trace in the
  peek holds the last two minutes however long the window was out of view;
  such a reading is lean (the cores and the processes, no memory), and none
  is taken while the meter is off. The runtime reads at most once every 2.5
  seconds however many windows ask, and keeps two minutes of readings in
  memory, starting them afresh after a gap (sleep, the meter off).
- **Everything Althar starts for a piece of work carries it in its
  environment** (`ALTHAR_WORK=task:<id>`, `coordinator:<project>` or
  `run:<project>`). Everything it starts inherits that, across process groups
  and `nohup`. So a server an agent left in the background, even an earlier
  launch's, is still counted to its task. A task's lead, its steps' agents and
  its runs are the task's; a coordinator's work is its project's.
- **CPU counts what reaped children used.** On a Mac, a small C program built
  at first use with the Command Line Tools asks `proc_pid_rusage` for every
  process (`processReader.ts`). On Linux, `/proc` says it. Without the tools,
  `ps` reads the processes, and short-lived work goes uncounted. Memory on a
  Mac is each process's footprint, as Activity Monitor shows it.
- **Althar itself is a row of its own:** the app, its windows and the
  runtime, counted in Althar's part.
- **Windows can't list processes,** so there the meters show the computer
  alone.
- **The meter is an app preference, on by default** (`showLoad`), switched in
  Settings or from the peek. Memory pressure draws the memory meter full,
  since a Mac keeps memory full of cache on purpose. Neither meter adds words
  about strain or heat.

## Waiting for an external change

A lead can yield with `wait_for` while its step is unfinished. The runtime
keeps the conditions on a held attempt and watches them without starting model
turns or holding an agent place. The task remains in Running, with its waiting
reason and the last and next check; idle work clocks are hidden.

- **Conditions are typed reads:** a connected project repository's PR merging,
  checks completing or passing, or a change to its head, comments, reviews or
  merge-queue state; checks on a branch or commit; or a UTC time. An empty check
  list is unknown. A wait can require any condition or all of them. A change
  already observed in an all-mode wait stays observed while the others wait.
- **The wait belongs to the runtime.** It survives a restart and reconciles
  current host state on recovery. A read that returns after Stop or a new
  instruction cannot resurrect the old hold. A wake is admitted once, through
  the ordinary queue for agents at work; the thread keeps what caused it.
- **Nothing is polled through an agent.** Existing connectors perform the
  reads and keep their conditional HTTP and rate-limit handling. Reads are
  normally thirty seconds apart, with backoff and the host's retry time on
  errors. Time waits wake at their time. A fully stopped runtime observes
  nothing until it starts again.
- **The wait is bounded.** A lead can give a timeout of up to seven days;
  without one it is twenty-four hours. The deadline is persisted. An expired
  wait, a PR closed without merging, lost access or an unreadable saved wait
  asks the person what to do. Transient read failures never count as success.
- **The person's word takes precedence.** Stop and abandonment cancel waits;
  a new message to the lead supersedes its wait before the next turn uses the
  step's tools. Resuming a stopped task carries on the task rather than
  rearming a cancelled watch silently.
- **A wake is not completion or approval.** The lead reads current state and
  carries on toward the request; it still reports the step only when done.
  Watching grants no additional push or merge authority. Host merge queues
  keep their own checks; a green PR is not proof it has merged.

The alternative was an agent-owned sleeping or polling loop, which would
occupy a place, spend context and lose its watch with its session. Typed
polling is the first implementation; webhook delivery and general external
services can feed the same lifecycle later. Repository maintainers own this
decision; revisit the transport when polling latency or request volume
justifies a receiver.

## Tasks wait for their blockers

A task can name other tasks it waits for, its blockers. Its plan counts down
as any plan does, but doesn't start on its own while any of them is open: it
starts by itself once they have all merged. Up next says so in its row
("Starts when Pairing merges"), and its card and page name each blocker with
how it stands.

- **Plain blockers, set by word.** The person tells the coordinator ("start
  Reconnect after Pairing"); the coordinator or a lead sets them with
  `wait_for_tasks`, or `propose_plan`'s `waits_for`. There is no graph planned
  and run as a whole: the person decided on 15 Nov that a task waiting for its
  blockers covers what is needed for now.
- **Kept in the record.** `task_waits` holds one row for each blocker, in the
  order named; adding or removing one is a fact on the task. A task can't
  wait for itself, nor for one that waits for it however far along: neither
  would ever start. One merged already is nothing to wait for.
- **Merged means done, once.** A blocker counts once its task is done: its
  pull request merged, or, for a task with none, marked done. Cleared then, it
  stays cleared (`cleared_at`), though it opens again for follow-up work or is
  abandoned after. The countdown looks again when a waiting plan's time comes,
  and then whenever the record changes, so it starts as soon as its last
  blocker is done. A plan that waits stays waiting across a restart, rather
  than being held as an overdue one is.
- **It starts with what they merged.** A worktree made with its draft is
  moved up, unused, to its base as the remote has it when its lead starts, so
  it has what its blockers merged meanwhile.
- **Only an abandoned blocker asks the person.** The waiting task leaves Up
  next for Needs you, counted wherever Needs you is (`waitingOn`), and
  notified: its page and plan card start it anyway, reopen the blocker, or
  stop waiting for it. Everything else goes on by itself.
- **The person's word comes first.** Start now starts a waiting plan at once,
  and a held plan stays held whatever its blockers do. Stop waiting takes one
  blocker off.

## Changes

- 8 Nov 2026: written from the ADRs under Replaces.
- 11 Dec 2026: an automation can run once, on a date at a time, and is then finished (DEV-320).
- 7 Dec 2026: what was left running counts only beside an agent at work, so with none at work the first task in Up next starts, and the place it kept is lent until its task's next work has one by its turn; memory a Mac can't read as it counts it is judged by the pressure macOS reports alone, and never counts as full (DEV-323, DEV-326).
- 29 Nov 2026: cards, Up next and the load meter count the same agents at work, a waiting task's own included, and a task with an agent at work isn't said or counted to wait.
- 23 Nov 2026: what host pressure holds back is said in Up next, on the held task's header and chip, and Start anyway starts one as the person's own start.
- 16 Nov 2026: tasks wait for their blockers, plain ones the coordinator and leads set, and start by themselves once they have merged (DEV-228, DEV-230).
- 12 Nov 2026: leads can yield on durable external conditions and resume when they are met, without holding an agent place (DEV-176).
- 11 Nov 2026: the runtime reads the computer in the background while the meter is on, so the peek's trace isn't empty when a window comes back into view.
- 10 Nov 2026: a lead's helpers each take a place of their own, four of a task's at once (ADR-087, [tasks § Helpers](tasks.md#helpers)).
- 15 Nov 2026: completed or stopped tasks release background-only places; live lead and helper turns still count, whatever the task’s recorded state.

## How agent process families share the machine

ADR-106 gives each provider session a worker identity. Commands and ordinary child processes share that worker's CPU allocation where the platform supports it: delegated CPU groups on Linux, optional shared CPU-weight jobs on Windows, and background policy on macOS. Native tool calls from the same session share an identity. Background priority remains the fallback, so a new language needs no scheduler adapter or resource setup.

Sustained contention or memory pressure temporarily paces additional autonomous work through the existing queue; recovery restores admission within the person's configured cap. Memory in use that can't be read as the system counts it, as on a Mac whose `vm_stat` doesn't answer, is judged by the pressure the system reports alone, and counts as normal where that can't be read either: free pages alone would count the cache a Mac keeps on purpose as used (DEV-326). Existing builds keep running, the saved setting stays intact, and direct user actions retain their priority. Idle CPU remains available. External services can escape a worker's process family, so this is automatic best-effort scheduling rather than a hard memory or universal CPU guarantee. [ADR-106](proposed/106-builds-and-tests-share-a-host-resource-budget.md) describes the controls, failure handling and native validation.
