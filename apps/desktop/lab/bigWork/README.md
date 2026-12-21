# Big work: one lead running many tasks

The person is running a Rust rewrite from one Claude Code session. That session
starts cloud sessions which record it as their parent, plus local subagents, and
oversees them. They want Althar to suit work that size: one lead splits the
work, starts many child tasks (in worktrees and on workers), hears from them,
steers them and brings their branches together. The person watches and steps
in.

This folder has two things: the research (what Althar has, what others do,
what's missing), and a lab, the real desktop app on one live page, with three
directions for how the person sees and steers such a run.

## Run the lab

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/bigWork/vite.config.ts
```

Open <http://localhost:6247/>. It's kept in Althar's Run list as **Big work lab**.

- **A**, **B**, **C** switch directions. **M** steps through the moments
  (Shift-M goes back). **T** turns dark mode on and off. **W** shows a narrow
  window.
- The address takes the same choices, for a screenshot:
  `?direction=a|b|c&moment=under|out|landing&theme=dark&narrow=1`. Adding
  `&open=<task>` opens that task's peek (`&open=workers-grpc`).

The lab is the whole window (router, tabs, board, the task page) on made-up
data, with no runtime. The task **Rust rewrite** has its lead on Claude Opus
5.5. It started 17 tasks in three waves, and has 3 helpers in its own worktree
for the shared engine. Those helpers do what the person's local subagents do
today. Everything lands on `rust-rewrite`, then goes to main as one pull
request. A few seams in `vite.config.ts` rewrite the task page as it's served,
each naming the words it replaces:

- A and C give the lead's task a face of the lab's, beside Conversation and
  Outputs.
- B docks the crew over the composer. It also draws each child's report as a
  line in the lead's thread, in place of "From the coordinator".

Three **moments** of the same run:

- **Under way.** 81% of Claude's week is used, and at this pace it runs out about
  15:40. One task asks the person something. One stopped when its build ran out
  of memory on a worker. Two are ready to land.
- **Out of usage.** Claude's week ran out at 15:38. Seven are held, each with its
  work pushed. Two moved to GPT-6.2 Sol, as the project's usage setting says, and
  the lead moved too. One decision: wait for Thursday, or move the held ones.
- **Landing.** Most have landed. Four are in the landing order on `rust-rewrite`,
  one of them in conflict with a sibling. Pull request #1702 to main is a draft.

These presses work, in the lab only, and show at once:

- answer a child's question
- message a child after its turn, or now
- move a stopped task to another worker
- land the ready ones in order
- wait out the week, or move the held tasks to Sol

Today, by contrast, the board shows each of the 17 children as a card of its own.
Only "Started by Rust rewrite" ties them together. The lead's task is one more
card among them.

## The three directions

All three share the same parts:

- **the peek:** a task's question with its answers, then its lead, where it
  runs, its branch, its work and its usage, then what it and its lead said, then
  a message box with **After its turn** and **Now**
- **the usage meters:** each plan's week, with this run's share drawn darker
- **the out-of-usage decision**
- **the landing line**

### A · Tasks face

The lead's task gets a **Tasks** face (key R) beside Conversation and Outputs.

- At the top: the run's strip ("1 asks you · 1 stopped · 2 ready to land · 8
  working…") and both plans' meters.
- Below it, the run grouped by what the person has to do: **Needs you**, **To
  land on rust-rewrite**, **Working**, **Held**, **Waiting**, **Landed**.
- Each row is a task: where it runs, its lead's model and effort, its last word,
  its share of the week and how long ago. A row opens in place into the peek. A
  task that needs the person opens by itself.

It shows the most at once and is a place to work through a run. But it sits away
from the conversation, and it's one more face to learn.

### B · Conversation and crew

There's no new face. The lead's conversation stays where the person already is,
with its crew docked over the composer:

- The decision of the moment comes first, on one line with its buttons: a
  question, the landing, or the week running out.
- Then a chip for each task, most urgent first. The rest fold into "5 waiting ·
  3 landed", and Claude's week shows at the end.
- A chip opens the peek.
- In the thread, each child's report to its lead is a line of its own (Ready to
  land, Asks, Stopped, or what it reported). That replaces a "From the
  coordinator" block, so the conversation reads as the run's log.

Steering stays in the conversation, and it scales down well to two or three
children. But 17 chips is about as many as it holds, and it shows no structure:
no waves, and no reason why something waits.

### C · Plan in waves

A **Plan** face lays out the run's shape:

- The tasks are nodes in their waves, with a line from each task to what it
  waits for. Hovering a task lights its lines.
- The engine helpers are one node in wave 1, in the lead's worktree.
- A last column shows what lands on `rust-rewrite`: its build, its pull request
  to main, the landing order, and what has landed.
- A node opens the peek.

It shows why something waits, and makes the integration branch a place things go
to. But the lead has to keep the graph true each time it replans, and each task
gets the least room for its words.

**My lean:** B as where the person lives, with A's Tasks face for working
through a big run, and C's landing column as A's landing group. C's waves are
worth it only if leads really plan in waves.

## Research

### The person's setup today

The person runs the rewrite from one Claude Code session, in two ways:

| | Local subagents (`Agent`) | Cloud sessions (`create_session`) |
|---|---|---|
| Where | This machine: one tree, one Cargo target, 4 cores. They queue on builds. | A container each, on its own branch |
| Started with | A prompt, a model and an effort | A whole brief, repo and branch, outcome branch, model and effort, tags. Parent recorded. |
| Talk to it | `SendMessage`, read at its next tool call; a finished one resumes with its context | `send_message` with `now` / `next` / `later` |
| Hear from it | A hand-back and a completion notice, failures included | Its messages queue as notifications, marked as data, not instructions. They can arrive hours late. |
| Watch it | Notices only | `list_sessions` with children: working / blocked / review-ready / completed / failed, with a line each. Cost and tokens per session, mostly seen on archive. Transcripts. |
| Change model or effort | No | No |
| Stop it | `TaskStop` | `interrupt_session`, `archive_session` |

What they lack, in their words:

- no shared files: git is the only channel, and unpushed work is lost
- no change of model or effort once it runs
- no usage meter: the session asks the person for the weekly percentage
- clean finishes can be silent
- no way to check a child's claims except against its branch, its transcript or
  a build
- one shared limit, which stopped all 18 sessions and 5 agents at once

How they split the work: cloud sessions take big, independent chunks that need
their own CPU, each on a branch. Local subagents take work that must change the
same files and land together, which the parent commits.

### How others do it (December 2026)

Sources are public docs, changelogs and issues. Apart from
[issue #92540](https://github.com/anthropics/claude-code/issues/92540) (closed,
"not planned"), the tools the person's session named aren't in public docs: the
now/next/later priorities, children in `list_sessions` and the status buckets
couldn't be checked.

**Claude Code**

- **Projects** ([docs](https://code.claude.com/docs/en/claude-projects.md),
  beta since September): a coordinator conversation sends work to threads, which
  are cloud sessions, or offers Suggested threads for the person to start.
  - Each thread runs in its own sandbox on a new branch, opens one pull request
    and auto-fixes CI and review comments.
  - The Overview groups threads as Ready for review / Waiting on you (failed
    ones too) / Working / Landing / Idle / Resolved, with token use per thread.
  - At a 5-hour or weekly limit, a thread waits and by default carries on at the
    reset. Thread caps given in chat are "not a hard cap", and there's no budget
    per thread.
  - A thread's approval stays in that thread: telling the coordinator "proceed"
    doesn't unblock it.
- **Subagents** take `model`, `effort` and a worktree, nest 3 deep, and run up
  to 64 at once.
- **Agent teams** share a task list with dependencies, but get no worktrees, and
  each teammate's model is fixed when it starts.
- **`claude agents`** lists rows as Working / Needs input / Idle / Completed /
  Failed / Stopped, each with a line and a pull-request chip.
- Messages between sessions are read between tool calls, are marked as coming
  from another session, and can't approve anything
  ([docs](https://code.claude.com/docs/en/cross-session-messaging.md)).

**Others**

- **Devin.** A coordinator launches managed Devins, each with its own ACU limit
  and its own VM and pull request. It's woken, even asleep, when a child
  finishes or needs input, so it never polls. Children fold under their parent
  with their pull requests. A Needs-you card merges listed pull requests in
  order.
- **Capy's Captains.** A long-lived agent runs a crew of threads, 3 deep, each
  with its own model and a parallel or stacked branch.
  - Three ways to send: Steer / Interrupt / Queue.
  - A finished child's summary wakes the parent; progress doesn't.
  - A blocked child's question goes up, and the parent answers it or passes it
    to the person.
  - When credits run out, the setting is Ask / Ask before credits / Keep going.
- **Grok Build** (Cursor, renamed 30 Nov). A coordinator plans and delegates but
  writes no code, with a worker model and an effort per subagent, 5 deep. Work
  comes back as branches and stacked pull requests. Agent messages are labelled
  untrusted.
- **Codex.** `spawn_agent`, `send_message` (queues), `followup_task` (starts a
  turn, or interrupts), `wait_agent`. Per-child model and effort broke after
  GPT-5.6. There's no cap per child.
- **Factory Workstreams.** The orchestrator alone writes task states (todo / in
  progress / in review / done / canceled; there's no failed). A model change
  applies "from the next turn and to new agents". When usage runs out, agents
  fall back to a cheaper model or stop.
- **Orca.** `worker-start --model --effort --worktree`, with typed mail:
  `worker_done(succeeded|failed)`, `escalation`, `question`, `heartbeat`. A task
  graph with blocked and failed states and retries. A usage meter warns at 80%.
- **T3 Code.** `delegate_task` picks the child's provider, model, worktree or
  machine.
  - Queue vs Steer. A child never has more permissions than its parent, and Stop
    stops the children too.
  - A Lineage view.
  - The parent wakes on failed checks, conflicts or a drop from the merge
    queue.
  - A rate-limited thread offers "Resume at reset".
- **Copilot.** Mission control and Projects (preview). One branch and one pull
  request per task. Agent Merge fixes CI and conflicts until it merges. At a
  budget limit, everything that uses credits stops.
- **Amp Spaces.** A cloud machine per thread, with cost per thread. A message
  carries no files or commits.
- **Warp/Oz.** `/orchestrate` proposes the children and waits for approval. A
  durable inbox per agent, and a team spend cap. Cancelling the parent leaves
  its children running.
- **Conductor** (bought by Meta in November) had agents start and message
  workspaces, stacks, and resuming after a limit. **Jules** shuts down on 31
  December.

**What keeps coming back**

1. The lead proposes the batch and the person approves it once (Warp, Claude's
   Suggested threads, Devin's auto-approve switch).
2. A brief that holds everything, since a child sees none of the lead's history.
3. Model and effort per child, changeable from its next turn.
4. Three ways to send: queue, steer, interrupt. Agents' messages are marked and
   never approve anything.
5. Typed reports from a child (done, blocked, question, plan changed) wake the
   lead. Progress doesn't.
6. Status grouped by what the person must do, with Failed and Waiting on you as
   groups of their own.
7. Children folded under their lead with their pull requests, and a graph of
   what waits for what.
8. A question reaches the person directly. Telling the lead "proceed" is never
   the only way.
9. Landing is planned: stacked branches where children share files, a merge
   order, a Landing state.
10. A budget the app holds per child and per run. At a limit, pause and resume
    at the reset, each child from where it stopped.
11. Stopping the lead stops its children, and a run survives a restart.

**Pitfalls others hit**

- Going wide did worse than mostly serial work. Errors build up over a long run
  (Factory).
- Children editing the same files conflict (agent teams, with no worktrees).
- Steering a child directly leaves the lead's plan stale.
- Status lags; the lead stops early or does the work itself.
- Caps go unenforced (Codex), or block work they shouldn't (Cursor).
- Cancelling the parent leaves the children running (Warp). Children look done
  before their report arrives (T3).
- Waking an idle session costs a turn on its whole context
  ([Claude's costs doc](https://code.claude.com/docs/en/costs.md)).

## What Althar has today

```mermaid
flowchart LR
  P([The person])
  L[Lead's task]
  T1[Child task<br/>in a worktree]
  T2[Child task<br/>on a worker]
  H[Helpers<br/>in the lead's tree]
  N[[Needs you]]
  M[(main)]
  L -- "draft_task + propose_plan / start_task<br/>3 a turn, 10 ever, 25 s countdown each" --> T1
  L --> T2
  L -- start_helper --> H
  L -- "message_lead, now or after its turn" --> T1
  T1 -. "only failed, stopped by the person,<br/>or done with nothing changed" .-> L
  T2 -- "wait_for_person" --> N
  N --> P
  P -- "merge, on their word" --> M
  T1 -- "its own pull request" --> M
  T2 -- "its own pull request" --> M
```

**Starting.** Leads and the coordinator share one pool of tools.

- A lead drafts and plans tasks (`draft_task`, `propose_plan`) or starts small
  ones (`start_task`).
- A child gets its own lead model, effort and agent, its reviewer and preset, a
  worktree or Local, a worker (`runs_on`), the branch it works toward, and
  blockers (`waits_for`).
- `parent_task_id` records lineage. The parent's thread gets a "Started X" line
  and a chip; the child's card says "Started by…".
- A lead may start **3 a turn and 10 ever** (`LEAD_STARTS`,
  `packages/runtime/src/coordinator/coordinator.ts:162`). Each one goes through
  the 25-second countdown.

**Helpers** (`start_helper`) work inside the lead's own task: 4 at once, 50 per
task, an hour each. They're what the person's local subagents are.

**Messages.** `message_lead` reaches any task's lead, signed with the sender's
task.

- `now` interrupts the turn; otherwise it waits for the turn to end.
- It starts a stopped lead.

**Hearing back.** `Situations` tells a parent only when a child failed, was
stopped by the person, or settled with nothing changed
(`packages/runtime/src/workflow/tasks/situations.ts`).

- Nothing comes when a child finishes its step, is ready, or merges.
- `wait_for` wakes on a time, a pull request or checks, never on a task.
- A child's question goes to the person's Needs you. The lead can't answer it
  (`coordinator/passedAnswers.ts`).

**Steering.**

- `change_lead` changes a running child's model, effort or agent from its next
  turn, which the person's cloud sessions can't do.
- `stop_task`, `restart_task`, `compact_lead`, `move_to_front`.
- `change_part` moves a task to another worker or folder.

**Workers.** A worker's commits come back as a bundle at the end of every turn,
and before ship, merge or move. Work isn't lost when a box goes away, unlike a
reclaimed cloud container.

**Usage.**

- Plan usage is read for each account, and `list_models` gives each model's
  room.
- The project's usage setting (move, wait or ask; move by default) decides
  what happens when a limit hits. Move tries the agent's next account, then
  hands the step to a free agent as a stand-in until the reset.
- Each task's cost is in its snapshot. It isn't on cards, and children's cost
  isn't added into their parent's.

**Integration.**

- Stacking (`start_change` on another change) and `join_changes` work only
  inside one task. Nothing does this across tasks.
- `update_branch`, `resolve_conflicts`, `work_toward`, and the merge line.
- A child starts only from a branch that's on the remote
  (`workspace/projects/towards.ts`).
- Blockers clear only once the blocker merges.
- Every merge waits for the person's word.

**Already ahead of the person's setup:**

- a running child's model and effort change
- usage is read, so the lead needn't ask for the weekly percentage
- a limit moves work instead of stopping all of it
- a worker's work comes back every turn
- a child's question reaches the person directly
- messages are signed with the task they come from

## Gaps, by priority

### Runtime

**P0: a run can't happen without these.**

1. **The start cap.** "10 ever, 3 a turn" ends a 17-task run. Replace it with
   the person approving a batch (one card for the batch, not a 25-second
   countdown each) and a size they set for the run
   (`coordinator.ts:162`, `fanOut` at `:587`).
2. **Wake the lead on every typed report:** ready, asks, failed, held, plan
   changed, landed, merged. Progress doesn't wake it, and reports that arrive
   together wake it once. Add a task condition to `wait_for`. Today it's woken
   only on failed, stopped or unchanged (`situations.ts:126-137`).
3. **A child knows its lead.** The child's brief names who started it and how
   to report, by kind (done, asks, failed, plan changed). `read_task` and
   `list_tasks` show parent and children; `list_tasks` gets a parent filter and
   reads past 50.
4. **An integration branch across tasks.**
   - The lead makes its run's branch.
   - Children start from it, even before it's pushed: Althar pushes it first.
   - A blocker clears when it lands on that branch, not only when it merges to
     main.
   - The lead lands children onto it in order. That's a merge to a branch other
     than main; how much of it needs the person's word is an open question.

**P1: a run works, but badly, without these.**

5. **The lead answers a child's question, or passes it on.** Only the person can
   answer today. A question the child's brief covers goes to its lead first; the
   rest goes to Needs you. The person can always answer directly, from either
   place.
6. **Usage for a run.** Add children's cost and week share into the run's. Add a
   budget per run the app holds, beside the per-task caps the project's notes
   keep. When a plan runs out, one event to the lead (what's held, what moved)
   and one choice for the person.
7. **Stop and hold cascade.** Stopping or holding the lead asks what happens to
   its children: all of them, or leave them running.
8. **Checking a child's claim.** Before a child lands, build its branch merged
   onto the integration branch. `read_task_diff` is there already.

**P2: runs get easier with these.**

9. **The batch as a plan.** The lead proposes N tasks with briefs, models,
   places and waves on one card the person approves or trims.
10. **Goals for children** on the lead's word, so a child goes on over several
    turns.
11. **Throughput.** At most 16 agents run at once on one computer, so a run of
    20 needs workers. Pools are proposed in ADR-103.
12. **Nesting.** Whether a child may run children of its own (Claude 3 deep,
    Grok Build 5, Capy 3).

### Window

**P0**

1. **A place for the run.** The lead's task shows its children and where each
   stands, grouped by what the person must do (A, or B's dock). Today there's a
   chip per child in the thread, and a card each on the board.
2. **The board folds a run's children under their lead.** One card with its
   strip ("2 need you · 8 working") instead of 17 cards. The lab shows today's
   board but doesn't prototype the folded one.
3. **Needs you, for a run.** A child's question and a stopped child show both in
   the run's place and in Needs you, and can be answered from either.

**P1**

4. **Peek and steer a child without leaving the lead.** Its question, facts and
   what it said; a message after its turn or now; move it, stop it, open it.
5. **Usage meters with the run's share.** Out of usage as one decision, not a
   card per task.
6. **Landing.** The order onto the integration branch, landed with one press. A
   conflict names the two tasks and the file.

**P2**

7. **The plan in waves** (C) as a face for long runs.
8. **A child's report as a thread item of its own** in the lead's conversation
   (B), instead of "From the coordinator".

## Open questions

1. **Who lands onto the integration branch?** The lead on its own word inside
   the run, or the person each time? The project's notes keep merging on the
   person's word. Seventeen children make that seventeen presses, unless one
   press lands several ("Land these 2 in order").
2. **Do siblings talk to each other,** or does everything go through the lead?
3. **Helpers or tasks for shared-engine work?** The person used local subagents
   in one tree for files that must land together. Althar's helpers are that: one
   worktree, and the lead commits. Are they enough, or does that work want
   stacked child tasks?
4. **One card per run on the board,** or children as cards of their own?
5. **A run's budget:** in percent of a plan's week, in dollars, or both? At the
   budget: hold, ask, or move?
6. **Does the lead move with its run when usage runs out?** The lab assumes the
   project's "move" setting moves the lead too.
7. **Which direction?** A, B or C, or B's dock with A's face.
8. **How far may a lead change its children?** Their review, preset, or where
   they run, as it can change their model today?
9. **May a child start children of its own?**

## Files

| File | What it is |
|---|---|
| `main.tsx` | The page: the app with its services, and the lab's bar and keys |
| `state.ts` | What the bar picks, kept across reloads; what the address asks for comes first |
| `vite.config.ts` | The lab's server, and the seams that rewrite the task page as served |
| `world.ts` | The made-up workspace: project, board, threads, models, plan usage |
| `run.ts` | The run: its 20 tasks and helpers at each moment, usage, landing order |
| `acts.ts` | What the person's presses change, at once, until the moment changes |
| `Peek.tsx` | The shared parts: a task's mark, its peek, the meters, the out-of-usage decision, the landing line |
| `TasksFace.tsx`, `CrewDock.tsx`, `PlanFace.tsx` | Directions A, B and C |
| `report.tsx` | B's report line for a child's word in the lead's thread |
| `shots/` | Screenshots (ignored by git) |
