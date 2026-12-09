# Shape, Phase 0: the measures

The measures of [the shape plan's Phase 0](../plans/shape.md#phase-0-measure-s-each)
that are numbers: 0.1, 0.2, 0.3, 0.5 and 0.7. Also the desktop's part of
[the sync plan's 0.1](../plans/sync.md#phase-0-measure-one-rule-the-phone-resumes).
0.4 is a census, in [What spans projects](what-spans-projects.md).

Everything ran on 8 and 9 December 2026, on althar at `f9f55da9` with this note's
harness on top. The machine was a Linux container with 4 cores, 15 GB of
memory, Node 22.23.5 and git 2.43.0. Measurements ran one at a time, with
nothing else at work.

## In short

- **0.1 Commits.** The plan's 12,000 a second at NORMAL holds for SQLite
  alone (13,259). Through the store's own layer a commit costs 144 µs:
  4,577 a second at NORMAL, 3,305 at FULL. With the disk busy, FULL falls
  to 570, at 20 ms p99. No commit took a second; `fullfsync` can't be
  measured here, and the bench runs on a Mac as it is.
- **0.2 Per agent.** A scripted agent at work makes about 550 commits and
  480 change rows a minute, 70% of them `thread_item`. At 160 agents
  each makes a third of that, as the runtime slows them. SQL for a
  person's own store is below.
- **0.3 A card's reads.** The time is the busiest, about 20 reads a card.
  Five reads the log doesn't hold: the time, Sessions' state in memory, a
  pull request about to open, Busy's places and workers, and git. A git
  look at 300,000 files takes 0.2 to 0.4 s a command, 0.7 s under load.
- **0.5 A project in memory.** 8,000 to 9,000 objects: 3 to 4 MB of JSON,
  5 to 6.5 MB of heap. Items are nearly 90% of it; a project's tasks and
  cards are under 0.5 MB. Objects load in 27 to 59 ms; today's queries
  take 30 s for the same.
- **0.7 A team's size.** Today's runtime doesn't hold 160 agents on 4
  cores, on one project or ten. It breaks the budgets at 8, and past 80
  it makes no more progress, at about 200 commits a second. The writer
  isn't the limit; working cards out again and the windows' reads are.
- **Sync 0.1.** A change reaches a window in about 25 ms. A screen shows
  it 0.1 to 6 s later, as it reads the screen again. Each window sends
  about 2.2 MB a minute of the feed, and each window up to 4 adds 3.4 s
  of read time a second to the runtime. At 8 windows it saturates.

## How it was run

- **The responsiveness run** (`packages/runtime/tests/real/`) does the
  runtime's measures. It is today's runtime with scripted agents, two
  windows and the edge, each on a thread of its own, reading as the app
  does. Its store is 400 tasks, a thread of 5,000 items, a coordinator of
  2,000, and a million changes. This note adds to it:
  - `ALTHAR_RAMP`: agents at work in steps (say `8,20,40,80,160`), each held
    `ALTHAR_RAMP_SECONDS`. A rename, a board and a task opened again are
    timed once a second meanwhile, or those `ALTHAR_RAMP_PROBES` names.
    `ALTHAR_PHASES=` (empty) runs the ramp alone.
  - `ALTHAR_PROJECTS`: projects the agents share, as evenly as they go.
  - `ALTHAR_PLACES`: the places among agents at work. A machine gives at
    most 16 (`MOST_AT_ONCE`), so 160 agents need it. The run lifts the cap
    with a mock; the runtime is unchanged.
  - `ALTHAR_COUNT_READS=1`: every read a screen makes of Sessions, Busy,
    Changes and the time, by the module that made it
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
- Neither the benches nor the runs are in CI. Each has its own Vitest
  config, as the responsiveness run already had.

## 0.1 The store's commits

**What:** small commits, one after another, for 3 seconds each. Each
commit changes one thread item and writes its change, as a streamed chunk
does. Two ways:

- **SQLite alone:** node:sqlite with the store's settings (WAL,
  `locking_mode = EXCLUSIVE`, foreign keys). Each commit is the item's
  update, its `change_log` row and `change_log_of` row, between `BEGIN
  IMMEDIATE` and `COMMIT`.
- **Through the store:** the same change through `@effect/sql`'s
  `withTransaction` and the ledger's `notify`, as the runtime writes.

Each ran idle, and with the disk busy as the responsiveness run's load
makes it: two processes each writing 32 MB, syncing it and starting
again, without end. The last rows add a busy loop on every core.

**One change a commit:**

| Way | Setting | Load | Commits a second | Median | p99 | Longest |
|---|---|---|---:|---:|---:|---:|
| SQLite alone | NORMAL | idle | 13,259 | 37 µs | 0.3 ms | 13 ms |
| SQLite alone | FULL | idle | 7,306 | 112 µs | 0.4 ms | 4 ms |
| Through the store | NORMAL | idle | 4,577 | 144 µs | 2.1 ms | 14 ms |
| Through the store | FULL | idle | 3,305 | 244 µs | 2.3 ms | 5 ms |
| SQLite alone | NORMAL | the disk busy | 5,245 | 40 µs | 0.4 ms | 42 ms |
| SQLite alone | FULL | the disk busy | 1,207 | 143 µs | 18 ms | 53 ms |
| Through the store | NORMAL | the disk busy | 2,925 | 153 µs | 2.6 ms | 48 ms |
| Through the store | FULL | the disk busy | 570 | 327 µs | 20 ms | 34 ms |
| SQLite alone | NORMAL | disk and cores busy | 2,932 | 40 µs | 7.3 ms | 102 ms |
| SQLite alone | FULL | disk and cores busy | 899 | 143 µs | 19 ms | 31 ms |
| Through the store | NORMAL | disk and cores busy | 1,703 | 129 µs | 9.1 ms | 89 ms |
| Through the store | FULL | disk and cores busy | 494 | 294 µs | 21 ms | 45 ms |

**In groups** (changes a second, through the store; the median commit in
brackets):

| Setting | Load | 1 | 4 | 16 | 64 | 256 |
|---|---|---:|---:|---:|---:|---:|
| NORMAL | idle | 4,577 (0.1 ms) | 7,827 | 8,766 | 11,071 | 10,785 (22 ms) |
| FULL | idle | 3,305 (0.2 ms) | 6,051 | 8,900 | 10,368 | 10,530 (23 ms) |
| NORMAL | disk and cores busy | 1,703 (0.1 ms) | 3,410 | 3,839 | 4,025 | 4,988 (46 ms) |
| FULL | disk and cores busy | 494 (0.3 ms) | 850 | 1,852 | 2,831 | 4,215 (56 ms) |

SQLite alone in groups of 256 took 24,817 changes a second at NORMAL and
21,668 at FULL, idle.

**What it says:**

- **The plan's 12,000 at NORMAL holds,** for SQLite alone: 13,259. Its
  3,600 at FULL is low for SQLite alone (7,306) and right for a commit
  through the store (3,305).
- **The store's own layer costs more than the sync.** Through `@effect/sql`
  and the ledger, a commit takes 144 µs to SQLite's 37 µs. That is the
  ceiling a single writer meets first, at about 4,600 a second.
- **A busy disk hurts FULL most:** 570 a second, 20 ms at p99. NORMAL keeps
  2,925. With the cores busy too, NORMAL falls to 1,703 and its longest
  commit is 89 ms.
- **No commit took a second here.** The longest was 102 ms. The plan's "up
  to a second" came from a Mac, with `fullfsync`, which this container
  can't do. It is not confirmed or refuted here.
- **Groups pay at FULL under load:** from 494 to 4,215 changes a second at
  256 a group, but each commit then takes 56 ms. Idle, groups past 64 gain
  nothing.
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
`ALTHAR_STRESS=0,2 ALTHAR_COMMIT_LOADS=busy`.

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
| Commits | 546 |
| of them, transactions that wrote | 457 |
| of them, writes outside a transaction | 90 |
| Change log rows | 483 |
| `thread_item` | 343 |
| `user_input` | 55 |
| `turn_delivery` | 41 |
| `task` | 27 |
| `card` | 11 |
| `mutation_receipt` | 6 |
| `external_link` | 2 |

Read-only transactions, 1,100 in the 45 seconds, are left out.
`mutation_receipt` and some of `task` are the run's own rename, once a
second. In all, 8 agents made 73 commits and 64 change log rows a second.

How the rate holds with more agents is in [0.7](#07-a-runtime-at-a-teams-size).

**Command** (as sync 0.1's one-window run, below):

```sh
cd packages/runtime && ALTHAR_WINDOWS=1 ALTHAR_PHASES=idle ALTHAR_REPEATS=1 \
  ALTHAR_PRESSES=1 ALTHAR_SHIPS=1 ALTHAR_DONES=1 ALTHAR_RAMP=8 \
  ALTHAR_RAMP_SECONDS=45 bun run test:responsiveness
```

The "per agent" and "store" rows of `test-results/responsiveness-run.json`
hold it.

### On a person's own store

A dogfood store wasn't available here. A person can measure their own.

**Where it is:**

- macOS: `~/Library/Application Support/Althar/althar.sqlite`
- Linux and Windows: `$XDG_DATA_HOME/althar/althar.sqlite`, else
  `~/.local/share/althar/althar.sqlite` (`%USERPROFILE%` on Windows)
- Or under `ALTHAR_PROFILE`, where it is set. A profile from before the
  rename has `charrette.sqlite` in `Charrette`.

Althar holds the store with an exclusive lock while it runs. Quit Althar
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

**Reads a second, with 8 agents at work** (31 seconds; 21 cards worked
out a second):

| Read | By the card (`cards.ts`) | By its standing (`standing.ts`, `kit.ts`) | On the log? |
|---|---:|---:|---|
| The time | 25 | 435 (`kit/git/standsOn.ts`) | No |
| `sessions.running` | 46 | 59 | Partly: a turn's start and end are `turn_delivery` rows |
| `sessions.onTasks` | 42 | | Partly, as above |
| `changes.openingNext` | 37 | 21 | No: a set in memory |
| `changes.holds` | | 21 | Yes: `workspaces.held_at` |
| `changes.conflictStanding` | | 21 | Yes |
| `changes.inHands` | | 21 | Partly: checks are observations, not on the log |
| `changes.fixing` | | 21 | Partly, as above |
| `changes.unshipped` | | 17 | No: git, ahead of what was pushed |
| `changes.pushing` | | 17 | Partly: the time, a session in memory, observations |
| `changes.nothingBuilt` | 4 | | No: git |
| `changes.aheadOfOpen` | | 2 | No: git |
| Busy: `now`, `line`, `held`, `waitsForWorker`, `workers` | | 0 | `held`, `waitsForWorker` and `workers` are in memory |

A thread's screen read Sessions and Changes too, under one a second each.

With the machine busy as well, every read fell by half or more, as fewer
cards were worked out (8 a second).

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
found the same. With 8 agents at work the runtime spawned, a second:

| Git command | A second |
|---|---:|
| `rev-parse HEAD`, the index and `HEAD^{commit}` | 15 |
| `diff HEAD` and `ls-files` (a card's uncommitted and new files) | 3.8 each |
| `add`, `write-tree`, `commit-tree` (a turn's checkpoint) | 2.6 each |
| `merge-base` and `diff <base>` (a card's files) | 2.2 each |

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

- **The time is the card's busiest read,** about 20 a card. A card that
  changes when a moment passes needs its deadline in its object, as
  shape 1.2 says.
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
  ALTHAR_REPEATS=2 ALTHAR_PRESSES=2 bun run test:responsiveness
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
encoded as JSON. They were then written to a table of objects (kind, id,
revision, body), and loaded back from it five times. The heap they take
was weighed after a forced collection, as the middle of three.

| Kind | Objects | JSON | Mean | Largest | On the heap |
|---|---:|---:|---:|---:|---:|
| Project | 1 | 0.5 KB | 465 B | 465 B | 1.9 KB |
| Tasks | 400 | 116 KB | 289 B | 335 B | 156 KB |
| Cards | 400 | 212 KB | 531 B | 1.6 KB | 243 KB |
| Items | 7,103 | 2.70 MB | 380 B | 1.7 KB | 3.96 MB |
| Notes | 40 | 9.6 KB | 241 B | 241 B | 12 KB |
| **All** | **7,944** | **3.03 MB** | | | **5.0 MB** |

The items are those of 27 threads: the long task's 5,000, the
coordinator's 2,000 and the rest. 11 review threads, of one item each,
can't be read through a task's thread and were left out. The 40 notes were
added for the measure; the run makes none.

The same measure on a project with 164 open tasks rather than 15 (the
160-agent run's, before its agents started, with 100,000 changes):

| Kind | Objects | JSON | On the heap |
|---|---:|---:|---:|
| Tasks | 400 | 123 KB | 170 KB |
| Cards | 400 | 380 KB (mean 949 B) | 443 KB |
| Items | 8,149, of 328 threads | 3.71 MB | 5.23 MB |
| **All**, with the project and notes | **8,990** | **4.22 MB** | **6.5 MB** |

**Load time:**

| Project | Through today's queries | Cards of it | Items of it | From the table of objects | The table on disk |
|---|---:|---:|---:|---:|---:|
| 15 open tasks | 7.3 s (counting on) | 3.1 s | 4.2 s | 27 ms (26 to 28) | 4.8 MB |
| 164 open tasks | 30.2 s | 6.4 s | 23.8 s | 59 ms (37 to 61) | 7.7 MB |

The first was read during a counting run, so its time through the
queries is high by an unknown part. The second wasn't.

**What it says:**

- **A project the size of the run's is 3 to 4 MB of JSON and 5 to 6.5 MB of
  heap.** The heap is about 1.6 times the JSON. A phone can hold it whole;
  so can a window, for a few projects.
- **Items are 88 to 89% of it.** A thread's items are what a client's store
  must bound, as the sync plan's lazy pages do. Cards, tasks and the
  project together are 330 to 500 KB: every open card of a project fits
  in memory on any client.
- **An open card is about twice the size of a settled one** (949 B to 531
  B on average): its change, its checks and its places.
- **Loading objects is about 500 times faster than reading through
  today's queries:** 59 ms to 30 s. The queries work every card out
  again, with its git look, and read every thread page by page.

**Command:**

```sh
cd packages/runtime && ALTHAR_OBJECTS=1 bun run test:responsiveness
```

`ALTHAR_NOTES` (40) sets the notes it adds.

**Not measured:** a phone's heap (Hermes), which isn't V8's; a
project with more than one long thread; the client store's indexes.

## 0.7 A runtime at a team's size

**What:** 160 scripted agents, each on a task of its own, given work in
steps of 8, 40, 80 and 160, each step held 30 seconds. Two windows and the
edge followed the feed, and a rename was timed once a second. First on one
project, then across ten in one runtime. The store was the run's, with
100,000 changes rather than a million, to keep seeding the 160 tasks to
about 8 minutes. The places were lifted to 170 (`ALTHAR_PLACES`).

The budgets (`tests/real/budgets.ts`): a call's p95 within 100 ms, the
event loop's p99 within 50 ms and its longest within 100 ms.

**One project, 163 open tasks:**

| Agents given work | In a turn | Loop: median / p99 / longest | Rename: median / p95 | Commits a second | Change rows a second | A change heard: median / p95 |
|---:|---:|---|---|---:|---:|---|
| 8 | 6.9 | 20 / 109 / 223 ms | 22 / 180 ms | 70 | 64 | 38 / 154 ms |
| 40 | 29 | 31 / 231 / 592 ms | 87 / 618 ms | 147 | 146 | 128 / 538 ms |
| 80 | 58 | 45 / 394 / 935 ms | 331 / 909 ms | 182 | 176 | 193 / 996 ms |
| 160 | 70 | 63 / 391 / 596 ms | 457 / 1,464 ms | 202 | 235 | 424 / 1,204 ms |

| Agents given work | Commits per agent in a turn, a minute | Rows per agent, a minute | Cards worked out a second | Coordinator shown, median | Projects shown, median |
|---:|---:|---:|---:|---:|---:|
| 8 | 613 | 561 | 28 | 2.7 s | 0.24 s |
| 40 | 304 | 302 | 17 | 14.5 s | 2.2 s |
| 80 | 190 | 183 | 7 | 42 s | 9.2 s |
| 160 | 173 | 202 | 11 | 83 s | 20 s |

The board and the home never answered a window within a 30-second step,
at any step. An earlier run timed the board from the test as well, with
steps of 8, 20, 40, 80 and 160. Each board read held its step until it
answered, so the steps ran 74, 191 and 509 seconds, and the container
restarted during the fourth. It found:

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
| 8 | 6.9 | 21 / 114 / 210 ms | 34 / 312 ms | 65 | 58 | 41 / 199 ms |
| 40 | 31 | 36 / 237 / 329 ms | 98 / 738 ms | 135 | 129 | 108 / 547 ms |
| 80 | 54 | 54 / 358 / 821 ms | 235 / 539 ms | 171 | 174 | 244 / 724 ms |
| 160 | 62 | 79 / 491 / 734 ms | 473 / 1,337 ms | 161 | 189 | 423 / 1,185 ms |

The first project's board answered its window in 22 s at 8 agents and 37
s at 40, then not within a step. The home, which holds every project's
open cards, took 2.8 s with nothing at work, and never answered under
load.

**What it says:**

- **Today's runtime doesn't hold 160 agents on 4 cores, on one project or
  across ten.** It breaks the budgets at 8 agents already: the loop's p99
  is 109 to 114 ms and a rename's p95 180 to 312 ms. With the project of
  15 open tasks it was 70 ms and 109 ms (sync 0.1).
- **It slows rather than fails.** Past about 80 agents it makes no more
  progress: about 200 commits and 235 change rows a second in all. Of 160
  agents given work, 62 to 70 are in a turn at once; each makes about a
  quarter of what it made at 8.
- **The store isn't the limit.** 200 commits a second is a twentieth of
  what one writer commits through the store (0.1). The time goes to the
  runtime's one thread: working cards out again, with their git looks,
  and the windows' reads, which wait for a store reader (the runtime
  logged "A read waited for room on a store reader" 48 times on one
  project and 47 across ten).
- **Open cards are what costs most.** A board of 163 open cards takes
  3.8 s with nothing at work and over a minute with 8 agents; one of 15
  takes 0.37 s. Spreading the agents across ten projects didn't help: the
  home holds every project's cards, and the runtime's thread is shared.
- **Hence, for the plan:** the measures point at the reads, not at the
  writer. Objects kept on the log (1.2), which a window reads rather than
  working cards out again, remove the largest cost. Moving git off the
  runtime's thread and streams to the live lane come next: `thread_item`
  rows are 58 to 78% of the change log at every step. A Rust writer would
  speed what isn't the bottleneck. Whether a runtime then holds 160 is for
  0.7 to measure again after 1.2.

**Commands:**

```sh
cd packages/runtime && ALTHAR_AGENTS=160 ALTHAR_PLACES=170 ALTHAR_PROJECTS=1 \
  ALTHAR_RAMP=8,40,80,160 ALTHAR_RAMP_SECONDS=30 ALTHAR_RAMP_PROBES=rename \
  ALTHAR_PHASES= ALTHAR_CHANGES=100000 ALTHAR_MINUTES=40 bun run test:responsiveness
```

And the same with `ALTHAR_PROJECTS=10`. Each took about 13 minutes, 8 of
them seeding. Each step's figures are also written to the log as it ends.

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
- **heard:** from a change's commit (`change_log.changed_at`) to the
  window hearing it;
- **shown:** from the first change a screen hadn't shown to the answer of
  the read that shows it. It includes the window's own pacing: it gathers
  changes for 60 ms, and reads each screen one at a time.

**Per window** (the project's screen; the thread's window in brackets):

| Windows | Reads per change | KB a minute: sent, read | Heard, median / p95 | Shown: projects | Shown: coordinator | Shown: board |
|---:|---:|---|---|---|---|---|
| 1 | 0.17 | 2,372, 2,484 | 25 / 99 ms | 136 / 272 ms | 1.2 / 2.2 s | 1.7 / 4.7 s |
| 2 | 0.17 (0.05) | 2,223, 2,160 (1,124) | 26 / 118 ms | 161 / 318 ms | 1.4 / 2.5 s | 2.2 / 4.0 s |
| 4 | 0.13 (0.05) | 2,157, 1,285 (1,097) | 27 / 93 ms | 190 / 416 ms | 1.3 / 2.9 s | 4.4 / 6.8 s |
| 8 | 0.09 (0.03) | 1,603, 627 (979) | 47 / 223 ms | 552 / 2,047 ms | 2.7 / 8.0 s | 6.4 s |

The edge read under one read in a hundred changes, and showed the home 3
to 6 seconds after a change.

**The runtime, for all its windows:**

| Windows | Read calls a second | Their time, summed | Statements' time, summed | Commits a second | Loop p99 | A board read, median |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 12.0 | 11.2 s/s | 6.4 s/s | 73 | 70 ms | 1.4 s |
| 2 | 14.5 | 13.5 s/s | 7.7 s/s | 72 | 75 ms | 1.5 s |
| 4 | 23.6 | 21.5 s/s | 12.3 s/s | 73 | 58 ms | 3.3 s |
| 8 | 23.3 | 72.9 s/s | 49.1 s/s | 55 | 109 ms | 4.0 s |

Summed times count reads that overlap, waits for a reader included, so
they pass a second a second.

**What it says:**

- **A change reaches a window in about 25 ms,** at p95 about 100 ms, with
  up to 4 windows. At 8 windows it doubles.
- **The time to show it is the time to read a screen again.** The board's
  read takes 1.4 s with 8 agents at work, and a change waits for the read
  under way and the next. The feed is not the delay.
- **Each window adds about 3.9 read calls a second and 3.4 s of read time
  a second,** up to 4. At 8 the runtime saturates: read time triples,
  commits fall by a quarter, and the agents slow with them.
- **Bytes are dominated by the feed:** about 2.2 MB a minute a window,
  some 600 bytes a change, whatever the window shows. Reads add 0.6 to 2.5
  MB a minute. A store of objects would read none of this again.
- The thread's window was on the long task, which isn't at work, so its
  "shown" is of one change. A window on a thread at work wasn't measured.

**Command** (for 1, 2, 4 and 8):

```sh
cd packages/runtime && ALTHAR_WINDOWS=4 ALTHAR_PHASES=idle ALTHAR_REPEATS=1 \
  ALTHAR_PRESSES=1 ALTHAR_SHIPS=1 ALTHAR_DONES=1 ALTHAR_RAMP=8 \
  ALTHAR_RAMP_SECONDS=45 bun run test:responsiveness
```

The "sync" rows of the run's results hold each window's figures.

**Not measured:** the phone's part, through the relay; a real Electron
window, whose renderer also has to draw; windows on other machines.
