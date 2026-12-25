# Merge order for the open pull requests, 25 December 2026

For Balázs, from ninemate. Read-only trial merge: nothing was pushed, commented, queued or changed on GitHub.

Main was at `1cea4c9bed`. #1660 (the 0.13.1 release) was open, green and not yet merged; everything below assumes it lands first. Other work was still moving some of these branches, so check the head column before acting.

## The short version

- **None of the 38 conflicts with main as it is.** 14 conflict with #1660 in text, and #1547 breaks some of its tests.
- **36 of the 38 merge onto main plus #1660 with the resolutions below.** #1548 and #1552 need their author to redo part of them.
- **No pull request has an approval on GitHub.** 21 change the frontend and need Balázs; 17 don't (#1198 still needs a re-review, because Balázs requested changes).
- **Five pull requests add a migration numbered 0130, and #1660 takes 0130.** All five must be renumbered.

## Balázs: look at these first

1. **Land #1660.** It moves the base under 14 others, so the sooner it is in, the sooner they can be brought up to date once.
2. **#1518** (pause an account). It conflicts with more pull requests than any other: #1198, #1203, #1447, #1548, #1551, #1552, #1645, and #1660. It is also the first migration in line.
3. **#1209** (monthly automations). #1548 can't be rebuilt until #1209 is in.
4. **#1646** (no Mac words on Linux and Windows). 70 files, so it goes stale fastest, and the native app has to port it.
5. **#1198** (sandbox placeholders). Changes were requested on an older head; the threads are answered and it waits for a second look.

## Order

```mermaid
flowchart TD
  R["#1660 release"] --> A["Group 1<br/>backend and docs<br/>no Balázs"]
  R --> B["Group 2<br/>small frontend"]
  B --> C["Group 3<br/>frontend, small fix after #1660"]
  C --> D["Group 4, one at a time<br/>migrations"]
  D --> E["#1548 after #1209<br/>#1552 after #1660<br/>(author rework)"]
```

The pull requests in a group can be queued together. Drafts must be marked ready first, which is when their end-to-end run happens for the first time.

**Group 1: backend and docs, no Balázs needed**

- Clean: #1581, #1627, #1629, #1644, #1563, #1564, #1628, #1634, #1457, #1458, #1459, #1460.
- With a small fix after #1660: #1551, #1626, #1635, #1661.
- The flaky-test fixes (#1581, #1627, #1629, #1644, #1563, #1551, #1626) are worth landing first: they make the queue less likely to send the rest back.
- Ready and green today: the four documents, #1564 and #1581. The others are drafts, or (#1551) need a rerun.

**Group 2: small frontend, no conflict with #1660**

#1447, #1642, #1655, #1582, #1643, #1637, #1449, #1641. Put #1447 in before #1203 and #1518. #1641 has a failing Rust job to look at first.

**Group 3: frontend that needs a fix after #1660, or a neighbour first**

#1181, #1209, #1416, #1547, #1553, #1556 (after #1641), #1645, #1646 (after #1564), #1418.

**Group 4: migrations, one at a time, each taking the next free number**

#1518 (0131), #1203 (0132), #1198 (0133, once re-reviewed). Then #1548 and #1552 once reworked (0134, 0135). The numbers follow the order they actually merge in. Each renumber is: rename the migration file, add its lines to `packages/runtime/tests/store/threads/storeBefore.test.ts`, and regenerate `schema.sql`.

## Real problems

### Ones git does not show

| Pull requests | What breaks | Fix |
| --- | --- | --- |
| #1518, #1203, #1198, #1548, #1552, with #1660 | All add migration `0130`; CI's numbers check refuses a second one | Renumber (above). #1617 also has a `0130_cards_as_of`, the same name as the release's |
| #1418, and #1553, each on its own | `api.schema.json` lacks `"here": false` on their new calls, so the contract test fails once merged with main. #1553 shows green on GitHub, so the queue would send it back | Merge main, then `bun run snapshot` in `packages/contracts` |
| #1547 with #1660 | A new aside can't take pictures: #1547 hides them there, #1660 adds them. Three of #1660's tests fail | In `ProjectView.tsx` give a new aside `images.props(receiver)` too, and delete #1547's test that asserts it has none |

### Textual conflicts that need care

| Pull requests | Where | What to do |
| --- | --- | --- |
| #1548 with #1209 | 17 files: the automation card, schedules, automation runtime, `tools.md` | Not resolved. Land #1209, then rebuild #1548 on it |
| #1552 with #1660 | `ChangeView.tsx`, 6 places: #1660 keeps half-written line comments, #1552 adds "since" diffs | Not resolved. #1552's author |
| #1416 with #1660 | `Asides.tsx` | Keep both, keyed by the id the aside began with. Both sets of tests pass. Not covered by either: pictures, a start that failed, then cleared mid-send |

#1416 is still needed: with #1660's `Asides.tsx` alone, its five clear-while-sending tests fail. Its title is out of date, since only the asides half is left.

### Straightforward conflicts, resolved on the scratch branch

| Pull requests | Files | Resolution |
| --- | --- | --- |
| #1181, #1660 | `ProjectView.tsx`, `cardWatcher.ts` | Keep #1181's draft actions; both imports |
| #1209, #1660 | `useAutomations.ts` | Both changes |
| #1518, #1660 | `useStart.ts`, `sessions.ts`, three tests | Both; keep the release's `Promise<boolean>` |
| #1551, #1660 | `restarts.test.ts` | Keep #1551's |
| #1553, #1660 | `main.ts`, `windows.ts` | `openLink`, with the release's quitting guard |
| #1556, #1660 | two tests | Both; the error sentence count becomes 100 |
| #1626, #1660 | `git.test.ts` | Both |
| #1635, #1660 | `package.ts` | Both assertions |
| #1661, #1660 and #1645 | `sessions.ts`, `turns.ts`, `planChanges.ts` | Both |
| #1556, #1641 | `ComputersSection.tsx` | #1641's list, with #1556's hidden filter |
| #1564, #1646 | `phones.ts` | Both sets of imports |
| #1203, #1447 | `sessionConnections.ts` | Both |
| #1447, #1518 | `agents.md` | Both lines |
| Migration pull requests | `storeBefore.test.ts` | Newest migration's lines first |
| #1518 with #1551 and #1645 | `restarts.test.ts`, `coordinator.ts` | Both |

#1552 also conflicts with #1553 (`desktop-app.md`, keep both lines) and #1551 (`restarts.test.ts`); neither was tried, since #1552 was left out.

### Checks

- #1418: end-to-end shard 1 fails (`e2e/local.spec.ts:98`, a scroll timeout), and the merge queue check is red.
- #1551: `verify` was cancelled when the desktop job ran past 10 minutes. Rerun it.
- #1641: the "Rust worker protocol" job fails. It didn't reproduce here.
- Gone since: #1418 with #1628 made a `keptCards` test fail about 9 runs in 10. At #1628's new head it passed 6 of 6.

## Every pull request

FE = changes the window, so needs Balázs's approval. BE = backend, tests or docs. "R" = conflicts with #1660. "M" = shares only the migration number or `storeBefore.test.ts`.

| PR | What it does | Side | Checks | Conflicts with | Balázs | Head read |
| --- | --- | --- | --- | --- | --- | --- |
| #1181 | Needs you says when an unfiled issue holds a task | FE | green | R | yes | `d0889def86` |
| #1198 | Sandboxes leave no placeholder files | BE | green, changes requested | R; M: #1203, #1518, #1548, #1552 | re-review | `bfa2e25d96` |
| #1203 | Trust a repository's agent settings before they run | FE | green | R, #1447; M: #1198, #1518, #1548, #1552 | yes | `4d6c24e823` |
| #1209 | Monthly automations | FE | green | R, #1548 | yes | `3ac812b081` |
| #1416 | Clearing an aside while its first words send (#941) | FE | green | R | yes | `a2e0bd71a5` |
| #1418 | Count a trusted review bot's rounds | FE | **e2e fails** | schema | yes | `e12ee10623` |
| #1447 | A slow agent start says its step | FE | green | #1203, #1518 | yes | `d3bece4a6a` |
| #1449 | Change card connects an unconnected host | FE | green | none | yes | `9dce853d8c` |
| #1457 | Security threat model | BE docs | green | none | no | `add3c07822` |
| #1458 | agentaccess.txt assessment | BE docs | green | none | no | `2a244caee9` |
| #1459 | OpenSpec assessment | BE docs | green | none | no | `2a8bee69b8` |
| #1460 | Notifications design | BE docs | green | none | no | `fa1db70f6f` |
| #1518 | Pause an account | FE | green | R, #1447, #1551, #1645; M: #1198, #1203, #1548, #1552 | yes | `117e9d12a0` |
| #1547 | Mark up an image | FE | green | R (not textual) | yes | `ec97acbc1c` |
| #1548 | Run an automation once | FE | green | R, #1209; M: #1198, #1203, #1518, #1552 | yes | `5a79dbac25` |
| #1551 | Flaky tests: restarts, app launch | BE tests | **verify cancelled** | R, #1518, #1552 | no | `4ca8b3417b` |
| #1552 | A task's diff since you looked, or since a round | FE | green (draft) | R, #1551, #1553; M: #1198, #1203, #1518, #1548 | yes | `262325a810` |
| #1553 | Copy a task's link | FE | green | R, #1552, schema | yes | `3ff794bc17` |
| #1556 | Removing a worker moves its tasks home | FE | green | R, #1641 | yes | `7a886ca1dc` |
| #1563 | Flaky runtime tests: busy places | BE tests | green (draft) | none | no | `2745b8f982` |
| #1564 | Phones connect to a home without a `.local` name | BE | green | #1646 | no | `4bd4a9dc5a` |
| #1581 | Flaky diff colours test | BE tests | green | none | no | `0bc6fa9da9` |
| #1582 | Flaky viewer and setups tests, with their fixes | FE | green (draft) | none | yes | `c95cdc9a5b` |
| #1626 | Flaky Windows runtime tests | BE | green (draft) | R | no | `24984650d0` |
| #1627 | Flaky desktop tests | BE tests | green (draft) | none | no | `c116d54168` |
| #1628 | Tell a lead which files changed while it was away | BE | green (draft) | none | no | `dffb51e105` |
| #1629 | Flaky runtime tests: socket, conflicts | BE tests | green (draft) | none | no | `0ca5873bc7` |
| #1634 | Workers install a project's tools | BE | green (draft) | none | no | `34cf6fcb0c` |
| #1635 | Linux packages ship no world-writable files | BE | green (draft) | R | no | `42579017f7` |
| #1637 | Undo keeps what came before a refused command | FE | green (draft) | none | yes | `19b9cf1176` |
| #1641 | Worker updates carry the version shown | FE | **Rust job fails** (draft) | #1556 | yes | `b2b6b2991b` |
| #1642 | Computers: memory figure layout | FE | green (draft) | none | yes | `c3e462e697` |
| #1643 | Antigravity sign-in on a worker | FE | green (draft) | none | yes | `d25213c516` |
| #1644 | Broken runtime tests | BE tests | green (draft) | none | no | `b10b8feabb` |
| #1645 | Plans warn on low usage; held reviews change model | FE | green (draft) | #1518, #1661 | yes | `dd176918d2` |
| #1646 | No Mac words, keys or icons on Linux and Windows | FE | green (draft) | #1564 | yes | `32f914e4df` |
| #1655 | Flaky e2e: evidence and lead picker | FE | green (draft) | none | yes | `aa8f1d503b` |
| #1661 | Refuse writes from an older controller generation | BE | green (draft) | R, #1645 | no | `c5f548212b` |

Draft plan documents, apart: **#1160** (Althar for the whole team, `36bb015efb`) and **#1180** (Ops mode, `15fa881395`). They merge cleanly together and their ADR numbers don't clash. #1174 is left out as asked.

For #1180, #1198, #1203, #1209, #1416, #1449, #1552, #1553, #1556, #1564 and #1661 the description says the last fixes weren't reviewed.

## The native app (#1617)

The runtime stays on Node, so these need porting because they change the window, its main process or its words: #1181, #1203, #1209, #1416, #1418, #1447, #1449, #1518, #1547, #1548, #1552, #1553, #1556, #1637, #1641, #1643, #1645, #1646, #1655.

- #1582's two fixes are already in #1617, written differently.
- #1642 is CSS only, which the native app compiles from the kit.
- #1626 and #1635 change desktop packaging scripts, which the native app packages differently.

## Already in main

Only the restarts half of #1416 (#971), fixed by #1423. #1660 does none of the other pull requests' work, going by its commit titles and #1416's tests.

## What was checked

The final scratch combination (main, #1660 and 36 pull requests) on Linux:

- Types and lint: no errors in any package.
- CI's own scripts: migration and ADR numbers, wire compatibility and measures pass.
- Tests: UI 5051, desktop 5128, runtime 6841, contracts 310, testing 680, provider adapters 888, worker protocol 269, site 239, Rust worker 124 and the smaller packages pass.
- What fails also fails on plain main on this machine: 31 runtime, 18 desktop, 27 host, 2 CLI, 2 transport and 1 provider adapter tests.

Not checked: the desktop's end-to-end tests, Windows and macOS. The queue squashes, while the trial used merge commits. #1548 and #1552 were never tested in combination. Textual overlap with #1617 was not re-measured at its latest head.
