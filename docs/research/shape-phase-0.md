# Shape, Phase 0: the measures

The measures of [the shape plan's Phase 0](../plans/shape.md#phase-0-measure-s-each)
that are numbers: 0.1, 0.2, 0.3, 0.5 and 0.7. Also the desktop's part of
[the sync plan's 0.1](../plans/sync.md#phase-0-measure-one-rule-the-phone-resumes).
0.4 is a census, in [What spans projects](what-spans-projects.md).

Everything ran on 8 and 9 December 2026, on a Linux container with 4
cores, 15 GB of memory, Node 22.23.5 and git 2.43.0, one measurement at a
time. The first pass ran on althar at `f9f55da9` with this note's harness
on top, with nothing else at work. The second, after its review, reran
0.1, 0.3's count, 0.7 and sync 0.1 at `a63625e0`, while another helper
built step 1.1 in the same tree and ran its tests: its runs waited for
the machine to be quiet and took a part again where something else ran
during it, as each section says, and its runtime had 1.1's work in
progress.

## In short

- **0.1 Commits.** SQLite alone took 12,645 a second at NORMAL, as the
  live writer locks the file, near the plan's 12,000. Through the store,
  approximately as the runtime writes, a commit costs about 100 µs: 6,230
  a second at NORMAL, 3,387 at FULL, give or take a quarter from run to
  run on this machine. With the disk busy, FULL falls to 463, at 23 ms
  p99. No commit took a second; `fullfsync` can't be measured here, and
  the bench runs on a Mac as it is.
- **0.2 Per agent.** A scripted agent at work makes about 550 commits and
  480 change rows a minute, 70% of them `thread_item`. At 160 agents
  each makes about a quarter of what it made at 8 in the same run, as the
  runtime slows them. SQL for a person's own store is below.
- **0.3 A card's reads.** Sessions is the busiest, about 6.6 reads a card;
  its rules read the time about 2.4 times a card (the first pass's 20 were
  most likely the store's own reads of it). Five reads the log doesn't
  hold: the time, Sessions' state in memory, a pull request about to open,
  Busy's places and workers, and git. A git look at 300,000 files takes
  0.2 to 0.4 s a command, 0.7 s under load; the runtime runs about 0.34 a
  tool call of each of a look's commands.
- **0.5 A project in memory.** 7,920 to 8,984 objects: 2.7 to 3.3 MB of
  JSON, 4.6 to 5.5 MB of heap, with 11 or 163 tasks open. Items are 84 to
  87% of it; tasks and cards are 0.3 to 0.5 MB. Objects load in 22 to 26
  ms; today's queries take 5 to 24 s for the same.
- **0.7 A team's size.** On 4 cores, today's runtime misses the budgets
  at 8 agents, and past 80 it makes no more progress, at 140 to 210
  commits a second, on one project or ten. With the windows still, the
  loop and the calls are the same, and the scripted agents' own loop
  takes about 5% of a core: the cost is the runtime's own work on each
  change, cards worked out again above all. The writer isn't the limit,
  and nothing measured says the language is.
- **Sync 0.1.** A change reaches a window in about 20 to 26 ms, with up
  to 8 windows. A screen shows it 0.1 to 3 s later, as it reads the
  screen again. Each window is sent about 2.8 MB a minute of the feed,
  and adds about 5 read calls and 7 s of read time a second; at 8
  windows the runtime held its commits this time, where the first pass
  saw them fall by a quarter.

## How it was run

- **The responsiveness run** (`packages/runtime/tests/real/`) does the
  runtime's measures. It is today's runtime with scripted agents, two
  windows and the edge, each on a thread of its own, reading as the app
  does. Its store is 400 tasks, a thread of 5,000 items, a coordinator of
  2,000, and a million changes. This note adds to it:
  - `ALTHAR_RAMP`: agents at work in steps (say `8,20,40,80,160`), each held
    `ALTHAR_RAMP_SECONDS`. A rename, a board and a task opened again are
    timed at most once a second meanwhile, each after the one before
    answered, or those `ALTHAR_RAMP_PROBES` names.
    `ALTHAR_PHASES=` (empty) runs the ramp alone. `ALTHAR_RAMP_STILL=1`
    holds each step again with the windows still, and `ALTHAR_RAMP_QUIET`
    has each step wait for the machine to be quiet, and taken again where
    it wasn't.
  - `ALTHAR_PROJECTS`: projects the agents share, as evenly as they go.
  - `ALTHAR_PLACES`: the places among agents at work. The tests' roomy
    machine gives 16, Althar's most (`MOST_AT_ONCE`); the run lifts the cap
    with a mock, and the runtime is unchanged. Whether 160 agents need it
    isn't shown: places are taken as an agent starts, and a run with 12
    agents and 4 places had 10.7 in a turn at once.
  - `ALTHAR_COUNT_READS=1`: every read a screen makes of Sessions, Busy
    and Changes, and every read of the time in the runtime, by the module
    on the stack, else by the reading fiber's span
    (`tests/real/cardReads.ts`).
  - `ALTHAR_OBJECTS=1`: the project as objects
    (`tests/real/objects.ts`).
  - Commits, from the store's own spans, and per window: reads per change,
    bytes and the time from a change to the window.
- **The store's bench** is `packages/persistence-sqlite/tests/real/commits.test.ts`.
- **Git's** is `packages/runtime/tests/real/gitStatus.test.ts`.
- **A counting run doesn't time.** Taking a stack at each read slows the
  runtime. Times come from runs with `ALTHAR_COUNT_READS` off.
- **The seeding was fixed for many tasks.** It found each new task on the
  coordinator's latest page, which holds only the newest few dozen cards,
  and named it by a count of that page, so the coordinator took a new plan
  for an old one. It now names each past every task of the project and
  finds it by its id (`tests/real/seed.ts`).
- **Each command below gives its settings.** A setting it doesn't give
  comes from `packages/runtime/test-results/responsiveness-run.json`, where
  that file is, before the run's own default: remove it first.
- **Units are decimal:** a KB is 1,000 bytes and an MB 1,000,000. The
  one binary size, the disk load's 32 MiB, says so.
- Neither the benches nor the runs are in CI. Each has its own Vitest
  config, as the responsiveness run already had.

## 0.1 The store's commits

**What:** small commits, one after another, for 3 seconds each. Each
commit changes one thread item and writes its change, as a streamed chunk
does. Two ways:

- **SQLite alone:** node:sqlite with WAL and foreign keys, as the live
  writer opens the store (`database.ts`), with a reader open beside it,
  as the read lane keeps them. Each commit is the item's update, its
  `change_log` row and `change_log_of` row, between `BEGIN IMMEDIATE` and
  `COMMIT`.
- **Through the store:** the same change through the store's client,
  `withTransaction` and the ledger's `notify`, with the read lane open.
  It is near what the runtime writes, not the same: the runtime's
  `updateItem` also encodes the item's content, reads a tool call's
  status and records the change (`change()`). Take it as approximate.

Each ran idle, and with the disk busy as the responsiveness run's load
makes it: two processes each writing 32 MiB, syncing it and starting
again, without end. The last rows add a busy loop on every core.

The store was made by the tree's migrations, which then held step 1.1's
log places as they were being written (`0121_logs.ts`, a row more for
each change, which its author puts at about 15 µs). The bench ran in six
parts, each run again until no other test, build or bench was seen on the
machine while it ran (sampled every 2 seconds).

**One change a commit:**

| Way | Setting | Load | Commits a second | Median | p99 | Longest |
|---|---|---|---:|---:|---:|---:|
| SQLite alone | NORMAL | idle | 12,645 | 34 µs | 0.5 ms | 26 ms |
| SQLite alone | FULL | idle | 6,468 | 117 µs | 1.6 ms | 6 ms |
| Through the store | NORMAL | idle | 6,230 | 95 µs | 2.6 ms | 11 ms |
| Through the store | FULL | idle | 3,387 | 238 µs | 2.1 ms | 6 ms |
| SQLite alone | NORMAL | the disk busy | 4,090 | 41 µs | 9.7 ms | 52 ms |
| SQLite alone | FULL | the disk busy | 630 | 187 µs | 21 ms | 26 ms |
| Through the store | NORMAL | the disk busy | 2,555 | 136 µs | 10 ms | 34 ms |
| Through the store | FULL | the disk busy | 463 | 363 µs | 23 ms | 38 ms |
| SQLite alone | NORMAL | disk and cores busy | 2,836 | 35 µs | 11 ms | 50 ms |
| SQLite alone | FULL | disk and cores busy | 696 | 170 µs | 19 ms | 30 ms |
| Through the store | NORMAL | disk and cores busy | 1,732 | 134 µs | 11 ms | 57 ms |
| Through the store | FULL | disk and cores busy | 377 | 350 µs | 22 ms | 26 ms |

**In groups** (changes a second, through the store; the median commit in
brackets):

| Setting | Load | 1 | 4 | 16 | 64 | 256 |
|---|---|---:|---:|---:|---:|---:|
| NORMAL | idle | 6,230 (0.1 ms) | 9,190 | 11,297 | 12,469 | 13,109 (17 ms) |
| FULL | idle | 3,387 (0.2 ms) | 6,885 | 9,808 | 10,319 | 13,055 (18 ms) |
| NORMAL | disk and cores busy | 1,732 (0.1 ms) | 3,367 | 4,617 | 4,066 | 5,846 (39 ms) |
| FULL | disk and cores busy | 377 (0.4 ms) | 809 | 1,483 | 2,785 | 4,816 (49 ms) |

SQLite alone in groups of 256 took 22,758 changes a second at NORMAL and
21,733 at FULL, idle.

**How much the figures move:** this container is shared, and the same
bench a few minutes apart differs by a quarter or more. Idle, at NORMAL,
SQLite alone took 12,645 and 17,072 a second in two runs of pass 2
(the second can't be shown clean of another bench's disk writes, so it
is left out), and through the store 6,230 and 6,464. The first pass,
with the file locked exclusively and the store at its committed
migrations, took 13,259 and 4,577. Dropping the exclusive lock made no
difference this bench can see; the store's way is faster than in the
first pass for no change this run can name, so take the machine's mood
as the likeliest cause, and a commit through the store as 100 to 150 µs.

**What it says:**

- **SQLite alone took about 12,600 a second as the live writer locks the
  file,** near the plan's 12,000. The plan's 3,600 at FULL is close to a
  commit through the store (3,387).
- **A commit through the store took 95 µs, the bare statements 34 µs.**
  The difference is the client, the ledger's statements as the store makes
  them and Effect; this run can't tell them apart. About 6,000 a second
  through the store, at NORMAL, idle, is the ceiling measured for one
  writer, and under 2,000 with the disk and the cores busy.
- **A busy disk hurts FULL most:** 463 a second through the store, 23 ms
  at p99. NORMAL keeps 2,555. With the cores busy too, NORMAL falls to
  1,732 and FULL to 377.
- **No commit took a second here.** With one change a commit, the longest
  was 57 ms (through the store, NORMAL, disk and cores busy); in groups of
  256, 151 ms (SQLite alone, NORMAL, the disk busy) and 122 ms through
  the store. In the first pass the longest were 102 ms and 131.7 ms. The
  plan's "up to a second" came from a Mac, with `fullfsync`, which this
  container can't do. It is not confirmed or refuted here.
- **Groups pay at FULL under load:** from 377 to 4,816 changes a second at
  256 a group, but each commit then takes 49 ms. Idle, groups past 16 gain
  little at NORMAL.
- Agents make about 70 commits a second at 8 agents (0.2), and the
  runtime made at most about 200 a second at 160 (0.7). Neither is near
  these ceilings.

**Command:**

```sh
cd packages/persistence-sqlite && bun run test:commits
```

Settings: `ALTHAR_COMMIT_SECONDS` (3), `ALTHAR_COMMIT_BATCHES`
(`1,4,16,64,256`), `ALTHAR_COMMIT_LOADS` (`idle,busy`),
`ALTHAR_COMMIT_WAYS` (`sqlite,store`), `ALTHAR_STRESS` (`cores,disks`, as
the responsiveness run reads it), `ALTHAR_COMMITS_OUT`
(`test-results/commits.json`). The disk-only rows are
`ALTHAR_STRESS=0,2 ALTHAR_COMMIT_LOADS=busy`. The second pass ran each
way and load apart (`ALTHAR_COMMIT_WAYS=store ALTHAR_COMMIT_LOADS=idle`,
and so on), each about 35 seconds, and took a part again where something
else ran during it.

**On a Mac,** the same command adds a third setting, FULL with
`fullfsync` and `checkpoint_fullfsync`, as the "FULL, fullfsync" rows. For
the plan's case, run it while a build fills the disk:

```sh
cd packages/persistence-sqlite && ALTHAR_COMMIT_SECONDS=5 bun run test:commits
```

**Not measured:** `fullfsync` (macOS only); a real build's load, rather
than the stress processes'; a disk other than this container's.

## 0.2 Commits per agent at work

**What:** the responsiveness run's scripted agents, 8 at work for 45
seconds with one window and the edge. A scripted turn streams 8 messages
of 30 chunks, one chunk each 15 ms, with a tool call after each message,
and starts again. That is faster than a model streams, so these are high.
The run counts change_log rows by aggregate type, and commits from the
store's spans: a transaction that wrote, or a write outside one.

| Per agent at work, a minute | |
|---|---:|
| Commits | 548 |
| of them, transactions that wrote | about 457 |
| of them, writes outside a transaction | about 90 |
| Change log rows | 483 |
| `thread_item` | 343 |
| `user_input` | 55 |
| `turn_delivery` | 41 |
| `task` | 27 |
| `card` | 11 |
| `mutation_receipt` | 6 |
| `external_link` | 2 |

Read-only transactions, 1,100 in the 45 seconds, are left out.
`mutation_receipt` and some of `task` are the run's own rename, made at
most once a second, each after the one before answered. In all, 8 agents
made 73 commits and 64 change log rows a second.

How the rate holds with more agents is in [0.7](#07-a-runtime-at-a-teams-size).

**Command** (as sync 0.1's one-window run, below):

```sh
cd packages/runtime && ALTHAR_WINDOWS=1 ALTHAR_PHASES=idle ALTHAR_REPEATS=1 \
  ALTHAR_PRESSES=1 ALTHAR_SHIPS=1 ALTHAR_DONES=1 ALTHAR_RAMP=8 \
  ALTHAR_RAMP_SECONDS=45 ALTHAR_AGENTS=8 bun run test:responsiveness
```

The "per agent" and "store" rows of the results,
`test-results/responsiveness.json` unless `ALTHAR_RESPONSIVENESS_OUT`
says, hold it.

### On a person's own store

A dogfood store wasn't available here. A person can measure their own.

**Where it is:**

- macOS: `~/Library/Application Support/Althar/althar.sqlite`
- Linux and Windows: `$XDG_DATA_HOME/althar/althar.sqlite`, else
  `~/.local/share/althar/althar.sqlite` (`%USERPROFILE%` on Windows)
- Or under `ALTHAR_PROFILE`, where it is set. A profile from before the
  rename has `charrette.sqlite` in `Charrette`.

While Althar runs it holds an exclusive lock on `althar.sqlite.owner`,
not on the store: the store is in WAL, and a reader can open it, as
`sqlite3 -readonly althar.sqlite`. To read a store at rest, quit Althar
first, or copy `althar.sqlite` and `althar.sqlite-wal` together and open
the copy. `change_log` is never pruned, so it holds the store's whole
history.

**Change log rows per agent-minute, by type,** since a day (change the
date):

```sql
WITH since AS (SELECT '2026-12-01T00:00:00.000Z' AS at),
agent_minutes AS (
  SELECT sum(julianday(ended_at) - julianday(delivered_at)) * 1440 AS minutes
  FROM turn_deliveries, since
  WHERE delivered_at >= since.at AND ended_at IS NOT NULL
)
SELECT aggregate_type,
       count(*) AS changes,
       round(count(*) / (SELECT minutes FROM agent_minutes), 1) AS per_agent_minute
FROM change_log, since
WHERE changed_at >= since.at
GROUP BY aggregate_type
ORDER BY changes DESC;
```

**The busiest minutes,** with the agents in a turn in each:

```sql
WITH since AS (SELECT '2026-12-01T00:00:00.000Z' AS at),
busiest AS (
  SELECT substr(changed_at, 1, 16) AS minute, count(*) AS changes
  FROM change_log, since
  WHERE changed_at >= since.at
  GROUP BY minute
  ORDER BY changes DESC
  LIMIT 20
)
SELECT minute, changes,
       (SELECT count(*) FROM turn_deliveries
         WHERE delivered_at <= minute || ':59.999Z'
           AND coalesce(ended_at, '9999') >= minute || ':00.000Z') AS agents_in_a_turn
FROM busiest
ORDER BY changes DESC;
```

Run either with `sqlite3 althar.sqlite < query.sql`; macOS has `sqlite3`.

**What the store can't say:** how many transactions there were. A
transaction writes several rows, and the store keeps no mark of where one
ended. Agent-minutes count turns only; an agent between turns writes
little. Changes the person's own presses made are counted with the
agents'.

## 0.3 What a card reads

**What:** every read a screen's query makes of the runtime's state outside
the store, by the module that made it: Sessions (its agents), Busy (the
places, the line and its workers), Changes (what a task's change holds and
opens) and the time. The run had 8 agents at work, two windows and the
edge, at the full store.

**Reads a second, with 8 agents at work** (31 seconds; 14.5 cards worked
out a second, fewer than the 21 of a run that doesn't count, as counting
slows the runtime):

| Read | By the card (`cards.ts`) | By its standing (`standing.ts`, `kit.ts`) | On the log? |
|---|---:|---:|---|
| `sessions.running` | 30 | 41 | Partly: a turn's start and end are `turn_delivery` rows |
| `changes.openingNext` | 26 | 14 | No: a set in memory |
| `sessions.onTasks` | 25 | | Partly, as `sessions.running` |
| The time | 16 | 18 (`kit/git/standsOn.ts`) | No |
| `changes.holds` | | 15 | Yes: `workspaces.held_at` |
| `changes.conflictStanding` | | 15 | Yes |
| `changes.inHands` | | 15 | Partly: checks are observations, not on the log |
| `changes.fixing` | | 15 | Partly, as above |
| `changes.unshipped` | | 12 | No: git, ahead of what was pushed |
| `changes.pushing` | | 12 | Partly: the time, a session in memory, observations |
| `changes.nothingBuilt` | 2.4 | | No: git |
| `changes.aheadOfOpen` | | 1.2 | No: git |
| Busy: `now`, `line`, `held`, `waitsForWorker`, `workers` | | 0 | `held`, `waitsForWorker` and `workers` are in memory |

A thread's screen read Sessions and Changes too, under one a second each.
`ALTHAR_COUNT_READS` now counts every read of the time in the runtime,
by the module on the stack where there is one, and else by the reading
fiber's span; the figures above are of a run with it (pass 2).

**The time is read about 2.4 times a card by the card's own rules,** in
`cards.ts` and in `standsOn.ts`'s `nowFor`. Around them, the store reads
it far more, for itself: in a card's span, about 78 reads a card are the read
lane timing each read's wait for a reader (two a read, through an
effect: `readLane.ts`) and the SQLite client's statement cache checking
an entry's age (a short run that split them found 57 and 20 a card).
Those decide nothing a card shows, so a client's store need not hold
them. The rest of the runtime read it about 1,450 times a second, the
agents' writes, the windows' reads and the read lane among them; a
screen's own reads of it (`boardProjections.ts`, `home.ts`, `thread.ts`)
can't be told from its store reads' in this count.

The first pass counted 435 reads a second by `standsOn.ts`, 20 a card,
and called the time a card's busiest read. It gave the counting clock to
Queries' layer alone, so it counted only the reads of services made with
that clock, and by the module on the stack. The recount, with the clock
wrapped for the whole runtime, finds 18 a second by `standsOn.ts`, and
about 20 a card by the statement cache, so those were most likely the
cache's reads made while `standsOn.ts` was on the stack. Sessions is the
card's busiest read: `sessions.running` and `sessions.onTasks` together
about 6.6 a card.

With the machine busy as well (the run's load phase), 4.6 cards were
worked out a second, against 10.7 in its idle phase and 14.5 in this
step, and the reads fell with them. `changes.aheadOfOpen` follows the
Ships the phases press: 8.2 a second idle and 3.6 under load, against
1.2 in the step.

**Busy is read only for a task that waits.** A card asks for the places
and the line only where its task waits for a place. In these runs places
outnumbered agents, so nothing waited. A further counting run gave 12
agents 4 places: 10.7 were in a turn at once, and still no card read
Busy. The run starts its agents while it seeds, and a turn of a session
already running didn't wait for a place. How often a waiting card reads
Busy wasn't measured.

**Git, for each card worked out.** Each look runs `git diff --raw
--numstat` against the base, `git diff --name-only HEAD` and `git
ls-files --others`. A read shares its looks among its cards, and a card
kept between reads is served only after its looks are taken again and
found the same. With 8 agents at work, one window and the edge (sync
0.1's one-window run, 46 seconds), the runtime spawned, a second:

| Git command | A second |
|---|---:|
| `rev-parse HEAD`, the index and `HEAD^{commit}` | 15 |
| `diff HEAD` and `ls-files` (a card's uncommitted and new files) | 3.8 each |
| `add`, `write-tree`, `commit-tree` (a turn's checkpoint) | 2.6 each |
| `merge-base` and `diff <base>` (a card's files) | 2.2 each |

**Per tool call:** the run started 64 turns of 8 tool calls, about 512
tool calls. It spawned `diff HEAD` and `ls-files` 176 times each, about
0.34 a tool call; `rev-parse HEAD` 240 times, about 0.47; and a
checkpoint's three commands 120 times each, about 1.9 a turn. A card's
look follows a change, not a tool call, so this is a rate, not a rule.
At 300,000 files, a look's two commands for what isn't committed (196 +
285 ms) come to about 0.16 s of git a tool call idle, and 0.22 s under
load.

**What each git look takes on a large repository** (warm cache, 7 runs
each, the median, then the median with the disk and every core busy, in
ms):

| Command | 10,000 files | 100,000 files | 300,000 files |
|---|---:|---:|---:|
| `diff --raw --numstat <base>` (a card's files) | 9 / 24 | 59 / 104 | 191 / 331 |
| `diff --name-only HEAD` (a card's uncommitted) | 9 / 21 | 53 / 105 | 196 / 308 |
| `ls-files --others` (a card's new files) | 9 / 16 | 73 / 133 | 285 / 345 |
| `status`, tracked only (`trackedStatus`) | 9 / 23 | 57 / 109 | 198 / 344 |
| `status`, untracked too (`look.ts`) | 12 / 35 | 111 / 201 | 397 / 697 |

The longest was 845 ms, `status` with untracked files at 300,000 under
load. Each repository had 1,000 files to a folder, 5 edited and 2 new.

**What it says:**

- **Sessions is the card's busiest read,** about 6.6 a card; the time is
  read about 2.4 times a card by its rules. A card that changes when a
  moment passes still needs its deadline in its object, as shape 1.2
  says, but it is few reads, not the most.
- **Five reads the log doesn't hold:**
  1. the time;
  2. Sessions' state in memory: whether it is stopping, handing over,
     accepting turns, held for usage, and what runs in the background;
  3. `changes.openingNext`, a pull request about to open;
  4. Busy's places held back, the tasks waiting for a worker and the
     workers' load;
  5. git: what a worktree has that isn't pushed or committed.

  And one the log holds only through another row: checks and pushes, kept
  as observations of an external link.
- **A card's git look is the cost that grows with the repository.** At
  300,000 files one look is about 0.7 s of git, three commands, and a
  second under load. Where many cards look at once in a large repository,
  git leaves the runtime's thread waiting on it, which is why the plan
  moves git off the writer.

**Commands:**

```sh
cd packages/runtime && ALTHAR_COUNT_READS=1 ALTHAR_RAMP=1,8 ALTHAR_RAMP_SECONDS=30 \
  ALTHAR_REPEATS=2 ALTHAR_PRESSES=2 ALTHAR_SHIPS=3 ALTHAR_DONES=2 \
  ALTHAR_AGENTS=8 ALTHAR_WINDOWS=2 bun run test:responsiveness
cd packages/runtime && ALTHAR_RUN=git bunx vp test run --config vite.real.config.ts tests/real/gitStatus.test.ts
```

Git's settings: `ALTHAR_GIT_FILES` (`10000,100000,300000`),
`ALTHAR_GIT_REPEATS` (7), `ALTHAR_GIT_OUT`.

**Not measured:** git with a cold cache; a real repository's shape
(history, large files, submodules); git on macOS, where `status` is often
slower; Busy's reads, which need a task waiting to start its agent.

## 0.5 A project in memory

**What:** the run's project read as objects: the project, its tasks, a
card for each, every item of every thread a screen can open, and its
notes. Each was read through today's queries, as the window reads it, and
encoded as JSON. A coordinator's `task` item comes from today's read with
its task's whole card (`cardOf`, `thread.ts`); it is held as a client
store would hold it, naming its task, with the card counted once among
the cards. They were then written to a table of objects (kind, id,
revision, body), and loaded back from it five times. The heap they take
was weighed after a forced collection, as the middle of three.

**A project with 11 open tasks** (the run's own, with a million changes):

| Kind | Objects | JSON | Mean | Largest | On the heap |
|---|---:|---:|---:|---:|---:|
| Project | 1 | 0.5 KB | 465 B | 465 B | 1.9 KB |
| Tasks | 400 | 115 KB | 289 B | 335 B | 155 KB |
| Cards | 400 | 211 KB | 527 B | 1.6 KB | 241 KB |
| Items | 7,079 | 2.33 MB | 329 B | 698 B | 3.56 MB |
| Notes | 40 | 9.6 KB | 241 B | 241 B | 12 KB |
| **All** | **7,920** | **2.67 MB** | | | **4.6 MB** |

The items are those of 23 threads: the long task's 5,000, the
coordinator's 2,000, of which 678 name a task, and the rest. 11 review
threads, of one item each, can't be read through a task's thread and were
left out. The 40 notes were added for the measure; the run makes none.

| Load | Time |
|---|---:|
| Through today's queries | 5.1 s |
| of it, the cards | 2.1 s |
| of it, every thread's items | 3.0 s, the coordinator's 1.9 s of it |
| From the table of objects, decoded | 22 ms (17 to 23) |
| The table on disk | 4.2 MB |

The machine was shared with another helper's tests during this recount,
so its times are rough.

**A project with 163 open tasks** (the 160-agent run's, with 100,000
changes, weighed after seeding, before its agents started):

| Kind | Objects | JSON | Mean | Largest | On the heap |
|---|---:|---:|---:|---:|---:|
| Project | 1 | 0.5 KB | 467 B | 467 B | 1.9 KB |
| Tasks | 400 | 123 KB | 307 B | 338 B | 170 KB |
| Cards | 400 | 379 KB | 948 B | 1.6 KB | 443 KB |
| Items | 8,143 | 2.78 MB | 342 B | 703 B | 4.16 MB |
| Notes | 40 | 9.6 KB | 241 B | 241 B | 12 KB |
| **All** | **8,984** | **3.29 MB** | | | **5.5 MB** |

Its items are those of 327 threads, 830 of the coordinator's naming a
task.

| Load | Time |
|---|---:|
| Through today's queries | 23.7 s |
| of it, the cards | 4.5 s |
| of it, every thread's items | 19.2 s, the coordinator's 6.2 s of it |
| From the table of objects, decoded | 26 ms (25 to 28) |
| The table on disk | 5.3 MB |

These are from the second of two runs, which nothing else on the machine
overlapped; the first, which another helper's tests did, took 27.0 s and
27 ms, with the same objects.

**Before the recount,** each coordinator `task` item held its whole card.
The figures were then 7,944 objects and 3.03 MB of JSON for the run's
project, and 8,990 objects, 4.22 MB of JSON and 6.5 MB of heap for the
larger one, which took 30.2 s through today's queries and 59 ms from the
table of objects.

**What it says:**

- **A project is 2.7 to 3.3 MB of JSON and 4.6 to 5.5 MB of heap,** with
  11 or 163 tasks open. The heap is about 1.7 times the JSON. A phone can
  hold one whole; so can a window, for a few projects.
- **Items are 84 to 87% of it.** A thread's items are what a client's
  store must bound, as the sync plan's lazy pages do. Cards, tasks and
  the project together are 327 to 503 KB: every card of a project fits
  in memory on any client.
- **A project with more open tasks has larger cards:** 948 B on average
  with 163 open, against 527 B with 11: an open card carries its change,
  its checks and its places.
- **Loading objects is two to three orders of magnitude faster than
  reading through today's queries:** 22 ms to 5.1 s, and 26 ms to 24 s
  for the larger project. The queries work every card out again, with
  its git look, and read every thread page by page.

**Command:**

```sh
cd packages/runtime && ALTHAR_OBJECTS=1 ALTHAR_PHASES= ALTHAR_AGENTS=8 \
  ALTHAR_WINDOWS=2 ALTHAR_REPEATS=1 ALTHAR_PRESSES=1 ALTHAR_SHIPS=1 \
  ALTHAR_DONES=1 bun run test:responsiveness
```

`ALTHAR_PHASES=` stops it after the objects and a quiet read of each
screen; it takes about a minute. `ALTHAR_NOTES` (40) sets the notes it
adds.

**Not measured:** a phone's heap (Hermes), which isn't V8's; a
project with more than one long thread; the client store's indexes.

## 0.7 A runtime at a team's size

**What:** 160 scripted agents, each on a task of its own, given work in
steps of 8, 40, 80 and 160, each step held 30 seconds. Two windows and the
edge followed the feed, and a rename was timed at most once a second.
First on one project, then across ten in one runtime. The store was the
run's, with 100,000 changes rather than a million, to keep seeding the 160
tasks to about 8 minutes. The places were lifted to 170 (`ALTHAR_PLACES`).

The budgets (`tests/real/budgets.ts`): a call's p95 within 100 ms, the
event loop's p99 within 50 ms and its longest within 100 ms.

Each step was held twice: with the windows following the feed and
reading their screens again, and then, as `ramp-<n>-still`, with the
windows still: they heard the feed but read nothing again for it. Each
step waited until nothing else was at work on the machine, and was taken
again, up to three times, where something was (`ALTHAR_RAMP_QUIET`);
every step below ran alone. The runtime was the tree as it then stood,
with step 1.1's log places in progress.

The scripted agents use the in-process transport (`InProcess`): their
timers and the chunks they stream run on the runtime's own event loop, the
one measured. What they cost by themselves was measured apart, with the
storm's loop alone (`storm.ts`'s turn, writing to a stream that is read
and dropped, in a process of its own): 62 agents streaming 4,100 chunks a
second took 4.8% of a core, about 12 µs a chunk, and 8 agents 3%. What the
runtime does with what they stream is the rest, and real agents would ask
it of the runtime as well, through a process's pipe rather than in memory,
but more slowly than these.

"A change heard" is the first window's; the second's was within about
10% at the median. A screen's "shown" counts only changes heard in its
step.

**One project, 163 open tasks** (windows following; still, below each):

| Agents given work | In a turn | Loop: median / p99 / longest | Rename: median / p95 | Commits a second | Change rows a second | A change heard: median / p95 |
|---:|---:|---|---|---:|---:|---|
| 8 | 7.0 | 20 / 91 / 242 ms | 29 / 139 ms | 70 | 64 | 39 / 141 ms |
| 8, still | 7.2 | 23 / 105 / 231 ms | 33 / 280 ms | 63 | 58 | 50 / 173 ms |
| 40 | 33 | 34 / 244 / 466 ms | 73 / 443 ms | 146 | 141 | 120 / 508 ms |
| 40, still | 29 | 35 / 292 / 446 ms | 151 / 561 ms | 126 | 125 | 117 / 593 ms |
| 80 | 53 | 46 / 396 / 624 ms | 339 / 829 ms | 174 | 173 | 194 / 940 ms |
| 80, still | 55 | 57 / 306 / 472 ms | 270 / 1,035 ms | 159 | 166 | 263 / 662 ms |
| 160 | 80 | 84 / 476 / 613 ms | 468 / 1,169 ms | 182 | 204 | 458 / 1,158 ms |
| 160, still | 66 | 92 / 670 / 919 ms | 645 / 1,264 ms | 163 | 190 | 555 / 1,154 ms |

| Agents given work | Commits per agent in a turn, a minute | Cards worked out a second | Coordinator shown, median |
|---:|---:|---:|---:|
| 8 | 603 | 29 | 3.1 s |
| 40 | 263 | 14 | 4.6 s |
| 80 | 197 | 9 | 21 s, of 2 |
| 160 | 136 | 4.5 | none in the step |

The board, the home and the projects never answered a window within a
step on this project. An earlier run timed the board from the test as
well, with steps of 8, 20, 40, 80 and 160. Each board read held its step
until it answered, so the steps ran 74, 191 and 509 seconds, and the
container restarted during the fourth. It found:

| Agents at work | A board read | A task opened again |
|---:|---:|---:|
| none | 3.8 s | 0.26 s |
| 8 | 68 s | 5.4 s |
| 20 | 166 s | 25 s |
| 38 | 470 s | 39 s |

The same board with 15 open tasks takes 0.37 s with nothing at work, and
1.4 s with 8 agents (sync 0.1).

**Ten projects, 16 agents and about 2 open tasks each** (the first
project 19 open):

| Agents given work | In a turn | Loop: median / p99 / longest | Rename: median / p95 | Commits a second | Change rows a second | A change heard: median / p95 |
|---:|---:|---|---|---:|---:|---|
| 8 | 6.9 | 21 / 96 / 148 ms | 34 / 153 ms | 68 | 62 | 41 / 155 ms |
| 8, still | 7.0 | 19 / 95 / 138 ms | 39 / 164 ms | 64 | 53 | 39 / 162 ms |
| 40 | 30 | 30 / 312 / 613 ms | 111 / 669 ms | 132 | 124 | 103 / 655 ms |
| 40, still | 28 | 43 / 316 / 551 ms | 127 / 548 ms | 117 | 113 | 163 / 572 ms |
| 80 | 54 | 67 / 340 / 363 ms | 313 / 1,092 ms | 142 | 146 | 224 / 834 ms |
| 80, still | 52 | 60 / 335 / 403 ms | 294 / 842 ms | 149 | 158 | 320 / 775 ms |
| 160 | 64 | 96 / 354 / 446 ms | 354 / 636 ms | 165 | 187 | 498 / 933 ms |
| 160, still | 93 | 86 / 380 / 472 ms | 511 / 815 ms | 211 | 224 | 418 / 786 ms |

Its first project's coordinator was shown in 3.7, 5.0 and 25 s at 8, 40
and 80 agents, the projects in 0.47, 0.72, 3.3 and 14 s, and its board in
21 s at 8 and 19 s at 40, then not within a step. The workspace, which holds
every project's open cards, took 2.8 s with nothing at work, and never
answered under load.

The first pass, before the windows could be still and the steps wait for
quiet, found the same within the runs' spread: a loop p99 of 109 to 491
ms, and about 200 commits a second at 160.

**What it says:**

- **The windows' reads aren't what breaks the budgets.** With the windows
  still, each step's loop and rename are the same as with them following,
  within the spread between runs: at 8 agents a loop p99 of 95 to 105 ms
  still against 91 to 96 following, at 160 380 to 670 against 354 to 476.
  Two windows and the edge reading their screens again add little to what
  the runtime does by itself.
- **Nor are the scripted agents.** Their own loop takes about 5% of a
  core at 62 agents in a turn. The rest is the runtime's own work on what
  they stream: each chunk recorded and committed, its change noted and
  sent on the feed, and every change that touches a card working it out
  again (`cardWatcher.ts`), with its store reads waiting for a reader (the
  runtime logged "A read waited for room on a store reader" 132 times on
  one project and 123 across ten). At 160 agents across ten projects,
  cards being worked out again held 75 to 95 seconds a second of the
  runtime's time, summed with their waits.
- **So today's runtime misses the budgets at 8 agents, by itself:** the
  loop's p99 is 91 to 105 ms against 50, and a rename's p95 139 to 280 ms
  against 100. Past about 80 agents it makes no more progress: 140 to 210
  commits and about 200 change rows a second in all, with 64 to 93 of 160
  agents in a turn, each making about a quarter of what it made at 8.
- **The store isn't the limit.** 200 commits a second is about a thirtieth
  of what one writer commits through the store, idle (0.1), and a ninth
  with the disk and the cores busy.
- **Open cards are what costs most.** A board of 163 open cards takes
  3.8 s with nothing at work and over a minute with 8 agents; one of 15
  takes 0.37 s. Spreading the agents across ten projects didn't help: the
  workspace holds every project's cards, and the runtime's thread is shared.
- **What it says of a runtime in TypeScript holding a team:** the cost
  measured is work per change, done on the one thread, much of it again
  for each change: cards worked out again and their reads. What a change
  must cost, a commit through the store, is about 100 µs: at 200 changes
  a second, 2% of the thread. Objects kept on the log (1.2), each worked
  out once as its change is made and read rather than worked out again,
  remove the largest part; git off the runtime's thread and streams on
  the live lane come next, as `thread_item` rows are 59 to 79% of the
  change log at every step. Nothing here says the language is the limit,
  nor that a Rust writer would help: it would speed what isn't the
  bottleneck. Whether a runtime then holds 160 is for 0.7 to measure
  again after 1.2.

**Commands:**

```sh
cd packages/runtime && ALTHAR_AGENTS=160 ALTHAR_PLACES=170 ALTHAR_PROJECTS=1 \
  ALTHAR_RAMP=8,40,80,160 ALTHAR_RAMP_SECONDS=30 ALTHAR_RAMP_PROBES=rename \
  ALTHAR_PHASES= ALTHAR_REPEATS=1 ALTHAR_PRESSES=1 ALTHAR_SHIPS=1 \
  ALTHAR_DONES=1 ALTHAR_WINDOWS=2 ALTHAR_CHANGES=100000 ALTHAR_MINUTES=40 \
  bun run test:responsiveness
```

And the same with `ALTHAR_PROJECTS=10`. Each took about 13 minutes, 8 of
them seeding. Each step's figures are also written to the log as it ends.
`ALTHAR_RAMP_STILL=1` holds each step again with the windows still, as
`ramp-<n>-still`: they hear the feed but read no screen again.
`ALTHAR_RAMP_QUIET` names a command run with `wait` before each step and
`since <ms>` after it, which fails where something else was at work, and
the step is taken again. `ALTHAR_OBJECTS=1` weighs the project as well.
The pass-2 runs gave all three, and took 20 to 22 minutes each.

**Not measured, or lowered:** a million changes (100,000 here); a phase
with the presses and the machine busy as well (left out, as every read
took minutes); agents on workers, which take no place here; a machine
with more than 4 cores. The scripted agents stream far faster than models
do, so at a given count they ask more of the runtime than real agents.

## Sync 0.1, the desktop's part

**What:** 8 agents at work for 45 seconds, at the full store, with 1, 2,
4 and 8 windows and the edge, one run each. Each window is a worker
thread that follows the feed and reads again as the app does: odd windows
show the project's screen (its board, its coordinator's thread and the
projects); even windows show the long task's thread and the projects. For
each window the run counts:

- **reads per change:** API reads it made, over the changes it heard;
- **bytes a minute:** the feed's events it was sent, and the answers to
  its reads;
- **heard:** from when the change was noted (`change_log.changed_at`,
  which the ledger stamps as it notes the change, before its commit) to
  the window hearing it;
- **shown:** from the first change a screen hadn't shown to the answer of
  the read that shows it. It includes the window's own pacing: it gathers
  changes for 60 ms, and reads each screen one at a time.

These are of the second pass: each run's step waited for the machine to
be quiet, and the one-window run's was taken twice, as another helper's
build overlapped the first. Its runtime had step 1.1's work in progress.

**Per window** (the first window, on the project's screen; the reads of
the second, on the thread, in brackets). "Heard" and "Shown: projects"
are the slowest window's, by its median; the other columns are the
first window's. Bytes are the JSON's bytes.

| Windows | Reads per change | KB a minute: sent, read | Heard, median / p95 | Shown: projects | Shown: coordinator | Shown: board |
|---:|---:|---|---|---|---|---|
| 1 | 0.14 | 2,760, 1,677 | 22 / 83 ms | 131 / 252 ms | 1.8 / 3.3 s | 3.1 / 7.7 s |
| 2 | 0.17 (0.05) | 3,153, 2,191 (188) | 19 / 66 ms | 133 / 241 ms | 1.0 / 2.6 s | 1.9 / 4.1 s |
| 4 | 0.16 (0.05) | 2,781, 1,838 (157) | 26 / 109 ms | 168 / 383 ms | 1.4 / 2.8 s | 1.9 / 5.9 s |
| 8 | 0.14 (0.04) | 2,870, 1,478 (119) | 26 / 94 ms | 226 / 611 ms | 1.9 / 4.2 s | 2.6 / 5.0 s |

The board was shown 15 to 25 times in each run. The thread's window was
shown one change in every run, so its "shown" is one sample, and is left
out. The edge read under one read in a hundred changes, and showed the
workspace 2.7 to 3.8 seconds after a change.

**The runtime, for all its windows:**

| Windows | Read calls a second | Their time, summed | Statements' time, summed | Commits a second | Loop p99 | A board read, median |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 9.4 | 13.1 s/s | 3.8 s/s | 72 | 56 ms | 2.6 s |
| 2 | 17.0 | 10.8 s/s | 5.2 s/s | 84 | 50 ms | 1.6 s |
| 4 | 28.5 | 25.6 s/s | 10.8 s/s | 75 | 60 ms | 2.2 s |
| 8 | 45.7 | 60.8 s/s | 30.6 s/s | 75 | 60 ms | 2.0 s |

Summed times count reads that overlap, waits for a reader included, so
they pass a second a second.

**Against the first pass,** which ran at `f9f55da9` on a machine to
itself, but counted the JSON's characters and let shown times carry from
the phase before: the heard and shown times are alike up to 4 windows.
At 8, the first pass saw heard double (47 / 191 ms), the board shown
once, and commits fall from 73 to 55 a second with the loop's p99 at
109 ms; this pass saw none of that. The thread's window read about
1,100 KB a minute then and 120 to 190 now, and each window is sent a
fifth more of the feed: the runtime here had 1.1's work in progress,
which changes the feed (`feed.ts`), and which change did it, this run
can't say.

**What it says:**

- **A change reaches a window in about 20 to 26 ms,** at p95 under
  110 ms, with up to 8 windows.
- **The time to show it is the time to read a screen again.** The board's
  read takes about 2 s with 8 agents at work, and a change waits for the
  read under way and the next. The feed is not the delay.
- **Each window adds about 5 read calls a second and 7 s of read time a
  second** (9.4 to 45.7 calls and 13 to 61 s from 1 window to 8). At 8
  windows, the reads' summed time is 61 seconds a second, most of it
  waiting for a store reader, but commits and the loop held, unlike the
  first pass. Where 8 windows' reads tip the runtime over lies close to
  this machine's spread.
- **Bytes are dominated by the feed:** about 2.8 MB a minute a window,
  some 730 bytes a change, whatever the window shows. Reads add 0.1 to
  2.2 MB a minute. A store of objects would read none of this again.
- The thread's window was on the long task, which isn't at work, so its
  "shown" is of one change. A window on a thread at work wasn't measured.
- **"Heard" includes the commit.** It starts as the ledger notes the
  change, before the transaction commits, so it is the commit and the
  feed together.

**Command** (for 1, 2, 4 and 8):

```sh
cd packages/runtime && ALTHAR_WINDOWS=4 ALTHAR_PHASES=idle ALTHAR_REPEATS=1 \
  ALTHAR_PRESSES=1 ALTHAR_SHIPS=1 ALTHAR_DONES=1 ALTHAR_RAMP=8 \
  ALTHAR_RAMP_SECONDS=45 ALTHAR_AGENTS=8 bun run test:responsiveness
```

The "sync" rows of the run's results hold each window's figures. The
second pass added `ALTHAR_RAMP_QUIET`, as 0.7's did.

**Not measured:** the phone's part, through the relay; a real Electron
window, whose renderer also has to draw; windows on other machines.

## What is left

- **0.7 after 1.2,** with cards kept as objects on the log, to see
  whether a runtime then holds 160 agents; and with the agents in
  processes of their own, and models' pace rather than the storm's.
- **A machine of its own.** This container is shared, and its figures
  move by a quarter between runs a few minutes apart; the commits bench
  in particular is worth running on a Mac, with `fullfsync`.
- **Nothing countable over the tree came out of Phase 0,** so
  `.github/measures.json` gains no count from it. The feed's hand-kept
  sets of what each screen follows (`feed.ts`) become one in the sync
  plan's 2.5, as they retire.
