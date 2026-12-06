# The runtime's folders

Where each file of `packages/runtime` goes: `src/<layer>/<area>/<file>`, its tests the same under `tests/`. [runtime.json](runtime.json) maps every file of `src/` and `tests/` to its new path, and the two scripts' names to camelCase, for the script that makes the moves; [`packages/runtime/layers.js`](../../../packages/runtime/layers.js) names each layer's folder. This file says what each folder is for, which files change more than the case of their first letter, and the calls a second look should check.

## Where a file goes

The layers stay as `layers.js` has them, top to bottom, and the layer is the folder: a file's path says what it may import. Inside a layer, files go by area. Every file keeps the layer it has today, so no import starts pointing up. Every `.ts` file is camelCase (`Sessions.ts` is `sessions.ts`, still exporting `Sessions`), and so is every folder. No folder of `src/` holds more than 20 files directly, but `api/`, which the table lets hold 30: one file per area of the API, as the contract has them. An `index.ts` is only where an entry needs one: the package's, and `api/workerHome/`'s.

`src/` holds only the package's entries and its composition root:

- `index.ts`: what a host gives the runtime beside its Host port (`@althar/runtime`).
- `host.ts`: the Host port (`@althar/runtime/host`).
- `runtime.ts`: the composition root.

Then the layers, each a folder:

- `api/`: **api**. What clients call: one handler file per area of the API, as the contract has them (`packages/contracts/src/api/<area>.ts`), what the areas' handlers share (`kit.ts`), and what puts them together and serves them over a port (`api.ts`).
  - `api/clients/`: who calls and how they come in: command receipts, the local socket and the network ingress, client identities, device pairings, permissions approved with a security key, what a home says of itself to a window elsewhere, and the window's buttons as tools.
  - `api/workerHome/`: the workers' side of the home (`@althar/runtime/workerHome`): its authority, codes, ledger, listener and execution, and what a worker serves back: snapshots, preview sockets, its workspace.
- `read/`: **read**. What screens show, read from the store.
  - `read/queries/`: Queries and each screen's reads, the board's cards and the one watcher that writes them, a task's graph.
  - `read/finder/`: the finder: its index, and searching documents and files.
  - `read/usage/`: what usage data says, what work spent, what Althar's places take on disk, how hard the computer works.
  - `read/host/`: what reaches the person outside the window, and what a host reads for itself.
- `coordinator/`: **coordinator · tools**. At its root, the coordinator, steering a task as the person's buttons do, the merge line, helpers, issue drafts and overlaps.
  - `coordinator/canvases/`: a project's canvases, their saves, their working copies and their git.
  - `coordinator/tools/`: the tool modules of Settings, pages, the computer and integrations, and adding the person's MCP servers.
- `workflow/`: **workflow**. A task's work as it goes.
  - `workflow/busy/`: places among the agents at work, the quick lane, and the person's moves in Up next.
  - `workflow/plans/`: a task's plan before it runs: its steps and who takes them, a draft's deadline, a team's words.
  - `workflow/runs/`: a started plan's run and its steps: places it takes, checkouts, plan changes, recovery after a restart, Ship, the lead's tools for a step, waits outside Althar, evidence.
  - `workflow/changes/`: a task's change on its code host: publishing, shipping and listening to it, what Althar last saw of it, the lead's pull request tools, merging here, a pull request's seal.
  - `workflow/conflicts/`: a change keeping up with the branch it goes into: conflict rounds, a lead resolving one, commits that only bring the base in, Althar's updates of a branch.
  - `workflow/pullRequests/`: the project's pull requests and releases: the coordinator's acts on them, the merge line's errand steps, following every open one, a task's screenshots on its own.
  - `workflow/reviews/`: reviews of someone else's pull request, the review a task is offered, the review after a merge, the fast lane.
  - `workflow/tasks/`: a task's course as the person steers it, and what it leaves as it settles; automations, other tools' work brought in, and changes to issues.
- `sessions/`: **sessions**. An agent's session on a thread. At its root, starting and stopping it, its state and connection, who stands in and who leads, a thread's goals, its siblings, and what the window reads past an item.
  - `sessions/turns/`: delivering turns: what follows a turn's end, where its time went, undoing it and its snapshots.
  - `sessions/input/`: what the person sends: where a message lands, bursts, files and images.
  - `sessions/briefs/`: briefs and handovers, compacting, and the coordinator's news.
  - `sessions/stalls/`: stalls, and the watch that reckons them.
- **agents · policy · connections · workspace**: four peers, four folders, one layer.
  - `agents/accounts/`: accounts and sign-ins, Copilot's, usage limits and what each plan has left.
  - `agents/models/`: the models agents offer, what is known of them, which are usable, Auto's moves, the person's preferences, presets, the coordinator's choice.
  - `agents/tools/`: the tool server and its schemas, and the person's MCP servers and skills, kept the same across their agents.
  - `agents/installs/`: agents Althar installs, the ACP catalog, why a start failed or may pass again, what a plan needs of the home.
  - `policy/`: at its root, a project's rules by revision, the settings for plans and reviews, a team's conventions.
  - `policy/rules/`: the rules: a command line as the shell reads it, paths, readers, git, what can't be undone, a sandbox's reach and the guards.
  - `policy/permissions/`: permission requests and their judge, questions, what each call of the API needs, the tally.
  - `connections/`: at its root, connections to code hosts and trackers, whether the computer is online, secrets.
  - `connections/codeHosts/`: what Althar reads and writes on a code host: fetches, remotes, credit, pull requests and their words, checks and their logs, line comments, bots.
  - `connections/issues/`: issues on trackers: their fields, the pace of filing, a project's tracker.
  - `connections/errands/`: the errands Althar runs on them: their notes, waits, wakes, tools and words.
  - `workspace/projects/`: projects and their repositories: opening and making them, folders by grant, new branches, where work starts and what it goes toward, what repositories tell agents, a project's words.
  - `workspace/tasks/`: what a task is and waits on: its kind, Needs you, its blockers, an automation's run, asides, finding a task.
  - `workspace/worktrees/`: a task's folders: its first write, Local checkouts, its base found again, folders brought back, removed and repaired, review copies, the coordinator's copies, diffs, findings, the code a message names.
  - `workspace/launches/`: what Althar runs itself: launches and their processes, kept runs, setups, terminals, what an agent left running.
  - `workspace/workers/`: the home's workers as a task meets them: listed, a run opened there, its preview, a task moved between places.
  - `workspace/elsewhere/`: other tools' work on this computer, read only.
- `store/`: **store**. What every part writes and is told.
  - `store/records/`: records and their revisions, a state's moves, a node attempt's, a task's, a run's and an attention request's state, what goes outside, follow-ups, a command's envelope.
  - `store/instance/`: this launch: its instance, reconciling the last, the config, what is live, who is calling, failures.
  - `store/threads/`: thread items and what they keep, cards, the chat's view, drafts, last messages, titles, notes, canvas comments, the search rows.
  - `store/tools/`: what a tool is and how a failed one is worded, tool calls and their moves, tools whose conversations are brought in, what an MCP call does.
  - `store/artifacts/`: the artifact store, what agents hand back, evidence, diagnostics, screenshots, a canvas's look.
  - `store/plans/`: a plan's parameters and where it runs: on the home or a worker, what keeps a worker from a run, a Ship's branch move.
  - `store/words/`: what went wrong in words, why a push failed, what this computer is called.
- `kit/`: **kit**. What knows nothing of Althar's records.
  - `kit/errors/`: the errors every layer fails with, their codes, a tool's refusal.
  - `kit/git/`: git and what it said, who a commit is by, forks, ref stamps, what an answer stands on, worktree links, SSH hosts.
  - `kit/machine/`: the machine and its processes: readings, pressure, how many at once, ports, the spawner, stopping, how a repository runs.
  - `kit/files/`: where things are kept on disk, log files, private files, the artifact store's files, attachments, copying, pictures, paths, disk usage.
  - `kit/background/`: background work by name, startup, lag, keyed locks.
  - `kit/time/`: the person's local time, an automation's slots.
  - `kit/bridges/`: the bridges to the app's main process: the computer and the page.

`tests/` mirrors it: a test goes in the folder of what it tests (`tests/workflow/runs/runs.test.ts`).

- `tests/host.test.ts`, `tests/structure.test.ts`: the Host port's, and the layer table's and its lint rules'.
- `tests/<layer>/<area>/`: every other test, beside its subject's folder.
- `tests/support/`: what tests share, with their names: `support.ts`, `agentHome.ts`, `changesSupport.ts`, `conflictsSupport.ts`, `elsewhereFixtures.ts`, `keeperFirst.ts` (the global setup), `knownModels.ts`, `recording.ts`, `socket.ts`, `workerTestFiles.ts`; and `fixtures/`.
- `tests/real/`: what is run by hand against this computer, never in CI: the responsiveness suite, as it is, and the real agents' suite in `tests/real/agents/`.
- `tests/relay/`: the home with the real relay, run in the relay's job with the relay built, as it is.

## What each folder holds

The new names, without `.ts`:

- `src/` (3): host, index, runtime
- `agents/accounts/` (7): accountSignIns, accounts, copilot, limits, planUsage, signInEnding, signIns
- `agents/installs/` (5): agentCatalog, installs, startAgain, startCause, workerRequirements
- `agents/models/` (12): coordinatorChoice, missedReports, modelFacts, modelMaker, modelMoves, modelRooms, models, preferences, presetBrief, presetModels, presets, usableModels
- `agents/tools/` (11): agentTools, mcpHealth, mcpLines, mcpProbe, mcpSync, skillSync, skills, toolSchemas, toolServer, workerMcp, workerSkills
- `api/` (25): accounts, api, attention, automations, canvases, changes, connections, coordinator, devices, folders, home, kit, launches, models, plans, projects, reviews, search, sessions, settings, skills, tasks, threads, tools, workers
- `api/clients/` (12): apiCommands, apiSocket, approvalKeyEnrollment, devicePairings, homeFolders, identities, networkApi, networkPermissionApprovals, permissionApprovalPage, permissionApprovals, relayedDoor, windowActions
- `api/workerHome/` (11): authority, canvasMirror, codes, errors, execution, index, network, store, workerPreviewSockets, workerSnapshots, workerWorkspace
- `connections/` (3): connections, connectivity, secrets
- `connections/codeHosts/` (15): changeSnapshot, checkLogs, credit, fetches, lineComments, mergeNeeds, pullRequestList, pullRequestStanding, pullRequestWords, queueTests, readChecks, recordedRemotes, reviewerBots, reviewing, whenGreen
- `connections/errands/` (7): errandNotes, errandTaskWaits, errandTools, errandWaits, errandWake, errandWords, errands
- `connections/issues/` (4): fields, issues, pace, projectTracker
- `coordinator/` (6): coordinator, helpers, issueDrafts, mergeLine, overlaps, taskActions
- `coordinator/canvases/` (4): canvasFiles, canvasGit, canvasSaves, canvases
- `coordinator/tools/` (8): computerTools, integrationHostTools, integrationSupport, integrationTools, mcpAdd, pageTools, settingWords, settingsTools
- `kit/background/` (4): background, keyedLock, lag, startup
- `kit/bridges/` (2): computerBridge, pageBridge
- `kit/errors/` (3): errorCodes, errors, toolErrors
- `kit/files/` (9): artifactFiles, attachments, diskUsage, findingPaths, fitPicture, homeCopyFile, locations, logFile, privateFiles
- `kit/git/` (8): commitIdentity, forks, git, gitSaid, refStamps, sshHosts, standsOn, worktreeLinks
- `kit/machine/` (10): atOnce, machine, ports, processReader, processTree, resourcePressure, runCommand, spawner, stopping, workerAtOnce
- `kit/time/` (2): localTime, slots
- `policy/` (3): conventions, plansAndReviews, policies
- `policy/permissions/` (5): callAccess, judge, permissions, questions, tally
- `policy/rules/` (11): gitPermissionRules, irreversible, pushGuard, readerRules, repositoryGuard, ruleContext, rulePaths, rules, sandboxReach, shellCommands, toolPlaces
- `read/finder/` (3): finderIndex, searchDocuments, searchFiles
- `read/host/` (2): hostReads, nudges
- `read/queries/` (18): board, boardProjections, calls, cardWatcher, cards, code, feed, feedHistory, graph, home, items, kit, queries, readHomeCards, standing, tasks, thread, worktrees
- `read/usage/` (4): machineLoad, spending, storageSizes, usageData
- `sessions/` (8): reading, sessionConnections, sessions, siblings, standIn, state, teamLead, threadGoals
- `sessions/briefs/` (4): briefs, compact, coordinatorNews, handover
- `sessions/input/` (4): admission, inputBatches, sentFiles, sentImages
- `sessions/stalls/` (2): stallWatch, stalls
- `sessions/turns/` (4): snapshots, times, turns, undo
- `store/artifacts/` (6): artifacts, canvasLook, diagnostics, evidence, handed, screenshots
- `store/instance/` (6): clientContext, config, failures, instance, live, reconcile
- `store/plans/` (6): parameters, placedOn, shipBranchMove, workerExecution, workerLookup, workerWait
- `store/records/` (9): attentionRequests, envelope, followUps, linkSnapshots, nodeAttempts, outward, records, runStates, taskStates
- `store/threads/` (12): canvasComments, cards, chatView, drafts, issueChangeWords, itemContent, lastDone, lastMessage, notes, searchRows, taskTitle, threads
- `store/tools/` (6): broughtTools, mcpActs, toolCalls, toolDefinition, toolMoves, toolRefusal
- `store/words/` (3): device, pushFailure, words
- `workflow/busy/` (3): busy, quickLane, upNextMoves
- `workflow/changes/` (13): changeHost, changeLeadTools, changePublishing, changeRecords, changes, checksAppear, followUpWords, listening, localMerge, publish, pullRequestReview, rulesChange, shipping
- `workflow/conflicts/` (4): baseOnly, branchUpdates, changeConflicts, conflicts
- `workflow/plans/` (4): draftDeadlines, plans, stepPick, teamWords
- `workflow/pullRequests/` (9): coordinatorPullRequests, coordinatorReleases, errandSettle, errandTask, errandWatch, follow, followBudget, pullRequestScreenshots, screenshotsComment
- `workflow/reviews/` (6): afterMergeReview, fastLane, mergeReviews, offer, reviews, smallChange
- `workflow/runs/` (12): capacity, evidenceGallery, externalWaits, lostLead, planChanges, recovery, runCheckouts, runRecords, runShipping, runTools, runs, shipRoute
- `workflow/tasks/` (10): automations, elsewhere, folderCleanup, issueChanges, leftBehind, replied, settled, situations, stopSaid, tasks
- `workspace/elsewhere/` (6): conversations, look, open, places, setups, stores
- `workspace/launches/` (9): keptRuns, launches, leftRunning, lockOutside, recordedSetup, runProcess, setups, terminals, toolNeeds
- `workspace/projects/` (11): folderSetup, folders, newBranch, newRepository, projects, repositoriesFound, repositoryInstructions, roles, startsFrom, towards, vocabulary
- `workspace/tasks/` (6): automated, kinds, needsYou, scratch, search, waits
- `workspace/workers/` (5): homeWorkers, taskPlaces, workerOpening, workerPreviewHttp, workerRun
- `workspace/worktrees/` (13): baseAgain, bringBack, checkouts, code, coordinatorFolder, diffs, firstWrite, local, otherTasks, removal, repair, reviewCopy, taskFindings

By layer: api 51 (48 in `api/`, and the root's 3), read 27, coordinator 18, workflow 61, sessions 22, agents 35, policy 19, connections 29, workspace 50, store 48, kit 38.

Files added since the plan was first written go in the layer `layers.js` gave them, beside what they are like: `relayedDoor.ts`, phones in through the relay, in `api/clients/` with the network ingress; `feedHistory.ts`, the feed's history filled in, in `read/queries/` with the feed; `linkSnapshots.ts`, the one writer of what an external link last saw, in `store/records/` with the other states' writers. Their tests go with them, `conflictsOnWorker.test.ts` to `workflow/conflicts/` and `heldForPerson.test.ts`, what the person said held on the input, to `sessions/input/`. `taskOf.ts` is gone.

## Renames

Every file keeps its name but for its first letter, which the 80 PascalCase ones lose, and these, where the folder now says a prefix and the rest still names the file alone, and nothing else in the package has that name:

| Was | Is |
| --- | --- |
| `ClientIdentities.ts` | `api/clients/identities.ts` |
| `runCapacity.ts` | `workflow/runs/capacity.ts` |
| `runPlanChanges.ts` | `workflow/runs/planChanges.ts` |
| `runRecovery.ts` | `workflow/runs/recovery.ts` |
| `changeListening.ts` | `workflow/changes/listening.ts` |
| `changeShipping.ts` | `workflow/changes/shipping.ts` |
| `reviewOffer.ts` | `workflow/reviews/offer.ts` |
| `sessionState.ts` | `sessions/state.ts` |
| `sessionTurns.ts` | `sessions/turns/turns.ts` |
| `turnTimes.ts` | `sessions/turns/times.ts` |
| `turnUndo.ts` | `sessions/turns/undo.ts` |
| `turnSnapshots.ts` | `sessions/turns/snapshots.ts` |
| `sessionBriefs.ts` | `sessions/briefs/briefs.ts` |
| `PermissionJudge.ts` | `policy/permissions/judge.ts` |
| `issueFields.ts` | `connections/issues/fields.ts` |
| `issuePace.ts` | `connections/issues/pace.ts` |
| `worktreeRemoval.ts` | `workspace/worktrees/removal.ts` |
| `WorktreeRepair.ts` | `workspace/worktrees/repair.ts` |
| `planParameters.ts` | `store/plans/parameters.ts` |

A prefix stays where dropping it would leave a name another file has, or one that says nothing alone: `changeConflicts` (beside `conflicts`), `changeHost` (`host.ts`), `changeRecords` and `runRecords` (`records.ts`), `runCheckouts` (`checkouts.ts`), `runShipping` (`shipping.ts`), `runTools` (`tools.ts`), `changePublishing` (beside `publish.ts`), `changeLeadTools` (a lead has run tools too), `sessionConnections` (`connections.ts`), `stallWatch`, `apiCommands` and `apiSocket` (tests' `commands.test.ts` and `support/socket.ts`), `errand*` (`notes`, `tools`, `waits`, `words` are taken; the folder keeps them alike), `tool*` in `store/tools/` (`calls.ts` is a screen's), `model*`, `canvas*`, `worker*`, `pullRequestScreenshots` (`screenshots.ts`).

No test is renamed. Several new names are shared, all from the case change: an API area's handler and the service it calls (`api/tasks.ts`, `workflow/tasks/tasks.ts`, `read/queries/tasks.ts`), as `api/tasks.ts` and `Tasks.ts` were.

## Entries

`package.json`'s exports point into the layers; only `.` and `./host` stay at the root:

| Export | Now | Then |
| --- | --- | --- |
| `.` | `src/index.ts` | `src/index.ts` |
| `./host` | `src/Host.ts` | `src/host.ts` |
| `./locations` | `src/locations.ts` | `src/kit/files/locations.ts` |
| `./logFile` | `src/logFile.ts` | `src/kit/files/logFile.ts` |
| `./artifacts` | `src/artifactFiles.ts` | `src/kit/files/artifactFiles.ts` |
| `./device` | `src/device.ts` | `src/store/words/device.ts` |
| `./attachments` | `src/attachments.ts` | `src/kit/files/attachments.ts` |
| `./screenshots` | `src/screenshots.ts` | `src/store/artifacts/screenshots.ts` |
| `./pageBridge` | `src/pageBridge.ts` | `src/kit/bridges/pageBridge.ts` |
| `./computerBridge` | `src/computerBridge.ts` | `src/kit/bridges/computerBridge.ts` |
| `./pullRequestReview` | `src/pullRequestReview.ts` | `src/workflow/changes/pullRequestReview.ts` |
| `./privateFiles` | `src/privateFiles.ts` | `src/kit/files/privateFiles.ts` |
| `./workerHome` | `src/workerHome/index.ts` | `src/api/workerHome/index.ts` |
| `./installs` | `src/Installs.ts` | `src/agents/installs/installs.ts` |
| `./windowActions` | `src/windowActions.ts` | `src/api/clients/windowActions.ts` |
| `./repositories` | `src/repositoriesFound.ts` | `src/workspace/projects/repositoriesFound.ts` |

## What the move changes besides the files

Beyond each import, the script or the change that runs it has these to re-path. On a disk that ignores case, as a Mac's and Windows' do, the two moves that change only a letter's case (`Host.ts` → `host.ts`, `Runtime.ts` → `runtime.ts`) go through a name between; `src/index.ts`, the API's handlers and their kit in `src/api/`, `tests/real/` and `tests/relay/` stay where they are.

- `packages/runtime/layers.js`: a folder for each layer, `{ path: 'api/**', cap: 30, why }` giving `api/` its cap and reason for the structure check, and no `exempt`.
- `packages/runtime/package.json`: the exports above.
- `packages/runtime/package.json`: `check` and `probe:tools` run `scripts/checkSourceSize.ts` and `scripts/probeTools.ts`, which the file-names rule takes as it takes `src/`.
- `packages/runtime/vite.config.ts`: `include` becomes `tests/**/*.test.ts` with `tests/real/**` and `tests/relay/**` left out, and `globalSetup` `./tests/support/keeperFirst.ts`. `vite.agents.config.ts`: `include` `tests/real/agents/*.test.ts`. `vite.real.config.ts` stays.
- `packages/runtime/tests/structure.test.ts`: its lint cases name modules by their old paths (`records.ts`, `Sessions.ts`, `elsewhere/look.ts`, `api/projects.ts`, and the paths, layers and targets its errors expect).
- What tests name by a path that isn't an import: `vi.mock('../src/spawner', …)` and `typeof import('../src/…')` (`severalChanges`, `coordinatorCopiesTakeover`, `processReader`), and paths built from where a test is: `fixtures/` (`rules`, `mcpProbe`), `../src` (`preparedStatements`, `structure`), `../../transport-node/…` (`networkApi`, `permissionApprovals`), `../layers.js` and `../../../lint/` (`structure`), `../../../apps/desktop/…` (`settingsTools`).
- The root `vite.config.ts`: `althar/calls-in-areas` names `packages/runtime/src/Api.ts`, now `src/api/api.ts`; the test-time rule's exception for `packages/runtime/tests/agents/**`, now the mirror of `src/agents/`, goes, as `**/tests/real/**` takes the real agents' suite.
- `.github/scripts/measures.py`: `WORDS_FILE` (`store/words/words.ts`), `CODES_FILE` (`kit/errors/errorCodes.ts`), `REGISTRY` (`kit/background/background.ts`), `LIVE` (`store/instance/live.ts`), `QUERIES` (`read/queries/`); and `test_measures.py`'s cases.
- `AGENTS.md`, `packages/runtime/ARCHITECTURE.md` (the module table, and "Where a file goes" from the tree above), and the docs that cite a runtime path.

## Checks

Run from this plan before the move, not committed, with lint's own `placesOf` and `targetOf`:

- **Every file once.** 942 files, 398 of `src/` and 544 of `tests/` (fixtures and support among them), each mapped once; no two to one path, in any case; no file beside a folder of its name; nothing at `src/`'s root but its three entries.
- **The cap.** No folder of `src/` holds more than its cap: `api/` 25 of its 30, and of the rest, held to 20, the largest are `read/queries/` (18), `connections/codeHosts/` (15), `workflow/changes/` and `workspace/worktrees/` (13).
- **The import graph.** Each of `src/`'s 2,561 relative imports (2,200 that load a module, 361 `import type`, which lint leaves), read as `lint/layers.js` reads it, rewritten to its new path and checked against the new table, has the verdict it has against the old one: all 2,200 allowed, none unresolved. Every file is in its layer, and in the peers' layer in its area, as today. The check catches a file out of place: with `git.ts` moved to `api/` and `Busy.ts` to `kit/`, it refuses 83 imports.

No file changes layer.

## Calls for a second look

1. **The root holds three entries, not every export.** "src/ holds only its entry points (… whatever package.json's exports point at …)" could keep all 16 export targets at the root, but 13 of them are kit, store, workflow, agents and workspace modules whose path would then not say their layer. They go to their layers' folders and the exports point there.
2. **The API's handlers stay `api/<area>.ts`**, one file per area as the contract has them, and as AGENTS.md says, in a folder the table lets hold 30. `api.ts`, which puts them together, is there beside them and their `kit.ts`, as the contract's `Api.ts` is beside its areas: 25 files. The api layer's other files go to `api/clients/`, the socket, the network ingress and command receipts with who is calling, and `homeFolders.ts` and `windowActions.ts` with them, as what a client is told and has.
3. **A layer's core at its folder's root.** `coordinator/`, `sessions/`, `policy/` and `connections/` keep the modules that are the layer itself at their root (`coordinator.ts`, `sessions.ts`, `policies.ts`, `connections.ts`), beside their areas' folders, and `api/` its handlers; `read/`, `workflow/`, `agents/`, `workspace/`, `store/` and `kit/` hold only folders.
4. **`coordinator` names the coordinator · tools layer.** Pieces of the coordinator below it keep their layers: `sessions/briefs/coordinatorNews.ts`, `workspace/worktrees/coordinatorFolder.ts`, `agents/models/coordinatorChoice.ts`, `workflow/pullRequests/coordinator*.ts`. `tools` would have named it as well, beside `agents/tools/` and `store/tools/`.
5. **`workflow/conflicts/` apart from `workflow/changes/`.** Changes fit in one folder (17); conflict rounds, base-only commits and branch updates are an area of their own, and their 12 tests leave a changes folder of 32.
6. **Areas repeat across layers**, as the layers cut them: `workflow/tasks/` and `workspace/tasks/`, `workflow/plans/` and `store/plans/`, `agents/tools/`, `coordinator/tools/` and `store/tools/`, `workflow/tasks/elsewhere.ts` and `workspace/elsewhere/`. `Elsewhere.ts` (workflow) and `elsewhere/` (workspace) were apart already.
7. **Files that could sit lower stay where `layers.js` puts them**: `publish.ts` (workflow, imports only kit), `settled.ts` (workflow, imports nothing), `workerRequirements.ts` (agents, about a plan), `callAccess.ts` (policy, imported by nothing in `src/`), `reading.ts` (sessions). Moving one down would be a change of its own.
8. **Small folders**: `kit/time/`, `kit/bridges/`, `sessions/stalls/`, `read/host/` hold two files each, `workflow/busy/` and `store/words/` three. Each is an area the layer comments name; merging them would make a folder of unlike things.
9. **The real agents' suite moves** from `tests/agents/`, now the mirror of `src/agents/`, to `tests/real/agents/`, beside the responsiveness suite: both run by hand, never in CI.
10. **Tests go by what they test**, read from each file's own words, not by what it imports: most import `Runtime`, `Projects` and `Queries`. Of the 506 tests and benches, 292 follow their name to a module (`changesBots` → `changes.ts`'s folder), and 214 were placed by reading them. The ones that cover several areas' edges go by the first area their name says: `briefsCapacityGitEdges` (`sessions/briefs/`, though most of it is git), `smallModulesEdges` (`kit/machine/`), `errandsUsageThreadsEdges` (`connections/errands/`), `issuesReviewsConflictsEdges` (`connections/issues/`), `setupsReviewsSettingsEdges` (`workspace/launches/`), `presetsAndApiEdges` (`agents/models/`), `plansAndQueriesEdges` (`workflow/plans/`), `automationsPlanLeadEdges` (`workflow/tasks/`), `apiProjectsFollowEdges` (`api/`). Each could be split by area as it moves. `home.test.ts` reads the home through Queries, so it is `read/queries/`'s, not the handler `api/home.ts`'s.
11. **Test folders past 20.** The cap is checked for `src/`; mirroring it, `tests/workflow/changes/` holds 32 tests, `tests/coordinator/` 22 and `tests/workflow/runs/` 21. Where a module has many tests, they could go in a folder named for it (`tests/workflow/changes/changes/`), which mirrors less.
12. **Test support keeps its names** in `tests/support/`, so the shared harness is `tests/support/support.ts`; `changesSupport.ts`, `conflictsSupport.ts`, `elsewhereFixtures.ts` and `workerTestFiles.ts` serve one area's tests each, and go there all the same.
