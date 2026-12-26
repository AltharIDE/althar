# Althar's user-experience tests: an inventory for a conformance suite

Survey of the tests that describe what a person sees and does in Althar's desktop app, written to plan a port of the window from React/Electron to Rust with GPUI, where the existing tests become a conformance suite both apps must pass. Read-only survey of `/home/user/althar` (nothing there was edited). Nothing was run except `bunx playwright test --list` in `apps/desktop` (it only loads the specs, to count their tests; no app was launched).

**How the counts were made.** Files, lines and Playwright tests are exact (`--list`, `wc`). The per-spec API classification is a static scan of each spec's source (comments stripped) plus the helpers it imports from `e2e/support.ts` and `e2e/canvasViews.ts`. The scripts are regex-based, so treat per-spec letters as reliable and per-call totals as ±5 %. Unit-test counts are counts of `it(`/`test(` calls, so a `for` loop or `it.each` counts once. Where something couldn't be confirmed, the text says so (§8).

---

## 1. End-to-end specs (`apps/desktop/e2e`)

### 1.1 What there is

| | Count |
| --- | --- |
| Spec files (`*.spec.ts`) | **151** |
| Playwright tests (`playwright test --list`, loops expanded) | **243** |
| Lines in specs | **22,067** |
| Helper modules (`support.ts` 627 lines, `canvasViews.ts`, `agentHome.ts`, `fakeCloud.ts`, `networkHost.ts`, `separateWorkspace.ts`, `workspaceHost.ts`, `startupProfile.ts`, 2 vite configs) | 10 files, 1,239 lines |
| Fixture app for computer use (`e2e/fixtures/computerApp/`: `main.cjs`, `preload.cjs`, 2 HTML pages, CSS) | 5 files, 91 lines |
| Specs that skip themselves at run time (platform or opt-in, marked ¹ below) | 18 |
| Specs that launch the app more than once (restart, persistence) | 41 |
| Specs that use `openFirstProject` (welcome → folder picker → project) | 139 |

**How they run.** `apps/desktop/playwright.config.ts`: `testDir: 'e2e'`, `workers: 1`, `retries: 1` in CI, test time `budget.large` and assertion time `budget.medium` from `@althar/testing/budget` (scaled per machine, `ALTHAR_TEST_SCALE`), `trace: 'retain-on-failure'`, sharding through `E2E_SHARD` (`playwrightShard`, by measured durations). `bun run test:e2e` → `apps/desktop/scripts/e2e.ts`: builds the app (`bun run build`, with `__ALTHAR_TEST_HOOKS__` compiled in because `mode !== 'package'`, `vite.node.config.ts:59`), takes one of three machine-wide slots (`ALTHAR_E2E_SLOTS`, lock dir `ALTHAR_E2E_LOCKS`), picks a private display on Linux (`scripts/display.ts`: Xvfb, else Chromium's headless Ozone at 1280×1024; `ALTHAR_E2E_DISPLAY=inherit|xvfb|headless`), wraps Playwright in its own `dbus-run-session`, and runs `bunx playwright test <args>`.

**Every spec drives the built Electron app** through `launch(home, env, { scheme, switches })` in `e2e/support.ts`: `_electron.launch` on a throw-away home with its own `profile/`, `worktrees/`, a PATH of only git/node/npm/bun (`appPath`), `HOME` pointed at the temp folder, `GIT_*` and desktop-identifying variables stripped, and the test hooks below set. `mainWindow()` picks Althar's window out of `electronApp.windows()` by its `/renderer/index.html` URL. On close, `failRefused()` fails the spec softly if the runtime refused a lifecycle move (`ALTHAR_REFUSED_MOVES`).

**In CI** (`.github/workflows/`): `e2e.yml` runs the whole suite in 4 shards on `ubuntu-24.04` under `xvfb-run` + `dbus-run-session` + an unlocked `gnome-keyring` (called by `desktop.yml` when a change reaches the app, and by `post-merge.yml`); quarantined-and-lapsed tests are skipped with `--grep-invert`. `desktop.yml` also runs `e2e/smoke.spec.ts` on Windows, `e2e/computerUse.spec.ts` on Ubuntu (with `xfwm4`) and Windows (`ALTHAR_TEST_NATIVE_COMPUTER=portable`), and `e2e/pairing.spec.ts` on macOS (isolated keychain) and Windows. `stress.yml` runs a ready PR's changed specs twice with no retry (`--repeat-each`); `nightly.yml` runs lapsed-quarantine specs and specs changed that day up to 5×. The merge queue does not run e2e. Real-agent specs (`real*.spec.ts`) and `workerLab.spec.ts` run only by hand.

**What a spec leaves behind.** 146 of 151 specs save screenshots into `test-results/` as *evidence* (about 500 `screenshot()` calls); none compares them to a baseline (no `toHaveScreenshot`, no `toMatchSnapshot`, no `ariaSnapshot` anywhere in the repo, and no visual-regression tool in any `package.json`).

### 1.2 By area

| Area | Specs | Tests | Lines | T1 | T2 | T3 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| First run & projects | 8 | 18 | 1,465 | 5 | 2 | 1 |
| Home, window & navigation | 13 | 19 | 1,277 | 2 | 6 | 5 |
| Conversation & composer | 25 | 44 | 3,487 | 8 | 11 | 6 |
| Tasks & board | 27 | 38 | 3,111 | 11 | 16 | 0 |
| Review, ship & code host | 14 | 23 | 1,936 | 6 | 7 | 1 |
| Settings & rules | 13 | 17 | 1,630 | 6 | 7 | 0 |
| Agents, accounts & usage | 8 | 14 | 950 | 5 | 2 | 1 |
| Connections & trackers | 2 | 2 | 137 | 0 | 1 | 1 |
| Runs, terminal & browser | 7 | 10 | 1,577 | 1 | 2 | 4 |
| Canvases, artifacts & viewer | 5 | 9 | 1,526 | 1 | 1 | 3 |
| Dictation | 2 | 2 | 162 | 1 | 1 | 0 |
| Computer use | 1 | 2 | 118 | 0 | 1 | 0 |
| Automations | 1 | 1 | 100 | 0 | 1 | 0 |
| Workspaces, workers & phones | 12 | 18 | 2,511 | 3 | 2 | 7 |
| App lifecycle | 8 | 21 | 1,266 | 0 | 2 | 6 |
| Real agents (opt-in) | 5 | 5 | 814 | 3 | 1 | 1 |
| **All** | **151** | **243** | **22,067** | **52** | **63** | **36** |

T1/T2/T3 are the portability tiers of §2.5. Areas are mine; a spec that crosses areas sits where its main flow is.

### 1.3 Every spec

Legend for the columns (each letter means the spec uses it at least once; lower case after `/` means through a `support.ts`/`canvasViews.ts` helper):

- **(a) locators**: `R` = `getByRole` calls, `T` = `getByText` (and the `shown()` helper, which is `getByText(...).filter({ visible: true })`), `L` = `getByLabel`, `P` = `getByPlaceholder`. All specs also use plain actions (`click`, `fill`, `press`, `keyboard.press`) and web-first assertions.
- **(b) DOM/CSS**: `E` DOM `evaluate`/`waitForFunction` in the page, `S` CSS or XPath `locator()`, `D` a `data-*` attribute, `K` a class/inline-style match (`[class*=…]`, `.althar-…`, `.xterm-…`, `toHaveClass`, `getComputedStyle`), `G` geometry or raw pointer (`boundingBox`, `mouse.move/down/up/wheel`, `toBeInViewport`, scroll offsets), `A` animation/frame probes (`getAnimations`, `requestAnimationFrame`), `M` `emulateMedia` (colour scheme, reduced motion) or `setViewportSize`, `R` `page.reload()`, `I` `setInputFiles`, `dispatchEvent`, `page.on(…)`, `addStyleTag`. Helpers: `s` `still()` (waits on `document.getAnimations()` and no `[class*="veil"]`), `t` `startTask()` (finds the plan card by `[data-rhythm="card"]`), `h` `holdRuntime()` (monkey-patches `MessagePort.prototype.postMessage`), `v` `reveal()` (`scrollIntoView` by `evaluate`), `w` `sizeWindow()`.
- **(c) Electron**: purposes of `electronApp.evaluate`/`browserWindow().evaluate` calls: `r` window size/state (`setSize`, `setMinimumSize`, full-screen events), `f` dialog answered (`dialog.showOpenDialog/showSaveDialog/showMessageBox` replaced), `l` app lifecycle (`app.quit`, `app.emit('activate'|'second-instance')`, `powerMonitor`, `getAppMetrics`, killing the runtime process), `n` notifications/tray/Dock capture, `m` application `Menu`, `p` `clipboard`, `x` `shell.openExternal` capture, `o` `nativeTheme`/window chrome, `v` `webContents`/`WebContentsView` (canvas and browser views), `k` `net`, `safeStorage`, `app.getPath`, `W` window listing, `g` globals a spec planted in the main process. Helpers: `F` `openFirstProject`/`chooseFolder` (answers the folder picker in main), `w` `sizeWindow`, `q` `closeWindow`/`quitAnyway`/`shownWindows`/`windowIdOf`, `c` canvas-view helpers. Suffix `+preload` = calls the preload bridge (`window.althar…`) from `page.evaluate`; `+windows()` = `electronApp.windows()`/`waitForEvent('window')` for a second window.
- **(d) shots**: number of `screenshot()` calls (and `shoot()` helpers).
- ¹ = skips itself at run time on some platforms or unless an opt-in variable is set.


#### First run & projects (8 specs, 18 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `bringIn.spec.ts` | 271 | 2 | Welcome imports Conductor/Orca worktrees and Claude Code conversations; waits while Claude Code holds one | R33 T8 | GM/s | /F | 8 | T1 |
| `cloneInto.spec.ts` | 67 | 1 | Clone a GitHub repository into an existing project from Repositories settings, connecting GitHub in place | R14 T2 L1 | /s | /F | 2 | T1 |
| `links.spec.ts` | 85 | 1 | althar://new link drafts a task into the composer (running, unknown project, cold start) | R7 T0 | DMS/sw | l/Fw | 3 | T3 |
| `newRepository.spec.ts` | 60 | 1 | Project from nothing: named, new repository made with a first commit on main | R10 T2 | /s | /F | 3 | T1 |
| `project.spec.ts` | 312 | 4 | Project in its own tab; rename/recolour, add/leave out/remove repository, bring a removed project back, coordinator note | R95 T19 L1 | DRS/st | /F | 13 | T2 |
| `setupProject.spec.ts` | 404 | 7 | New project from non-repo folders, existing project, GitHub clone (one/several), publish to GitHub; first-run variants | R85 T14 L5 | M/st | /F | 26 | T1 |
| `smoke.spec.ts` | 28 | 1 | Starts on the first screen and makes a project of a repository (also run on Windows) | R2 T0 | – | /F | – | T1 |
| `welcome.spec.ts` | 238 | 1 | First run: tour, agents, first project from a found repository, code host/tracker step, then home | R53 T1 | EGKMS/sw | /w | 11 | T2 |

#### Home, window & navigation (13 specs, 19 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `appearance.spec.ts` | 55 | 1 | Kept dark opens dark with no white flash; Settings › Appearance switches at once | R8 T0 | DEKS | o/F | 3 | T3 |
| `barShadow.spec.ts` | 47 | 2 | Conversation bar shadow appears only once the thread scrolls under it (light/dark) | R1 T0 | DEGS/sw | /Fw | 3 | T2 |
| `christmasIcons.spec.ts` ¹ | 110 | 1 | Seasonal app icons offered until a date; chosen one goes on the Dock (Mac only) | R17 T0 | DERS/s | n/F | 3 | T3 |
| `fullScreen.spec.ts` ¹ | 44 | 1 | macOS full screen: tabs move into the traffic-lights room and back (Mac only) | R1 T0 | G/s | r/F | 3 | T1 |
| `home.spec.ts` | 247 | 2 | Home across projects: what runs/waits, projects beside it, a project-less chat | R85 T7 | EM/st | l/F+preload+windows() | 12 | T3 |
| `homeReturn.spec.ts` | 85 | 1 | Back to Home is instant: kept screen shown with runtime held, no outline | R7 T1 | E/ht | /F | – | T2 |
| `homeTab.spec.ts` | 32 | 1 | Home tab dismissed stays dismissed across restart and can be reopened | R9 T0 | – | /F | 2 | T1 |
| `language.spec.ts` | 74 | 1 | Second (pseudo) language chosen in Settings applies to window and menu at once and persists | R10 T1 | /s | m/F | 3 | T3 |
| `news.spec.ts` | 59 | 1 | Althar tab: update dot, What's new, Coming next, version line reopens it | R11 T0 L1 | DEKRS/s | /F | 3 | T2 |
| `panes.spec.ts` | 128 | 2 | Conversation/board panes shown/hidden from ⋯ or c/b keys, sides swapped, header still (light/dark) | R8 T2 | EGS/sw | /Fw | 9 | T2 |
| `search.spec.ts` | 73 | 1 | Finder searches task text and files, morphs into actions, keeps the coordinator draft | R8 T2 | DEIKMS/t | /F | 3 | T2 |
| `switching.spec.ts` | 136 | 1 | Back to an open project tab shows the kept screen, scroll and draft intact, runtime held | R23 T1 | EGS/ht | /F | – | T2 |
| `window.spec.ts` ¹ | 187 | 4 | Linux window chrome: own buttons reach the window, KDE button order, close/maximize before any project | R20 T0 | DEGIKS/s | mo/F | 1 | T3 |

#### Conversation & composer (25 specs, 44 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `asideCard.spec.ts` | 65 | 1 | An aside the coordinator starts gets its own card and opens in place | R8 T2 | EGM/st | /F | 2 | T2 |
| `asides.spec.ts` | 371 | 5 | Aside pills beside the coordinator: start, own composer, make a task, × clears, own picker | R64 T14 | ADEGS/hst | /F | 13 | T2 |
| `clearChat.spec.ts` | 163 | 2 | /clear with Show earlier/Back to now/Undo; Clear chat… forgets and restarts from records | R33 T19 | R/s | /F | 8 | T1 |
| `code.spec.ts` | 136 | 1 | Code an agent names: peek, open beside conversation/board, task diff, open in editor | R17 T5 | G/st | /F | 4 | T1 |
| `compaction.spec.ts` | 36 | 1 | A full coordinator answers a follow-up and compacts on its own while idle | R3 T3 | /s | /F | 1 | T1 |
| `composerPicks.spec.ts` | 79 | 1 | / lists skills before the agent starts; a picked one becomes a chip | R7 T1 | GM/s | /F | 5 | T1 |
| `connection.spec.ts` | 252 | 5 | Offline/service down: waits instead of Stuck, Try again, idle worker loss, stale retry | R21 T17 | E/st | kr/F | 7 | T3 |
| `drafting.spec.ts` | 60 | 1 | Task card shows while the coordinator streams draft_task, then the plan card (held) | R5 T9 | DMS | /F | 5 | T2 |
| `drafts.spec.ts` | 101 | 1 | Composer draft survives navigation; dictation finishes while away into a home pill | R16 T2 | G | /F | 9 | T1 |
| `earlierTurns.spec.ts` | 244 | 1 | Scroll back through 400 seeded turns with paging, anchor kept, no divider at the start | R3 T16 | ADEGKS/st | p/F | 2 | T3 |
| `effort.spec.ts` | 64 | 1 | Plan shows the effort the coordinator picked; person changes it before start | R11 T4 | DS | r | 3 | T2 |
| `files.spec.ts` | 122 | 1 | Files/folders added by picker, drop, paste: chips with sizes, sent, opened by the agent | R8 T12 | EIS/tv | p/F | 2 | T3 |
| `firstWord.spec.ts` | 463 | 7 | Reply placeholder/thinking holds its place until first words; slow start; >30 s note; reduced motion; queue | R44 T13 | ADEGKMRS/hst | /F | 16 | T2 |
| `goals.spec.ts` | 69 | 1 | /goal starts a goal, shown in the thread and controlled in place | R17 T5 | /st | /F | 5 | T1 |
| `handed.spec.ts` | 109 | 1 | What a lead hands back: streaming output, screenshot, document, file, table, Copy | R25 T8 | E/st | p/F | 5 | T3 |
| `images.spec.ts` | 124 | 1 | Dropped images shown small, downscaled, sent as image blocks; empty file refused | R14 T8 | EI/st | /F | 4 | T2 |
| `leadPicker.spec.ts` | 86 | 1 | Plan card model/effort pickers stay within their row beside the board, through picks and scroll | R14 T1 | DGS/s | r | 2 | T2 |
| `leadSwitch.spec.ts` | 59 | 1 | Lead switched to another agent with effort picked while it starts; picker keeps the pick | R8 T3 | G/st | r/F | 1 | T1 |
| `questions.spec.ts` | 87 | 1 | Agent question on the home survives a runtime crash; answered from the keyboard in the task | R10 T9 | E/st | l/F | 3 | T3 |
| `savePicture.spec.ts` | 207 | 1 | Save a picture from thread or lightbox via save dialog, full-size original | R23 T1 | EGIMS/st | fgkr/F | 6 | T3 |
| `sendMidTurn.spec.ts` | 31 | 1 | Settings › Tasks chooses whether mid-turn sends queue or steer | R6 T0 | M | /F | 2 | T1 |
| `shownPictures.spec.ts` | 63 | 1 | Pictures a lead shows after the task: captioned, ordered, lightbox with arrow keys | R10 T2 | EGS/st | /F | 2 | T2 |
| `stillThread.spec.ts` | 177 | 1 | An idle coordinator thread starts no animation and nothing moves for a minute | R8 T2 | ADEGIKS/st | r/F | – | T2 |
| `unplanned.spec.ts` | 240 | 4 | Draft whose plan never came: Plan it/Discard; draft cards keep their place in the thread | R43 T28 | DEGS/s | /F | 6 | T2 |
| `waitingForPerson.spec.ts` | 79 | 2 | Lead waiting on the person: Needs you with its question; card or composer answer closes it | R20 T7 | S/st | /F | 2 | T2 |

#### Tasks & board (27 specs, 38 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `abandonUpNext.spec.ts` | 60 | 1 | Held plan abandoned from its Up next row, asked first; Settled says so | R13 T5 | DGS/s | r/F | 2 | T2 |
| `behind.spec.ts` | 62 | 1 | Over the composer: dev server left running and the PR listened to, each stoppable | R9 T2 | G | r/F | 3 | T1 |
| `blockers.spec.ts` | 91 | 1 | Task waiting on another says so everywhere; comes to the person when that one is abandoned | R18 T11 | G | r/F | 1 | T1 |
| `changeTeam.spec.ts` | 83 | 2 | Change a running task's team from its ••• menu; thread notes it (light/dark) | R23 T4 | G/st | r/F | 4 | T1 |
| `course.spec.ts` | 74 | 1 | Stop, resume, abandon and reopen a task from its menu | R17 T7 | /t | /F | 4 | T1 |
| `diffColours.spec.ts` | 99 | 1 | Task change shown in syntax colours (TS comment/template, CSS), light/dark | R4 T0 | DKMS/stw | /Fw | 1 | T2 |
| `dividerCards.spec.ts` | 109 | 1 | Board cards stay in their lanes while the conversation divider is dragged (no slide) | R4 T0 | ADEGIS/stw | /Fw | 3 | T2 |
| `evidence.spec.ts` | 111 | 1 | Lead evidence atop outputs and in thread: built, screenshot, test run, not tried; GIF poster | R18 T6 | EG/st | /F | 5 | T2 |
| `externalWait.spec.ts` | 44 | 2 | External wait shown as work in progress, Stop cancels (light/dark) | R9 T5 | DS/stw | /Fw | 2 | T2 |
| `graph.spec.ts` | 113 | 1 | Task Graph face: lanes per agent, review finding opens in code, Ship as a second round | R31 T3 | DGS | r/F | 5 | T2 |
| `heldBack.spec.ts` | 116 | 1 | Memory pressure holds work back: Up next says why/until when; start anyway | R21 T8 | DEGS/stw | r/Fw | 5 | T2 |
| `keptHeld.spec.ts` | 69 | 1 | Keep for later on a task awaiting Ship: leaves Needs you, Ship still there when opened | R18 T5 | – | r/F | 2 | T1 |
| `kinds.spec.ts` | 117 | 1 | Board with every kind of task (ready change, question, at work, plain), find by topic | R34 T11 | S | /F | 8 | T2 |
| `lanes.spec.ts` | 80 | 1 | Lanes collapse to rails as the window narrows; Needs you reopens when something arrives | R15 T1 | EG/sw | /Fw | 6 | T2 |
| `line.spec.ts` | 234 | 1 | Up next line with reviews and a task: drag to front/back/outside, start order | R32 T5 | DEGKS/st | r/F | 4 | T2 |
| `local.spec.ts` | 196 | 1 | Local task in the person's checkout: asks, waits for commit, hands the checkout back | R24 T15 | DEMS/s | /F | 11 | T2 |
| `markdown.spec.ts` | 215 | 2 | Changed markdown opens rendered with changes marked, source a key away; README as GitHub | R41 T1 | G/stvw | /Fw | 6 | T1 |
| `nothingBuilt.spec.ts` | 75 | 3 | Lead built nothing: Nothing built on card/header; Done settles it (light/dark) | R8 T7 | S/st | /F | 2 | T2 |
| `opens.spec.ts` | 46 | 1 | Ready change opens on its outputs; quick task opens on its conversation | R9 T2 | – | /F | 2 | T1 |
| `outputs.spec.ts` | 227 | 1 | Task outputs (wide/narrow): stopped branch, draft PR, open and merged PR | R25 T10 | DGMS/stw | /Fw | 5 | T2 |
| `parts.spec.ts` | 287 | 5 | Task parts change both ways by telling the lead: prototype↔change↔chat, review/lead/place | R27 T17 | DGS/sv | r/F | 10 | T2 |
| `places.spec.ts` | 98 | 2 | Finished preview frees its place; live holder named; helper-waiting task stays Running | R18 T10 | /st | /F | 3 | T1 |
| `rename.spec.ts` | 59 | 1 | Rename a task in its header (Escape/Enter); title updates on the board | R12 T2 | /t | /F | 4 | T1 |
| `smallChangeTeam.spec.ts` | 111 | 2 | Small change card offers Change the team…; held small change started from the dialog | R20 T3 | DGS/st | r/F | 6 | T2 |
| `stopped.spec.ts` | 50 | 1 | Stopped task waits in Up next with Resume; back to Running once resumed | R10 T8 | /t | /F | 2 | T1 |
| `upNext.spec.ts` | 142 | 1 | Up next lists waiting tasks in start order above plans; drag to reorder starts them | R22 T8 | G/st | /F | 4 | T1 |
| `waiting.spec.ts` | 143 | 1 | Why a task waits over the composer; load popover counts; move to front / free the place | R24 T11 | DEGS/stw | r/Fw | 10 | T2 |

#### Review, ship & code host (14 specs, 23 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `abandon.spec.ts` | 72 | 1 | Abandon with open PR offers closing it on GitHub; board closes it from its row | R13 T4 | G | r/F | 3 | T1 |
| `abandonMerged.spec.ts` | 114 | 1 | Merged task with a later commit sits in Needs you; abandoning leaves the commit out | R19 T8 | GR | r/F | 6 | T1 |
| `afterMergeQuiet.spec.ts` | 93 | 1 | After-merge review with minor findings ends as one quiet line, nothing in Needs you | R14 T6 | DS | r/F | 2 | T2 |
| `afterMergeReview.spec.ts` | 75 | 1 | After-merge review rule in project Tasks settings and app defaults (light/dark) | R23 T2 | DMS | /F | 6 | T2 |
| `app.spec.ts` | 497 | 5 | Core flows: first project, coordinator plans → implement → review → ready, draft PR, notifications/Dock, keep-awake | R101 T41 L1 | DES/st | ln/F | 23 | T3 |
| `conflicts.spec.ts` | 144 | 2 | Unresolvable conflict explained on card and task, Resolve now; quit mid-merge recovers | R11 T9 | S/st | r/F | 4 | T2 |
| `mergeQueue.spec.ts` | 156 | 3 | Merge into a merge queue shows In the merge queue at once (task, Needs you, small card) | R12 T5 | GS | r/F | 1 | T2 |
| `merging.spec.ts` | 67 | 1 | Merged then Back at once: card says Merging, then Settled when GitHub merges | R8 T6 | – | r/F | 2 | T1 |
| `optionalChecks.spec.ts` | 55 | 1 | Only an optional check failing still reads Ready to accept, failure as a quiet note | R3 T5 | G | r/F | 1 | T1 |
| `push.spec.ts` | 85 | 1 | Push ten commits in one press; count gone as the press ends | R9 T1 | G | r/F | 2 | T1 |
| `reviewOffer.spec.ts` | 100 | 2 | Review offered only when the lead offers it (Add / No thanks), reviews pushed head | R9 T2 | DGS/s | r/F | 2 | T2 |
| `rounds.spec.ts` | 238 | 2 | Merged task back to work, Ship opens a second PR; two-repository task | R50 T20 | GS | r/F | 11 | T2 |
| `shipRoute.spec.ts` | 106 | 1 | Ship to Merged waits in place on a required check and merges once it passes | R20 T8 | GS | r/F | 3 | T2 |
| `taskMerge.spec.ts` | 134 | 1 | One merge of two PRs: first refused → back with the person, then both merged in order | R15 T3 | G | r/F | 2 | T1 |

#### Settings & rules (13 specs, 17 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `about.spec.ts` | 136 | 1 | About Althar: storage tiles, switches, Free up space lands on task folders (lit), narrow | R22 T5 | EGKMS/sw | r/Fw | 6 | T2 |
| `allowAlways.spec.ts` | 129 | 1 | Allow always becomes a rule, lets the next call through, asks again once removed | R28 T12 | E/st | /F | 6 | T2 |
| `allowEverything.spec.ts` | 142 | 1 | Allow everything on a task or project clears waiting deploy calls | R19 T10 | /st | /F | 9 | T1 |
| `folders.spec.ts` | 185 | 1 | Finished task folder cleaned up from Settings, work still readable, comes back when used | R27 T10 | – | r/F | 6 | T1 |
| `modelBrowser.spec.ts` | 147 | 1 | Full model picker under CPU load: default effort / model off show in the next frame (timed, console) | R15 T0 | EMR | /F | 1 | T2 |
| `presetTuning.spec.ts` | 59 | 1 | Built-in preset tuned as the person's own and reset | R12 T7 L1 | M | /F | 4 | T1 |
| `rules.spec.ts` | 139 | 2 | Project rules changed and kept; coordinator answers a task permission | R20 T11 | /t | /F | 5 | T1 |
| `runningSettings.spec.ts` | 117 | 2 | Running settings with dozens of labs/prototypes: truncated list, setup in place, Ask the coordinator | R25 T3 | DGS | r/F | 4 | T2 |
| `settingsSections.spec.ts` | 179 | 1 | Every Settings and project-settings section drawn light/dark with agents set up, 800 px too | R30 T2 | M/sw | /Fw | 7 | T1 |
| `setups.spec.ts` | 129 | 1 | Repository setup steps edited in Running, kept, refused edit put back | R15 T2 | ERS/s | /F | 3 | T2 |
| `taskFolderPlace.spec.ts` | 93 | 1 | Choose where task folders go; next task uses it without restart; reset to default | R12 T3 | S | r/F | 3 | T2 |
| `tools.spec.ts` | 142 | 3 | MCP servers and Skills settings: add to an agent's own file, open, remove; empty states | R32 T9 | /s | /F | 4 | T1 |
| `webReach.spec.ts` | 33 | 1 | Project web switch kept across views, privacy trade-off shown | R1 T1 | MS/s | /F | 2 | T2 |

#### Agents, accounts & usage (8 specs, 14 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `account.spec.ts` | 94 | 1 | Althar account vs fake cloud: sign in by code, delete/cancel, other account, sign out | R23 T3 | /sw | /Fw | 7 | T1 |
| `accounts.spec.ts` | 84 | 1 | Several accounts per agent: add one, lead moves to it when the usual is out | R19 T6 | /t | /F | 4 | T1 |
| `agents.spec.ts` | 88 | 1 | Every registry agent shown: installed ones first, others to download/install | R35 T5 | /s | /F | 5 | T1 |
| `featureFlags.spec.ts` | 159 | 2 | Accounts behind a feature flag: off by default, menu shortcut turns on, packaged ignores it | R31 T4 | ER/sw | /Fw | 10 | T2 |
| `limits.spec.ts` | 231 | 5 | Agent out of usage: hand to next agent, wait for reset, ask the person, hand over | R40 T31 | S | /F | 14 | T2 |
| `planUsage.spec.ts` | 51 | 1 | Plan-usage gauge in the bar, who is nearly out, peek from click and Ctrl/⌘U | R4 T1 | G | /F | 1 | T1 |
| `signedOut.spec.ts` | 101 | 2 | Signed-out agent error → Sign in again in Settings → Try again; plan step asks at once | R18 T2 | G/st | /F | 4 | T1 |
| `usage.spec.ts` | 142 | 1 | Anonymous usage events reach fake PostHog while on, none once off | R22 T1 | E/t | +preload | 1 | T3 |

#### Connections & trackers (2 specs, 2 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `clickup.spec.ts` | 63 | 1 | Connect ClickUp by pasted token; project switch for PR links on issues | R12 T5 | S | /F | 5 | T2 |
| `trello.spec.ts` | 74 | 1 | Connect Trello through the browser (fake OAuth loopback), renews itself | R10 T6 | – | gx/F | 4 | T3 |

#### Runs, terminal & browser (7 specs, 10 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `browser.spec.ts` | 515 | 2 | Browser beside the thread: isolated page, pointed comments with crop, Viewport, refusals | R61 T14 | DEGRS/st | glrv/F+preload | 10 | T3 |
| `leadDrivesPage.spec.ts` | 376 | 1 | Lead drives the side page through Althar tools: snapshot, type, click, screenshot, viewport | R4 T7 | DES/t | Wgnrv/F | 2 | T3 |
| `run.spec.ts` | 165 | 1 | Run the default branch from the project front; run card stops/reruns; Storybook beside | R41 T1 | AEGS | r/F | 10 | T2 |
| `runOutput.spec.ts` | 115 | 1 | Real run output crosses the tail limit, follows, holds the reader's place, shutdown | R12 T1 | EGKS/sw | /Fw | 3 | T2 |
| `screenshots.spec.ts` | 142 | 2 | Agent screenshots draw HTTP pages only; canvas_look never reaches Althar listeners (no UI) | R0 T0 | – | g | – | T3 |
| `terminal.spec.ts` | 200 | 2 | Status line terminals: opens in repo, foreground process, close asks; failed run; Quit asks | R23 T1 L1 | DEIKS/sw | fl/Fw | 6 | T3 |
| `terminalBar.spec.ts` | 64 | 1 | Layout menu hides/shows the terminal bar; kept across launches | R6 T0 L1 | G/sw | /Fw | 2 | T1 |

#### Canvases, artifacts & viewer (5 specs, 9 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `artifactThreads.spec.ts` | 62 | 1 | Artifact shown in coordinator and lead threads, drawing then published | R10 T4 | /t | r/F | 4 | T1 |
| `boardDownload.spec.ts` | 372 | 2 | Download one board in each format and size at exact pixels; dark menu | R3 T2 | DGKS/t | fnrv/Fc | 5 | T3 |
| `boards.spec.ts` | 539 | 3 | Canvas of boards: all/one/every page, pointing at a part, dark/narrow, pan with middle/space | R29 T3 | DGIKS/t | fgrvx/Fc+windows() | 15 | T3 |
| `canvases.spec.ts` | 343 | 2 | Lead draws canvases (directions, chart, page); comments; redraw; aside opens canvases | R71 T16 P4 | EGKRS/tv | grvx/Fc+preload | 16 | T3 |
| `viewer.spec.ts` | 210 | 1 | Viewer for PDF, Office, notebook, picture, sound; before/after for changed files; no server asked | R29 T14 L2 | DEIS/stw | /Fw | 2 | T2 |

#### Dictation (2 specs, 2 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `dictation.spec.ts` | 67 | 1 | First dictation: offer model, download, live words at cursor, shortcut, Escape discards | R7 T4 | KS | /F | 3 | T2 |
| `looseDictation.spec.ts` | 95 | 1 | Dictation from anywhere via shortcut, pill at foot, placed into another project's composer | R29 T2 | /s | /F | 5 | T1 |

#### Computer use (1 specs, 2 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `computerUse.spec.ts` ¹ | 118 | 2 | Task opens/reads an app, asks once to use the computer, moves a note between apps | R16 T9 | EM/st | /F | 5 | T2 |

#### Automations (1 specs, 1 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `automations.spec.ts` | 100 | 1 | Automation proposed by the coordinator, turned on, its page, made by hand, run, paused | R21 T5 P3 | DGS | /F | 7 | T2 |

#### Workspaces, workers & phones (12 specs, 18 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `commandLine.spec.ts` | 140 | 1 | CLI reaches the desktop workspace socket; secrets/permissions; turned off persists | R7 T0 | MS/s | /F | 2 | T2 |
| `computers.spec.ts` | 255 | 2 | Settings › Computers: readings, agents, Add a worker; enrolled worker connects/drops/removed | R30 T1 L1 | MR/sw | /Fw | 8 | T1 |
| `homesManage.spec.ts` | 255 | 3 | Workspaces chip/menu and Manage workspaces; latest pick wins; window placement | R43 T3 L5 | EM/s | f/Fq+preload+windows() | 7 | T3 |
| `pairing.spec.ts` ¹ | 333 | 1 | Desktop pairs with a separate HTTPS workspace, reconnects after restart, revocation | R32 T5 L2 | EKMS/s | kp/F+preload+windows() | 6 | T3 |
| `phones.spec.ts` | 98 | 1 | Pair a phone over HTTPS from the workspaces menu; Remove takes it off | R15 T11 | M/s | /F | 7 | T1 |
| `relay.spec.ts` | 159 | 2 | Relay sign-in from Pair a phone vs fake cloud; keeps trying; off; unlinked and back | R20 T17 | /sw | /Fw | 8 | T1 |
| `workerLab.spec.ts` ¹ | 151 | 1 | Add a real Linux worker over SSH (lab only, opt-in) | R32 T10 L1 | DKMS/sw | /Fw | 12 | T2 |
| `workspaceSetup.spec.ts` | 343 | 3 | First workspace set up over (fake) SSH as steps; trouble/stop/resume; clone on its window | R49 T12 L9 | DEMS/s | kr/F+preload+windows() | 14 | T3 |
| `workspaceTerminal.spec.ts` ¹ | 147 | 1 | Terminal in a workspace window over SSH runs typed commands | R17 T0 L7 | GKS/sw | /Fw+windows() | 1 | T3 |
| `workspaceTools.spec.ts` ¹ | 205 | 1 | Workspace MCP servers: names this computer's it lacks and adds them in one press | R22 T0 L6 | M/s | fg/F+windows() | 2 | T3 |
| `workspaceWork.spec.ts` ¹ | 210 | 1 | Workspace window shows lead pictures; host-refused push explained with the way out | R31 T6 L7 | EGM/s | /F+windows() | 6 | T3 |
| `workspaces.spec.ts` ¹ | 215 | 1 | SSH workspace checked, its window isolated, reconnects without reopening its store (Linux) | R46 T3 L8 | EMR/st | l/Fq+preload+windows() | 8 | T3 |

#### App lifecycle (8 specs, 21 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `crashes.spec.ts` | 210 | 2 | Crash reports (renderer, main, native) to fake PostHog while on; nothing once off | R13 T3 | ES/s | gl+preload | 2 | T3 |
| `inTray.spec.ts` ¹ | 209 | 3 | Off Mac: closing last window leaves Althar in the tray with work; Quit still asks; stops computer use | R13 T1 | E/st | fmnv/Fq+preload+windows() | 2 | T3 |
| `profileInUse.spec.ts` | 134 | 2 | Profile held by another runtime is explained, Try again; second launch brings the first forward | R7 T5 | – | Wv | 1 | T3 |
| `quit.spec.ts` ¹ | 251 | 8 | Quit asks with work running; Cancel/Quit anyway; background closing; activation while closing | R35 T2 | /s | flv/Fq | 3 | T3 |
| `report.spec.ts` | 133 | 1 | Logs on disk; Report a problem with window picture, listing, masked logs | R15 T3 | E | f/F | 4 | T2 |
| `restarts.spec.ts` ¹ | 202 | 3 | Quit/reopen carries a step on; runtime killed twice pauses it; suspend/resume | R10 T13 | S/st | ln/F | 1 | T3 |
| `startup.spec.ts` | 42 | 1 | Populated profile opens before agent/usage checks; timings logged | R1 T0 | EK | – | 1 | T2 |
| `update.spec.ts` | 85 | 1 | Failed migration on update: window explains, backup kept, Report this | R11 T2 | /s | nx | 2 | T3 |

#### Real agents (opt-in) (5 specs, 5 tests)

| Spec | Lines | Tests | Flow it checks | (a) locators | (b) DOM/CSS | (c) Electron | (d) shots | Tier |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | :---: |
| `real.spec.ts` ¹ | 102 | 1 | Real agent coordinates and leads a task (ALTHAR_REAL_AGENT) | R16 T3 | – | f | 2 | T1 |
| `realArtifact.spec.ts` ¹ | 160 | 1 | Real agent artifact chat looks at boards headless before publishing | R9 T0 | /s | fn+windows() | 1 | T3 |
| `realDictation.spec.ts` ¹ | 73 | 1 | Real speech model transcribes a recorded voice (ALTHAR_REAL_SPEECH) | R3 T0 | EKS | /F | 2 | T2 |
| `realTimings.spec.ts` ¹ | 327 | 1 | Timings by stage for "hi" and a code question with a real agent | R14 T0 | – | r/F | 1 | T1 |
| `realTools.spec.ts` ¹ | 152 | 1 | Real coordinator/lead run, screenshot, stop, rerun checks through Althar tools | R11 T3 | – | r/F | 3 | T1 |

---

## 2. How the specs touch the app

### 2.1 Counts per class

"Own code" is what the spec file itself writes; "with helpers" adds what the `support.ts`/`canvasViews.ts` helpers it calls do (for example `openFirstProject` answers the folder picker inside Electron's main process, and `still()` evaluates `document.getAnimations()` in the page).

| Class | Specs, own code | Specs, with helpers |
| --- | ---: | ---: |
| (a) accessibility/text locators and user actions | 151 (150 use `getByRole`; `screenshots.spec.ts` drives no UI at all, only the main process with `ALTHAR_NO_RUNTIME`) | 151 |
| (b) DOM or CSS internals | 118 | 139 |
| (c) Electron internals | 74 | 150 (every spec but `startup.spec.ts`) |
| (d) screenshots as evidence | 146 | 146 |

**Pure (a)**: in its own code only **`smoke.spec.ts`** (and through its helpers it still answers the folder picker in Electron's main process). With helpers counted, **none** is pure (a). Eighteen more specs are (a)+(d) in their own code: they need nothing of the DOM or Electron but what the shared helpers do (open a project, wait until still) and a screenshot: `account`, `accounts`, `agents`, `allowEverything`, `cloneInto`, `compaction`, `course`, `goals`, `homeTab`, `looseDictation`, `newRepository`, `opens`, `places`, `relay`, `rename`, `rules`, `stopped`, `tools`.

Class (b) by kind (specs, own code): CSS/XPath `locator()` 71 · geometry or raw pointer 59 · DOM `evaluate` 56 · a `data-*` attribute 42 · `emulateMedia`/`setViewportSize` 27 · class or inline-style match 22 · `page.reload()` 13 · input files/page events/`addStyleTag` 10 · animation probes 6. Through helpers: `still()` 92 specs, `startTask()` 58, `sizeWindow()` 24, `holdRuntime()` 4 (`asides`, `firstWord`, `homeReturn`, `switching`), `reveal()` 4.

### 2.2 The Playwright surface they use (what a driver must offer)

Counted across the specs and helpers:

- **Locators**: `getByRole` 3,145 (43 distinct roles: `button` 1,439, `heading` 248, `region` 197, `radio` 149, `dialog` 141, `textbox` 121, `article` 104, `navigation` 100, `menuitem` 73, `radiogroup` 62, `list` 59, `main` 56, `complementary` 46, `listitem` 35, `switch` 34, `group` 31, `img` 31, `option` 28, `menu` 26, `tab` 25, `combobox` 24, `checkbox` 21, `alert` 13, `tablist` 10, `banner` 9, `menuitemradio` 9, `slider` 8, `status` 7, `note` 5, `link` 5, `tooltip` 4, `menuitemcheckbox` 3, `figure` 3, `separator` 3, `listbox` 3, `row`, `paragraph`, `columnheader`, `gridcell`, `searchbox` 2 each, `toolbar`, `table`, `cell` 1 each); options used: `name` (string or RegExp) ~2,860, `exact` 281, `level` 195, `checked`/`selected` a handful. `getByText` 747, `getByLabel` 61, `getByPlaceholder` 7, **`getByTestId` 0**. Chaining: `filter` 182 (`hasText`, `has`, `visible`), `first` 193, `last` 95, `nth` 55, `all` 25, `count` 20, `or` 6.
- **Actions**: `click` 1,319, `press` 272 + `keyboard.press` 206 (29 distinct keys/chords: `Escape` 104, `Enter` 66, `ControlOrMeta+Shift+Comma` 34, `Home`, `ControlOrMeta+k`, `ArrowRight`, `Control+Backquote`, single letters for pane keys…), `fill` 128, `hover` 31, `scrollIntoViewIfNeeded` 21, `focus` 20, `keyboard.type` 11, `blur` 7, `pressSequentially` 5, `check` 1; `mouse.move` 70, `mouse.up` 9, `mouse.down` 7, `mouse.click` 3, `mouse.wheel` 2; `boundingBox` 70.
- **Reads**: `getAttribute` 30, `textContent` 13, `isVisible` 12, `innerText` 3, `inputValue` 1.
- **Assertions**: `toBeVisible` 1,396, `toHaveCount` 479, `toContainText` 174, `toHaveAttribute` 148, `toHaveValue` 47, `toBeChecked` 43, `toBeHidden` 42, `toHaveText` 39, `toBeFocused` 32, `toBeAttached` 23, `toHaveAccessibleName` 11, `toBeEnabled` 7, `toBeInViewport` 6, `toBeDisabled` 3, `toHaveClass` 3, `toHaveJSProperty` 3, `toHaveAccessibleDescription` 2, `toHaveURL` 2; `expect.poll` in 63 specs, `toPass` 9.
- **Attributes asserted or read** (`toHaveAttribute`/`getAttribute`): `aria-checked` 50, `aria-label` 23, `aria-selected` 19, `data-theme` 17, `aria-valuenow` 10, `aria-current` 10, `aria-busy` 10, `src` 8, `aria-pressed` 7, `aria-expanded` 5, `aria-disabled` 4, `data-state` 2, `data-scrolled` 2, `data-move` 2, `data-aside` 2, `title`, `placeholder`, `href`, `data-items`, `data-ink` 1 each. 50 specs read an `aria-*` attribute; 27 read a non-ARIA one.

### 2.3 Electron internals, by purpose

Direct `electronApp.evaluate`/`browserWindow(page).evaluate` calls in specs (71 specs make at least one):

| Purpose | Calls | Specs | Notes |
| --- | ---: | ---: | --- |
| Window size/state (`setSize(1440, 900)`, `setMinimumSize`, `enter-full-screen`) | 51 | 44 | **36 of the 71 make no other such call**; `sizeWindow()` adds 24 specs |
| Dialog answered (`showOpenDialog`/`showSaveDialog`/`showMessageBox` replaced) | 20 | 11 | plus `openFirstProject`/`chooseFolder` in 139 specs |
| `webContents`/`WebContentsView` (canvas and browser views, `executeJavaScript`, `sendInputEvent`, `capturePage`) | 23 | 8 | `boards`, `boardDownload`, `canvases`, `leadDrivesPage`, `browser`, … |
| Notifications, tray, Dock badge/icon capture | 20 | 8 | `app`, `inTray`, `christmasIcons`, … |
| App lifecycle and power (`app.quit`, `app.emit('activate'/'second-instance')`, `powerMonitor.emit('suspend'/'resume')`, `powerSaveBlocker`, `getAppMetrics` → `process.kill(runtimePid, 'SIGKILL')`) | 16 | 10 | `app`, `browser`, `questions`, `restarts`, `quit`, `links`, `terminal`, … |
| Globals a spec planted in main (captured calls read back) | 14 | 8 | e.g. `globalThis.shown`, `badge`, `awake`, `inTraySaid`, `__outside`, `opened`, `dockShown`, `windowCalls`, `listenAs` |
| `nativeTheme`, background colour, menu bar visibility | 9 | 2 | `appearance`, `window` |
| `clipboard.readText()` | 5 | 4 | `earlierTurns`, `files`, `handed`, `pairing` |
| `net.isOnline` override, `safeStorage`, `app.getPath`, `process.env` | 5 | 4 | |
| `shell.openExternal` captured | 4 | 4 | `boards`, `browser`, `canvases`, `leadDrivesPage` (+`trello`, `update` via `shell`) |
| Application `Menu` item clicked / labels read | 3 | 3 | `homesManage`, `report`, `language`; `window` reads labels |
| Window listing | 2 | 2 | |

Also: 10 specs call the preload bridge from the page (`window.althar.preferences()`, `window.althar.workspaces.state()`: `browser`, `canvases`, `crashes`, `home`, `homesManage`, `inTray`, `pairing`, `usage`, `workspaceSetup`, `workspaces`), and 11 wait for or list a second window (`electronApp.windows()`, `waitForEvent('window')`: workspace windows, the canvas window).

### 2.4 DOM-level seams a native app would have to provide another way

**DOM `evaluate` calls in the page, by what they read** (excluding Electron receivers):

| Reads | Calls | Specs |
| --- | ---: | ---: |
| In-page probes the spec installs and reads back (`MutationObserver`s and patched prototypes: `outlined`, `pillsSeen`, `clearedBack`, `queuedSeen`, `heard`, `setupsKept`, `shownAt`/`pressedAt`, `releaseRetry`), thrown errors, `fetch` | 30 | 17 |
| Scroll position (`scrollTop`, `scrollHeight`, `clientHeight`) | 29 | 14 |
| Preload bridge (`window.althar…`) | 22 | 10 |
| DOM structure/text (`querySelector`, `textContent`, `dataset`) | 12 | 8 |
| Computed style/colour | 11 | 10 |
| Animations and frames (`getAnimations`, `requestAnimationFrame`, `performance.now`) | 11 | 8 |
| Image decoded (`naturalWidth`) | 11 | 9 |
| Reload detection (`Object.assign(window, …)`) | 9 | 4 |
| Synthetic events (`DataTransfer`, paste, drop) | 7 | 4 |
| Focus/selection, geometry, media (`<audio>`), `localStorage`, transport hold (`MessagePort`) | 5 + 5 + 4 + 4 + 2 | |

The in-page probes are the specs that prove "the UI is instant" and "nothing moved": `switching`/`homeReturn` watch that the outline of a screen being read never appears at any moment while the runtime is held; `stillThread` hooks `Element.prototype.animate` and `animationstart`/`transitionstart` and reads every block's position each frame for a minute; `dividerCards` checks cards don't slide during a divider drag; `firstWord` reads the reply placeholder's place to the pixel; `asides` counts pills seen per frame; `modelBrowser` times press → changed frame (< 100 ms under full CPU load, the only latency assertion in the suite).

**`data-*` attributes the specs depend on: 25 names**, 23 rendered by the app (`data-testid` is on a page `browser.spec.ts` serves itself; `data-drawn` is put there by `canvasViews.shoot()`):

| Attribute | Specs | Set in |
| --- | ---: | --- |
| `data-theme` (on `<html>`, light/dark) | 16 | `packages/ui/src/lib/dom/theme.ts`, `styles/dark.css` |
| `data-rhythm` (`[data-rhythm="card"]`, also in `support.ts` `startTask`) | 8 (+58 via `startTask`) | `packages/ui/src/coordinator/TaskCard`, `AutomationCard`, … |
| `data-review` | 4 | `thread/ReviewLine` |
| `data-move` | 3 | `board/NextLine`, `composer/Composer`, `thread/MergeLine` (ListMotion items) |
| `data-item` | 3 | `thread/*`, `composer/Composer` |
| `data-state` | 2 | Radix-style open/closed state (`TaskLaunch`, `NextLine`, `Board`), setup steps |
| `data-row` | 2 | `board/NextLine`, `setup/ProjectSetup`, `features/finder/Parts.tsx` |
| `data-conversation-bar`, `data-aside`, `data-floats-host`, `data-scrolled`, `data-part`, `data-diff`, `data-lane`, `data-arrivals`, `data-picture`, `data-ink`, `data-chip`, `data-items`, `data-task`, `data-thread-preview`, `data-area`, `data-side` | 1 each | kit components (`thread/Asides`, `composer/Composer`, `thread/TaskFace`, `overlay/ground.ts` for `data-part` in a canvas, `thread/Diff`, `board/Board`, `thread/Round`, `setup/SettingParts`, `chrome/ProjectHeader`, `features/finder/OneBox.tsx`, `thread/ReviewLine`, `coordinator/TaskCard`, `thread/SelectedWords`, `chrome/WindowButtons`); `data-area` I could not find in source (see §8) |

**CSS/XPath selectors: 112 distinct selector strings** in `locator()`/`querySelector()` across specs and helpers (some are templates):

| Kind | Distinct | Examples |
| --- | ---: | --- |
| `data-*` attribute | 33 | `[data-rhythm="card"]`, `section[data-arrivals]`, `[data-lane="running"] [data-move]`, `article[data-items]:focus` |
| Tag/structure | 26 | `html` (17 uses, all for `data-theme`), `header`, `article`, `form`, `p`, `pre > span`, `canvas`, `audio`, `iframe`, `input[type="file"]` |
| Class name | 19 | `[class*="veil"]` (also `still()`), `[class*="glow"]`, `[class*="interim"]`, `ol[class*="sorting"]`, `[class*="agentRow_"]`, `.xterm-helper-textarea`, `.althar-terminal`, `.althar-board`/`.althar-controls`/`.althar-world`/`.althar-catch` (canvas ground), `althar-chip`, `althar-overlay` (custom elements in canvas/browser views) |
| ARIA/role attribute written as CSS | 19 | `section[aria-label="Conversation"][aria-busy]:visible`, `header[aria-label="…"]`, `article[aria-current="true"]`, `[role="tablist"][aria-label="Conversations"]` (these map onto role/name/state queries) |
| XPath | 13 | `xpath=..`, `xpath=ancestor::figure[1]`, `xpath=ancestor::div[contains(@class, "scroll")][1]` (mostly "the row/card around this element", often only to crop a screenshot) |
| Inline style | 1 | `span[style*="--syn-"]` (syntax colours) |
| Playwright engine | 1 | `visible=true` |

Of the 159 `locator()` calls, 17 are `locator('html')` for the theme and 22 are XPath ancestor scopes.

### 2.5 Portability tiers

**Moved (22 Dec 2026):** 64 specs, 47 of them T1, run through the shared driver (`e2e/driver`), whole on Electron, and on the
native app with `ALTHAR_E2E_APP=native`, where each now starts at the welcome and goes as far as the native screens do.
Left of T1: `markdown`, `real`, `realTimings` and `realTools`, which start Electron themselves, and `fullScreen`, which tells
Electron's window it went full screen.

| Tier | Meaning | Specs | Tests | Lines |
| --- | --- | ---: | ---: | ---: |
| **T1** | Needs only (a) plus primitives any driver can give: geometry/pointer, window size, colour scheme/reduced motion, reload, folder/save dialog answer, `still()`, `startTask()`, screenshots. May read the profile's SQLite or files (UI-agnostic fixtures). | **52** | **69** | 5,674 |
| **T2** | Also uses CSS/XPath selectors, `data-*`, class matches, DOM `evaluate`, in-page probes, `holdRuntime`, input files — but no Electron hook beyond window size and dialogs. | **63** | **102** | 8,455 |
| **T3** | Needs Electron main-process hooks: notifications, tray, menu, clipboard, `shell` capture, power events, killing the runtime, the preload bridge, second windows, or `webContents` of canvas/browser views. | **36** | **72** | 7,938 |

Five T2 specs differ from T1 only by checking `html[data-theme]` (`afterMergeReview`, `drafting`, `externalWait`, `outputs`, `runningSettings`): with a driver read of the window's appearance they are T1 too (57 specs). Others are T2 only because a CSS selector picks the element a screenshot is cropped to (`kinds.spec.ts`'s `locator('form')`, for one); I didn't count those reliably, so T2 is an upper bound on the specs that need real rewrites.

- **T1 (52)**: abandon, abandonMerged, account, accounts, agents, allowEverything, artifactThreads, behind, blockers, bringIn, changeTeam, clearChat, cloneInto, code, compaction, composerPicks, computers, course, drafts, folders, fullScreen, goals, homeTab, keptHeld, leadSwitch, looseDictation, markdown, merging, newRepository, opens, optionalChecks, phones, places, planUsage, presetTuning, push, real, realTimings, realTools, relay, rename, rules, sendMidTurn, settingsSections, setupProject, signedOut, smoke, stopped, taskMerge, terminalBar, tools, upNext.
- **T3 (36)**: app, appearance, boardDownload, boards, browser, canvases, christmasIcons, connection, crashes, earlierTurns, files, handed, home, homesManage, inTray, language, leadDrivesPage, links, pairing, profileInUse, questions, quit, realArtifact, restarts, savePicture, screenshots, terminal, trello, update, usage, window, workspaceSetup, workspaceTerminal, workspaceTools, workspaceWork, workspaces.
- **T2 (63)**: the rest.

---

## 3. Test hooks

The app's hooks exist only in a build with `__ALTHAR_TEST_HOOKS__` (`apps/desktop/vite.node.config.ts:59`, true unless `--mode package`); a packaged app ignores them. They split by who reads them, which decides what a native shell must reimplement: **runtime-side hooks** are read by the runtime utility process (`apps/desktop/src/runtime/runtime.ts`, `fakeAgents.ts`, `fakeConnectors.ts`, `phones.ts`, `packages/runtime/src/store/records/records.ts`) and keep working if the native app keeps the TypeScript runtime; **main-side hooks** are read by Electron's main process (`apps/desktop/src/main/…`, `src/speech/speech.ts`) and must be reimplemented in the native shell.

**Set by `launch()` for every spec** (`e2e/support.ts:165`):

| Variable | Read by | What it does |
| --- | --- | --- |
| `ALTHAR_PROFILE` = `<home>/profile` | main + runtime | The profile folder (store `althar.sqlite`, `desktop.json`, logs, artifacts) |
| `ALTHAR_WORKTREES` = `<home>/worktrees` | runtime | Where task folders go (unless chosen in Settings) |
| `ALTHAR_FAKE_AGENTS=1` | runtime | Scripted fake agents under Claude Code's and Codex's ids, in the runtime's process (`fakeAgents.ts`), a fake GitHub at `https://github.test` (`fakeConnectors.ts`), tokens kept in memory |
| `ALTHAR_CODE_HOME` = `<home>` | main (`main/places/folders.ts`) | Where "where people keep code" is searched (welcome finds repositories there) |
| `ALTHAR_QUIT_WITHOUT_ASKING=1` | main (`main/quit/quit.ts`) | Quit never asks; `quit.spec`, `inTray.spec`, `terminal.spec` set `0` |
| `ALTHAR_FAKE_TRAY=0` (off a Mac) | main (`main/edge/edgeWindows.ts`) | No tray, so closing the last window quits; `inTray.spec` sets `1` |
| `ALTHAR_REFUSE_FORBIDDEN_MOVES=1`, `ALTHAR_REFUSED_MOVES=<file>` | runtime (`records.ts`) | Refuse lifecycle edges not drawn in `@althar/domain`, write each to the file; `launch()` fails the spec when it finds any |
| `ALTHAR_QUIET=1` (Mac, unless `ALTHAR_E2E_FOREGROUND=1`) | main | No Dock icon, no focus, see-through window, notifications off |
| `HOME`/`USERPROFILE`/`APPDATA`, `PATH` (git/node/npm/bun linked into `<home>/.e2e-path` + system dirs); `GIT_*`, desktop names, `ELECTRON_RUN_AS_NODE`, `ALTHAR_NATIVE_KEYRING` stripped | OS | Nothing of the person's machine is read |
| Chromium switches: `--no-sandbox` as root; `--ozone-platform=headless --ozone-override-screen-size=1280,1024` when `ALTHAR_E2E_OZONE=headless`; per spec `--use-fake-device-for-media-stream` (camera) or an `althar://new?...` link (`links`) | Electron | |
| `colorScheme` (Playwright) | Playwright | Light unless `{ scheme: 'system' }` (13 specs), which leaves it to `desktop.json`'s appearance |

**Set by individual specs:**

| Variable | Side | What it does | Specs |
| --- | --- | --- | --- |
| `ALTHAR_FAKE_REMOTE`, `_API`, `_WEB`, `_<REPO>` | runtime | Bare repositories the fake GitHub pushes to (per repository) | 19 + 5 + 4 + 2 |
| `ALTHAR_FAKE_PULLS` | runtime | Someone else's pull requests on `kestrel/web` to review | line |
| `ALTHAR_FAKE_LIMITED` | runtime | Token reaches only some repositories | setupProject, workspaceSetup |
| `ALTHAR_FAKE_CHECKS` (JSON), `ALTHAR_FAKE_CHECKS_PASS` (file) | runtime | Checks on every PR commit; they pass once the file exists | optionalChecks, realTools, shipRoute, taskMerge |
| `ALTHAR_FAKE_RULES` (JSON) | runtime | Required checks on main | mergeQueue, optionalChecks, shipRoute |
| `ALTHAR_FAKE_QUEUE` | runtime | Main merges through a merge queue | mergeQueue |
| `ALTHAR_FAKE_HELD` (JSON method → file) | runtime | Fake GitHub calls wait until the file exists | mergeQueue, merging |
| `ALTHAR_FAKE_REFUSED` (JSON method → file) | runtime | Calls refused with the file's words while it exists | taskMerge |
| `ALTHAR_FAKE_CONNECTORS=github\|demo` | runtime | Fake GitHub with real agents; demo connectors (ClickUp, Trello) | clickup, trello, welcome, realTools |
| `ALTHAR_FAKE_AGENT_HELD` (JSON marker → file) | runtime | A marker's turn waits until the spec writes the file (`fileHolds`) | firstWord, stillThread, taskMerge |
| `ALTHAR_FAKE_SLOW_START` (ms), `ALTHAR_FAKE_FAIL_START` (file) | runtime | Fake session start slow; fails while the file exists | firstWord |
| `ALTHAR_FAKE_OUT` (`claude-code:3600`, `codex@usual`) | runtime | Agents out of usage, with or without a reset | accounts, limits |
| `ALTHAR_FAKE_SIGNED_OUT`, `ALTHAR_FAKE_UNCHECKED` | runtime | Agents read as signed out / sign-in uncheckable | welcome, crashes |
| `ALTHAR_FAKE_EVERY_AGENT` | runtime | List every registry agent (not installed) | agents, welcome |
| `ALTHAR_FAKE_CONNECTION` (file: `offline`/`server`/`waits`/`lost`), `ALTHAR_FAKE_SERVICE` (URL) | runtime | The fake agents' network and service state | connection |
| `ALTHAR_FAKE_COMPACTION_IDLE_MS` | runtime | Idle time before the coordinator compacts | compaction |
| `ALTHAR_FAKE_PLAN` (percent) | runtime | Plan usage every plan reports | planUsage |
| `ALTHAR_FAKE_PRESSURE` (`memory`/`cpu`) | runtime | Machine pressure the scheduler reads | heldBack |
| `ALTHAR_CLOUD_ORIGIN` | runtime | Althar Cloud = `e2e/fakeCloud.ts` server | account, featureFlags, relay |
| `ALTHAR_PHONE_HOST`, `ALTHAR_PHONE_PORT` | runtime | Address phones pair with | phones, relay |
| `ALTHAR_FAIL_MIGRATION` | runtime | A migration that always fails | update |
| `ALTHAR_TRELLO_CLIENT_ID` | runtime (also a build define) | Trello signs in through Althar's app | trello |
| `ALTHAR_FAKE_POSTHOG` (URL) | main | Usage/crash events go to a local server | crashes, usage |
| `ALTHAR_REPORT_URL` | main (and a build define) | Report a problem goes to a local stand-in Worker | report |
| `ALTHAR_FAKE_SPEECH`, `ALTHAR_FAKE_SPEECH_SLOW`, `ALTHAR_FAKE_SPEECH_SAYS` | main + speech process | Stand-in speech model; slow writing; what it heard | dictation, drafts, looseDictation, hardWords |
| `ALTHAR_FAKE_MICROPHONE` | main | Chromium's fake microphone, no OS prompt | realDictation (implied by `FAKE_SPEECH`) |
| `ALTHAR_NO_RUNTIME` | main | Runtime never starts: the failure screen | screenshots, window |
| `ALTHAR_OFFER_PSEUDO` | main | Offer the pseudo-locale beside English | language |
| `ALTHAR_AS_PACKAGED` | main | Behave as packaged (ignore feature flags kept on) | featureFlags |
| `ALTHAR_NATIVE_KEYRING` | main | Use the OS keychain, not Playwright's mock | pairing, realArtifact |
| `ALTHAR_QUIT_UNANSWERED` | main | Runtime gives Quit no answer | quit |
| `ALTHAR_TEST_COMPUTER` | main (`main/computer/main.ts`) | Stand-in computer-use worker | computerUse, inTray |
| `ALTHAR_HOST_RELEASE_KEY`, `ALTHAR_HOST_RELEASE_MANIFEST`, `ALTHAR_SSH_TOOLS` | main (`main/workspaces/main.ts`) | Workspace setup over a fake OpenSSH, installing a release signed by a test key | workspaceSetup, computers, workerLab |

**Read by the specs or runner only** (no app hook): `ALTHAR_E2E_FOREGROUND`, `ALTHAR_E2E_OZONE`, `ALTHAR_E2E_DISPLAY`, `ALTHAR_E2E_SLOTS`, `ALTHAR_E2E_LOCKS`, `E2E_SHARD`, `ALTHAR_TEST_SCALE` (budgets), `ALTHAR_E2E_FRAMES` (mergeQueue keeps frames for a recording), `ALTHAR_E2E_ISOLATED_KEYCHAIN` (pairing's macOS part), `ALTHAR_SHOTS` (before/after names for evidence shots; 5 specs), `ALTHAR_STILL_FOR` (stillThread's watch, 60 s default), `ALTHAR_TEST_NATIVE_COMPUTER` and `ALTHAR_FIXTURE_KIND`/`_FILE` (computerUse and its fixture app), and the opt-in sets `ALTHAR_REAL_AGENT`/`_MODEL`/`_EFFORT`, `ALTHAR_REAL_SPEECH`/`_VOICE`/`_WORDS`, `ALTHAR_TIMINGS_APP`/`_LABEL`, `ALTHAR_WORKER_LAB`/`_AGENTS`/`_CODE`/`_MANIFEST`/`_REAL`. `ALTHAR_RELEASE_BASE` appears only inside an expected command line (computers, workerLab).

**Hooks that aren't variables:**

- `desktop.json` in the profile, written before launch by 21 specs: `appearance` (light/dark), `featureFlags` (`withFeatures()`; 4 specs), `keepWorkingOnClose`, `icon`. A native shell has to read the same file with the same keys. `home-setup.json` is checked by `workspaceSetup`.
- The folder picker answered in main (`chooseFolder`: `dialog.showOpenDialog` replaced), in 139 specs through `openFirstProject`.
- Main-process monkey-patches a spec installs and reads back through `globalThis` (notifications shown and clicked, Dock badge, `powerSaveBlocker` holds, `shell.openExternal` targets, tray notices, message boxes, window-button calls).
- The renderer's transport held (`holdRuntime`), the `window.althar` preload bridge, `localStorage` (`althar.door` in unit tests).
- Agents' own settings files in `<profile>/agent-home` (`e2e/agentHome.ts`: Claude Code's `.claude.json`, Codex's `config.toml`, OpenCode's `opencode.json`, skills, `agent-sync/mcp-health.json`), read because `ALTHAR_AGENT_HOME` defaults there.

---

## 4. Fake agents and fixtures

**The fake agent.** `packages/provider-adapters/src/testing/fakeAgent.ts` (3,362 lines) is a scripted ACP agent that speaks real ACP through the agents' SDK. In the app it runs in the runtime's own process (`apps/desktop/src/runtime/fakeAgents.ts`, 149 lines, loaded only with `ALTHAR_FAKE_AGENTS=1` in a hooks build) under Claude Code's and Codex's registry entries. Unit tests script it by role and turn (`script`); **in the app it plays the markers in the person's words** (DEVELOPMENT.md, "Tests that hold"). It knows its role by the tools it is offered, and markers in a task's description reach the lead because the coordinator passes them on. The fake defines about 108 role markers; the specs use about 55. Most used: `[lead:finish]` 77, `[lead:wait]` 39 (works until stopped), `[lead:edit]` 39, `[coordinator:plan]` 31, `[answers-after:Ns]` 25, `[coordinator:plan-no-review]` 23 (+ every `planTask`/`startTask`), `[lead:slowly]` 11, `[lead:ask]` 7, `[coordinator:start]` 7, `[review:pass]` 6, `[lead:commit]` 6, `[lead:call <tool> <json>]` 6 (the lead calls one of Althar's tools as told), `[ends-after:3s]` 5, `[coordinator:slowly]` 5, `[fails-after:4s]` 4, `[lead:wait-for-person]`, `[lead:show]`, `[lead:serve]`, `[coordinator:plan-small]` 4 each, `[thinks-after:]`, `[reads-after:]`, `[lead:offer-review]`, `[lead:evidence]`, `[coordinator:plan-fails]`, `[coordinator:plan-effort]` 3 each; once or twice: `[signed-out]`, `[review:findings]`, `[lead:resolve-fails]`, `[lead:computer(-launch)]`, `[lead:canvas…]`, `[coordinator:artifact]`, `[coordinator:automate]`, `[after:<slug>]` (blockers), `[context:85]` (compaction). The helper `planTask(page, title, lead)` sends `"<title> [coordinator:plan-no-review] <lead markers>"`; `startTask` then presses Start now on the plan card.

**Holding the fake, not timing it.** A spec passes `ALTHAR_FAKE_AGENT_HELD` (marker → file) and writes the file once it has asserted the waiting state (`fileHolds`); the fake GitHub is held the same way (`ALTHAR_FAKE_HELD`), refused (`ALTHAR_FAKE_REFUSED`), its checks passed (`ALTHAR_FAKE_CHECKS_PASS`), the connection cut (`ALTHAR_FAKE_CONNECTION`). **The channel between a spec and its fakes is the file system and the environment, never the window**, so it carries over to any UI.

**Fake code host and trackers.** `apps/desktop/src/runtime/fakeConnectors.ts` (293 lines): GitHub answered by `@althar/connectors/testing`'s fake service at `https://github.test` with repositories `kestrel/api` (+`kestrel/web`), pushes into bare repositories the spec made (`ALTHAR_FAKE_REMOTE*`), checks, rules, merge queue, holds and refusals as above; `ALTHAR_FAKE_CONNECTORS=demo` gives demo ClickUp and Trello. `connectGitHub(page)` in `support.ts` connects it through the UI with a pasted token.

**Fake cloud.** `e2e/fakeCloud.ts` (203 lines): Althar Cloud's account API on localhost (sign-in by code, rotating sessions, ways in, account deletion needing a recent sign-in, relay key and a relay pass it refuses with 503), reached through `ALTHAR_CLOUD_ORIGIN` (account, featureFlags, relay).

**Other local servers** (23 specs make one): fake PostHog (crashes, usage), a stand-in reports Worker (report), the agents' service (connection), dev servers and pages for runs, the browser and screenshots (run, runOutput, browser, leadDrivesPage, screenshots, stillThread, viewer), standalone HTTPS workspaces for pairing (`e2e/networkHost.ts` built by `networkHost.config.ts`), an SSH-reached workspace (`e2e/separateWorkspace.ts`, `e2e/workspaceHost.ts` over `/usr/sbin/sshd`, Linux only), phones pairing over HTTPS (phones, relay).

**Seeded and read stores.** 17 specs open `<profile>/althar.sqlite` with `node:sqlite`, and `startup` seeds one through `e2e/startupProfile.ts` (24 projects, 1,200 tasks, 48 open). Seeding or tampering: `earlierTurns` (400 turns written into the coordinator's and a task's thread while the app is closed), `asides` (a trigger that refuses a write), `profileInUse` (holds the store open). Reading to assert what the UI can't show: `accounts`, `conflicts`, `folders`, `inTray`, `limits`, `quit`, `restarts`, `taskFolderPlace`, `taskMerge`, `update` (`PRAGMA integrity_check`, migration id), `viewer`, the real-agent specs, and `workingLead()` in `support.ts` (waits for a turn delivered). These depend on the runtime's schema, not the UI.

**Repositories.** `apps/desktop/tests/repository.ts`: `repository(under, name = 'kestrel')` makes a git repository with one commit on `main` (a `README.md`), with a fixed author; 145 specs use it. 48 specs run git or other processes themselves (`execFileSync`), for bare remotes, extra commits, conflicts, worktrees of other tools (`bringIn`), a fake `claude` binary. `worktreeOf()` finds the task's worktree on disk.

**Other fixtures**: `e2e/agentHome.ts` (agents' MCP servers, skills and health; settingsSections, tools, workspaceTools), `e2e/fixtures/computerApp/` (a tiny Electron app the computer-use lead drives), the kit's `packages/ui/src/fixtures/thread/recording.gif` (evidence), files written into the profile's `artifacts/`, `speech/` model folder stand-ins, logs read back (`report`, `startup`).

**Consequence for the port.** Nearly the whole fixture layer (fake agents, fake GitHub, fake cloud, seeded stores, repositories, holds) sits in the runtime process or the file system. If the GPUI app keeps the TypeScript runtime as a process it starts (as Electron's utility process does now, and as `apps/host` does for remote workspaces) and passes the same environment to it, every runtime-side hook works unchanged; only the main-side hooks (§3) and the window-level seams (§2) need native equivalents.

---

## 5. Kit tests and stories (`packages/ui`)

**Stories.** Storybook 10.6.7 (`@storybook/react-vite`), config `packages/ui/.storybook/main.ts` (stories `src/**/*.stories.tsx`, plus `src/storybook/Introduction.mdx`, `Principles.mdx`), addons `addon-a11y` (preview sets `a11y: { test: 'error' }`), `addon-docs`, `storybook-addon-pseudo-states`. A toolbar global switches light/dark by `document.documentElement.dataset.theme`; locale by `?althar-locale=`.

| | Count |
| --- | ---: |
| Story files | **319** (one component each, roughly) |
| Exported stories | **3,017** (3,012 typed `Story`) |
| `play` functions (interaction tests, `storybook/test`: `userEvent.click` 1,155, `userEvent.keyboard` 205, `userEvent.type` 144, `within` 2,145, `expect` 3,851) | **1,458** in 266 files |
| Files using the `States` grid (`src/storybook/States.tsx`: one component in each state, hover/focus/pressed forced by the pseudo-states addon) | 191 |
| Stories named `…Dark` | 117 |
| Story files importing shared fixtures (`src/fixtures/`: 44 files under `files`, `home`, `setup`, `thread`, `work`, `world`) | 151 |
| Explicit layouts | `fullscreen` 74 files, `padded` 57, `centered` 9 |

By title area: Thread 76 files, Setup 68, Primitives 45, Chrome 32, Screens 23 (Welcome, Opening, Start, NewProject, ProjectRules…), Board 16, Composer 14, Coordinator 11, Outputs 10, Home 9, Foundations 7, Dock 5, Browser 2, Files 1.

**Stories run as tests.** `packages/ui/tests/stories.ts` runs every story and every `play` in jsdom through `composeStories` (`stories.thread|setup|screens|chrome|rest.test.tsx`), skipping 34 browser-only stories (`BROWSER_ONLY`: ones that measure layout, `inert`, drags). So the 1,458 plays are an executable interaction suite today, but in jsdom: no layout, no pixels.

**No screenshot baselines.** There is no visual-regression test of any story or screen. Screenshots of stories are taken by hand (DEVELOPMENT.md "Showing a change works": `bunx playwright screenshot … iframe.html?id=<title>--<name>`). `ui.yml` builds Storybook (`bun run build`) and uploads it as the `storybook` artifact; `wrangler.jsonc` and a `deploy` script exist, but I found no workflow that deploys it.

**Kit unit tests**: `packages/ui/tests`, 208 test files, about 1,721 tests (Vitest, jsdom, `testing('small')`, 90 % line/branch gate on `src`):

| Area | Files | Tests |
| --- | ---: | ---: |
| thread | 45 | 420 |
| screens | 20 | 226 |
| setup | 31 | 215 |
| chrome | 18 | 139 |
| lib (motion, DOM, text helpers) | 17 | 134 |
| composer | 15 | 124 |
| outputs, primitives, files, board, coordinator, foundations, home, seal, browser | 9/11/6/5/8/5/4/1/1 | 84/80/74/71/39/39/34/9/7 |
| root: `tokens.test.ts` (every colour token light and dark, dark a full set, meaning colours at WCAG AA, `MOTION`/`EASE_OUT`/`SCALE` in `lib/motion/motion.ts` equal to `tokens.css`), `layers.test.ts`, `buttons.test.ts`, `pureEdges.test.ts`, `wordsEdges.test.ts`, `Sheen.test.tsx`, 6 story runners | 12 | 26 + all stories |

171 of the 208 files render components with Testing Library (`getByRole` 2,163 uses in 154 files, `fireEvent` 911 in 108, `userEvent` 401 in 48, `querySelector` 276 in 77, inline `style` reads 177 in 43, `data-*` 243 in 51); 36 test pure logic. Benchmarks: `tests/thread/Code/code.bench.ts`, `tests/thread/Terminal/terminal.bench.ts` (nightly, warnings only).

**Motion in the kit**, which parity must cover: 152 `@keyframes` and 193 CSS files with keyframes or transitions; 147 source files honour reduced motion (`useReducedMotion`); motion primitives in `src/lib/motion/` (`ListMotion`, `SizeMotion`, `Afterimage`, springs `MOTION.move` = spring(0.314, 0.85), `MOTION.slide`, enter 200 ms / exit 140 ms on `cubic-bezier(0.23, 1, 0.32, 1)`). Only a handful of e2e specs assert motion (stillThread, dividerCards, firstWord, earlierTurns, asides, mergeQueue frames, modelBrowser); stories show it but nothing checks it frame by frame.

---

## 6. Unit tests of the renderer and the kit's neighbours

**`apps/desktop/tests`**: 351 test files (~4,473 tests), Vitest with jsdom for the renderer.

| Folder | Files | Tests (approx.) | What |
| --- | ---: | ---: | --- |
| `renderer/` | 242 | 3,320 | 161 component files (2,663 tests): screens rendered with **view model + kit components** through `withServices(...)` and a fake `Client` (`tests/fixtures.ts`, 1,780 lines of contract-typed snapshots: `ThreadSnapshot`, `BoardSnapshot`, `HomeSnapshot`, cards, models, agents; `tests/storeWorkspace.ts` feeds `@althar/client-store`); about 135 of them go through the services and fake workspace, the rest render a view alone. 19 view-model hook files (142 tests: `press.test.ts`, `asides.test.ts`, `useAddWorker`, `images`, `workActions`…). 62 pure-logic files (515 tests). Queries: `getByRole` 6,320 uses in 144 files, `getByText` 2,565, `userEvent` 3,158 in 130 files, `querySelector` only 67 in 36 files, no snapshots |
| `main/` | 76 | ~819 | Electron main: windows/chrome/menu (113), workspaces (124), system/dictation/keyring/app icon (114), browser views (206), places, preferences, diagnostics, quit, updates, attention |
| `runtime/`, `workspaces/`, `overlay/`, `flatpak/`, `scripts/`, `channels/`, `speech/`, `startup/`, `connection/`, `seal.test.ts` | 33 | ~330 | the desktop's runtime host, workspace windows, canvas overlay driver, packaging scripts, the IPC channel list |

Renderer component tests by feature (files/tests): task 21/434, settings 16/216, project 11/216, board 6/163, shared/thread 10/138, canvases 5/101, projectSettings 2/95, data 5/75, home 5/65, composer 6/64, newProject 3/63, connections 2/59, start 3/55, team 2/53, browser 1/52, tabs 3/52, workspaces 4/46, usage 2/38, models 3/37, runs 3/35, automations 1/35, rules 2/34, and 25 smaller folders.

**`packages/client-store`**: 5 files, 92 tests: `sync/oracle.test.ts` (a property test: 24 seeds × 90 random steps of workspace changes, feed, out-of-order reads, restarts, presses; at the end every held collection equals a fresh read), `sync/driver.test.ts`, `store/store.test.ts`, `store/tanstack.test.ts`, `screens/selectors.test.ts`. It is the window's (and the phone's) store of the workspace: objects, collections with how much is held, presses shown until what they caused arrives.

**`packages/words`**: 4 files, 16 tests (`locale.test.ts`: every locale matches English's shape and parameters; `complete.test.ts`, `words.test.ts`, `formats.test.ts`), plus the kit's `wordsEdges.test.ts`. The words themselves: 114 files under `src/en` (`app`, `kit`, `main`, `errors`), about 3,489 sentences written as TypeScript functions (`more: (n) => \`and ${n} more\``), 20,637 lines.

**What a Rust port needs the same tests for:**

- **Same vectors, new implementation** (port the cases as JSON golden files generated from the TypeScript, and run them against both): the renderer's pure logic that decides what a screen says (62 files: `shared/thread/thread.test.ts` 54 tests on thread items and rounds, `shared/tasks/standing|taskStatus|outcomeStory|blockers`, `shared/calls/permissions|nothingBuilt`, `features/finder/searchRanking|finderEntries`, `features/rules/sandboxGroups`, `shared/composer/composerCommandsOf`, `shared/dictation/live|recorder|vocabulary`, `shared/window/accent|scheme|frames|language`, `features/automations/automationWords`, `features/updates/barUpdates`, `features/project/front|runsOn|projectDraftRecovery`, `features/settings/computer/addWorker`, `shared/computers/workerReach`, word helpers `timeLeft`, `presets`); `client-store`'s 92 tests, the oracle above all; `words` (every sentence, every parameter); the kit's `tokens.test.ts` and `lib/` (motion springs, text helpers; 17 files, 134 tests).
- **Same behaviour, re-expressed**: the 19 view-model hook tests and the "press at once" tests (`data/press.test.ts`, `synced.press`, and about 30 files that hold the client's answer with `held()` or `Promise.withResolvers` to show a press before it comes), which encode The UI is instant; the main-process tests of quit, windows, tray, places and preferences, which become tests of the native shell.
- **Replaced by the conformance layer rather than ported one by one**: the ~2,663 renderer component tests and ~1,566 kit component tests. They query by role in the great majority of cases, so they are good material for a second, runtime-free conformance tier (§7 v), but porting them test by test to GPUI would duplicate the suite.

---

## 7. Proposal: a conformance suite

Strongest and cheapest first. Estimates are of specs or tests covered, from the counts above.

### (i) An app-agnostic driver for the end-to-end specs

Write the specs against a small driver instead of raw Playwright; implement it twice: on Playwright/Electron (thin, what `support.ts` already is) and on the native app through a test-only control socket compiled in with a `test-hooks` feature (as `__ALTHAR_TEST_HOOKS__` is now), serving the window's accessibility tree and taking actions.

The subset that covers the specs (from §2.2):

```ts
interface App { window(): Win; windows(): Array<Win>; waitForWindow(): Promise<Win>; close(): Promise<void>; quit(): Promise<void> }
interface Win extends Scope {
  keyboard: { press(chord: string): Promise<void>; type(text: string): Promise<void>; down/up(key: string) }
  mouse: { move(x, y); down(); up(); click(x, y); wheel(dx, dy) }
  setSize(width: number, height: number): Promise<void>       // sizeWindow, setSize(1440, 900), setViewportSize
  emulate(o: { colorScheme?: 'light' | 'dark'; reducedMotion?: 'reduce' | 'no-preference' }): Promise<void>
  appearance(): Promise<'light' | 'dark'>                       // replaces locator('html') + data-theme (17 uses)
  still(): Promise<void>                                        // no finite animation running, no launch veil
  reload(): Promise<void>                                       // page.reload → the window rebuilt from what it kept
  screenshot(o: { path: string; clip?: Rect }): Promise<void>
}
interface Scope {
  getByRole(role: Role, o?: { name?: string | RegExp; exact?: boolean; level?: number; checked?: boolean; selected?: boolean }): Loc
  getByText(text: string | RegExp, o?: { exact?: boolean }): Loc
  getByLabel(text: string | RegExp, o?: { exact?: boolean }): Loc
  getByPlaceholder(text: string): Loc
}
interface Loc extends Scope {
  filter(o: { hasText?: string | RegExp; has?: Loc; visible?: boolean }): Loc; first(): Loc; last(): Loc; nth(i: number): Loc; or(other: Loc): Loc
  all(): Promise<Array<Loc>>; count(): Promise<number>
  click(o?: { button?; modifiers?; position? }): Promise<void>; fill(text); press(chord); pressSequentially(text); hover(); focus(); blur(); check()
  scrollIntoViewIfNeeded(); waitFor(o?: { state }); boundingBox(): Promise<Rect | null>
  textContent(); inputValue(); getAttribute(aria: `aria-${string}`); isVisible(); isChecked(); screenshot(o)
}
// expect(loc): toBeVisible/Hidden/Attached, toHaveCount, toHaveText/toContainText, toHaveValue, toBeChecked, toBeFocused,
// toBeEnabled/Disabled, toHaveAttribute('aria-…'), toHaveAccessibleName/Description, toBeInViewport; expect.poll, toPass.
interface Hooks { answerFolderPicker(paths: Array<string>); answerSaveDialog(path: string); holdRuntime(): Promise<() => Promise<void>> }
```

On the native side each locator resolves over AccessKit nodes (role, name, description, value, toggled/selected/expanded/disabled/busy, bounds; "visible" = in the tree, not hidden, non-empty bounds); actions go as AccessKit action requests or as synthesised input at the node's bounds. GPUI 0.3.0 (the copy at `/tmp/gpuisrc/gpui-0.3.0`, not part of this repository) already depends on `accesskit` 0.24, gives `div` and text elements an `a11y_role`, writes node bounds, handles `Click`/`Focus`/`Blur` action requests (`src/window.rs` ~8069–8118), and its test contexts have `simulate_keystrokes`, `simulate_click`, `debug_bounds(selector)` and `render_to_image` (`src/window.rs:3554`). AccessKit nodes carry `author_id` and `class_name`, a natural place for the few test seams that have no role.

Coverage: **T1, 52 specs / 69 tests, with no change beyond swapping `support.ts` for the driver** (57 with `appearance()`); **T2, 63 specs / 102 tests, after per-spec edits**: about 112 selectors and 23 `data-*` attributes become role/name queries (most map directly: 19 are ARIA attributes written as CSS, 22 are XPath "the card around this", 17 are the theme check), and the in-page probes become driver probes (`watch(predicate)` over tree updates for "never showed", `animationsStarted()` and per-frame bounds for "nothing moved", press → frame time); **T3, 36 specs / 72 tests, after native-shell hooks**: folder/save/message dialogs, notifications and Dock/tray capture, application menu, clipboard, external links, power suspend/resume, killing and restarting the runtime, a second window, the preload calls (become driver calls), and the canvas/browser web views (these stay web content inside the native app, so `canvases`, `boards`, `boardDownload`, `browser`, `leadDrivesPage`, `viewer` keep a web-view driver for their inside). The 5 real-agent specs and `workerLab` stay manual.

### (ii) Accessibility-tree snapshots per screen, compared between the apps

No spec takes an aria snapshot today, but the specs already mark where the UI is settled: about 500 `screenshot()` call sites (730 counting each spec's own `shoot()` helper calls) in 146 specs, each after `still()`. Have the driver's `screenshot()` also write a normalised accessibility snapshot of the same element (Playwright `locator.ariaSnapshot()` on Electron, the AccessKit subtree on native: roles from the 43 in use, names, states, levels, values; generic containers dropped), and compare the two apps' snapshots per checkpoint. Cost: one driver method and a normaliser; coverage grows with (i): 226 checkpoints in the T1 specs at once, about 540 with T2. This is the strongest structural check for "every screen has the same parts, words and states", and it needs no pixel agreement. The same serializer can run on the renderer's 155 Testing Library screen tests (jsdom gives roles and names, not layout) for a runtime-free tier: feed the same contract fixtures (`tests/fixtures.ts`) to the native screens in a GPUI test context and compare trees.

### (iii) Per-story geometry and screenshots for the kit

3,017 stories in 319 files already enumerate the kit's states, 191 files as `States` grids with forced hover/focus/pressed, 117 dark variants. Export each story's args (via `composeStories`) to JSON fixtures; build a native kit gallery that renders the same component in the same state; compare per story: (1) the accessibility tree, (2) bounds of every named node within a tolerance (Playwright `boundingBox` on the Storybook iframe vs AccessKit bounds), (3) a perceptual image diff (SSIM-style, not exact: Chromium's and GPUI's text rasterisers differ), light and dark. Start with Foundations (7 files), Primitives (45) and Chrome (32), which everything else is made of, then Composer (14) and Thread (76). The 1,458 `play` functions are component-level interaction tests already; run against the gallery through the driver's Testing-Library-shaped subset (`within`, `getByRole`, `userEvent.click/type/keyboard`, `expect`) they would check behaviour too. Animations: compare the motion tokens directly (`tokens.test.ts` already pins `MOTION`, `EASE_OUT`, `SCALE` to `tokens.css`; add the Rust values), and sample a few transitions frame by frame (enter/exit/move/slide) rather than every one.

### (iv) Memory and latency budgets

Today nothing measures memory (`app.getAppMetrics()` appears in 5 specs only to find the runtime's pid to kill it). The only latency assertion is `modelBrowser.spec.ts` (press → changed frame < 100 ms with every core busy). `scripts/measureStartup.ts` (3 launches on `startupProfile`: 24 projects, 1,200 tasks) and `scripts/measureLongThread.ts` (a 2,000-message thread: open, 20 wheel events, switch; frame gaps over 33 ms) are manual and assert nothing; Vitest benchmarks run nightly as warnings. DEVELOPMENT.md forbids durations in correctness tests and puts speed in performance runs that gate nothing.

Proposal: a `measure` run with fixed scenarios built from these seeds, run on both apps: idle after start on the populated profile; the long thread opened and scrolled back; ten project tabs opened (kept screens, as `switching.spec.ts`); a board of many cards; Settings opened. Record the window side's resident memory (Electron: browser + renderer + GPU processes; native: its one process), **excluding the runtime process both share** and the agents. Memory is not a duration, so a gate fits the policy: e.g. native ≤ a set fraction of Electron's on each scenario, measured on the same CI runner. Keep latency (first frame, press → frame from the probes in (i), tab switch to a kept screen) as nightly warnings, as the repository does for its benchmarks.

### (v) Cheap enablers that the specs depend on

- **Words golden** (a day or two, unlocks text locators): render every `@althar/words` English sentence with sample parameters to JSON; the native app's words must reproduce it exactly. 747 `getByText` and ~2,860 accessible names in the specs are these words.
- **Tokens and motion golden**: export the colours `tokens.test.ts` resolves (light and dark) and the motion tokens; test the Rust theme against them.
- **client-store oracle**: if the window's store is rewritten in Rust, port `oracle.test.ts` and drive both implementations with the same seeded traces.
- **Profile compatibility**: `desktop.json` keys and the runtime's environment, so the same pre-seeded profiles open in both apps.

**Suggested order**: (v) words + tokens → (i) driver with T1 on both apps → (iv) memory scenarios from the first screens that run natively → (ii) snapshots at T1 checkpoints → (iii) gallery for primitives/chrome → T2 rewrites → T3 shell hooks.

**Risks**: GPUI's accessibility coverage (roles, names, states on every element the kit needs) is the precondition for (i) and (ii); I saw that 0.3.0 has the plumbing but did not check its completeness. Text in AccessKit is per node, so `getByText` (substring and RegExp over rendered text) needs the native app to expose text runs with their content. Specs that read pixels (`boardDownload`), canvas web views, `xterm`'s DOM (`.xterm-helper-textarea`, 3 specs) and the browser pane depend on web content the native app will still embed or replace.

---

## 8. What I couldn't confirm

- Per-call totals come from regexes; letters in the per-spec table were spot-checked on about 20 specs, not all 151. Some descriptions condense headers that run longer than I read in full.
- `data-area` (`viewer.spec.ts`, `a[data-area]`) is not set anywhere in `packages/ui/src` or `apps/desktop/src`; it probably comes from a document engine's rendered output (Office/PDF viewer), unconfirmed.
- Whether Storybook's `a11y: { test: 'error' }` runs anywhere: `tests/setup.ts` applies only the preview's annotations through `setProjectAnnotations(preview)`, and I found no axe call in the kit's tests or a Storybook test runner, so it looks interactive-only.
- Whether Storybook is deployed: `wrangler.jsonc` and `bun run deploy` exist; no workflow calls them.
- Test counts in unit tests count `it(`/`test(` calls (a loop or `it.each` counts once); Playwright's 243 is exact but includes tests that skip themselves at run time (18 specs have such conditions).
- GPUI facts come from `/tmp/gpuisrc/gpui-0.3.0`, outside this repository; other surveys cover GPUI itself.
