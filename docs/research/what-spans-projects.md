# What spans projects

Measure 0.4 of [the shape plan](../plans/shape.md#phase-0-measure-s-each): every
table with no project, every read and write of those that genuinely span
projects, every kind of change the log records with no project, and an owner
for each. Phase 3.1 decides from it, and step 1.1 places from it the changes
that have no project to sequence under.

It was read from althar at `264629de`, from the schema
([schema.sql](../../packages/persistence-sqlite/schema.sql), migrations to
`0120`) and the code. Nothing was run but a scratch database built from
`schema.sql`.

This note says workspace, as the shape plan does, for what the code and the
other documents still call a home (`runtime_homes`, `HomeId`).

## In short

- **Counts.** The store has 107 tables. 67 have a `project_id`; of the 40
  that don't, one is `projects` itself. The other 39:
  - 15 belong to a project through a parent, or by what they hold;
  - 4 are the runtime's own bookkeeping;
  - **20 span projects or belong to none**, one of them unused.

  Two full-text indexes over project rows sit outside the 107. 6 tables
  with a `project_id` get rows with none. About 200 statements in 54
  modules touch these tables.
- **Corrections to the plan.**
  - Its "47 of 114" counts the `CREATE TABLE` statements in `schema.sql`,
    with the full-text indexes' 8 shadow tables and less
    `schema_migrations`. Without the shadow tables it is 39 of 106.
  - The finder's index doesn't span projects: each of its rows has one.
  - It missed the actors, paired devices, the runtime's launches and
    command receipts, presets, the person's instructions for every project,
    and the one workflow every run points to.
  - Usage isn't the organization's: the stored readings are of a person's
    own agent subscription. An organization's spend would come from its
    projects' sessions.
- **What 1.1 takes from it.**
  - 1.1 adds **one log with no project, the workspace's own**, beside the
    projects' logs: the sync plan's "the home's own" scope. On it go a
    project's creation, renames, ink and removal; `connection`,
    `agent_account`, `skill`, `account_status`, and the settings that
    aren't a project's; and, for now, agents' usage readings.
  - The 1.1 migration puts the `change_log` and `record_events` rows with no
    project on that log.
  - **Most writes to these tables reach no log at all**: settings, model
    preferences, presets and paired devices among them. Each needs a kind
    on the workspace's log, or the live lane
    ([Written but logged nowhere](#written-but-logged-nowhere)).
- **What 3.1 takes from it.** An owner for each table, from the plan's three
  (the person's, the organization's, the project's) and two more: **the
  runtime's own**, for what is this computer's and never synced, and
  **constants**, the same in every workspace. 44 foreign keys from project
  rows point into these tables, and a project that moves must find them
  where it goes.
- **What runs hot:** `api_commands` on every press from every client;
  `client_devices` twice on each command from a phone or another computer;
  and, on every turn, the person's instructions, the agent's account and
  its latest status, and whether the agent is off.

## How it was counted

- Tables, columns and foreign keys from a scratch SQLite database built from
  `schema.sql`, with the vocabulary tables its header lists made first and
  the full-text indexes' shadow tables left to SQLite.
- Reads and writes by searching `packages/runtime/src`,
  `packages/persistence-sqlite/src`, `apps/host/src`, `apps/cli/src` and
  `apps/desktop/src/main` for each table after `FROM`, `JOIN`, `INTO` and
  `UPDATE`, and for the record helpers that write by name (`change`,
  `bumpRevision`, `make`, `move`). Migrations and tests are left out.
- Kinds of change from every `aggregateType` the runtime passes to
  `Ledger.record`, `Ledger.notify` and `fact`
  ([records.ts](../../packages/runtime/src/store/records/records.ts)), with
  whether a `projectId` goes with it.
- Rates are rough, read from the code: what reaches each statement and how
  often that runs. None was measured.

## The tables

### What has no project column

**Through a parent (13, by foreign key)**

| Table | Its project, through |
|---|---|
| `board_card_views` | `task_id → tasks.project_id` |
| `canvas_comments` | `canvas_id → canvases.project_id` (also `thread_id → threads`) |
| `canvas_copies` | `canvas_id → canvases.project_id` |
| `canvas_resolutions` | `comment_id → canvas_comments → canvases.project_id` |
| `canvas_saves` | `canvas_id → canvases.project_id` (also `repository_id → repository_bindings`) |
| `canvas_seen` | `canvas_id → canvases.project_id`. Who has seen it is the one person's: under many people it is a person's within the project |
| `canvas_versions` | `canvas_id → canvases.project_id` |
| `change_log_of` | `cursor → change_log.project_id`, which may be null: it follows its change |
| `evidence_galleries` | `thread_id → threads.project_id` |
| `task_model_keeps` | `task_id → tasks.project_id` |
| `task_waits` | `task_id → tasks.project_id`, and `on_task_id → tasks` in the same project. The schema doesn't hold that; [waits.ts](../../packages/runtime/src/workspace/tasks/waits.ts) refuses a wait across projects |
| `thread_goals` | `thread_id → threads.project_id` |
| `turn_undo_recoveries` | `thread_id → threads.project_id` |

**By what they hold (2)**

| Table | How |
|---|---|
| `instructions` | Two layers ([instructions.ts](../../packages/runtime/src/policy/instructions.ts)): `scope = 'project'` keyed by the project's id in `scope_id`, with no foreign key; `scope = 'everywhere'` for every project, the person's |
| `credited_commits` | A commit Althar made again without agents' credit lines, original to credited ([credit.ts](../../packages/runtime/src/connections/codeHosts/credit.ts)). Each is a commit of one project's repository, but nothing says which |

**The runtime's own bookkeeping (4)**

| Table | What it is |
|---|---|
| `finder_dirty` | The finder's queue: rows changed since it last indexed, filled by triggers on `tasks`, `threads`, `thread_items`, `user_inputs`, `external_links`, `project_notes` and `projects` |
| `finder_progress` | How far the finder's first indexing has got, by source |
| `change_log_history` | Where filling in `change_log_of` for older changes has got (`Ledger.fillHistory`) |
| `schema_migrations` | Which migrations ran |

Outside the 107, the two full-text indexes, `finder_match` and
`task_search`, index `finder_rows` and `task_search_rows`, which both have a
`project_id`. They are the runtime's own too.

**Spanning projects, or of none (20)**

| Group | Tables |
|---|---|
| Who and where | `actors`, `devices`, `client_devices`, `runtime_homes`, `runtime_instances` |
| Commands from clients | `api_commands` |
| Agents' accounts and usage | `agent_accounts`, `principals`, `account_statuses`, `plan_usage_readings`, `plan_usage_weeks`, `agent_installations` (unused) |
| Model preferences | `model_preferences`, `model_blocks`, `agent_blocks`, `preset_tunings` |
| Code hosts and trackers | `connections` |
| Settings | `settings` |
| The workflow | `workflow_definitions`, `workflow_versions` |

### Where `project_id` may be null

| Table | Rows with no project today |
|---|---|
| `change_log`, `record_events` | Yes: `connection`, `agent_account`, `skill`, and some `setting` changes ([The change log](#the-change-log)) |
| `command_receipts` | Yes: opening a project and bringing back a removed one (`projects.ts`, before the project's row is there), the person's instructions for every project, and retries the runtime can't place yet (`permissions.ts`, `undo.ts`). These are a second layer: every API command keeps an `api_commands` receipt (`api/api.ts`), and about 20 domain commands also keep a `command_receipts` row inside it |
| `processes` | Yes: probes of an agent's catalog and models (`agentCatalog.ts`, `models.ts`) |
| `presets` | Yes, by design: the person's presets for every project |
| `setting_changes` | Yes, by design: an agent's change to Althar's own settings |
| `observations`, `work_items`, `mutation_receipts` | No: every writer today names a project. The column allows null from earlier |

`one_press_settles` has a `project_id` with no foreign key. Seven project
tables also keep which computer a row is on, in a `device_id` (`workspaces`, `repository_locations`,
`project_folders`, `device_project_settings`, `run_attempts`, `automations`,
`processes`): they are a project's, with a part that differs by computer.

### Project rows that point into spanning tables

A project moved to another workspace or runtime carries these, and each must
resolve there. Counted from the tables with a `project_id`, there are 44.
Counting `projects` itself (`created_by_actor_id`, `tracker_connection_id`)
and the canvas tables that reach their project through a parent
(`canvas_comments`, `canvas_resolutions`, `canvas_versions`, each to
`actors`), there are 49.

| Points to | From tables with a `project_id` | From | With `projects` and the canvas tables |
|---|---:|---|---:|
| `actors` | 22 | Every "by whom": `tasks.created_by_actor_id`, `user_inputs.author_actor_id`, `decisions.decided_by_actor_id`, `record_events.actor_id`, `threads.owner_actor_id`, and 17 more | 26 |
| `devices` | 9 | `workspaces`, `repository_locations`, `project_folders`, `device_project_settings`, `run_attempts`, `automations`, `processes`, `command_receipts`, `decisions.sender_device_id` | 9 |
| `connections` | 4 | `external_links`, `followed_pulls`, `issue_drafts`, `review_drafts` | 5, with `projects.tracker_connection_id` |
| `workflow_versions` | 3 | `runs`, `task_plans`, `workflow_executions` | 3 |
| `runtime_instances` | 3 | `processes`, `run_attempts.controller_instance_id`, `work_items.claimed_by_instance_id` | 3 |
| An agent's account | 3 | `provider_sessions.account_id`, `.principal_id`, `.installation_id` (the last never set) | 3 |

Today `actors` holds three rows: the person, Althar and the coordinator,
made at start ([instance.ts](../../packages/runtime/src/store/instance/instance.ts)).
Every paired device acts as the person.

## Every read and write

Paths are under `packages/runtime/src/` unless they say otherwise. "Every
press" means every command a client sends; "every turn" means each turn an
agent starts.

### Who and where

| Table | Module and function | Reads, writes | Reached by | Rate |
|---|---|---|---|---|
| `actors` | [store/instance/instance.ts](../../packages/runtime/src/store/instance/instance.ts) `findOrCreateActor` | R, W | `Instance.layer` | Once at start |
| `actors` | 23 joins in 16 modules: `sessions/sessions.ts`, `sessions/turns/turns.ts`, `workflow/busy/busy.ts`, `workflow/runs/{runs,capacity,recovery,lostLead,runShipping}.ts`, `workflow/changes/listening.ts`, `workflow/tasks/stopSaid.ts`, `workspace/launches/launches.ts`, `workspace/tasks/kinds.ts`, `connections/errands/errands.ts`, `store/threads/{notes,searchRows}.ts`, `read/queries/thread.ts` | R | Each tells the person's words from an agent's by `actors.kind` | Every turn, every message sent, every look for a place |
| `devices` | `store/instance/instance.ts` | R, W | `Instance.layer` | Once at start; written on first launch |
| `devices` | [api/clients/identities.ts](../../packages/runtime/src/api/clients/identities.ts) `register`, `findOn`, `list` | R, W | `RegisterClientDevice`, pairing (`devicePairings.ts`), `ListClientDevices`, and `check` (below) | On pairing; on each call from a paired device |
| `devices` | [api/workspace.ts](../../packages/runtime/src/api/workspace.ts) `LeftHome` | W (`home_looked_at`) | `LeftHome` | Each time the person leaves Home |
| `devices` | [read/queries/home.ts](../../packages/runtime/src/read/queries/home.ts) `home` | R | `GetHome` | Each Home read |
| `devices` | [read/queries/kit.ts](../../packages/runtime/src/read/queries/kit.ts) thread items' `answered_from` | R | `GetThreadItems` | Each thread read |
| `devices` | [agents/tools/agentTools.ts](../../packages/runtime/src/agents/tools/agentTools.ts) `repositoryRoots` | R (the first device) | Tools and skills found in a project's repositories | Per session start |
| `client_devices` | `api/clients/identities.ts` `check`, `authenticate`, `challenge` | R | [api/api.ts](../../packages/runtime/src/api/api.ts) `ClientAuthority`, `networkApi.ts` | **Every call from a phone or another computer's socket**, on the readers, and twice for a command (before it, and again as it runs); none for the window |
| `client_devices` | `identities.ts` `register`, `revoke` | W | `RegisterClientDevice`, `RevokeClientDevice`, `RevokeConnectionDevice`, pairing | Rare |
| `runtime_homes` | `store/instance/instance.ts` | R, W | `Instance.layer` | Once at start |
| `runtime_homes` | [apps/host/src/updates/prepare.ts](../../apps/host/src/updates/prepare.ts), [store.ts](../../apps/host/src/updates/store.ts) | R | An update being prepared | Per update |
| `runtime_instances` | `store/instance/instance.ts`, [reconcile.ts](../../packages/runtime/src/store/instance/reconcile.ts) | R, W | `Instance.layer`, its finalizer | Once at start, once at a clean end |
| `api_commands` | [api/clients/apiCommands.ts](../../packages/runtime/src/api/clients/apiCommands.ts) `execute` | R, W (a select, an insert, an update) | Every command, through `ClientAuthority` | **Every press, from every client**, under one admission lock |
| `api_commands` | `apiCommands.ts` layer | W | Marks the last launch's pending commands uncertain | Once at start |
| `api_commands` | [api/clients/networkPermissionApprovals.ts](../../packages/runtime/src/api/clients/networkPermissionApprovals.ts) | R | A permission approved from the phone's page | Per approval |
| `schema_migrations` | [packages/persistence-sqlite/src/database/database.ts](../../packages/persistence-sqlite/src/database/database.ts) | R, W | `Database.layer`, which runs the migrations | Once at start |
| `schema_migrations` | [read/host/hostReads.ts](../../packages/runtime/src/read/host/hostReads.ts), [apps/desktop/src/main/report/mainFacts.ts](../../apps/desktop/src/main/report/mainFacts.ts) | R | A report the person sends | Rare |
| `change_log_history` | [packages/persistence-sqlite/src/writes/ledger.ts](../../packages/persistence-sqlite/src/writes/ledger.ts) `fillHistory` | R, W | `Feed.history` loop ([feedHistory.ts](../../packages/runtime/src/read/queries/feedHistory.ts)) | In the background after start, until the history is filled |

### Agents' accounts and usage

Every row is this computer's: `agent_accounts`, `principals` and
`connections` carry a `device_id`, and the sign-ins themselves are folders
on disk and sealed secrets, never in the store.

| Table | Module and function | Reads, writes | Reached by | Rate |
|---|---|---|---|---|
| `agent_accounts` | [agents/accounts/accounts.ts](../../packages/runtime/src/agents/accounts/accounts.ts) `get`, joined to `settings` for its Copilot host | R | `Limits.outAccount` ([limits.ts](../../packages/runtime/src/agents/accounts/limits.ts)), from [turns.ts](../../packages/runtime/src/sessions/turns/turns.ts) as each turn is delivered | **Every turn** |
| `agent_accounts` | `accounts.ts` `of`, `get`, `rows` | R | `Limits.allowed`, `pick`, `route`, `choices`; `SignIns`; `PlanUsage`; `usableModels`; `modelRooms`; `Status` | Every session start and lead chosen, each capacity check, each usage round |
| `agent_accounts` | `accounts.ts` `insert`, `add`, `rename`, `remove`, `signOut`, `order`, `restoreUsual`, `ofNow` | W | `AddAccount`, `RenameAccount`, `RemoveAccount`, `SignOutAccount`, `OrderAccounts`; an agent's usual account made on first use | Rare |
| `agent_accounts` | [read/queries/thread.ts](../../packages/runtime/src/read/queries/thread.ts) (the lead's account), [read/usage/spending.ts](../../packages/runtime/src/read/usage/spending.ts) | R | `GetThread` | Each thread read |
| `agent_accounts` | [workflow/runs/recovery.ts](../../packages/runtime/src/workflow/runs/recovery.ts) | R | An answer to a usage limit naming an account | Per answer |
| `principals` | [sessions/sessions.ts](../../packages/runtime/src/sessions/sessions.ts) `accountLimited` | R, W | A turn ending on a usage limit | Rare, in bursts |
| `principals` | `accounts.ts` `ofNow` | W | An agent's usual account made | Once per agent |
| `principals` | `limits.ts` `outOf`, [planUsage.ts](../../packages/runtime/src/agents/accounts/planUsage.ts) `limited` (joined to `account_statuses`) | R | `Limits.outAccount` from `turns.ts`; account choice; usage | **Every turn** |
| `account_statuses` | `sessions.ts` `accountLimited` | W | A turn ending on a usage limit | Rare, in bursts |
| `account_statuses` | `limits.ts` `outOf` (an account's latest status), `planUsage.ts` `limited` | R | `Limits.outAccount` from `turns.ts`; account choice; usage | **Every turn**; every usage round |
| `plan_usage_readings` | `planUsage.ts` `keepUsage` | W | `PlanUsage.read` loop; `GetPlanUsage` with `refresh`; after a limit | Per account every 5 minutes at most |
| `plan_usage_readings` | `limits.ts` `roomOf`, `recovered`; [signIns.ts](../../packages/runtime/src/agents/accounts/signIns.ts); `planUsage.ts` `rows` | R | Account choice, capacity, `GetPlanUsage` | Every session start and lead chosen |
| `plan_usage_readings` | `limits.ts` `outOf` | R | `Limits.outAccount` from `turns.ts` | Each turn, only while the account's latest status is `limited` and it named no reset |
| `plan_usage_weeks` | `planUsage.ts` | R, W | `PlanUsage.read` | Every 5 minutes |
| `plan_usage_weeks` | `read/usage/spending.ts` | R | `GetThread` (what a task spent) | Each thread read |
| `agent_installations` | none | none | Listed in `revisionedTables`; `provider_sessions.installation_id` is never set | Never |

### Model preferences and presets

| Table | Module and function | Reads, writes | Reached by | Rate |
|---|---|---|---|---|
| `agent_blocks` | [agents/models/preferences.ts](../../packages/runtime/src/agents/models/preferences.ts) `isAgentOff`, `agentsOff` | R | `turns.ts`, `sessions.ts`, `limits.ts`, `capacity.ts`, `runs.ts`, `recovery.ts`, `plans.ts`, `stepPick.ts`, `planUsage.ts`, the coordinator, `GetSettings`, `ListPresets` | **Every turn**, every session start, every plan proposed |
| `agent_blocks` | `preferences.ts` `setAgentOff` | W | `SetAgentOff`; the coordinator's settings tool | Rare |
| `model_blocks` | `preferences.ts` `blockedModelsOf`; `limits.ts` | R | Session start ([sessions/state.ts](../../packages/runtime/src/sessions/state.ts)), `stepPick.ts`, account choice, `GetModels` ([models.ts](../../packages/runtime/src/agents/models/models.ts)), the coordinator's lead ([coordinatorChoice.ts](../../packages/runtime/src/agents/models/coordinatorChoice.ts)) | Every session start; each models read |
| `model_blocks` | `preferences.ts` `setModelBlocked` | W | `SetModelBlocked`; the coordinator's settings tool | Rare |
| `model_preferences` | `preferences.ts` `defaultEffortOf`, `defaultEffortsOf` | R | Session start (`sessions/state.ts`), `GetModels` | Every session start |
| `model_preferences` | `preferences.ts` `setDefaultEffort`, `clearDefaultEffort` | W | `SetDefaultEffort`; the coordinator's settings tool | Rare |
| `preset_tunings` | [agents/models/presets.ts](../../packages/runtime/src/agents/models/presets.ts) `builtInPresets`, through `presetsIn` | R | The card watcher (`standing.ts`, a planned task's preset), `plans.ts`, `taskActions.ts`, the coordinator, `ListPresets`, `ApplyPreset` | Each planned task's card worked out |
| `preset_tunings` | `presets.ts` `tunePreset`, `resetPreset` | W | `TunePreset`, `ResetPreset` | Rare |

### Code hosts and trackers

| Table | Module and function | Reads, writes | Reached by | Rate |
|---|---|---|---|---|
| `connections` | [connections/connections.ts](../../packages/runtime/src/connections/connections.ts) `rows`, `rowOf` | R | `hostOf`, `placeOf`, `adapters`: every call to a code host or tracker; `ListConnections` | **Every code host call**: `Changes.listen` every 30 seconds per open change, each push, ship and review post |
| `connections` | `connections.ts` `connectToken`, `connectCli`, sign-in, `moveTo`, `learnWorkspace`, renewal | W | `ConnectToken`, `ConnectCli`, `StartSignIn`, `Disconnect`; a token renewed or refused | Rare; a renewal per token's life |
| `connections` | [policy/rules/sandboxReach.ts](../../packages/runtime/src/policy/rules/sandboxReach.ts) | R | What a lead's sandbox lets through | Every session start |
| `connections` | [connections/issues/projectTracker.ts](../../packages/runtime/src/connections/issues/projectTracker.ts); [workspace/projects/projects.ts](../../packages/runtime/src/workspace/projects/projects.ts) | R | `GetProjectTracker`, `SetProjectTracker`, issue work | Per tracker call |

### Settings

The `settings` table is a key and a value. Its keys, by owner:

| Key | Module | Read when | Written by | Whose |
|---|---|---|---|---|
| `plan_countdown_seconds`, `review_rounds`, `review_rounds_out` | [policy/plansAndReviews.ts](../../packages/runtime/src/policy/plansAndReviews.ts) | Each plan proposed, each review round | `SetPlansAndReviews`; settings tool | The person's |
| `new_project_*` (9 keys: usage limit, accounts, ending, pushing, screenshots, conflicts, issues, review after merge) | `plansAndReviews.ts` | Each project made | `SetNewProjectDefaults`; settings tool | The workspace's defaults |
| `co_author` | [connections/codeHosts/credit.ts](../../packages/runtime/src/connections/codeHosts/credit.ts) | Each push, merge and canvas commit (`changes.ts`, `canvasSaves.ts`) | `SetCoAuthor` | The person's |
| `review_seal`, `review_seal_style` | [workflow/changes/pullRequestReview.ts](../../packages/runtime/src/workflow/changes/pullRequestReview.ts) | Each review posted | `SetReviewSeal`, `SetReviewSealStyle` | The person's |
| `post_team_reviews`, `run_outside`, `send_mid_turn` | [workflow/reviews/reviews.ts](../../packages/runtime/src/workflow/reviews/reviews.ts) | Each review of a teammate's pull request; `send_mid_turn` only by `GetSettings` | `SetPostTeamReviews`, `SetRunOutside`, `SetSendMidTurn` | The person's |
| `ship_route` | [workflow/runs/shipRoute.ts](../../packages/runtime/src/workflow/runs/shipRoute.ts) | Each ship | `SetShipRoute` | The person's |
| `automations_paused` | [workflow/tasks/automations.ts](../../packages/runtime/src/workflow/tasks/automations.ts) | Each automation's tick and listing | the pause for every automation | Unclear: the person's or the workspace's |
| `folder_wait` | [workflow/tasks/folderCleanup.ts](../../packages/runtime/src/workflow/tasks/folderCleanup.ts) | Every folder sweep (5 minutes) | its setting | The runtime's own: this computer's disk |
| `agents_at_once`, `agents_at_once:<worker>` | [workflow/busy/busy.ts](../../packages/runtime/src/workflow/busy/busy.ts), [kit/machine/workerAtOnce.ts](../../packages/runtime/src/kit/machine/workerAtOnce.ts) | `Busy.look`: each wake, and every 5 seconds while a task waits for a place | `SetAgentsAtOnce`, per worker | The runtime's own, and each worker's |
| `agent_tools` | [agents/tools/agentTools.ts](../../packages/runtime/src/agents/tools/agentTools.ts) | Each session given the person's MCP servers and skills | Settings' tools | The person's, with each project's choice inside the one value |
| `copilot.cli.host:<account>` | `accounts.ts` | With the account (a join) | `SignInAccount` with a host | The person's, with the account |
| `sign_in_ending:<account>` | [signInEnding.ts](../../packages/runtime/src/agents/accounts/signInEnding.ts), `planUsage.ts` | Each usage round | `DismissSignInEnding` | The person's, with the account |
| `acp:<device>:<id>`, `acp-revision:<device>` | [agents/installs/agentCatalog.ts](../../packages/runtime/src/agents/installs/agentCatalog.ts) | At start; `GetAgentCatalog` | Adding or removing an agent from the ACP registry | The person's, on this computer |
| `acp-registry:<device>` | `agentCatalog.ts` | At start; `GetAgentCatalog` | A refresh of the registry | The runtime's own: a cache |
| `lead.waits:<thread>` | `sessions.ts` `keepAsked`, `keptOf`, `dropAsked` | A lead's start that waits for its worker | The same | **A project's**: it is a thread's, kept where nothing says so |

The coordinator's settings tool
([settingsTools.ts](../../packages/runtime/src/coordinator/tools/settingsTools.ts))
reads and writes many of these on an agent's word, through the same
functions.

### The rest

| Table | Module and function | Reads, writes | Reached by | Rate |
|---|---|---|---|---|
| `instructions` | [policy/instructions.ts](../../packages/runtime/src/policy/instructions.ts) `instructionsFor`, through `instructionsInBrief` | R (both layers) | `turns.ts`, as each turn of the coordinator or a task's lead is made | **Every such turn**, twice |
| `instructions` | `instructions.ts` `setInstructions`, `instructionsOf` | R, W | `SetInstructions`, `GetInstructions` | Rare |
| `workflow_definitions`, `workflow_versions` | [workflow/runs/runs.ts](../../packages/runtime/src/workflow/runs/runs.ts) `workflowVersion` | R; W once | Each run and plan made | Per run; written once per profile |
| `credited_commits` | `credit.ts` `recallMade`, `rememberMade` | R, W | `creditBranch`, before a task's branch is pushed or merged | Per push and merge |
| `credited_commits` | [read/queries/worktrees.ts](../../packages/runtime/src/read/queries/worktrees.ts), [workflow/changes/changeHost.ts](../../packages/runtime/src/workflow/changes/changeHost.ts) | R | A worktree's state; listening to a change | Each worktree read; per listen round |
| `finder_dirty`, `finder_progress` | [read/finder/finderIndex.ts](../../packages/runtime/src/read/finder/finderIndex.ts) | R, W | The `Finder.index` loop; `finder_dirty` is also written by triggers on every message, input, task and thread written | Every 300 ms while there is work, and on every message |

## The change log

`Ledger.record` and `Ledger.notify` put the project the caller passes on
the change; the ledger works out nothing and checks nothing
([ledger.ts](../../packages/persistence-sqlite/src/writes/ledger.ts)). Each
caller names it from the row it changes, or from the thread, task or session
it acts in. What a change is of, its task and thread, is worked out from the
rows it names ([changeOf.ts](../../packages/persistence-sqlite/src/writes/changeOf.ts)),
and a change with no project is of no task.

**With a project, always (30):** `project`, `task`, `task_plan`, `run`,
`workspace` (a task's folder), `node_attempt`, `thread`, `thread_item`,
`user_input`, `turn_delivery`, `provider_session`, `permission_request`,
`attention_request`, `decision`, `finding`, `change_set`, `external_link`,
`issue_draft`, `issue_change`, `review_draft`, `conflict_resolution`,
`errand`, `project_note`, `policy`, `automation`, `automation_occurrence`,
`followed_pull`, `canvas`, `mutation_receipt`, `card`. Each caller takes it
from the row (`row.projectId`, `task.projectId`, `thread.projectId`), from
the request's context (permissions and questions), or, for `card`, from the
card the watcher worked out.

**The rest:**

| Kind | Project today | Where | Rate | In 1.1 |
|---|---|---|---|---|
| `connection` | Never | `connections.ts`: added, renewed, state moved, workspace learned | Rare | The workspace's log |
| `agent_account` | Never | `accounts.ts` `record` | Rare | The workspace's log |
| `skill` | Never | [api/kit.ts](../../packages/runtime/src/api/kit.ts) `skillAct`; the settings tool. Its revision is the highest in `record_events` plus one | Rare | The workspace's log |
| `setting` | Only a project's | A project's instructions and a project's setting changed by an agent carry it. With none: instructions for every project (`instructions.ts`), Althar's own settings changed by an agent (`settingsTools.ts`), the ACP catalog's revision (`agentCatalog.ts`, `acp-catalog:<device>`) | Rare | A project's on its log; the rest on the workspace's log |
| `account_status` | **The session's**, though the account is every project's | `sessions.ts` `accountLimited` | When a turn hits a usage limit | The workspace's log, with the account. Every project the account serves needs to hear it |
| `run_attempt`, `workflow_execution`, `node`, `agent_installation` | Never written now | Still named in `changeOf.ts` for older rows | Never | Nothing. Older rows keep their project, or none for `agent_installation` |

**1.1 adds one log with no project: the workspace's own,** beside the
projects' logs. It is the sync plan's "the home's own" scope
([Scopes](../plans/sync.md#scopes-who-gets-what)), which already holds the
projects as listed, plan usage and this device. Once there are many people,
the person's own things on it (preferences, devices, agents' accounts) move
to the person, as Phase 3.1 decides.

**`project` goes on its own log alone.** Its changes go on the project's own
log, as now, and on no other: a change is on one log. A client still learns
that a project exists, was renamed or was archived without a second copy. A
project made while it watches comes from its log's start, and one made before,
which it holds no place in, it is told to read (`SnapshotRequired`, `unheld`).
A rename or an archive comes on the project's log, which a client that lists
the project holds a place in: a read says the places of the projects archived
after it too, so the client hears the archive. (The first build of 1.1 put a
project's own changes on the workspace's log as well; the review of it took
that out, as the copy cost a second place for every project's change and the
clients had to pass it over.)

**The migration.** The rows of `change_log` and `record_events` with a null
`project_id` (the kinds above, and `agent_installation` from before) go on
the workspace's log in 1.1's migration.

**What the live lane carries with no project** (never logged, for 1.3):
`PlanUsage`, `CloudAccount` and `Connection` (online or not)
([live.ts](../../packages/runtime/src/store/instance/live.ts)).

## Written but logged nowhere

Most writes to these tables put nothing on the change log. A window sees
them because it made them and reads again, or hears of them on the live
lane; another window, a phone, or a client catching up from a position
never does. Each needs a kind of its own on the workspace's log, or the
live lane where it changes too often to keep.

| What is written | Where | Reached by | Propose |
|---|---|---|---|
| Co-author | [credit.ts](../../packages/runtime/src/connections/codeHosts/credit.ts) `setCoAuthor` | `SetCoAuthor` ([api/settings.ts](../../packages/runtime/src/api/settings.ts)) | `setting` on the workspace's log |
| Plans and reviews; new projects' defaults | [plansAndReviews.ts](../../packages/runtime/src/policy/plansAndReviews.ts) `keep` | `SetPlansAndReviews`, `SetNewProjectDefaults`; the settings tool | `setting` on the workspace's log |
| Ship route | [shipRoute.ts](../../packages/runtime/src/workflow/runs/shipRoute.ts) `setShipRoute` | `SetShipRoute` | `setting` on the workspace's log |
| Team reviews, reviews outside, sending mid-turn | [reviews.ts](../../packages/runtime/src/workflow/reviews/reviews.ts) `setPostTeamReviews`, `setRunOutside`, `setSendMidTurn` | `SetPostTeamReviews`, `SetRunOutside`, `SetSendMidTurn` | `setting` on the workspace's log |
| The review seal and its style | [pullRequestReview.ts](../../packages/runtime/src/workflow/changes/pullRequestReview.ts) `setReviewSeal`, `setReviewSealStyle` | `SetReviewSeal`, `SetReviewSealStyle` | `setting` on the workspace's log |
| Agents at once, here and per worker | [busy.ts](../../packages/runtime/src/workflow/busy/busy.ts) `set`, `setWorker` | `SetAgentsAtOnce` | `setting` on the workspace's log |
| How long folders wait | [folderCleanup.ts](../../packages/runtime/src/workflow/tasks/folderCleanup.ts) `setWait` | `SetFolderWait` ([api/folders.ts](../../packages/runtime/src/api/folders.ts)) | `setting` on the workspace's log |
| Every automation paused | [automations.ts](../../packages/runtime/src/workflow/tasks/automations.ts) `setAllPaused` | `SetAutomationsPaused` | `setting` on the workspace's log. Today only each automation's card says it, on its project's log |
| An agent turned off, a model turned off, a model's default effort | [preferences.ts](../../packages/runtime/src/agents/models/preferences.ts) `setAgentOff`, `setModelBlocked`, `setDefaultEffort`, `clearDefaultEffort` | `SetAgentOff`, `SetModelBlocked`, `SetDefaultEffort`; the settings tool | A kind for model preferences on the workspace's log |
| A built-in preset tuned or reset | [presets.ts](../../packages/runtime/src/agents/models/presets.ts) `tunePreset`, `resetPreset` | `TunePreset`, `ResetPreset` | A kind for presets on the workspace's log |
| A preset saved, edited or removed | `presets.ts` `savePreset`, `editPreset`, `removePreset` | `SavePreset`, `EditPreset`, `RemovePreset` | The same kind: on the workspace's log with no project, on its project's log with one. Neither is logged today |
| Which roles get an MCP server or skill | [agentTools.ts](../../packages/runtime/src/agents/tools/agentTools.ts) `setToolRoles`, `setSkillRoles`, `setToolInProject` (`agent_tools`) | `SetToolRoles`, `SetToolInProject` ([api/tools.ts](../../packages/runtime/src/api/tools.ts)) | `setting` on the workspace's log. Its per-project choices are a project's, kept in the same value |
| A device paired or revoked | [identities.ts](../../packages/runtime/src/api/clients/identities.ts) `register`, `revoke` | `RegisterClientDevice`, `RevokeClientDevice`, `RevokeConnectionDevice`, pairing | A kind for devices on the workspace's log. A revocation is also told at once, to close its connections, as now |
| A Copilot account's host | `accounts.ts` `login` (`copilot.cli.host:<account>`) | `SignInAccount` with a host | `agent_account` on the workspace's log |
| A sign-in's ending dismissed | `planUsage.ts` `dismiss` (`sign_in_ending:<account>`) | `DismissSignInEnding` | With usage, below |
| Agents' usage readings and weeks | `planUsage.ts` `keepUsage` | `PlanUsage.read`, every 5 minutes; `GetPlanUsage` | Today only on the live lane (`PlanUsage`). By the decision above, a kind for usage on the workspace's log, written when a reading the person sees changes |
| When this device last left Home | [api/workspace.ts](../../packages/runtime/src/api/workspace.ts) `LeftHome` | `LeftHome` | Nothing: a field of the device, read with its own id ([What screens show](../plans/shape.md#what-screens-show)) |
| A token's new expiry | `connections.ts` renewal | A token renewed | Nothing: no one shows it |
| Commands' receipts, launches, the finder's queue, credited commits | `apiCommands.ts`, `instance.ts`, `finderIndex.ts`, `credit.ts` | | Nothing: the runtime's own |

## An owner for each

Owners as Phase 3.1 puts them, the person's, the organization's or the
project's, with two more it doesn't name: **the runtime's own**, for what is
this computer's and never synced, and **none, a constant**, for what is the
same in every workspace. On a person's own computer all of these stay in the
one store, as now, and their changes go on the workspace's log; the owner
says where each goes once there are many people, and in Althar Cloud.

| Table | Owner | Why |
|---|---|---|
| `actors` (the person) | The person's: the control plane | A person is an account; in a team, a row per member, made from the access list |
| `actors` (Althar, the coordinator) | None: fixed roles | The same in every workspace. Project rows should name a role, not a row a workspace made |
| `devices` (this computer) | The runtime's own | The machine the runtime runs on, which its folders, worktrees and processes name |
| `devices` (a paired device), `client_devices` | The person's: on their devices, and the control plane's sessions in the cloud | A device signs in as its person, with its own key |
| `runtime_homes`, `runtime_instances` | The runtime's own | Which workspace this file is, and its launches |
| `api_commands` | The runtime's own | Receipts for retries over one connection; never synced. A command that crosses a project's move is left open |
| `agent_accounts`, `principals` | The person's, on their devices | Agents' sign-ins are never shared ([Left open](../plans/shape.md#left-open)) |
| `account_statuses`, `plan_usage_readings`, `plan_usage_weeks` | The person's | They read a person's own subscription. An organization's budgets and limits are new, and the control plane's |
| `agent_installations` | The runtime's own, or dropped | Unused. What is installed is a computer's |
| `model_preferences`, `model_blocks`, `agent_blocks` | The person's | How they like their agents. An organization turning a model off for everyone would be a new rule of its own |
| `preset_tunings`, `presets` with no project | The person's | Their own ways to run a task |
| `connections` | The person's; the organization's for an app installed for it | A sign-in to a code host or tracker. `projects.tracker_connection_id` points a project at the person's connection, which another member can't use |
| `settings`: plans and reviews, co-author, seal, team reviews, ship route, tools' roles, account keys, ACP agents | The person's | Preferences and their own agents |
| `settings`: `new_project_*` | The organization's (control plane); the person's for their own workspace | What every new project starts with |
| `settings`: `automations_paused` | Unclear | A switch over every project's automations: the person's if automations are theirs, the workspace's if not |
| `settings`: `agents_at_once`, `folder_wait`, `acp-registry` | The runtime's own | This computer's capacity, disk and a cache |
| `settings`: `lead.waits:<thread>` | The project's | A thread's; it belongs in a table with the thread's id |
| `instructions` (every project) | The person's | Their words for every project |
| `instructions` (a project) | The project's | Already keyed by it |
| `workflow_definitions`, `workflow_versions` | None: a constant | One built-in workflow, made once per profile under a random id; three project tables point to it. A fixed id would move with any project |
| `credited_commits` | The project's | Commits of its repositories. It needs the repository or project it is of |
| `finder_dirty`, `finder_progress`, `finder_match`, `task_search`, `change_log_history`, `schema_migrations` | The runtime's own | Rebuilt from the project tables, or the file's own state |

## Outside the store

Not tables, but spanning projects all the same, for 3.1 to place:

- **Sealed secrets** in the profile ([secrets.ts](../../packages/runtime/src/connections/secrets.ts)):
  code hosts' tokens, the Althar Cloud session and this computer's device key
  ([cloudAccount.ts](../../packages/runtime/src/connections/cloudAccount.ts)). The person's.
- **The worker ledger**, a SQLite file of its own with 14 tables
  ([api/workerWorkspace/store.ts](../../packages/runtime/src/api/workerWorkspace/store.ts)):
  enrolled workers, the projects each may work on, and their runs. The
  workspace's; its rows already name their project where they have one.
- **Agents' own folders and Althar's skill store** on disk: the person's, on
  this computer.

## What I wasn't sure of

- **Rates are read from code, not measured.** "Every turn" and "every
  session start" are what reaches the statement; how many statements a turn
  makes wasn't counted.
- **The plan's 47 and 114** match `CREATE TABLE` less `schema_migrations`
  exactly, but that reading is inferred.
- **The 23 joins to `actors`** were found by searching; a join written
  across lines in an unusual way could be missed. The same goes for every
  table, though a search for a table name on the line after `FROM` or `JOIN`
  found none.
- **Whose `automations_paused` and `new_project_*` are** depends on whether
  a workspace in the cloud has settings of its own apart from its
  organization's. The plan doesn't say.
- **Where usage goes once there are many people.** The readings are of a
  person's own agent subscription, so the person's; for now they sit on the
  workspace's log. Whether an organization's budgets read them, or only its
  projects' sessions, is the cloud's question.
- **`api_commands` across a move.** A command retried after its project
  moved to another runtime would find no receipt there. Whether receipts
  move with a project is a protocol question this census doesn't settle.
