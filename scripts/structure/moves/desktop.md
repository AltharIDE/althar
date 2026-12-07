# @althar/desktop after the move

The app keeps a folder per process under `src/` (`main`, `preload`, `renderer`, `runtime`, `speech`, `overlay`, `computer`, `connection`, `logs`); each process's entry stays where its Vite config names it. What changes:

- **The five files at the root of `src/`**, which several processes share, go into folders: `channels/`, `startup/`, `homes/`.
- **`main/`** (59 files beside five folders) keeps `main.ts` and `boot.ts` and puts every other module in a folder for its part, as ARCHITECTURE.md's table of main's modules already groups them.
- **The window's `shared/`** (106 files) splits into fifteen folders, beside the three it has.
- **`features/task`** (34) and **`features/settings`** (41) split inside themselves; no file changes feature, so the window's count of imports across features (`desktop-cross-feature-imports`) stays as it is.
- **Five `.tsx` files** whose main export is a hook or a function become camelCase; four scripts and five end-to-end specs lose their kebab-case.
- **Tests mirror the folders** (`tests/channels.test.ts` → `tests/channels/channels.test.ts`). End-to-end specs test journeys through the whole app, not a folder, and stay flat in `e2e/`.

1,135 files; 557 move (250 under `src/`, 293 tests, 9 scripts and specs, and a fixture's 5 files).

## Folders

At the root of `src/`, what the processes share:

| Folder | What it holds |
| --- | --- |
| `src/channels/` | Every channel between the window and the main process, one entry each (`channels.ts`) |
| `src/startup/` | The local startup steps main, the preload and the window share (`startup.ts`), and V8's compiled code kept between launches (`compileCache.ts`) |
| `src/homes/` | Homes on other computers and workers added over SSH, as main, the preload, the window and the connection process share them: connection settings (`homes.ts`) and adding a worker (`workers.ts`) |

The main process, `src/main/`, with `main.ts` (putting the parts together) and `boot.ts` (where Electron starts) at its root:

| Folder | What it holds |
| --- | --- |
| `main/ipc/` | Main's end of the channels to the window (`ipc.ts`), and what a window on another computer's home may reach (`policy.ts`, today `homes/policy.ts`) |
| `main/windows/` | Althar's own windows: opened on their home, locked down (`windows.ts`), dressed by platform and desktop (`windowOptions.ts`, `desktop.ts`, `desktopChrome.ts`), light or dark (`appearance.ts`, `colorScheme.ts`), brought forward (`bringForward.ts`), links handed to the browser (`externalLink.ts`), the menu (`menu.ts`) |
| `main/edge/` | The edge of the screen: where Althar shows (`edge.ts`) and drawing it (`edgeWindows.ts`) |
| `main/preferences/` | The app's own preferences: typed (`appPreferences.ts`), kept in `desktop.json` (`preferences.ts`), held for this launch (`heldPreferences.ts`), a note said once (`claimOnce.ts`), crash reports' consent (`crashConsent.ts`), opening at login (`loginItem.ts`) |
| `main/attention/` | What the runtime says needs the person: notifications and the Dock's count (`attention.ts`, `notify.ts`), and keeping the Mac awake (`awake.ts`) |
| `main/runtimeProcess/` | The runtime's utility process: started and restarted (`runtimeProcess.ts`, `restarts.ts`), its attention over the API (`runtimeAttention.ts`), a store it can't serve (`storeFailure.ts`), whether the computer is online (`online.ts`) |
| `main/diagnostics/` | This launch as its logs tell it (`logs.ts`, `launch.ts`), the thread running late (`lag.ts`), crash reports (`crashes.ts`, `crashReports.ts`), usage data (`usage.ts`, `usageData.ts`) |
| `main/places/` | Where Althar keeps things and what the window is handed: the profile, logs and task folders (`places.ts`, `locations.ts`, `storage.ts`, `taskFolders.ts`), where the window keeps what it remembers (`windowFolder.ts`), folder and file grants (`folders.ts`, `attachments.ts`), pictures by digest (`pictures.ts`, `pictureAddress.ts`) |
| `main/system/` | What only main can reach of the system: the window's asks of it (`system.ts`), the app's icon and the icons to choose from (`appIcon.ts`, `appIcons.ts`), the clipboard (`clipboard.ts`), alert sounds (`sounds.ts`), dictation's microphone and speech process (`dictation.ts`), the keychain secrets are sealed with (`keyring.ts`, `sealing.ts`) |
| `main/quit/` | Quitting with work under way (`quit.ts`, `quitWork.ts`) |
| `main/updates/` | Updates (`updates.ts`) and the updater wired to Electron (`updater.ts`) |
| `main/browser/` | As today, the pages beside the conversations, now with agents' screenshots (`screenshots.ts`, `screenshotWindow.ts`), which its `main.ts` serves (18 files) |
| `main/homes/` | As today, homes on other computers and workers over SSH, now with a worker's run seen from the window (`workerHome.ts`, `workerSnapshot.ts`) (16 files) |
| `main/canvases/`, `main/computer/`, `main/report/` | Unchanged |

The window's shared parts, `src/renderer/shared/`:

| Folder | What it holds |
| --- | --- |
| `shared/words/` | How common things are said and drawn: times (`time.ts`, `Now.tsx`), this computer (`device.ts`), a folder (`folders.ts`), a code host's or tracker's name and mark (`products.ts`), a project's ink (`inks.ts`), the home (`homeName.ts`) |
| `shared/models/` | Who works: the models every agent offers (`models.ts`), their names (`modelNames.ts`), the picker (`ModelChoice.tsx`), agents as drawn (`agents.ts`), what they used (`usage.ts`), how full a conversation's context is (`contextMeter.tsx`) |
| `shared/items/` | A thread's items as the window holds them (`items.ts`): what streams to it (`heard.ts`, `useStreamed.ts`, `useOutputs.ts`), what a turn hands back (`handed.ts`), images and files sent (`images.ts`, `files.ts`) |
| `shared/composer/` | What a composer holds: drafts kept by their thread (`drafts.ts`, `DraftComposer.tsx`), comments and crops (`comments.ts`, `draftCrops.ts`), attachments (`useAttachments.ts`), slash commands (`composerCommands.ts`), a send waiting on its session (`useUnstartedSend.ts`), and words put in for the person (`helpMeFix.ts`, `openCoordinator.ts`, `planIt.ts`) |
| `shared/calls/` | What waits on the person, by kind (`calls.ts`): a permission as the kit asks it (`permissions.ts`, `callCommand.ts`), an agent's question (`questions.ts`), MCP servers' marks (`mcpServers.ts`) |
| `shared/thread/` | A thread's items as the kit's blocks (`thread.ts`, `ThreadBlocks.tsx`, `LiveBlocks.tsx`), in rounds (`rounds.ts`), with its turns' time (`turnTime.ts`), earlier turns (`EarlierTurns.tsx`), motion (`MessageMotion.tsx`), the virtual list (`virtual.ts`), what a screen offers the parts in it (`ThreadHost.tsx`), and what sits under a turn: what it handed back (`HandedBack.tsx`, `CommandOutput.tsx`, `evidence.ts`), allow rules' receipt (`RuleReceipt.tsx`), a failed turn's way out (`WayOut.tsx`), a setting changed (`SettingChangeOf.tsx`), links in its words (`noteLinks.tsx`, `pasted.ts`), the coordinator's signature (`signed.tsx`) (18 files) |
| `shared/merges/` | What is on its way into a branch (`merging.ts`, `pinnedMerges.tsx`), and merging without a pull request on this Mac (`mergeHere.ts`) |
| `shared/cards/` | What a thread shows as a card: issue changes (`ChangesCard.tsx`), a drafted issue (`DraftCard.tsx`), a push asked for (`PushRequestOf.tsx`), a repository put on a host (`PutOnHost.tsx`), a run of the project (`RunOf.tsx`), the places a waiting task holds (`Holders.tsx`) |
| `shared/tasks/` | A task as every place says it: where it stands (`taskStatus.ts`, `standing.ts`, `blockers.ts`), its title (`taskTitle.ts`), steps (`steps.ts`), checks (`checks.ts`), ship's route (`shipRoute.ts`, `shipping.ts`), what it came to (`outcome.ts`), generated files (`generated.ts`), Local (`local.ts`, `LocalPlace.tsx`), a stand-in lead (`StandInPlace.tsx`), what runs behind it (`running.ts`), and the tasks the coordinator is drafting (`useDrafts.ts`) |
| `shared/computers/` | This computer and the home's workers: the agents it runs at once (`usePlaces.ts`), workers (`useWorkers.ts`, `useProjectWorkers.ts`), their reach (`workerReach.ts`) and updates (`workerUpdates.ts`) |
| `shared/repositories/` | Repositories: where a remote is hosted (`remotes.ts`), the ones main found (`found.ts`), those on the connected hosts (`hostRepositories.ts`), this computer's projects on a host (`projectsHere.ts`), the branch new tasks work toward (`useWorkToward.ts`) |
| `shared/window/` | The window itself: its accent and scheme (`SystemAccent.tsx`, `accent.ts`, `scheme.ts`), its bar's buttons (`useWindowChrome.ts`), slow frames and uncaught errors for main's log (`frames.ts`, `windowErrors.ts`), what a place shows while it reads or when it failed (`Pending.tsx`, `ReadFailed.tsx`), the load popover (`loadPeek.ts`), kept widths (`useKeptWidth.ts`), online (`useOnline.ts`), the app's preferences, icon and sounds (`usePreferences.ts`, `appIcons.ts`, `useSounds.ts`), the edge (`edge.ts`), updates (`useUpdate.ts`), Althar's version and pages (`appVersion.ts`, `links.ts`) (18 files) |
| `shared/code/` | As today, the code a thread's agent names, now with opening a folder in an editor at a file and line (`OpenIn.tsx`) |
| `shared/conversation/`, `shared/dictation/` | Unchanged |

`words`, `window`, `items`, `merges` and `calls` read nothing else of `shared/`. Over them: `models` (words); `code`, `composer`, `computers` and `repositories`; then `thread` (calls, code, items, merges, models, words); `tasks` over `thread` (what a task came to reads its evidence); `cards` over `tasks`; `conversation` and `dictation` over `composer`.

Inside `features/task/` (its root keeps `route.tsx`, `TaskScreen.tsx`, `TaskView.tsx`, `useTask.ts`, its bar's `parts.tsx`, `chosenFaces.ts`, `origin.ts`, and `Outputs.tsx` with `Failure.tsx`, which share `Task.module.css` with the view):

| Folder | What it holds |
| --- | --- |
| `task/thread/` | What its conversation shows: helpers' work, reports, a review's draft and its outcomes, the tasks its lead started, Auto's model moves, a small change's card, what its lead left running, computer use, what goes on behind it, undoing a turn, and taking the person to a place in it |
| `task/calls/` | The calls waiting on the person: a permission, a stuck step, a usage limit, moving where its model isn't offered |
| `task/outputs/` | Outputs' parts: before it has made anything, Ship, screenshots on its pull request, actions in flight, its change and comments on its lines |
| `task/graph/` | Its Graph face (`GraphFace.tsx`, `graph.ts`) |

Inside `features/settings/` (its root keeps `route.tsx`, `SettingsPage.tsx` and the quick settings, `QuickSettings.tsx` and `QuickCards.tsx`):

| Folder | What it holds |
| --- | --- |
| `settings/setting/` | What every section stands on: the hook a setting is a few lines on (`useSetting.ts`), its words (`text.ts`), whose settings in a window on another home (`home.ts`), the sections by id (`sections.ts`), where an error takes the person (`open.ts`), who changed a section last (`ChangedBy.tsx`), the styles (`Settings.module.css`) |
| `settings/tasks/` | How every task goes: the Tasks section and its settings (plans and reviews, sending mid-turn, Ship's route, co-author, review seal, running outside work, automations paused, new projects' defaults), and presets |
| `settings/computer/` | Computers and this computer: workers and adding one, agents at once, task folders, storage, dictation |
| `settings/appearance/` | The edge of the screen and its pictures, and the app's icon |
| `settings/agents/` | The agents' catalog, their models, MCP servers and skills, and what is on this computer |

## Renames

| Before | After | Why |
| --- | --- | --- |
| `renderer/features/homes/Experimental.tsx` | `experimental.tsx` | its main export is `useExperimental` |
| `renderer/features/project/ClearChat.tsx` | `clearChat.tsx` | its main export is `useClearChat` |
| `renderer/shared/ContextMeter.tsx` | `shared/models/contextMeter.tsx` | its main export is `contextMeter`, a function |
| `renderer/shared/PinnedMerges.tsx` | `shared/merges/pinnedMerges.tsx` | its exports are hooks (`useEdge`, `usePinnedMerges`) |
| `renderer/shared/code/CodeHost.tsx` | `shared/code/codeHost.tsx` | its exports are a context and hooks |
| `renderer/data/services.tsx` | `renderer/data/Services.tsx` | its main export is `ServicesProvider`, a component, beside the `Host`'s types and hooks |
| `renderer/features/finder/parts.tsx` | `renderer/features/finder/Parts.tsx` | a family of the finder's parts; its main export is its first, `Box` |
| `e2e/fixtures/computer-app/` | `e2e/fixtures/computerApp/` | a folder is camelCase |
| `scripts/mac-smoke.ts`, `measure-long-thread.ts`, `measure-startup.ts`, `measure-startup.config.ts` | `macSmoke.ts`, `measureLongThread.ts`, `measureStartup.ts`, `measureStartup.config.ts` | kebab-case `.ts` |
| `e2e/real-artifact.spec.ts`, `real-dictation`, `real-timings`, `real-tools`, `terminal-bar` | `realArtifact.spec.ts`, `realDictation`, `realTimings`, `realTools`, `terminalBar` | kebab-case `.ts` |

Mixed files that export a component beside hooks under another name (`homes/SetUp.tsx`, `project/Asides.tsx`, `task/Started.tsx`, `team/Team.tsx`, `shared/Pending.tsx`, `shared/ThreadHost.tsx`, `dictation/Carried.tsx`, `Loose.tsx`) keep their PascalCase.

## Judgment calls

- **`main/ipc.ts` goes into a folder with `homes/policy.ts`.** At main's root it would import every part's channels and be imported by every part, while `main.ts` beside it imports every part: the root and each folder would import each other. `policy.ts` comes with it because `ipc.ts` reads it and the homes read `ipc.ts`.
- **`windowFolder.ts` is in `places/`, not `windows/`**: it says where the window's data is kept, and the runtime's process reads it; in `windows/` it would tie the runtime's process to the windows.
- **`Outputs.tsx` and `Failure.tsx` stay at the task's root** with `TaskView.tsx`: the three share `Task.module.css`, and in `outputs/` they would make the root and `outputs/` import each other.
- **Settings' shared pieces go down into `setting/`** rather than staying at the root under the page, for the same reason: the page imports the sections, and the sections import the words and the hook.
- **`shared/` is cut by what each piece is about, in layers**: nothing in `words/`, `window/`, `models/` or `items/` reads the folders over them.
- **Folder cycles today's files already have stay.** Main's folders and the runtime's import each other today (`main` ⇄ `browser`, `canvases`, `homes`, `report`, `runtime`); after the move the same imports join `browser`, `canvases`, `places`, `preferences`, `report` and `runtimeProcess` (`appPreferences.ts` reads the browser's cookie choices, the browser's `main.ts` the runtime's process). The runtime's folder and `windows/`, `homes/`, `computer/` drop out of it. The window's features import each other today (214 imports, a measure that may only fall); settings' new folders sit inside that cycle by the same imports. No folder the plan splits has a cycle among its own parts.
- **Files added since the plan was written** have their places: `main/appIcons.ts` (the icons the person can choose, which the window reads too) with `appIcon.ts` in `system/`, and its test `appIconDock.test.ts` in `tests/main/system/`.
- **Tests across processes or the window's features** sit at the root of what they span: `seal.test.ts` at `tests/`; `homeWindow`, `routes`, `routesHeld`, `homeReturn` and `smallCopy` at `tests/renderer/`; `sanityCounting` and `sanityStatus` at `tests/renderer/features/`; `shared.test.ts` and `waitingParts` at `tests/renderer/shared/`. The packaging's tests mirror what they read beside `src/`: `tests/flatpak/` (the manifest, known hosts, the bridge to the device's own agent) and `tests/scripts/` (packaging, startup's measure). The helpers (`fixtures.ts`, `mockKeys.ts`, `render.tsx`, `repository.ts`, `setup.ts`, `welcome.ts`, `fixtures/`) stay at the root of `tests/`.

## Checks

Every file placed once, no two at one place, no folder over 20 (the largest are `main/browser/`, `shared/thread/` and `shared/window/`, 18 each, and `runtime/`, 19, unchanged), names as the rule says, companions named as their subject, tests in folders `src/` has (or `flatpak/`, `scripts/` beside it), no cycle between the parts of a split folder, and no folder cycle without today's imports under it.

## Paths named elsewhere

- The root's `vite.config.ts` lints `apps/desktop/e2e/{real,real-tools,real-artifact,workerLab}.spec.ts` apart: `realTools`, `realArtifact`. `apps/desktop/src/runtime/runtime.ts` names `e2e/real-tools.spec.ts`.
- `package.json` runs `scripts/measure-long-thread.ts` and `scripts/measure-startup.config.ts`; `.github/workflows/release.yml` runs `scripts/mac-smoke.ts` and names `src/main/usageData.ts`, as do `vite.node.config.ts`, `.env.example`, `apps/site/src/privacy/Privacy.tsx` and `packages/runtime/src/UsageData.ts`; `.github/workflows/desktop.yml` names `src/homes.ts`.
- Comments that cite moved modules by path, kept in step: `main/desktop.ts`, `main/edge.ts`, `main/ipc.ts`, `main/crashReports.ts`, `main/screenshots.ts`, `renderer/shared/frames.ts`, `windowErrors.ts`, `links.ts` (`apps/site/src/content/facts.ts`), in `src/`, `e2e/support.ts`, `packages/runtime/src/Failures.ts`.
- Files that find something by their own place: `tests/channels.test.ts` (`../src`), `tests/edge.test.ts` (`../resources/tray`), `tests/flatpak.test.ts`, `flatpakSsh`, `codexHost`, `knownHosts` (`../flatpak/…`), `tests/homeUpdate.test.ts` and `hostReleaseKey` (`fixtures/…`), `tests/measureStartup.test.ts` (`../scripts/measure-startup.config.ts`, `../../../packages/…`), `tests/package.test.ts` (`../src/runtime/runtime.ts`, `../vite.node.config.ts`, `../package.json`), `tests/scheme.test.ts` (`../../../packages/ui/src/styles`), `tests/windowActions.test.ts` (`../src/renderer/features/task/useTask.ts`).
- `packages/testing/durations.json` keys the tests by their paths; `packages/testing/tests/quarantine.test.ts` names `tests/tabs.test.tsx`.
- AGENTS.md names `features/settings/useSetting.ts` (now `features/settings/setting/useSetting.ts`); ARCHITECTURE.md's tables of processes, main's modules and the window's folders become the tables above; README, `resources/icons/README.md`, `docs/decisions/desktop-app.md`, `foundations.md`, `packaging.md` and `docs/glossary.md` name moved paths.
