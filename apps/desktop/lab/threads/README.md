# Threads lab: a project tab of ongoing threads

A prototype of a view beside Tasks for ongoing threads of thought: the
launch, the brand, hiring, the company. Unlike tasks, they don't settle. They
sit idle most of the time, and you come back to them. A thread can still
start tasks, make artifacts and set up automations, as the coordinator does,
but it doesn't have to.

The lab is the whole desktop app in the browser, on made-up data. A few seams
in the source as it is served add the view to a project's header
(`vite.config.ts`). Each thread's conversation is the app's own: a task's
conversation in its aside form, with the real composer, model picker,
question card and working state.

```sh
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/threads/vite.config.ts   # http://localhost:6214
node lab/threads/shoot.mjs                                                              # screenshots into lab/threads/shots
```

The bar under the window: **A–D** pick the direction, **N** cycles how many
threads there are (a few, many, none yet), **T** switches to dark, **W**
narrows the window to the app's narrowest. Click a thread to open it. A task
it started opens from its chip. In A and B you can start a new thread.

## What others do

- **Claude Projects, redesigned (Sep 2026).** A project is "one ongoing
  conversation where Claude coordinates a stream of related work". The
  coordinator decides which messages become threads, and sees what threads
  report back rather than every step. An Overview pane groups threads by
  state: Ready for review, Waiting on you, Working, Landing, **Idle** and
  **Resolved**. A thread resolves when it's marked, or after a week with no
  activity, and can be reopened. Project memory lives in files every thread
  reads (`MEMORY.md`). In classic Projects, each chat starts fresh and shares
  only the project's knowledge.
- **Capy: Captains.** A captain is "a long-lived agent that runs other
  threads for you", one per area. It keeps `NOTES.md` (its plan) so it
  "continues where it stopped". It sleeps between turns, and its crew,
  timers or automations wake it. Thread states are Working, Waiting, Failed
  and **Idle** (with the time since), plus a separate Needs you flag. A
  Settled section moves back up when something happens.
- **T3 Code.** Its sidebar is an inbox of active threads. Settled ones sit
  below, auto-settled after days of quiet or once their PR merges, and new
  activity brings them back to the top. Threads can be snoozed (they come
  back early if they ask something) or archived (which stops their
  schedules).
- **Orca.** A feed of agents across worktrees: finished turns, blocked
  agents, a preview of each one's latest reply. There's no long-lived thread
  and no summary of where things stand.
- **Elsewhere, for "where it's at".** Linear's project updates: a health
  value plus a short update, the latest on the overview, which an agent can
  draft from what changed. Basecamp's hill charts (figuring out, then
  executing) and its automatic check-ins. Devin's sessions sleep rather than
  end.

## What Althar has already

- **The coordinator:** one per project and always on. It answers questions
  itself and turns changes into tasks on the board.
- **Asides, on Scratch.** An aside is a task with a conversation and a copy
  of the default branch, and nothing else. It is kept off the board, has the
  coordinator's tools, and its turns are signed Coordinator. It is cleared
  rather than settled, and asides left a week fold into "N older". It never
  counts as work or as needing you. It becomes a task once it takes a
  worktree or an output. The 13 October note puts this as "a temporary chat
  is the lightest form" of a task.
- **Automations** start a task on a schedule. **Goals** belong to a task.

So the cheapest thread is **an aside that is kept**: the same object on a
third shelf beside Scratch and the board. It's never cleared by age, and
adds three things: a line of where it's at, kept by its agent; a standing
(working, needs you, idle, resting); and an automation that wakes it with a
message instead of starting a task.

```mermaid
flowchart LR
  P[Project] --> C[Coordinator]
  P --> B[Board: tasks]
  P --> T[Threads: kept asides]
  C -- starts --> B
  C -- "opens / files into (C)" --> T
  T -- starts --> B
  T -- makes --> A[Artifacts]
  T -- sets up --> W[Automations]
  W -- "wakes (new)" --> T
  T -- "reports (C)" --> C
```

## The directions

- **A. Threads.** A list, after Claude's project chats and T3's inbox. What
  needs you and what's working go first, then the rest by their last word.
  Threads quiet for two weeks fold under Resting. Under each name is its
  line: what waits on you, what it's doing, or where it's at, plus what it
  has under way (a running task, when it wakes). Write at the top to start
  one. Open one and it takes the view, with where it's at in one line over
  its conversation (open that line for next, decided and open). Threads are
  peers of the coordinator, each with its tools.
- **B. Captains.** After Capy. A few long-lived agents, each named by the
  area it looks after, as cards. Its standing reads Needs you, At work, or
  Asleep for so long. The card shows its notes (now, next) and its crew and
  rhythm: the tasks it started, and when it wakes. The coordinator is the
  first card ("Leads the board, in Tasks"). Open a captain and it takes the
  view like the home does: its conversation, with its notes beside it
  (where it's at, next, decided, open, its crew, its rhythm, what it made).
  New captains are made by area.
- **C. The coordinator's threads.** After Claude's redesigned Projects. The
  view is the project's home, the same coordinator conversation as in Tasks,
  with a board of threads where the board of tasks is. The real board,
  lanes and all: Idle where Up next is, then Working, Needs you, and Resting
  where Settled is. You talk to the coordinator. It puts what's worth
  keeping in a thread and hears what threads report, so "what's new?" is
  answered from all of them. Open a thread and it takes the board's place,
  so you can look in or talk to it directly. This is the closest to "the
  same coordinator, a different paradigm".
- **D. Where things are.** State first, talk second, after Linear's updates
  and Basecamp's check-ins. The tab (Project) is one document. At the top is
  what changed since you last looked. Then each thread's entry: where it's
  at, what needs you, what's next, what's open, what it started. Threads at
  rest get a line each at the foot. Open one and its page shows first:
  where it's at (which you can correct in place, and its agent reads),
  next, decided, open, what it started, and what it said before, so you can
  see how it moved. Its conversation is a switch away, and what you write
  under the page goes there.

## Rough cost to build

- **The core, for all four:** a `threads` shelf for kept asides; standing
  worked out from the session and open calls; where it's at, written by a
  tool the thread's agent calls after a turn; the view in the header; and
  threads in Needs you when a call of theirs waits. Medium.
- **A:** small on top of the core.
- **B:** areas, a mark and structured notes per thread; a crew from the
  tasks a thread started (tasks already record where they came from).
  Medium.
- **C:** the coordinator hears threads' reports (a follow-up when a
  thread's turn ends) and routes to an existing thread. That changes its
  brief and tools. Medium to large.
- **D:** a structured page with its history, and a catch-up since you last
  looked (the home already keeps when you looked). Medium.

## Open questions

1. **One front door or many?** The coordinator routes everything (C), or
   threads are peers you talk to directly (A, B, D)?
2. **Is a thread a kept aside?** That means the same object on its own
   shelf, made a task the same way. Or is it something new?
3. **Who keeps "where it's at"?** The agent after every turn, only when it
   changes, or the person too (as D lets you)?
4. **Does a thread rest by itself?** Claude resolves after a week, and T3
   and Capy settle after a few days. The lab rests threads after two quiet
   weeks, and anything new brings them back.
5. **Does a thread have code?** Asides get a copy of the default branch. A
   marketing thread may need none, but making artifacts needs somewhere to
   put them.
6. **Waking:** should an automation be able to message a thread (every
   Friday at 9:00) rather than start a task?
7. **Needs you and the home:** asides are left out today. A thread waiting
   on your pick probably shouldn't be.
8. **What's it called?** Threads, Captains or Project. And does keeping an
   aside turn it into a thread?
