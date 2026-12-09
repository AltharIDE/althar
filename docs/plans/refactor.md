# Refactor

> **Temporary.** Where Althar's code hurts as it has grown, and the order in
> which the refactors pay for each other. Delete this file when the last phase
> ships, and keep the rules that lasted in ARCHITECTURE.md, AGENTS.md and the
> decisions they amend.

Proposed on 25 November 2026, from a read of main at 7d65412: the import graph
of every package, 912 commits of history (churn, what changes together, what
the fixes touched), the last week of CI through the Actions API, and the
decisions in `docs/decisions`. An independent review then tried to prove it
wrong, and its findings that held are folded in.

## Where it hurts

Six causes explain most of the pain. Each is measured below, and each measure
is a baseline that may only fall (`.github/measures.json`).

1. **Every feature goes through the same few files.** The contract
   (`packages/contracts/src/protocol/api.ts`, 6,901 lines) is in 27% of all commits, and
   the runtime's `api/api.ts` and `queries.ts` sit beside it. One new call needed
   seven edits across the seam, five of them mechanical: a stub line in two
   test files, a `vi.fn` in the desktop's fake client, a copied member in the
   desktop's client. Any two migrations in flight conflicted, on the tail of
   `migrations/index.ts`, `checksums.ts` and one line of `schema.sql`: 36
   migration pull requests since 1 November.
2. **State has no owner.** The lifecycles are written down in `@althar/domain`
   and nothing holds the code to them: 7 of the 13 `transition()` calls pass a
   literal starting state, so the check can't fail. A node attempt's state is
   written from 24 places, an attention request's from 20 and a task's from 12.
   `records.change()` is a blind UPDATE with 242 callers. SQL sits in 145 of the
   runtime's 318 modules, and 372 `json_extract` calls read state kept in JSON.
3. **Work reacts through an in-memory bus, and nothing can wait for it.** A
   follow-up to a change rides on `Live`, so a crash between the change and the
   reaction loses it, and a test can only poll for it. 17 of the 18 commits that
   fixed flaky tests also fixed product code: most flakes are real races. 2,647
   runtime tests run on real time, against 469 on the test clock.
4. **Files were split by size, not by responsibility.** The 21 November split
   of Runs, Changes and Sessions, done to pass the size gate, left re-export
   stubs that built a 32-module import cycle. Counting value imports, the
   runtime had cycles of 28, 8, 6 and 3 modules, and nothing checked cycles or
   the direction of imports.
5. **Knowledge sits in the wrong layer, and is copied.** The runtime compares
   code-host names 58 times and agent ids 53 times, and builds each host's REST
   and GraphQL by hand. The fake agent matches the runtime's brief wording. A
   race fix (`cb1d6b08`) reached the task's composer and not `ProjectView`'s
   copy of it.
6. **What ships isn't checked before it ships.** Releases that don't match
   connect, and decoding breaks both ways: on 20 November a thread item's
   `role` went from four values to six, which every older client fails to read,
   while `API_VERSION` has never moved. 16 of 17 post-merge failures were one
   gate that ran only after merge, the contract's branch coverage, which kept
   main red for about 45 hours from 22 to 24 November. Quarantine had no owner
   and no end.

## Phases

Sizes are effort, not dates: S is days, M a week or two, L several weeks. Every
item leaves no re-export stub and no bag of dependencies behind; says in
AGENTS.md or its area's ARCHITECTURE.md how to do it the new way, so the agents
writing most of the code don't rebuild the old shape; moves its measure and
lowers the baseline; and amends the decision it changes, with a dated entry.

### Phase 0: guard the wire and stop paying the tax

Guard the wire and remove the busywork that made every later step expensive.

- **0.1 Every gate before merge (S).** Each package a ready pull request changes
  that gates on coverage measures it there; since #1243 the queue runs only what
  its entries could break together, and post-merge measures every package. The
  guards that read one file at a time are lint rules (`althar/test-time`,
  `althar/spec-time`, `althar/system-keys`, `althar/no-future-dates`), and test
  durations come from the newest post-merge run instead of a hand-kept file.
- **0.2 Quarantine with an owner and an end (S).** A quarantine lasts seven
  days from its issue, or until the test fails both attempts twice in a day;
  then it is `broken`, skipped on pull requests and in the queue, run every
  night and listed on every summary, with the owner written on its issue. Only
  an issue CI filed quarantines.
- **0.3 A snapshot of the wire (M).** `packages/contracts/api.schema.json`
  holds every call's payload, success and error, its lane and whether a socket
  may call it, and a test fails on a diff nobody regenerated. Clients read a
  newer workspace's unknown members (an open role, open watch and attention events,
  unknown thread items left out) where they failed before. The phone's own
  repository checks itself against althar's main every night.
- **0.4 Counts that only fall (S).** `.github/measures.json`, checked against
  main's on every pull request and group (in `numbers`).
- **0.5 Migrations that don't collide (S).** Found by their file names, with
  main's held to main's byte for byte by `numbers`, and `schema.sql` sorted by
  table, one column a line.
- **0.6 Stubs that don't list every call (S).** The contract's and the desktop
  client's test handlers, and the desktop's fake client, answer any call they
  aren't given.
- **0.7 Untie the runtime's cycles (S).** Imports from the file that makes each
  name, type imports marked, and the helpers that kept imports pointing up moved
  down; `import/no-cycle` and `althar/exported-where-made` keep it so.
- **0.8 Layers as a table (M).** `packages/runtime/layers.js` places every
  module in one of eight layers, and `althar/layers` refuses an import up them
  and a module it doesn't place.
- **0.9 A size gate that doesn't force bad splits (S).** `queries.ts` is left
  out until 1.4, and the gate's message points at the layers.
- **0.10 What the review found (S).** The lead-switch fix in `ProjectView`, the
  two calls the socket list named that don't exist, the `once()` that did
  nothing, and one word, Needs you, for a task that needs the person.

### Phase 1: break the hubs up by area

- **1.1 The contract by area, mechanically (M).** Each area's schemas and group in `packages/contracts/src/api/<area>.ts`,
  what two areas share in `shared.ts`, and the barrel as before. The snapshot
  is byte for byte the same before and after.
- **1.2 Rules declared on the RPC (M, medium risk).** Who may call each RPC, and
  on which lane, is declared on it, replacing the allowlist, `BEHIND_CALLS`, the
  payload sniffing and the checks inside handlers. Its own pull request,
  because it changes authority. Landed: `call`, `command` and `stream` take
  each call's rules (`socket`, `admin`, `lane`), the middleware holds every
  call to them, and the snapshot records them; no call's rules changed. A
  socket's code-host-only checks stay in their handlers, as they depend on the
  store and on the sign-ins a connection started.
- **1.3 Handlers by area (M).** Each area's handlers in `packages/runtime/src/api/<area>.ts`,
  taking only the services they use, on a small kit of what several share;
  `api/api.ts` composes them and checks the whole with `satisfies ApiHandlers`.
- **1.4 Queries by screen (M, medium risk).** Items, thread, board, workspace,
  standing and feed, behind the same service, with one watcher that writes
  cards. Landed: each screen's reads a module of `packages/runtime/src/read/queries/`
  on a kit of what several share, which `queries.ts` composes, under the size
  gate like every other file.
- **1.5 Screen reads off the main thread (M, high risk).** To the read workers,
  with an eye on their 32-job queue. Its own item, because it changes timing.
  Landed, its first slice: one way a read says it may go there, `onReaders`
  (`queries/kit.ts`), on a client the store makes from the writer's
  (`Database.ReadLane.client`): a statement outside a transaction goes to the
  read-only worker `ReadPriority` names, and a transaction, with every
  statement in it, to the writer. The screens' reads take it: a task's thread
  and the coordinator's, their items, output and documents, the board and its
  older settled cards, the workspace and the projects, the tasks, a card, and the
  code a thread names, its diffs, findings and line comments; and so does the
  card watcher, whose cards they wait for. A full lane no longer refuses a
  statement as busy: past 32 it waits for room, in order, and never runs on
  the writer. A store in memory has no readers, so its reads run on the
  writer with `query_only` on, and every test that reads a screen fails one
  that writes. The timing: a read after a command sees what it did, as a
  command answers once committed; a read during a write sees what was
  committed before it, where it used to wait for the write, and the feed says
  to read again, now only once a write is committed (`Ledger.listen` wakes
  after the commit, never for one rolled back). A read under way is shared
  by where the readers see the store stand (`ReadLane.version`), on its own
  lane, and an answer's feed position is checked on the readers, so neither
  waits for a write; a thread's gallery is kept on the writer only where it
  is behind its reports. On the writer stay, each saying why: the change feed
  and what Nudges counts, which have nothing new until a write commits, and
  the line comments a message keeps as it is sent; their count is a measure.
  Improved on the way: a lane sends its worker up to eight statements at
  once, which it reads one after another without waiting for the runtime's
  thread between them; a reader keeps 2,000 prepared statements, the one used
  longest ago going first, where it kept 64, the oldest made going first; it
  waits for a lock as long as the writer, where it gave up at 100 ms; the
  readers close after the writer again; and the log says when a read waited
  a quarter of a second or more for room, and when a worker stopped under its
  reads. On a store of 30 tasks, its cards worked out on every read, a board
  read took 78 ms (128 sending one at a time, 85 keeping 64 statements, 88 on
  the writer) and a thread 18 (12 on the writer); with the runtime's thread
  kept 80% busy, a board took 177 ms (750 one at a time, 96 on the writer,
  which held the thread throughout) and a thread 95 (14). Left: what a
  screen's read reads through another service runs on the writer, as each
  service holds its own client, and waits for a write under way: a card
  worked out afresh reads through Changes (conflicts, fixes, what is in the
  person's hands) and Busy, and a thread and the coordinator's through
  Sessions (`placement`, `retryable`), Coordinator and Changes; a kept card
  doesn't. Moving them needs each method checked for what it writes outside a
  transaction, and several swallow a failure (`orElseSucceed`), so one missed
  would show a wrong card rather than fail; a service's own run helpers
  provide the writer again under any one moved. A read that is mostly one
  statement after another (a thread) takes a turn of the runtime's thread for
  each, so it is slower while that thread is busy, where the writer answered
  it at once but held the thread: fewer, larger statements would help. A
  statement whose reader gave up still runs once sent, and a slow one holds
  its lane, though only its lane, where on the writer it held every call;
  stopping a worker whose running statement's reader gave up, with others
  behind it, would free it. The by-hand responsiveness run should time it all
  on a store of the person's size. The coordinator's `list_tasks` and
  `read_task` still read pull requests on the writer.
- **1.6 A desktop client derived from the RPC groups (M).** Hand-written code
  stays for the half-dozen calls that combine others; one feature at a time.
  Landed: the client makes a method of every call from the contract, and every
  feature calls the made methods with the contract's payload, a default the
  contract leaves optional said at the call (the board's and the workspace's
  `cached`). Twelve stay written by hand, each doing more than pass its payload
  on: reading a thread's items in batches, two reads a signal gives up on
  (search, and what a place takes on disk), four that answer with part of what
  the runtime does (making an automation, older settled tasks, an agent's
  accounts found, the note to merge a pull request in), a permission's answer,
  which goes through main where main answers them, the change feed's and a
  terminal's streams, and what isn't a call (`behind`, `close`).
- **1.7 Config by area, and a Host port (M).** The desktop's runtime host gets a
  small facade instead of reading internal services, and the CLI moves onto the
  API. Landed: `@althar/runtime/host` (`startHost` and its `Host`) is how the
  desktop's utility process, the Linux workspace and the CLI start the runtime and
  reach it, with the reads a host makes for itself in the runtime
  (`hostReads.ts`); the main entry keeps what a host gives it, and no service.
  The CLI's own task is a client of the API over a port with the window's role,
  so it does what the window does, on purpose (apps/cli/ARCHITECTURE.md):
  `/model` for the next turn, `/stop` pausing the goal, `/agent` as the
  person's switch, messages and `/goal` as the window's, errors as
  `reason: words`, and a question, a checkout or a stuck step answered in the
  window. Its printer reads what the API sends, in the order it came, from a
  watch that comes back when it breaks. `RuntimeOptions` is the sum of one
  interface per area of the layer table, each with the options its modules
  read; modules still read it whole.
- **1.8 One conversation model in the window (M).** The task, the coordinator
  and the artifact room share one view model, so a fix lands once. Landed:
  `apps/desktop/src/renderer/shared/conversation/`, which a task's thread (and
  so an aside's and an artifact's chat) and the coordinator's stand on:
  `useConversation` reads the thread and makes what the person does in it,
  sending, the queue, trying again, compacting, moving the lead and handing it
  over, and the cards an agent leaves in its thread;
  `useLead` keeps who leads, as the picker says it, the switch's race
  (`cb1d6b08`) among it; `useComposer` sends what a composer holds and gives
  back what Althar doesn't take, an artifact's first words too. Each screen
  gives it what differs (where its thread is kept, what a rewrite does, what
  it hears of its own) and keeps its own presses, an interrupt among them so
  the lint reads what each shows, on `usePress` with the conversation's parts
  and in its order. Where the copies had drifted, the fixed one was
  taken: the coordinator now spends a stale pick, holds a pick until the
  newest read of its thread lands, shows Try again on its way, and its
  presses stay under way until a read after them shows; an artifact's first
  words carry the pictures of the parts pointed at. Eleven presses that
  waited, written twice, are written once.
- **1.9 One way to show a press at once (S).** `useTask.act` as one primitive;
  one hook for the 14 setting hooks; `althar/press-at-once` over `.ts` hooks.
- **1.10 Boundaries in the window and the kit (S).** A boundary lint for
  features and the kit's layers, the kit's subpath exports, and unused kit code
  removed.

### Phase 2: give state an owner

Its first slices start beside Phase 1.

- **2.1 Background work with a handle (L).** Every loop and fork registers by
  name and runs on Clock-driven schedules, starting as a thin registry that
  changes no behaviour. Tests get `settle()` and `tick(name)`, then a runtime
  test kit replaces module-level recorders, `process.env` writes and
  synchronous git. This takes over Phase 4 of [Tests that hold](tests-that-hold.md).
  Landed, its first slice: the thin registry (`packages/runtime/src/kit/background/background.ts`),
  each runtime's own, through which 37 loops of 25 modules start by name, forked
  in the scope they were, failing and stopping as they did: those on a timer
  (`every`, on the Clock) and those that wait on a queue, the record or a stream
  (`run`). Each marks its rounds: a stream's loop, each event it handles; a woken
  loop, from the moment it gathers in. What a round hands to a fiber of its own
  goes through `fork` where it ends by itself (a settled task's stop, a stall's
  action, the end of a review after a merge). `settle()` and `tick(name)` are in
  the runtime's `tests/support/support.ts`: they wait on the registry, not the clock, and
  give up by the test's own time. Two tests that slept a second for a loop tick it
  instead. Forks that don't start by name are a measure. Left: the plans'
  countdown, the usage-limit holds and the host's pressure, whose rounds have to
  be told from their waits first; what each request, session and launch's start
  forks for itself, and what a round forks deeper down, which `settle` doesn't
  wait for (136 forks in all); and the test kit.
- **2.2 Durable reactions (L).** Follow-ups written in the same transaction as
  the change, as an outbox on `work_items` or cursors over `record_events`;
  `Live` goes back to streaming the window. First: the reaction to a turn's end.
  Landed, its first slice: what follows a turn's end, on an outbox on
  `work_items` (`packages/runtime/src/store/records/followUps.ts`). An outbox rather than
  cursors, for three reasons: `work_items` is the outbox 07 describes already,
  with the states, the holder and the attempts a follow-up needs, so nothing
  had to be migrated; a turn's end is given to its reactions only once all of
  its end is done (an account's limit kept, the thread's notices written),
  which a cursor woken by the record growing would read before; and a launch
  tells its own follow-ups from an earlier one's by who holds them, as
  `outward.ts` tells its actions. A turn's end is owed in the transaction that
  records it (`sessions/turns/turns.ts`), one work item each, and given as Live says
  the turn ended to each reaction as work of its own by name, one after
  another: Runs checking a step for its report, Changes looking at a lead's
  conflict round, its checks, what it committed and its branches, a helper's
  result going to its lead, the review after a merge, and the coordinator told
  of a draft with no plan. It is done once all of them, and the work each
  hands on (`later`), are over; a launch that stopped first leaves it owed,
  and the next gives it again (`afterRestart`), where each does only what a
  restart doesn't carry on already and what is safe twice: a quick task's
  first write branched, a lead's commits held and pushed and its branches
  followed, a helper's result brought to its lead. Runs, Changes and Helpers
  still hear sessions, the person and the connection on Live, so FollowUps
  runs that loop of theirs (`among`), and a turn's end runs as the loop hears
  it, the order their one stream kept, though two turns' ends may be given in
  one order and said in the other; should the loop end, what waits for its
  place goes on in the order given. What an earlier launch owed goes first,
  before anything of the new launch for that module. Tests end a turn no
  agent ran with `endTurn` and settle.
  Its second slice: an end of three kinds, each a work item of its own kind
  read back by it, which a reaction names as it listens (`after`) and is
  given alone. A session's end is owed in the transaction that records it
  (`sessionConnections.ts`) and given as Live says it: Runs checks the step
  whose agent went, in its place among what its loop still hears; Changes
  settles a conflict round, asks a lead gone about its checks, and pushes and
  holds what it committed; Helpers fails a helper whose agent went and tells
  its lead. After a restart Runs looks for a quick task's first write,
  Changes pushes, holds and follows branches, and Helpers does nothing, a
  helper at work being carried on as Althar starts. Changes and Helpers heard
  nothing else on Live, so their loops went. The person's answer to a call
  its agent set aside is owed in the answer's transaction
  (`Permissions.answer`), and its lead told it (`Situations.answered`),
  keyed by the call so that told twice it goes once; after a restart it is
  only queued, for what carries the lead on. Situations' loop went too. The
  coordinator's drafts with no plan are read from the store when its turn's
  end is given again (`draftedIn`: the tasks asked for in the words the turn
  read, made while it ran), the news queued rather than starting its agent,
  and keyed by the turn. What is done is swept a week after
  (`FollowUps.sweep`). On the way: a reaction that failed, or the work it
  handed on, failing to FollowUps rather than caught where it was, as all
  but Changes' parts now do, is kept on its work item (`last_error`) and
  logged with the follow-up and its thread; a restart says in one line
  what it gave again, and warns of each it couldn't read; and three loops
  that woke for every event on Live, each message's every streamed growth
  among them, are gone: Live's listeners went from 10 to 7, a count that
  only falls.
  Its third slice: what only Runs still took from Live. The person's words
  are owed in the transaction that accepts them (`Sessions.send`), by their
  input, and the start of a turn that carries them in the one that records
  its prompt sent (`sessions/turns/turns.ts`), by its turn, in one step with what
  it gives that nothing interrupts, only while the turn still runs; one
  over or stopped by then is done with nothing given (`forgo`). Their word
  is only what they sent from a window or a paired device (`personsWord`):
  a socket's message, shown in the thread, answers nothing, as it did
  before. Each is an end of its own kind, given to Runs with turns' and
  sessions' ends, one at a time in the order they came: the words close a
  waiting lead's card, answering the calls open as they were sent, and
  release its wait on something outside; the turn carries its step on.
  After a restart the words do the same, which is safe twice, and a turn
  they started that Althar's stop cut short before its step went on has
  that step carried on as a restart carries on one at work, once it has a
  place: only where its session ended as the runtime closed, or was found
  live after a crash, never where the person stopped it. The connection, a fresh reading of an account's plan and an agent
  trying its service again mid-turn are what happens now: none is in the
  record, and what waits for them is looked at again as Althar starts, so
  nothing is owed; Runs hears them in its stall watch's loop, its one on
  Live. So Runs' `among` went, and with it FollowUps' places among what a
  module hears, which no module needs now: each reaction goes in the order
  given. Live's listeners went from 7 to 6. Busy's end of a session that
  waited for a place is a reaction too (`Busy.sessionEnded`): a restart
  that came before it was done started again the agent the person had
  stopped, `restored` reading the wait left on its thread as one Althar's
  stop cut short. Now, given again, it lets that wait go where no session
  came on the thread since; `restored` leaves a thread whose session's end
  is still owed, read once a look through the index of what is claimed;
  and an end as the runtime closes owes nothing, as a restart carries it
  on itself. The coordinator's card for a draft whose
  plan never came was posted with the draft already, outside its
  transaction: it is posted in the transaction that makes the draft now
  (`card`), once however often its command is given, so a restart has it
  whatever became of its turn's end, which only reads it again. And a `run`
  loop takes from its queue through the registry (`loop.take`), which marks
  what it took in the step that takes it: `settle` never finds a loop idle
  with work waiting in its queue, or taken and not yet in its round. The
  seven loops that took from a queue do; FollowUps still forks each end by name,
  as its order, not to avoid the gap. Left: a call closed other than one
  set aside and answered, which owes nothing; a turn a stop cut short,
  which owes nothing, so Changes' hold and push at launch
  (`holdAfterRestart`, `pushNow`) stay; Stalls, with what Runs looks at
  now, Busy's wake, Overlaps, the coordinator's live drafts and the wait on
  a review's turn, which read Live as what happens now, and stay; and a
  loop woken by the record growing (the ledger's `listen`) or by a stream,
  whose wake `settle` doesn't see until its round begins.
  Its fourth slice: those loops take their wake through the registry too.
  The ledger gives each listener a queue it offers a wake to as what grew
  the record commits, and Live and the sign-ins say each event to each
  listener's own queue (`kit/background/listeners.ts`), offered to all
  before any is woken, rather than through a PubSub, which hands what it
  publishes straight to a fiber waiting on it, out of the registry's sight
  until that fiber runs. A loop takes the record's wake with `loop.listen`
  and each event it hears with `loop.stream`, a round each, as it takes
  from a queue with `loop.take`, so from the moment a wake comes to the end
  of the round it starts, `settle` waits. Eleven loops do: the
  coordinator's drafts and its drafts discarded, Overlaps, Stalls, Busy's
  hearing, the models' and usage data's sign-ins, usage data's and Nudges'
  reads of the record, the card watcher, woken by the record or a card
  asked for, and the relay's renewal, which took from its queue past the
  registry; and an overlap's look is forked by name, so what an edit
  starts is waited for too. Each has a test that settles with every round
  but a timer's begun late (`late`), as on a busy machine, which fails
  without it. A loop whose first round comes before it waits makes its
  queue its own first (`claim`), so what comes during that round counts,
  and the card watcher's back-off after a round that failed rests
  (`rest`), settled though the record grows meanwhile. The
  registry sees a wake only once it is offered: what comes from outside, a
  relay's message on its socket, an agent's on its pipe or a sign-in
  check's process, is under way before then, and a test waits until it
  is. Left: the forks that don't start by name, the plans' countdown and
  the usage-limit holds among them, whose waits `settle` doesn't see; and
  a timer's wake, between its sleep and its round, which a test ticks
  rather than moving the clock.
- **2.3 One writer per aggregate (L).** One helper, extracted from the guarded
  transitions already in Plans, Reviews, IssueDrafts and IssueChanges and the
  worker ledger's fenced compare-and-set. Each aggregate's module alone writes
  its status, from the domain lifecycles, with the fact in the same statement
  and rows decoded with schemas. Illegal edges are logged for a release before
  they are refused. In order: node attempts, tasks, runs, attention requests.
  Landed, its first slice: the helper, `move` (`packages/runtime/src/store/records/records.ts`),
  which moves a row's state from where its caller needs it to stand, or from
  wherever it stands, with what else changes and its next revision, in one
  statement, each edge checked against its lifecycle in `@althar/domain`; one
  the lifecycle forbids is logged, with where the row stood and whose move it
  was, and made all the same. Issue changes move through it, along a lifecycle
  the domain now draws as doc 06 says it. A node attempt's state is written only
  by `nodeAttempts.ts`, which admits an attempt and moves it from where it really
  stands: its 27 writers call it, each naming itself, and their measure is 1.
  Its second slice: a task's, a run's and an attention request's state are
  written only by their modules, `taskStates.ts`, `runStates.ts` and
  `attentionRequests.ts`, each moving its row from where it really stands: the
  tasks' 12 writers, the runs' 6 and the calls' 20 call them, each naming
  itself, and their measures are 1, 1 and 2 (runs' is new). Those that checked a
  literal starting state, which could never refuse, move from where the row
  stands; abandoning and reopening a task still refuse what the lifecycle
  forbids from where it stands, before anything moves. The domain draws an
  attention request's lifecycle, as doc 01's lifetimes say it, and doc 05 draws
  it too. The calls' other writer withdraws an undone turn's calls in one UPDATE
  that moves no revision (`sessions/turns/undo.ts`), which `move` would.
  Its third slice decided each edge the code took that a lifecycle forbade:
  the doc follows the code where it is a real flow, and of the two that only
  a race took, one is fixed and the other could never happen. `move` now
  refuses what a lifecycle forbids under the tests, as a defect that names
  the edge and whose move it was (`ForbiddenMove`), so a move nobody drew
  fails the test that makes it rather than drifting. However it is caught,
  and on whatever fiber, `move` tells it to a list the tests' shared setup
  reads, which fails the test that made one once it ends, naming the edge
  and whose move it was; a test that refuses one on purpose takes it
  (`takeRefused`). Where it matters for what runs next, the catches that keep
  a failure to where it happened let it through too (`refusedOr`):
  `contained`, FollowUps' reactions, a step's starts, hand-overs and
  publishing that would ask the person instead, and Reviews' startup. In a
  release it is logged as an error and made all the same,
  so an edge nobody foresaw never breaks the person's work. The tests'
  shared setup says to refuse (`ALTHAR_REFUSE_FORBIDDEN_MOVES`, read by
  `RefuseForbidden` in `records.ts`); a runtime started as a release
  (`release`) never does, whatever the environment says, and the packaged
  desktop app, the host's entry and the command line start theirs so. A
  lifecycle says where its rows are made, too (`starts`). What was decided:
  - **Node attempts**: the domain and doc 05 draw, each with what Althar does
    there, admitted to held (a step that waits before it starts, for a place,
    its checkout or a reset); held to admitted (a held step given its place);
    waiting_attention to held (one answered, or stopped by a restart, that
    waits for a place or a reset); admitted or held to waiting_attention (one
    that couldn't start, or held and not handed on, asks the person); failed
    to waiting_attention (its hand-over failed to carry on, the one move out
    of an end, made one way whoever asks the person, `reopenAttempt`: its end
    and its node's taken back, unless another attempt took its place);
    running, waiting_attention or held to cancelled (a stop, an
    unstart, a removal, a skip or a Ship ends it at once, in the transaction
    that decides it, without `cancelling`); admitted, waiting_attention or
    held to failed (a review handed over, or publishing tried again);
    admitted or waiting_attention to succeeded (its report kept before it
    ran, or while it waits on the person); and an attempt made `admitted`,
    besides `ready`, which nothing writes yet. Where the doc named another
    state for the same meaning, it now says what the code does and why: a
    hand-over the doc ended `superseded` the code ends `failed`, as the
    attempt's node, which has no `superseded`, and a new attempt takes over;
    a lead's step handed over goes on in the same attempt; nothing writes
    `superseded` yet. The sweeps of a stop, an unstart, a removal and a Ship
    still name `ready`, `verifying`, `uncertain` and `reconciling`, which
    nothing writes, so no edge from those to `cancelled` is drawn: one taken
    would fail the tests.
  - **Attention requests**: answered to open, a stuck call whose answer
    failed to carry on, open again to answer anew (`runRecovery.reopenStuck`),
    the one way back from an end, which doc 05 says beside doc 01's
    lifetimes.
  - **Tasks and runs**: a task is made `open`, besides a draft, where it is
    asked for with no plan to wait for, as a review, or brought in; a run is
    made `running`, besides `admitted`, which nothing writes yet.
  - **A task settled from a draft**, only by a race, is fixed: settling a
    merged task moves it only from open or abandoned, as it read it before
    git's work (`moveTaskFrom`), so one reopened as a draft meanwhile is left
    a draft, and the next settle, as a run of it ends, reads it again; one
    abandoned meanwhile is done all the same; one settled meanwhile is
    settled once; and one whose round of work opened meanwhile, read again
    where it moves, is left for that round to settle. `leadTools.test.ts`
    holds settle's git while the task moves.
  - **An answered call withdrawn at startup** could never happen: the
    withdrawal in `Permissions.layer` of the calls an earlier launch set
    aside never found one, since Permissions needs Instance, and building
    Instance reconciles the earlier launch first, which withdraws every open
    permission call and cancels every open request (`reconcile.ts`); and
    nothing answers a call before the layers are built. The block is gone,
    reconcile being the one place that does it, and the restart test covers
    a call set aside too. Nothing a person sees changed.
  - **On the way**: asking the person about a step moves its attempt only
    from admitted, running, held or waiting, or reopens one a hand-over
    ended, and asks nothing where it can't, as where a review's new attempt
    took over; reopening moves the node back only from failed; and a
    hand-over's end leaves an attempt a stop cut short as it is. Doc 05 says
    which drawn states nothing writes yet: `ready`, `verifying`,
    `cancelling`, `uncertain`, `reconciling` and `superseded` for an
    attempt, `admitted` for a run, and `expired` for a call.

  Run with forbidden moves refused, the 33 files of the runtime's tests that
  move these rows most take no edge beyond these, nor do the apps' tests
  that run a real runtime (the command line's local and workers, the
  desktop's client and its home's pictures, the host's workspace and workers).
  Once every refusal failed its test however it was caught, 41 files across
  runs, reviews, helpers, Ship, changes, FollowUps, the coordinator and
  situations took none either. CI's whole run is the rest's check.
  Its fourth slice finishes it. A plan's, a review draft's and an issue
  draft's state each have a lifecycle in `@althar/domain`, drawn from what the
  code does (`planLifecycle`, `reviewDraftLifecycle`, `issueDraftLifecycle`),
  and a writer of their own in `store/records`: `planStates.ts`,
  `reviewDraftStates.ts` and `issueDraftStates.ts`, which make each in the
  state its lifecycle starts in and move it only from where its caller read
  it stand, in the transaction it moves in (`movePlanFrom`,
  `moveReviewDraftFrom`, `moveIssueDraftFrom`), each move naming whose it is.
  Plans', Reviews' and IssueDrafts' guarded changes, which had set the state
  through a spread no count saw, move it through these, and change what else
  they change with `change` as before; a plan's other writers (a proposal
  replacing the one before, an acceptance held, a task let go and a project
  removed, which declined it) do too. A plan never moves without its fact:
  its writer records it with the move. Doc 05 draws a plan's lifecycle beside
  a task's and a run's, and doc 06 each draft's. Their measures are 1
  (`runtime-plan-writers`, from 5 seen; `runtime-review-draft-writers`,
  `runtime-issue-draft-writers`). Where a row is made is its writer's too: a
  task (`newTask`), a run (`newRun`), a call (`openAttention`), a plan
  (`proposePlan`), a draft and an attempt (`admitAttempt`) are made through
  `make` (`records.ts`), which refuses under the tests, and logs and makes in
  a release, a row made in a state its lifecycle doesn't start in, as `move`
  does an edge.
  The worker ledger, a file of its own on node:sqlite apart from the store,
  draws its attempts' and agent runs' lifecycles beside it
  (`api/workerWorkspace/ledgerStates.ts`), not in `@althar/domain`, where each
  state would want a table of its words in the store. Its moves were fenced
  compare-and-sets already; each is now prepared through one writer
  (`moving`), from the states it names to one, and as a statement's edges are
  known as it is prepared, they are checked then: one its lifecycle doesn't
  draw fails the ledger's opening, so every test that opens one refuses it
  before any row moves. A project command's cancel, one statement that
  either cancelled it or asked its worker to, is a move and a flag in one
  transaction. Its measure went from 6 to 1 (`runtime-worker-ledger-writers`).
  The desktop's end-to-end runs refuse too: their launch starts the app's
  runtime refusing (`ALTHAR_REFUSE_FORBIDDEN_MOVES`), which a packaged app,
  a release, never does, and `move` says each refusal in a file the launch
  names (`ALTHAR_REFUSED_MOVES`), which it reads as the app closes, however
  it closed, failing the spec softly, so what else failed is said too.
  Run with forbidden moves refused, 64 files of the runtime's tests across
  plans, reviews, issue drafts and issue changes, issues, the coordinator,
  helpers, questions, projects, runs, Ship, changes, tasks, automations and
  the worker workspace took no edge beyond what is drawn, the lifecycles here being drawn
  from what the code does: a draft filed again from failed or uncertain, a
  filing told to wait by its tracker waiting again, a draft waiting never
  sent failing, and a review not posted drafted again, pending once more.
  Nor did the end-to-end specs of a task's course and of one merged in its
  task (`course`, `merging`); the first, run with a run's edge to suspended
  taken out of its lifecycle, failed naming it.
  Left: the fact in the same statement, which SQLite can't write with an
  UPDATE but through a trigger: a plan's writer records it with each move, and
  Reviews' and IssueDrafts' one guarded change each in the move's
  transaction, but a node attempt's, a task's, a run's and a call's callers
  still record it beside their move; rows decoded with schemas; and an
  undone turn's calls, once their revision is to move.
- **2.4 Typed JSON and real columns (M).** A schema per thread-item kind, the
  task and thread on the change feed, join keys out of JSON.
  Landed, its first slice: each kind of thread item keeps what its schema
  says (`packages/runtime/src/store/threads/itemContent.ts`), one a kind, the cards Althar
  writes whole being the contract's. `addItem` and `updateItem` take the kind
  and its content, typed by that schema; the screens' read of items
  (`queries/items.ts`), the recorder of tool calls, a lead's line of skills
  and the automation and question cards decode with `contentOf`, not field
  by field. A field an older release kept of another shape, or didn't keep,
  reads as absent, as it did; an entry of a list that doesn't read is left out,
  not the list, as the old readers filtered it. A field the schema doesn't name,
  at any depth, is kept; one it names that read otherwise is written back as it
  was kept, unless its writer changes it (`storedOf`), so a row read and
  written back loses only what its writer changed. A card an older release
  kept part of, read and written back, is kept as it was, never refused. A
  write is otherwise kept as its writer gave it: the schemas change
  nothing as they encode but the order of fields, which code compares as text
  (a line not said twice, a merge line not written again), so encoding runs
  for none yet, a decision until those compare decoded content. Decoding costs
  about 15 µs an item where parsing it costs 2, so a page of 200 items about
  3 ms more. The keys out of JSON, in one migration (0110): the record a card
  stands for (a task's card's or an artifact's task, a draft, issue changes,
  an automation, a question's call) is its row's `subject_id`, written from
  its schema's key, indexed in place of the index on a task card's JSON, and
  read by the 20 queries that read the JSON; a question's thread and session
  are its call's `thread_id` and `provider_session_id`, read by 14. The
  migration fills them from the JSON, reading only the rows that have one
  (2.8 s on a store of 400,000 items), and the JSON keeps them for a release.
  `json_extract` in the runtime went from 399 to 363. Tests start from a
  store the release before made: by the store's migrations (`schema.test.ts`)
  and through the runtime (`storeBefore.test.ts`). Fixed on the way, as the
  writes were typed: a message whose links Althar unfurled kept only its words
  and the links, losing who sent it and the pictures, files and line comments
  it went with (`Issues.unfurlInput`); and the search read a tool call's kind
  by the window's name for it (`toolKind`) and a refusal its item never keeps
  (`declined`), so no task was found by the files its lead edited, its test
  writing the window's shape: it reads the kind the recorder keeps, and a
  refusal from the call's last answer (`searchRows.ts`).
  Landed, its second slice, in one migration (0112): each change in the feed
  keeps the task and thread it is of beside it, in `change_log_of`, which the
  ledger writes as it adds the change, worked out from the rows it names by
  the mapping the runtime had (`TASK_OF`, now the store's `changeOf.ts`, with
  the feed's threads beside it as `THREAD_OF`, both typed over every kind the
  feed names). Not a column on `change_log`: SQLite reads every row of a STRICT
  table with checks as a column is added, 2.2 s a column on a feed of two
  million changes, and the feed is never trimmed. So nothing at a launch reads
  the feed's history: 0112 says where the ledger began (`change_log_history`),
  a loop started by name (`Feed.history`) fills the changes before it a batch
  of 500 at a time, newest first, so each holds the writer a few milliseconds
  (2,000 took 13 to 25 ms on a loaded computer; about 8 s of the writer's time
  in all for two million changes, over some minutes), and the card watcher and
  the feed's read work out a change with nothing kept yet as they did
  (`taskOfChange`, `threadOfChange`); adding a change costs SQLite about 8 µs
  more.
  An external link's snapshot has one writer, `linkSnapshots.ts`
  (`keepSnapshot`, `snapshotColumns`), each write naming whose it is, a merged
  pull request kept as anything else said in the log with it, and a measure
  holds it at one (`runtime-link-snapshot-writers`); its state is a column it
  keeps beside the snapshot, filled by 0112 (1.1 s on 200,000 links) and read
  by the 28 queries that read it in JSON. A step result's step is the item's
  own column, filled by 0112 (1.6 s on 400,000 items, 1.2 s of it SQLite
  checking each as the column is added), written by `addItem` and
  `updateItem` (`stepOf`) and read by the 14 queries that read it in JSON. Each
  is indexed for what finds rows by it, the finder's marks set aside while
  0112 fills them, and the JSON keeps both for a release. The transcript in
  `threads.ts`, a task's latest report in `queries/standing.ts` and the fast
  lane's line of a model move read their items with `contentOf`: a field of
  another shape reads as absent, a card that isn't whole as far as it goes,
  and a row that isn't an object reads as empty rather than failing the
  transcript. `json_extract` in the runtime went from 362 to 320. Tests start
  from a store the release before made (`schema.test.ts`, `storeBefore.test.ts`,
  whose feed reads the same before and after its history is filled), and
  write links as the store keeps them (`snapshotColumns`).
  Left: the record's and the work items' payloads (`sha`, `why`, `id`) and the
  other fields still read in JSON (320); the nested parts the item schemas
  leave `Unknown` (evidence, findings, a pull request's summary, line
  comments, a question's fields), each read by its own reader, the
  transcript's included; a question's answers, read by hand from its call's
  payload; the finder's view of a link, which still reads its state in JSON;
  and dropping the JSON's copies of the keys a release on.

For every item: a reconcile pass for rows already in states the lifecycle
forbids, tests that start from a store the last release made, and migrations
batched per release. Where the code takes edges the lifecycle forbids (held to
admitted, cancelled without cancelling, a handover ending as failed, a call
answered opened again, a task made open and a run made running), either the
lifecycle and doc 05 change, or the code does: a decision for each.

### Phase 3: shape it for where Althar is going

Parallel streams, each once its area has an owner: `defineTool` for the 115
tools (3.1); code hosts behind their adapters, with product names linted out of
the runtime (3.2); agents as strategies (3.3); the fake agent split, with no
fake reading the briefs (3.4); compatibility beyond the snapshot, with
`API_VERSION` as a major version and every client told what its home supports
(3.5); codes across the wire and words at home (3.6); typed IPC and a split main
process (3.7).

- **3.1 `defineTool` (M).** Landed: every one of Althar's tools, 162 by name
  in 170 definitions (a name the coordinator and a lead each have their own
  of counts twice), is one `defineTool` in its area
  (`packages/runtime/src/store/tools/toolDefinition.ts`): its name and description, its
  input as the agent reads it (JSON Schema, as listed) and as its call reads
  it (a schema it is decoded with, or a reading of its own that refuses with
  why), who is offered it, and its call. Who is offered it is on the
  definition: its roles, and whether a review's lead from outside or a
  helper may use it (`inReview`, `inHelper`), in place of the coordinator's
  list of what a lead keeps its own of and the list of a helper's tools.
  The server lists, decodes, words and guards each from that, gives each
  call what the module serving it has, and takes nothing else: a tool
  written out another way doesn't type-check. `tools.md` is what each kind
  of session is offered, as the agent reads it, which a test compares, so
  the wire to the agents is reviewed as `api.schema.json` is; it was written
  before the move and didn't change. A call that needs a `Scope` doesn't
  type-check: it opens its own, as no tool's call needed one before.
  Improved along the way, a tool's failure is logged one way everywhere,
  as the agent reads it: the words it was told, with what looks like a
  credential taken out, and the error's kind, never the error itself. A
  code host's or a tracker's answer to an agent probing its API (a 404, a
  422) goes at info, so it doesn't fill a bug report's last errors; a
  service that failed, Althar's own failing and a defect, with its stack,
  as warnings, so "what it did is in its log" holds. Before, ten areas
  logged a failure's raw error at warning, and the integration, page,
  errand, fetch and computer tools, `run_it`, the merge tools and the
  canvases' defects logged nothing. Left: the canvas tools (8) and a lead's
  `push_tag` read their input as they go, field by field or by three
  readers in `changeHost.ts`, not decoded first; a tool's JSON Schema and
  the schema its input is decoded with are written side by side, where one
  could be made from the other; and the decisions below.
  - **Decoding comes first.** A call both malformed and refused for another
    reason (not a task's lead, no page here) hears of its input first, as
    does a `wait_for` repeated once its wait is recorded, which was told so
    whatever it sent; and one whose input a handler read only on one of its
    ways (a lead's reply or edit naming its `message`) is decoded whole. Where a handler took a
    `why` it only says in the threads, one that isn't text is still passed
    over, not refused.
  - **A lead's own `comment_on_issue`**, its task's issue unless it names
    another and several at once, was never offered: the pool's took its
    place when leads and the coordinator shared one tool set (#663). Its
    definition is gone and a lead is offered the pool's as before, whose
    call still takes the task's issue where it names none; whether a lead
    should read its own is a decision.

- **3.2 Code hosts behind their adapters (M).** Landed: what differs between
  code hosts is said by each host's adapter, behind the connectors' one port,
  `CodeHost`: what a connection's host can do (`capabilities`, as before),
  and what its product does its own way, the same on every connection and
  read without one (`hosting`, on every host an adapter or the fake makes, and
  on `products`). That is its service's name, its command line, its hourly
  allowance, the ref a change's head is kept at, Data Center's `scm/` and
  pages, whether it takes teams as reviewers, reads checks at a branch, lets
  an author give a verdict, draws `<picture>`, holds a merge or an auto-merge
  to a head and runs a pipeline again whole; its words (its queue's button,
  why a check doesn't run again, what a token needs to push); and the calls
  Althar makes of its API past the model (a change's path, reviewers, a
  thread resolved, a draft, a search), built in its adapter and sent through
  the connection's API as before, which the connectors' tests check per
  host. A tracker says whether its issues are a repository's
  (`repositories`) and why it can't set a field (`gaps`), and its product
  how long a batch waits between issues (`paced`). The runtime asks these:
  its 63 comparisons of a code host's name, and those of Bitbucket's two
  products and the tables by host the measure didn't see, are gone but one,
  a skill's source in the store, which names no host. `althar/no-host-names`
  refuses a code host's name compared, matched, looked for in a list written
  there or keyed on in the runtime's `src`. Every host makes the same
  requests and says the same words but in two places, each now one fact said
  once: a lead hears why a Bitbucket Cloud check doesn't run again as the
  coordinator does (only a pipeline runs again, and it isn't one), where it
  heard that Bitbucket's checks don't, which its pipelines do; and a pull
  request on Bitbucket Data Center is fetched by its own ref, as a review
  fetches it, so a fork's is fetched where it was refused, and refused as
  before where that ref can't be fetched (`refsKept`). What a call
  refuses before or whatever the host answers (a GitLab reviewer by name,
  GitHub's thousand matches, a thread on another pull request) is Althar's
  refusal (`CallRefused`), said and logged as before; an answer a call can't
  read is said as that, not as the agent's arguments. Left: the trackers the same way, whose names the runtime still
  compares 26 times in six modules (Linear's, Jira's, Trello's and ClickUp's
  labels, assignees, attachments, account probe and comment requests); words
  that name the one host with a gap (Bitbucket Cloud's merge at a head, its
  manual steps and whole pipelines, GitHub's teams and search), said in the
  runtime where a host's `says` could say them for another host with the
  same gap; and the fake service, which picks its words and capabilities by
  its product's name, where it could take its adapter's.

- **3.3 Agents as strategies (M).** Landed: what differs between agents is
  said by each agent's entry in the registry, as its `strategy`
  (`AgentStrategy`, `packages/provider-adapters/src/registry/registry.ts`), which
  every entry says whole: whether its adapter runs `/compact`; how its
  plan's usage is read (`usage`: its own channel first, Codex's app-server,
  then its plan's endpoint; what its sessions say, then the endpoint, Claude
  Code's; its listing of sign-ins by provider, OpenCode's, read only when
  asked or while the account works; or its plan's endpoint); the provider
  whose week it shares (Codex's ChatGPT, which OpenCode's ChatGPT sign-in
  draws on); who makes its models and its plan's name; the switchers that
  keep its accounts; whether what it shares of its usual folder is other
  programs' (OpenCode's data folder); where its usual account lives in a
  Flatpak; the host its sign-in takes (Copilot CLI's GHE.com tenant, by its
  variables and flag); and its own log of a session (Codex's). One the
  person connects, and the fake under an id the registry hasn't, has
  `PLAIN_STRATEGY`, none of these ways, as an id the runtime didn't name
  took none before; the runtime's fake agents take the strategy of the
  registry's agent of the same id. OpenCode's own providers say how they
  are always paid, and whether Go's usage can be read is OpenCode's
  (`goReadable`). The person's own agents, whose MCP servers and skills
  Althar keeps in step, each have a keeper (`serverKeepers.ts`, beside how
  their files are read): its name and command, how a server is added,
  taken out and signed in, through its own command or, OpenCode's, its file
  edited in place, what Codex refuses and leaves of a server, a server's
  lines in its file, how its list is asked and read (an older Codex by its
  table), and its skills' folder, the others' it reads, and whether it
  takes plugins' and a repository's. The tools whose conversations come in
  (Claude Code's and Codex's, as other tools) say once how they run
  (`broughtTools.ts`). Native Copilot is asked whether it is native, never
  which, as three places did already. The runtime asks these: its 64
  comparisons of an agent's id, and the tables by agent the measure didn't
  see (a model's maker, a plan's name, OpenCode's providers' pay, Settings'
  and sync's records by the person's agent), are gone but one, Codex as
  another tool naming its worktrees' folders by their parent. Every agent
  runs the same commands with the same arguments and environment and says
  the same words, which provider-adapters' `tests/registry/strategy.test.ts` and
  `tests/servers/serverKeepers.test.ts` hold per agent, as the runtime took each
  branch by its id. `althar/no-agent-ids` refuses an agent's id, as the
  registry writes it or `claude`, compared, asked with `in`, looked for in
  a list or a set, or keyed on in the runtime's `src`; the lines that name
  Claude Code and Codex as other tools, whose stores Althar reads
  (`OtherTool`, in `elsewhere/`), and the names agents credit themselves by
  in commits say why on their own. A regex and a string's start or end are left alone, as a model's
  name and a program's path share an agent's. Along the way, a terminal
  sign-in to another host (only Copilot CLI's line takes one; native
  Copilot's own sign-in takes one too, as before) forgets that account's
  agent's models, where it named Copilot, read before it signs in; and a
  session's notice of one of the person's servers is kept under the agent
  its format says keeps it (Claude Code's `_meta`), where it was kept under
  `claude` whatever the agent. Left: OpenCode's providers' plans in the runtime, which compares
  their ids, not an agent's (Go's reading and its week in `PlanUsage` and
  `Spending`, `opencode-go` 9 times), where OpenCode's entry could say its
  plans' ways; the words that name the agent with a way of its own
  (Spending's why a ChatGPT week can't be read names Codex), said where a
  strategy could say them; native Copilot's own names (`ALTHAR_COPILOT_ACCOUNT`, its sign-in host's
  settings key), its one loop's; the desktop's comparisons of an agent's id
  (19) and the host's (3), which the lint doesn't reach; and an agent's id
  named as a value, as a default lead is `claude-code`, which the lint lets
  pass. Among those values, what the person's agents' keepers could say:
  where each keeps its settings, which their commands are run with
  (`commandEnv` sets Codex's `CODEX_HOME`, its variables are listed by name),
  where their commands are (the PATH adds OpenCode's `~/.opencode/bin`), a
  plugin's skills read from Claude Code's `~/.claude` (`pluginSkills`), and
  skill sync's owner of a folder falling back to `claude` for its type, a
  folder there being always one of theirs.

- **3.4 The fake agent split, with no fake reading the briefs (M).** Landed, its
  first slice: a runtime test says what the fake agent does, turn by turn, in
  a script (`packages/provider-adapters/src/testing/script.ts`): each role's
  turns in order, each what the agent does whatever its prompt says (says
  this, uses a tool of its own, calls one of Althar's tools with this input,
  commits a file, ends the turn so, fails so), with what each turn was given
  and what Althar answered each call kept for the test, and `played` failing
  a test whose script went otherwise than written. The app's specs,
  which can't reach the fake in its process, still say it in the person's
  words: a scenario's name, or a role's markers. A session's role is the tools
  Althar offers it, and a judge is a session its definition starts with no
  tools, where the fake read the coordinator's, a helper's and a judge's
  briefs. The tests that relied on the fake reading a nudge, news or a brief
  say what the agent does outright: the lead that points back at its
  proposal, an errand's step taken, a send-back's update_branch, a comment
  answered in its thread, a review's draft, and fourteen tests of a pull
  request's checks (a fix pushed, out of tries, failing on main too, an agent
  that goes). Where the words were what a test was about, it asserts them
  itself: the `git diff` a review's lead is told, the evidence files a
  reviewer's brief names, the thread a comment's news names. A lead that
  settles without saying what it built, or leaves a scratch file about, goes
  on once its report is refused, whatever the refusal says. The fake read
  Althar's words in 36 places, and reads them in 21, a count that only falls.
  Left, each still read, and relied on by the tests named:
  - **The review cycle**: a lead settling findings ("Settle each") and a
    reviewer's later round ("A check of the fixes", "More to review"), in the
    22 runtime test files with `[review:findings]` or `[review:always]` and
    three specs (`app`, `graph`, `afterMergeQuiet`).
  - **A branch brought up to date**: "Bring the branch up to date: merge … into
    it" and "resolved but not committed", in 13 runtime test files and
    `conflicts.spec.ts`; and the checks that fail after it (`[lead:fix]`,
    `[lead:fix-more]`, `[lead:fix-hold]`, `[lead:fix-late]`), which read "Checks
    failed", in five of them and `changes.test.ts`.
  - **A pull request's description**: finish_step's ask for one, with the
    template it quotes and the repositories it names, for every task that ends
    in a pull request, in the runtime's tests and the app's; and the
    coordinator told which repositories a draft changes ("as repositories:"),
    and its slug ("Drafted …", a word alone, which the count doesn't see).
  - **Told to carry on** after a stall, a loop or a step taken over ("Carry on
    with the task", "Your last turn", "You ran"), for `[lead:finish]`.
  - **The person's words among Althar's**: the reminder to report, the time
    told again and a settled task's brief set before them ("This task is
    settled:", kept in a constant the count doesn't see), so a scenario's name
    reads as the person said it; and an answer told after a restart ("The
    person answered"), which `questions.spec.ts` shows.
  - **The adapter's own words** after a refusal: its resume, and the note it
    carries with the next prompt, which the adapter's contract tests check the
    fake hears.

  Each goes as these did: the runtime's tests script their agents, and the
  app's fake plays named scenarios that sequence a role's turns rather than
  read what each is. At none, a lint can refuse a read.

- **3.5 Compatibility beyond the snapshot (M).** Landed: `API_VERSION` is the
  wire's major version. A client and a workspace of one work together, whichever is
  the newer; of another, each says which to update. The wire check
  (`wire.py`) says what is a break: besides an older client on a newer workspace,
  it now judges a newer client reading an older workspace's answer to a call both
  have, and refuses a field added to an answer as required or made required, a
  member taken from a union that isn't open, and an answer narrowed, unless
  `API_VERSION` goes up; a raise it finds no break for it warns of. Run on the
  three changes to the wire since 0.3, it finds none. The handshake:
  `GetConnectionInfo` says `has`, every call the workspace has, for every role,
  beside a socket's `calls`; it is the read clients of another computer make
  first already, so nothing waits on another round trip, and a window on its
  own runtime makes none. A client refuses a call its home doesn't list before
  it goes (`refusingCalls`, `WorkspaceLacks`): the window's client and the command
  line's do, and a part of the window that needs one says the Althar on the
  workspace is older than this one, and to update it. A workspace from before `has` is
  taken to have every call, as before. Wherever a client meets its home's
  version (a local endpoint, an HTTPS challenge, an SSH host, which now says
  the version it serves, a pairing code, the desktop's check of an SSH workspace,
  the runtime's refusal of a client's first call), another one says This workspace
  runs a newer (or older)
  Althar than this one, and which to update, where it said the workspace couldn't be
  trusted, the code was invalid, or to update both; a workspace's window says it
  under the workspace's name, not on the page for its own runtime. A nudge's kind
  and a notice's step are open: a nudge of a kind the desktop doesn't know is
  told as a call, and a step it doesn't know is drawn as Althar's own line.
  Left: the check compares neighbouring snapshots only, so a change can pass
  each step and break across two releases of one major (a field dropped and
  added again of another type, a union opened, cut and closed again); comparing
  the snapshot at each release tag of the same major would close it, once the
  check fetches tags. A newer client's payload to an older workspace, where it
  takes more (a new literal or optional field), is refused or dropped there
  and the check doesn't judge it, which wants a call's payload to say what it
  added, or a new call; the phone reads `has` and says which to update once its pin
  moves, as it says another version today; a socket's handshake itself, where
  a workspace of another version closes without saying which (the local endpoint
  and the SSH host say it before); and a product elsewhere than in
  `ListConnections`, a task's phase and the literals inside a tool call, each
  closed until someone decides what the window draws for one it doesn't know
  (a column for an unknown phase, a mark for an unknown product).

- **3.6 Codes across the wire and words at home (M).** Landed, its first slice: an
  `ApiError` carries `code` where it has one (`ErrorCode`, in the contract's
  `errorCodes.ts`), an open union of stable names, each with the facts its words
  need and never words; a code a newer workspace adds reads as `Unknown`, a fact a
  client doesn't know as `unknown`, and a code that doesn't read at all, its facts
  of another shape, as `Unknown` too (`HeardCode`), so a code never costs a
  client the error. An error is made only of a code that can be sent (`SentCode`),
  and a command's goes, and is kept, without one it can't (`sendable`), as one a
  newer runtime kept. The window (`messageOf`) and the command line
  say an error from its code in their own release's words (`errorWords`), else by
  the workspace's message, else that Althar couldn't do it, never as nothing. `message`
  stays, for clients already released: the runtime and the contract make it of
  the same words a client says of the code (`codeWords`), so a released client
  reads word for word what it did, which a test holds for every code, each of
  its whys and each shape of its facts, read from the contract's schema, and one
  sentence is read by it, an agent and the window. 22 codes: the version and workspace
  refusals (`ApiVersionMismatch`, `WorkspaceLacks`, the window's `WorkspaceKeeps`), the
  permission refusals the workspace makes itself (`PersonRequired`, `Forbidden`), what
  isn't there any more (`NotFound`, by the interface's word for it), the
  refusals of a task's presses (`TaskRefused`, `ShipRefused`, `CantMerge`,
  `NoChangeToOpen`, `ChangedSinceSeen`), of a thread's (`SessionRunning`,
  `NoSession`, `RetryRefused`, `NothingToClear`, `AlreadyDelivered`), of a call's
  (`AttentionClosed`, `QuestionUnanswered`, `AlwaysNotOffered`, `NothingToWaitFor`,
  `NotHeld`) and of the rules (`RulesChanged`). The runtime gives its error its
  code in `errorCodes.ts`, and a handler refuses with `codedError`; a branch
  missing on this computer keeps the runtime's words, which name it. Errors the
  runtime sends with no code are a measure. Along the way, the places in the
  window that showed a workspace's words as they were (a code host's refusal, git's, a
  token refused, a name taken, a folder changed) and pairing a phone say an error
  through `messageOf` or `errorWords` too, so each takes the window's words once
  its error has a code.
  Its second slice: every refusal the runtime makes, and every reason words.ts
  says the person can put right, has a code, 63 more, each with the facts its
  words need and no other: a project's and what goes into one (`NotARepository`,
  `FolderRefused`, `CloneRefused`, `PublishRefused`, `RepositoryRefused`,
  `RepositoriesNeeded`, `BranchNotFound`, `ProjectRefused`, `UnknownAgent`,
  `DocumentRefused`, `ImageRefused`, `FileRefused`, `NoteRefused`), a code
  host's, a tracker's and an account's (`NotConnected`, `NotAnIssue`, the
  command-line tools' `CliSignedOut`, `CliUnanswered` and `CliElsewhere`,
  `OtherAccount`, `ConnectorFailed`, `PushRefused`, `GitFailed`,
  `SignOutFailed`, `AccountRefused`, `OutwardUncertain`, and the drafts'
  `DraftClosed`, `DraftUntitled`, `ChangesClosed`, `ReviewDraftClosed`,
  `ReviewDraftIncomplete`), the rules' and the record's (`RuleOnAnotherList`,
  `CommandIdReused`), the workspace's own (`SnapshotRequired`, `RequestFailed`,
  `ConnectionClosed`, `DatabaseInUse`, the receipts' `CommandRefused`,
  `DeviceRefused`, `ConnectionRefused`, `PairingRefused`, the desktop's
  `PhonesRefused`, `ApprovalRefused`, `OpenElsewhere`,
  `WorkersOff`, `WorkerRefused`, `FolderSnapshotRefused`,
  `AgentConnectionRefused`, `GoalRefused`, `CoordinatorUnavailable`, an agent's
  `OptionUnavailable` and `TurnInProgress`, and `NotFound` and `Forbidden` for
  what its workers and windows elsewhere ask of it), and a task's work
  (`PresetRefused`, `ChangeRefused`, `MergeReviewRefused`, `SkillRefused`,
  `ServerRefused`, `UndoRefused`, `BranchRefused`, `ScreenshotsRefused`,
  `AttachRefused`, `ReviewRefused`, `LaunchRefused`, `PlacementRefused`). The
  refusals that carried their own sentence carry their code whole now, made as
  they are refused, and their message is its words. Where a sentence names the
  workspace's computer, or passes on what another part said (git, a host, a worker,
  the merge line, an agent's file, the agents' catalog), the code says what
  was refused and the workspace says the rest, as a branch missing here did. Each
  message is what a released client read before, word for word: every new
  sentence is pinned in the contract's testing module (86 codes), the runtime's
  tests hold its errors to them, and a corpus of 7,428 of the runtime's errors,
  said before and after, differs only where an error was made by hand in a
  shape the runtime doesn't make. Errors the runtime sends with no code fall
  from 102 to 14, now counting every error words.ts says and the desktop's
  own part of the workspace. The window, its main process and the command line decide by
  an error's code (`refusalOf`, `refusedAs`) wherever a screen acts on one:
  a name taken, a sign-in to make again, a push behind, a merge that conflicts,
  undo's files, a document too large, a picture or a run not kept, pairing's
  final refusals, a snapshot to read again, a connection closed. A workspace of an
  older release, which sends no code, is read in that one place by what it
  sent: its reason, which names the code or one it was renamed to, its why,
  and else its words, where they are the code's own sentence for a why; a test
  holds every refusal the release before made by hand, and every pinned one,
  to the code a workspace of this release sends for it, never with another why.
  Decisions by an error's words fall from 40 to none, a measure that only
  falls.
  Left: the 14 errors still said only in their words, each worded elsewhere:
  what an agent said as it couldn't start, was refused or stopped, or kept its
  model or effort; an install's and the keychain's; the skills package's
  refusals (but for the two the runtime makes); the agents' tools'
  (`ToolRefused`, a sentence each, some 300, which the window meets as Keep
  them together and Drop it); and the fast lane's and automations', worded for
  the coordinator. Composed names stay facts where splitting them would take a
  code each: a pull request's (PR #12), a host's noun, a worker's name, the
  branch or pull request a run is on, and the files a protected push held
  back, which the runtime keeps as one line; a merge's files and detail, which
  its code sent before this slice, still go for every why;
  the errors the window makes itself, as a move it refuses, which it says by
  their message; a refused pull request's files, which its code carries as the
  runtime lists them in words, not their paths; the phone, which shows
  `message` until its pin moves and it words codes itself; and, should a
  client's words change, whether a released client reads the new ones from its
  home, or the runtime keeps the old sentence for it, a decision the test that
  holds each sentence will ask for.

- **3.7 Typed IPC and a split main process (M).** Landed: every channel between
  the window and the main process, 147 of them (102 the window asks main, 20 it
  tells main, 25 main tells it), is one entry in `apps/desktop/src/channels/channels.ts`
  with what it carries and what it answers. Main's end of them and the
  preload's are the only code that touches Electron's IPC; a handler reads
  what it is sent as `unknown`, as main did, and must answer its channel's
  shape; the preload's bridge satisfies the window's `Host`; and
  `tests/channels/channels.test.ts` refuses a channel either side uses that isn't
  named, or one named that isn't used on both. No channel's name, arguments
  or answer changed. `main.ts` went from 1,831 lines to 457 that put the
  parts together in the order they started before, each part a module that
  holds its own and takes what it uses (seventeen new, and the holders of
  updates and the edge beside what they hold); what the runtime says reaches
  the part it is for by its type. Left: the messages between main and its
  utility processes (the runtime's parent port, the speech process, a workspace's
  connection) are still loose shapes read by hand; the arguments main checks
  by hand could be the channels' own schemas, once a schema can stay out of
  the preload's bundle; and what main answers the window is typed in two
  places for some channels, the window's `Host` (`FoundRepositories`,
  `DictationState`) and the module that answers.

Deferred on purpose: steps as a registry (3.8), until the next step type is
planned; one port for where work runs (3.9), as a short design note the worker
work in flight follows, rather than a refactor under it.

## Measures

| Measure | 25 Nov | Where |
| --- | --- | --- |
| Share of commits touching the contract | 27% | by hand |
| Edits to add one RPC | 7, five of them mechanical | by hand |
| Runtime modules on a value import cycle | 45 (cycles of 28, 8, 6 and 3) | `measures.json`, and lint |
| `json_extract` calls in the runtime | 372; 399 on 1 Dec, 363 after 2.4's first slice, 320 after its second | `measures.json` |
| Code-host and agent name comparisons in the runtime | 62 and 58; code hosts' 63 on 1 Dec, 1 after 3.2; agents' 64 on 1 Dec, 1 after 3.3 | `measures.json`, and lint for both |
| Runtime tests that sleep on the real clock | 166 (2,646 `it.live` against 467 `it.effect`) | `measures.json` |
| Runtime forks that don't start by name | 178 on 1 Dec, 136 after 2.1's first slice, 131 after 2.2's, 130 after its fourth | `measures.json` |
| Listeners on Live in the runtime | 10 on 1 Dec, 7 after 2.2's second slice, 6 after its third | `measures.json` |
| Places that write a status | 27 node attempts on 1 Dec, 1 after 2.3's first slice; 21 attention requests, 12 tasks and 6 runs, 2, 1 and 1 after its second; 12 of an external link's snapshot, 1 after 2.4's second; 5 plans seen, besides one guarded change of each of plans, review drafts and issue drafts that none saw, and 6 of the worker ledger's, each 1 after 2.3's fourth | `measures.json` |
| Imports from one of the window's features into another's | 212 (30 Nov) | `measures.json` |
| Screens' reads on the writer | 27 on 1 Dec, 4 after 1.5's first slice | `measures.json` |
| Presses in the window that wait on their answer | 151 (1 Dec), some on purpose; 140 after 1.8 | `measures.json` |
| Places the fake agent reads Althar's words to know what turn it is | 36 (1 Dec); 21 after 3.4's first slice | `measures.json` |
| Errors the runtime sends with no code | 124 on 1 Dec (71 it makes, 53 reasons the person can put right); 102 after 3.6's first slice (65 and 37); 14 after its second, counting every error words.ts says (0 and 14) | `measures.json` |
| Places a client decides by an error's words, not its code | 40 on 2 Dec; none after 3.6's second slice | `measures.json` |
| Tools defined outside `defineTool` | 170, of 162 names (1 Dec); none after 3.1, which the type holds; 9 still read their input as they go | the type, `tools.md` |
| Quarantined tests | 12 | each run's summary |
| Post-merge incidents | 3 in 21–25 Nov, the longest about 45 hours red | by hand |
| Lines with no coverage gate | about 43k | by hand |

## Where it stands

- **The first pull request** does all of Phase 0, with 1.1 and 1.3, done by
  scripts that can be run again on a newer main. After it, no runtime module
  is on a value import cycle, one new call adds no line to a test stub, and
  adding a migration is one file.
- **The second pull request** does 1.4, the first slice of 1.6, and 1.10. The
  screens' reads are a module each under `packages/runtime/src/read/queries/`, with
  one watcher that writes the board's cards. The window's client makes a method
  of every call from the contract, so a new call needs no edit there; the 233
  methods still written by hand are a count that only falls. The kit is imported
  by area, with no root entry; lint holds its layers, with 19 imports across
  parts listed as exceptions; and its unused parts are gone. The window's
  features import each other 214 times, a count that only falls.
- **The third pull request** does 1.2. Each call says its rules as it is made,
  in its area: whether a socket may make it, whether only the person's own
  clients may, and its lane. They replace the list of a socket's calls,
  `BEHIND_CALLS`, reading a command from its payload, and the pairing and
  workers handlers' own checks; lint refuses a rule annotated on after, and
  the wire check refuses a call newly kept to the person's own clients.
- **Left from Phase 0:**
  - Still closed to unknown members: products outside `ListConnections`, a
    task's phase and the literals inside a tool call (3.5 opened nudge kinds
    and a notice's step kind). Clients already released stay intolerant; only
    clients from this release on read what they don't know.
  - Windows' smoke test doesn't skip a lapsed quarantine.
  - `shared.ts` in the contract is 2,721 lines: what two or more areas use,
    which 2.4 should thin.
- **1.7** has landed (above). Left from it: a module still reads the whole of
  `RuntimeConfig`, not its area's part; and the CLI's printer can't say what
  the API doesn't carry: a turn's state where no notice says it, an ended
  session's state, the option a permission was answered with, how a closed
  permission request went, an agent resuming after a refusal, and whether a
  turn the person stopped from the CLI was cut short (apps/cli/ARCHITECTURE.md).
- **3.1** has landed (above): every tool is one definition, and `tools.md`
  holds what agents are offered. Left from it: the canvas tools and a lead's
  `push_tag` read their input as they go, and two decisions, above.
- **3.4** has its first slice (above): the runtime's tests script the fake
  agent's turns, and it knows its role by its tools. Left from it: the review
  cycle, a branch brought up to date, a pull request's description, being told
  to carry on, the person's words among Althar's and the adapter's own, which
  the app's specs rely on too, through named scenarios.
- **3.7** has landed (above), ahead of the rest of Phase 3: the window's
  channels to main are typed in one module, and `main.ts` only puts the main
  process's parts together. Left from it: the utility processes' messages,
  and schemas for what main is sent.
- **3.2** has landed (above): what differs between code hosts is said by
  each host's adapter, and lint refuses a host's name decided by in the
  runtime. Left from it: the trackers' names, the words that name the one
  host with a gap, and the fake's choice by name.
- **3.3** has landed (above): what differs between agents is said by each
  agent's `strategy` in the registry, and by each of the person's agents'
  keeper of its servers and skills, and lint refuses an agent's id decided
  by in the runtime. Left from it: OpenCode's providers' plans, the words
  that name the agent with a way of its own, native Copilot's own names, and
  the desktop's and the host's comparisons.
- **3.5** has landed (above): `API_VERSION` is a major version, the wire check
  judges a newer client on an older workspace too, every client is told what its
  home has, and one of another major says which to update. Left from it: a
  newer client's payload to an older workspace, the phone's side once its pin
  moves, and the three unions still closed.
- **3.6** has its second slice (above): every refusal the runtime makes and
  every reason the person can put right carries a code, in the words a
  released client read, and the window and the command line decide by codes,
  reading an older workspace by what it sent, in one place. Left from it: 14 errors
  worded elsewhere (an agent's, an install's, the keychain's, the skills
  package's, the agents' tools', the fast lane's and automations'), the
  window's own, and the phone.
- **2.4** has its second slice (above): a schema per kind of thread item,
  which every write goes through and every read of an item decodes with, the
  transcript and a task's card too; a card's record, a question's thread and
  session, a link's state and a step result's step in columns; and the feed's
  task and thread kept beside each change, its history filled in the
  background. Left from it: the payloads and other fields still read in JSON,
  the nested parts the schemas leave `Unknown`, and dropping the JSON's copies
  a release on.
- **2.3** has landed (above): every state with a lifecycle is written by its
  own module, plans', review drafts' and issue drafts' too, and the worker
  ledger's through one writer along lifecycles drawn beside it; each row is
  made where its lifecycle starts; and what a lifecycle forbids fails the unit
  test or end-to-end spec that made it, while a release logs it and makes it.
  Left from it: the fact in the same statement for the older writers, rows
  decoded with schemas, and an undone turn's calls.
- **2.2** has its fourth slice (above): nothing of what follows a change is
  heard on Live any more, the person's words and the turn they start owed
  as they are recorded; Busy's end of a waiting session and the
  coordinator's draft cards hold across a restart; and `settle` sees every
  wake a loop takes, work queued for it, the record growing and what it
  hears on Live. Left from it: what reads Live as what happens now, which
  stays, and the forks not started by name, whose waits `settle` doesn't
  see.
- **Where it ends, 2 Dec 2026.** The seventeenth pull request rounds the
  refactor off. Every item above has landed or has its slices, and every
  package is in folders by area (ADR-108). What the refactor took apart is
  held by lint (`althar/calls-in-areas`, `althar/layers`, `althar/structure`,
  `althar/file-names`, `althar/no-host-names`, `althar/no-agent-ids`,
  `althar/press-at-once`, `althar/off-the-thread`) and by the measures, which
  only fall. What each item leaves, above, is no longer a round of its own:
  the rest of 1.5, of 2.2, 2.4 and 3.6, and the phone's side once its pin
  moves, are done as the work that touches them comes, to the same rules
  (AGENTS.md).
