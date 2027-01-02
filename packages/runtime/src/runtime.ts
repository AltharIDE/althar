import { DevicePairings } from './api/clients/devicePairings'
import { RelayReaches } from './api/clients/relayReach'
import { Commands, Database, Ledger, type Migration, migrations } from '@althar/persistence-sqlite'
import { usingLocated } from '@althar/provider-adapters'
import { Context, Effect, Layer } from 'effect'
import type { SecureRandom } from 'effect/crypto'

import { startupLayer } from './kit/background/startup'

import { Accounts } from './agents/accounts/accounts'
import { AgentCatalog } from './agents/installs/agentCatalog'
import { setupTalk } from './agents/tools/agentTools'
import { SetupHealth } from './agents/tools/setupHealth'
import { Artifacts } from './store/artifacts/artifacts'
import { backgroundLayer } from './kit/background/background'
import { Automations } from './workflow/tasks/automations'
import { AccountSignIns } from './agents/accounts/accountSignIns'
import { Copilot } from './agents/accounts/copilot'
import { Busy } from './workflow/busy/busy'
import { Changes } from './workflow/changes/changes'
import {
  type AgentStderr,
  Agents,
  Connectors,
  deviceSignInsOnly,
  RuntimeConfig,
  type RuntimeOptions,
  WebCrypto,
} from './store/instance/config'
import { Connections } from './connections/connections'
import { Connectivity } from './connections/connectivity'
import { Installs, type InstallsOptions } from './agents/installs/installs'
import { Instance } from './store/instance/instance'
import { IssueChanges } from './workflow/tasks/issueChanges'
import { Helpers } from './coordinator/helpers'
import { IssueDrafts } from './coordinator/issueDrafts'
import { Issues } from './connections/issues/issues'
import { IntegrationTools } from './coordinator/tools/integrationTools'
import { Fetches } from './connections/codeHosts/fetches'
import { Reserve } from './store/instance/reserve'
import { FollowUps } from './store/records/followUps'
import { Launches } from './workspace/launches/launches'
import { PtySpawner, Terminals } from './workspace/launches/terminals'
import { Live } from './store/instance/live'
import { Presence } from './store/instance/presence'
import { MachineLoad } from './read/usage/machineLoad'
import { Overlaps } from './coordinator/overlaps'
import { PageTools } from './coordinator/tools/pageTools'
import { ComputerTools } from './coordinator/tools/computerTools'
import { Canvases } from './coordinator/canvases/canvases'
import { CanvasSaves } from './coordinator/canvases/canvasSaves'
import { Elsewhere } from './workflow/tasks/elsewhere'
import { Shelves } from './workflow/tasks/shelves'
import { Situations } from './workflow/tasks/situations'
import { PlanUsage } from './agents/accounts/planUsage'
import { Permissions } from './policy/permissions/permissions'
import { Questions } from './policy/permissions/questions'
import { PermissionJudge } from './policy/permissions/judge'
import { Policies } from './policy/policies'
import { Projects } from './workspace/projects/projects'
import { Coordinator } from './coordinator/coordinator'
import { SettingsTools } from './coordinator/tools/settingsTools'
import { TaskActions } from './coordinator/taskActions'
import { Plans } from './workflow/plans/plans'
import { Reviews } from './workflow/reviews/reviews'
import { Runs } from './workflow/runs/runs'
import { PullRequestScreenshots } from './workflow/pullRequests/pullRequestScreenshots'
import { fillIndex } from './store/threads/searchRows'
import { fillFeedHistory } from './read/queries/feedHistory'
import { finderIndex } from './read/finder/finderIndex'
import { FolderCleanup } from './workflow/tasks/folderCleanup'
import { Tasks } from './workflow/tasks/tasks'
import { CloudAccount } from './connections/cloudAccount'
import { Secrets } from './connections/secrets'
import { Sessions } from './sessions/sessions'
import { LeftBehind } from './workflow/tasks/leftBehind'
import { computerChats } from './workflow/tasks/computerChats'
import { Setups } from './workspace/launches/setups'
import { shippedSkillsLayer } from './agents/tools/skills'
import { Limits } from './agents/accounts/limits'
import { AutoModels } from './agents/models/modelMoves'
import { FastLane } from './workflow/reviews/fastLane'
import { MergeReviews } from './workflow/reviews/mergeReviews'
import { ModelFacts } from './agents/models/modelFacts'
import { Models } from './agents/models/models'
import { SignIns } from './agents/accounts/signIns'
import { Errands } from './connections/errands/errands'
import { MergeLine } from './coordinator/mergeLine'
import { ToolServer } from './agents/tools/toolServer'
import { WorktreeRepair } from './workspace/worktrees/repair'
import { WorkerSnapshots } from './api/workerWorkspace/workerSnapshots'
import { WorkerFetches } from './workspace/workers/workerFetch'
import { ApiCommands } from './api/clients/apiCommands'
import { ClientIdentities } from './api/clients/identities'
import { ApprovalChallenges } from './api/clients/approvalChallenges'
import { Approvers } from './api/clients/approvers'
import { type AttestationOptions, AttestationVerifier } from './api/clients/attestation'
import { RefuseForbidden } from './store/records/records'

export interface RuntimeLayerOptions extends RuntimeOptions {
  /** The profile's database file, or `:memory:` for tests. */
  readonly database: string
  /** Where the store copies itself before an update migrates it (`backupsIn(profile)`); without it, no copy is made. */
  readonly backups?: string
  /** An update reservation permit supplied only by the trusted host. */
  readonly databaseMaintenanceToken?: string
  /** Migrations a test adds after the store's own, such as one that fails. Never in a packaged app. */
  readonly extraMigrations?: ReadonlyArray<Migration>
  /** The agents it may start. The registry's, unless a test gives others. */
  readonly agents?: Layer.Layer<Agents>
  /** Where secrets are kept: sealed by the app's main process, in memory for tests; without it, nowhere, as in the command-line client. */
  readonly secrets?: Layer.Layer<Secrets>
  /** The code hosts and trackers it connects to: theirs, over the network, unless a test gives fakes. */
  readonly connectors?: Layer.Layer<Connectors>
  /**
   * What a phone's approval key is taken with as it is enrolled (ADR-119): Althar's app, as each platform's attestation
   * names it, development builds only where the workspace runs as development, and how Google's revocation list is read.
   */
  readonly approvals?: AttestationOptions
  /** What checks a phone's approval key as it is enrolled: Android's and Apple's attestations, unless a test gives its own. */
  readonly attestation?: Layer.Layer<AttestationVerifier>
  /**
   * Where the person's own agents are looked for: their PATH and the usual places, unless a test gives its own, as the
   * end-to-end tests do, so that what this computer has installed isn't what they find (`agents/installs/installs.ts`).
   */
  readonly agentSearch?: InstallsOptions['search']
  /** What ids are made from: the platform's randomness, unless a harness gives its own (`@althar/runtime/testing`). Never in a packaged app. */
  readonly random?: Layer.Layer<SecureRandom.SecureRandom>
}

/**
 * The registry's agents, carrying the person's own code-host sign-ins (ADR-097), each where Installs finds it and
 * Copilot through Althar's own sign-in. Althar's sealed connection tokens are never put in their environment. An
 * outside review still loads none of the repository's config or hooks and uses git's untrusted-copy settings
 * (`readingUntrusted`).
 */
const registry = (stderr?: AgentStderr): Layer.Layer<Agents, never, Installs | Copilot> =>
  Layer.effect(
    Agents,
    Effect.gen(function* () {
      const installs = yield* Installs
      const copilot = yield* Copilot
      // In a Flatpak a bundled copy lives inside the app's sandbox: the sign-in
      // line the person runs names the app that carries it (`usingLocated`).
      return Agents.fromRegistry(
        (definition) => usingLocated(definition, () => installs.locate(definition), process.env.FLATPAK_ID),
        stderr,
        (accountId) => copilot.provider(accountId),
      )
    }),
  )

/**
 * The runtime, composed: the store, this launch, and the services clients
 * call. Building it opens and migrates the database (copying it first, where
 * a migration is pending) and reconciles what an earlier launch left; closing
 * it stops every session and records the end of the launch. A store that
 * can't be copied or migrated fails the build, so nothing runs on it.
 */
export const layer = (options: RuntimeLayerOptions) => {
  const clientIds =
    options.loopbackSignIn === false && options.clientIds !== undefined ? deviceSignInsOnly(options.clientIds) : options.clientIds
  const store = Layer.mergeAll(Ledger.layer, Commands.layer).pipe(
    Layer.provideMerge(
      startupLayer(
        'store',
        Database.layer({
          filename: options.database,
          ...(options.databaseMaintenanceToken === undefined ? {} : { maintenanceToken: options.databaseMaintenanceToken }),
          ...(options.backups === undefined ? {} : { backups: options.backups }),
          ...(options.extraMigrations === undefined ? {} : { migrations: [...migrations, ...options.extraMigrations] }),
        }),
      ),
    ),
    Layer.provideMerge(options.random ?? WebCrypto),
    // What runs in the background, by name: this runtime's own (kit/background/background.ts).
    Layer.provideMerge(backgroundLayer),
    // A release never refuses a move its lifecycle forbids, whatever the environment says (store/records/records.ts).
    Layer.provideMerge(options.release === true ? Layer.succeed(RefuseForbidden, false) : Layer.empty),
  )
  const base = Layer.mergeAll(
    ToolServer.layer.pipe(
      Layer.provideMerge(
        Errands.layer.pipe(
          Layer.provideMerge(
            Layer.mergeAll(
              DevicePairings.layer,
              RelayReaches.layer,
              ApprovalChallenges.layer.pipe(
                Layer.provideMerge(Approvers.layer),
                Layer.provideMerge(options.attestation ?? AttestationVerifier.phones(options.approvals)),
              ),
            ).pipe(
              Layer.provideMerge(Layer.mergeAll(ApiCommands.layer, ClientIdentities.layer)),
              Layer.provideMerge(startupLayer('instance', Instance.layer)),
            ),
          ),
        ),
      ),
    ),
    Live.layer,
    startupLayer('modelfacts', ModelFacts.layer),
    Artifacts.layer,
  ).pipe(
    Layer.provideMerge(store),
    Layer.provideMerge(Layer.succeed(RuntimeConfig, options)),
    Layer.provideMerge(options.agents ?? registry(options.agentStderr)),
    Layer.provideMerge(
      Copilot.layer({
        // Its own app's alone: Copilot takes no token of the GitHub App's.
        ...(options.copilotClientId ? { clientId: options.copilotClientId } : {}),
        ...(options.copilotEnterpriseClientIds === undefined ? {} : { enterpriseClientIds: options.copilotEnterpriseClientIds }),
        ...(options.fetch === undefined ? {} : { fetch: options.fetch }),
        appVersion: options.appVersion,
      }),
    ),
    // Agents Althar downloads at the person's asking, where it keeps them; the registry's point at them where the person has none.
    Layer.provideMerge(
      Installs.layer({ root: options.agentsRoot, fetch: options.fetch, onDevice: options.onDevice, search: options.agentSearch }),
    ),
    Layer.provideMerge(options.secrets ?? Secrets.none('Althar keeps sign-ins in the app; it can open them, and this can’t.')),
    Layer.provideMerge(options.connectors ?? Connectors.live(clientIds, options.fetch, options.githubApp)),
  )
  // Each project's rules; each agent's accounts, whether each is signed in, and which are out of usage until their reset (ADR-012).
  // The models each agent offers, read from its sessions, or asked of it once: sessions name them to the coordinator.
  // Whether the computer is online, as the app says, and whether an agent's service answers (ADR-060).
  // What of the person's own setup their agents load, read as Settings opens (agents/tools/setupHealth.ts).
  // Who is looking at what, in memory, told on Live as it changes (store/instance/presence.ts).
  const present = Presence.layer.pipe(Layer.provideMerge(base))
  const catalog = Layer.mergeAll(AgentCatalog.layer, SetupHealth.layer(setupTalk)).pipe(Layer.provideMerge(present))
  const connected = startupLayer('connectivity', Connectivity.layer).pipe(Layer.provideMerge(catalog))
  const able = Layer.mergeAll(
    startupLayer('limits', Limits.layer),
    startupLayer('planusage', PlanUsage.layer),
    // Auto moves a lead to a lighter model on the plan's usage: it reads the same limits (agents/models/modelMoves.ts).
    AutoModels.layer.pipe(Layer.provideMerge(startupLayer('limits', Limits.layer))),
  ).pipe(
    Layer.provideMerge(startupLayer('models', Models.layer)),
    Layer.provideMerge(
      startupLayer('signins', SignIns.layer).pipe(
        Layer.provideMerge(
          startupLayer('accounts', Accounts.layer).pipe(
            Layer.provideMerge(startupLayer('policies', Policies.layer).pipe(Layer.provideMerge(connected))),
          ),
        ),
      ),
    ),
  )
  const judging = startupLayer('permissionjudge', PermissionJudge.layer).pipe(Layer.provideMerge(able))
  // What follows from a turn's or a session's end, or a call set aside that the person answered, owed as it is made and done
  // by name, after a restart too (store/records/followUps.ts).
  // Beside it, the room kept for saying that the disk has none (store/instance/reserve.ts).
  const owing = Layer.mergeAll(FollowUps.layer, Reserve.layer(options.database)).pipe(Layer.provideMerge(judging))
  // A task's worktrees are set up as they are made, and its lead's first turn waits for them.
  // Runs fetch the branch or pull request they run through the person's connections to code hosts, as leads ask Althar to (ADR-066).
  const core = Layer.mergeAll(
    startupLayer('projects', Projects.layer),
    startupLayer('sessions', Sessions.layer),
    Launches.layer,
    WorkerSnapshots.layer,
    WorkerFetches.layer,
  ).pipe(
    Layer.provideMerge(Fetches.layer),
    Layer.provideMerge(
      Layer.mergeAll(
        Permissions.layer,
        Setups.layer.pipe(Layer.provideMerge(Questions.layer)),
        startupLayer('connections', Connections.layer),
      ).pipe(Layer.provideMerge(owing)),
    ),
  )
  // How many tasks are at work at once on this machine, and what waits for a place among them; and a task that settles stops all it left running.
  // The person's own terminals, in a task's worktree, the project's repository or where a run ran (folders-and-runs.md, Terminals).
  const busy = Layer.mergeAll(Busy.layer, LeftBehind.layer, Terminals.layer.pipe(Layer.provide(PtySpawner.node))).pipe(
    Layer.provideMerge(core),
  )
  // A task's issue, and changes to issues on the person's trackers, which its pull request offers as it opens and merges.
  const tracked = IssueChanges.layer.pipe(Layer.provideMerge(Issues.layer.pipe(Layer.provideMerge(busy))))
  // A task's pull request, the issues the coordinator drafts and the reviews leads draft, through the person's connections to code hosts and trackers.
  // Its merge starts the review of a small change, and Make it a full task starts one before it merges (workflow/reviews/fastLane.ts).
  // A lead's helpers, each a session of its own on one of its task's changes (ADR-087).
  const reviewing = Layer.mergeAll(Reviews.layer, IssueDrafts.layer, Helpers.layer).pipe(Layer.provideMerge(tracked))
  // Reviews after a merge run in their own task (workflow/reviews/mergeReviews.ts), which the fast lane's merges and Merge now owe.
  const fastLane = FastLane.layer.pipe(Layer.provideMerge(MergeReviews.layer.pipe(Layer.provideMerge(reviewing))))
  const linked = Changes.layer.pipe(Layer.provideMerge(fastLane), Layer.provideMerge(reviewing), Layer.provideMerge(tracked))
  // A task's screenshots, in one comment on its pull request, kept as its Outputs show them (ADR-077).
  const shown = PullRequestScreenshots.layer.pipe(Layer.provideMerge(linked))
  // Runs drive a task's steps; plans start runs when their time comes; the person steers a task's course; the coordinator plans tasks and passes messages on.
  // Finished tasks' folders go after their wait, or when the person cleans up, and come back when needed (ADR-056).
  // Worktrees whose link to their repository broke are repaired as Althar starts, or as git fails in one (decisions: folders-and-runs, A worktree whose link broke).
  const work = Layer.mergeAll(Tasks.layer, Shelves.layer, FolderCleanup.layer, WorktreeRepair.layer).pipe(
    Layer.provideMerge(Plans.layer.pipe(Layer.provideMerge(startupLayer('runs', Runs.layer).pipe(Layer.provideMerge(shown))))),
  )
  // Signing accounts in inside Althar, with each agent's own login (ADR-012).
  // Signing in to this computer's Althar account, by a code the browser confirms (connections/cloudAccount.ts).
  const signing = Layer.mergeAll(startupLayer('account-signins', AccountSignIns.layer), CloudAccount.layer).pipe(Layer.provideMerge(work))
  // Work that starts by itself on a schedule, as tasks and reviews like any other (docs/plans/automations.md).
  const automating = startupLayer('automations', Automations.layer).pipe(Layer.provideMerge(signing))
  // How hard this computer works, and each piece of work's part, while a window shows it. Tasks made before search, indexed.
  // Leads whose work meets another running task's hear of it once (coordinator/overlaps.ts).
  // The coordinator merges on the person's word: through the host's queue, or Althar's own line for each branch (ADR-081).
  return MergeLine.layer.pipe(
    Layer.provideMerge(
      Layer.mergeAll(
        startupLayer('coordinator', Coordinator.layer),
        TaskActions.layer,
        // The settings, read and changed by the coordinator and leads as the person can (ADR-097), the place for
        // artifacts among them, through the canvases' own CanvasSaves (the one layer, built once).
        SettingsTools.layer.pipe(Layer.provide(CanvasSaves.layer)),
        IntegrationTools.layer,
        // The page beside a conversation, read and driven by its lead and the coordinator (ADR-100).
        PageTools.layer,
        ComputerTools.layer,
        // The project's canvases, drawn by its agents and commented on by the person (ADR-104).
        Canvases.layer.pipe(Layer.provideMerge(CanvasSaves.layer)),
        // What other tools left for a project's repositories, and bringing it in (workflow/tasks/elsewhere.ts).
        Elsewhere.layer,
        MachineLoad.layer,
        Overlaps.layer,
        // A child that ended, and a call that waits while the person is away (workflow/tasks/situations.ts).
        Situations.layer,
        startupLayer('search-index', fillIndex),
        finderIndex,
        // The feed's history from before each change carried its task and thread, filled in the background (0112).
        fillFeedHistory,
        // The skills an older Althar shipped come out of the person's store on the first start after it stopped.
        startupLayer('skills', shippedSkillsLayer),
        // The person's chats with no project, where this computer is theirs alone (workflow/tasks/computerChats.ts).
        startupLayer('computer', computerChats(options.database)),
      ).pipe(Layer.provideMerge(automating)),
    ),
    Layer.tap((services) => {
      const sessions = Context.get(services, Sessions)
      // What waits for a place is looked at once all of it is known: every source added, and what a restart stopped waiting again.
      // What an earlier launch owed after an end and didn't finish comes first, now every reaction to it listens.
      return Effect.andThen(
        Context.get(services, Busy).launched,
        Effect.andThen(
          Context.get(services, FollowUps).resume,
          Effect.andThen(
            Effect.andThen(Effect.andThen(sessions.recoverQueued, Context.get(services, Coordinator).carryOn), sessions.recoverGoals),
            Context.get(services, Shelves).catchUp,
          ),
        ),
      )
    }),
  )
}

// oxlint-disable-next-line althar/exported-where-made -- the CLI and the workspace make a command's envelope as `Runtime.envelope` (index.ts).
export { envelope } from './store/records/envelope'
