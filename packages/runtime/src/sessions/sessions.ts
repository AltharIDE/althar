import { type GoalLead, endGoalRound, goalLaunchChoice, pauseGoal, runnableGoal } from './threadGoals'
import type { MessageSender, SentCanvasComment, UndoTurnResult } from '@althar/contracts'
import { type CommandEnvelope, Ids, type ProjectId, newId } from '@althar/domain'
import { Commands, bumpRevision } from '@althar/persistence-sqlite'
import type { AgentExited, AgentRequestFailed, PermissionDecision, PermissionRequest, SessionEvent } from '@althar/provider-adapters'
import { Cause, Clock, Context, Deferred, Duration, Effect, Fiber, Layer, Option, Queue, Schema, Scope } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'
import { type Account, Accounts } from '../agents/accounts/accounts'
import type { Accepting } from './input/admission'
import { syncIo } from '../agents/tools/agentTools'
import { Artifacts } from '../store/artifacts/artifacts'
import { Background } from '../kit/background/background'
import { foldersBackFor } from '../workspace/worktrees/local'
import { keepComments } from '../store/threads/canvasComments'
import { touchTask } from '../store/threads/cards'
import { coordinatorRow, forgetItems } from '../store/threads/chatView'
import { COMPACT } from './briefs/compact'
import { Agents, RuntimeConfig } from '../store/instance/config'
import {
  AlreadyDelivered,
  EffortUnchanged,
  type GitFailed,
  type NoRoom,
  ModelUnchanged,
  NoSession,
  NotFound,
  SessionFailed,
  SessionRunning,
  TaskRefused,
  UndoRefused,
  type UnknownAgent,
} from '../kit/errors/errors'
import { Failures } from '../store/instance/failures'
import { FollowUps, type Owed, type PersonSaid } from '../store/records/followUps'
import { git } from '../kit/git/git'
import { Connections, signedRemote } from '../connections/connections'
import { makeInputBatches } from './input/inputBatches'
import { givenIn, keepStopped, saidIn, startsIn, stoppedIn } from './input/waiting'
import { makeSteering } from './turns/steering'
import { Instance } from '../store/instance/instance'
import { makeKeyedLock } from '../kit/background/keyedLock'
import {
  type LeftRunning,
  QUIET_FOR,
  TRAILS_FOR,
  WAKE_FOR,
  addressOf,
  commandOfCall,
  exitCodeIn,
  printedMore,
  servingAt,
  shownOf,
  tailOf,
  uncoloured,
} from '../workspace/launches/leftRunning'
import { Limits, backWords, goneWords, routeWords } from '../agents/accounts/limits'
import { isAgentOff } from '../agents/models/preferences'
import { freshRoute, OFF_WAITS, routedWords } from '../agents/accounts/offRoute'
import { type KeptLineComment, withLineComments } from '../connections/codeHosts/lineComments'
import { Live, type TurnStopper } from '../store/instance/live'
import { noteServerStatus } from '../agents/tools/mcpHealth'
import { BETWEEN_AGENTS_MS } from '../workspace/tasks/needsYou'
import { Permissions } from '../policy/permissions/permissions'
import { PlanUsage } from '../agents/accounts/planUsage'
import { Policies } from '../policy/policies'
import { holding, portFor, type PortsPart, portsSeenBelow } from '../kit/machine/ports'
import { answerQueued, Questions } from '../policy/permissions/questions'
import { outputText } from './reading'
import { retriesNothingOfTheirs, retryOf } from './retries'
import { makeNeverStarted, type Unstarted } from './neverStarted'
import { Reserve } from '../store/instance/reserve'
import { change, fact, timestamp } from '../store/records/records'
import { reviewBaseOf, targetRefOf } from '../workspace/worktrees/diffs'
import { MERGE_REVIEW, mergeCopyOf, reviewCopyOf } from '../workspace/worktrees/reviewCopy'
import { type InputFile, keptId, requestFilesForTurn } from './input/sentFiles'
import type { InputImage } from './input/sentImages'
import { makeSessionBriefs } from './briefs/briefs'
import { Models, isModel } from '../agents/models/models'
import { Installs } from '../agents/installs/installs'
import { type SessionConnectionsDependencies, makeSessionConnections, stoppedStart } from './sessionConnections'
import {
  AcceptedInput,
  BASELINE_WITHIN,
  type Disposition,
  type Failure,
  IDLE_EVERY,
  PORTS_EVERY,
  type Running,
  type RunningSummary,
  SERVING_EVERY,
  SERVING_TRIES,
  type Store,
  type TaskRepository,
  type TaskThread,
  type ThreadContext,
  accountOf,
  canCompactWhileIdle,
  idleCompactionDue,
  idleSince,
  modelNamed,
  optionValue,
  passedOnOf,
  settleEffort,
  startIn,
  summaryOf,
} from './state'
import { type SessionTurnsDependencies, makeSessionTurns, releaseHeld } from './turns/turns'
import { makeThreadMoves } from './turns/threadMoves'
import { Setups } from '../workspace/launches/setups'
import { localZone } from '../kit/time/slots'
import { type StandIn, isBack, standInOf } from './standIn'
import { stopProcesses, treeOfCommand } from '../kit/machine/stopping'
import { teamLeadOf } from './teamLead'
import { type OutputSoFar, addItem, keepAltharCall, moveToEnd, toolItem } from '../store/threads/threads'
import { sayWaiting, waitWords, workerNameFor } from './workerWaitWords'
import { ToolServer } from '../agents/tools/toolServer'
import { canUndoTask, recoverTurnUndo, undoConversation, undoTarget } from './turns/undo'
import { agentSaid, lostWords, startedAfreshWords, summarize, words } from '../store/words/words'
import { makeThreadPlace } from './threadPlace'
import { taskWorker } from '../store/plans/workerExecution'
import { awayWords, holdOn, WORKER_WAIT, type WorkerHold, type WorkerTaken } from '../store/plans/workerWait'

/**
 * What a start from what the thread kept (`startLast`) returns, started nothing, where the agent the person asked for
 * changed after it read it: it reads again. Never a session's id.
 */
const PICK_CHANGED = 'pick-changed'

/**
 * What a task's lead's start waits for, as Busy says (`gateStarts`): its worker has no room for it. An older release runs
 * another task, by its id where known; one that runs tasks side by side is at its own number (`full`), or updates.
 */
export interface WorkerHeld {
  readonly workerId: string
  readonly heldBy: string | null
  readonly full?: { readonly running: number; readonly atOnce: number } | 'updating'
}

/** A switch or a fresh session under way on a thread, and what the person picked for it meanwhile (`handovers`). */
interface Handing {
  /** The session on its way out, where there was one: what is picked shows on it while it still holds the thread. */
  readonly from: Running | undefined
  /** The agent taking the thread, and the model and effort it was asked to start on, where they were named. */
  readonly agentId: string
  readonly model: string | undefined
  readonly effort: string | undefined
  /** The lead the incoming session takes up before its first turn: its own agent's model or effort, or another agent back. */
  pick: Running['nextLead']
  /** What the incoming session took up as it took the thread. */
  adopted: Running['nextLead']
}

export class Sessions extends Context.Service<
  Sessions,
  {
    /** Starts an agent session on a task's thread, in the task's worktree. */
    start(input: {
      readonly threadId: string
      readonly agentId: string
      readonly model?: string
      /** How hard it thinks, where the agent offers a choice; the agent's own default without one. */
      readonly effort?: string
      /** The account it runs on, where the person picked one; else as `Limits.pick` says. */
      readonly accountId?: string
      /** Who it stands in for, where Althar started it in place of the lead the task was given (standIn.ts). */
      readonly standsIn?: StandIn
      /**
       * The person's own start, which nothing else waits on: where another run holds its task's worker, it waits for the
       * worker in the background, the thread saying for whom, and this answers at once, with no session id yet.
       */
      readonly waitsAside?: boolean
    }): Effect.Effect<string, SessionRunning | NotFound | UnknownAgent | SessionFailed | GitFailed | NoRoom | TaskRefused | Failure>
    /**
     * Starts the agent last on the thread again, on the model and effort it
     * had, for what waits in its queue: false, and nothing started, where no
     * agent has been on it.
     */
    startLast(
      threadId: string,
    ): Effect.Effect<boolean, SessionRunning | NotFound | UnknownAgent | SessionFailed | GitFailed | NoRoom | TaskRefused | Failure>
    /**
     * Tries the thread's last turn again, as the person asked, where it
     * failed (ADR-060): what they said in it goes again, with what waits
     * since, to the agent on the thread, started again where it went. False,
     * and nothing done, where neither a failed turn nor an ended session can be retried. `byPerson` where the person's
     * own client asked: only theirs lets go what was held for them (`held_for_person`); anyone else's, as the
     * coordinator's tool's, sends again what isn't theirs, and holds what is for them.
     */
    tryAgain(
      threadId: string,
      byPerson?: boolean,
    ): Effect.Effect<boolean, SessionRunning | NotFound | UnknownAgent | SessionFailed | GitFailed | NoRoom | TaskRefused | Failure>
    /** Whether Try again can act now: the same rule the window uses for its error's action. */
    retryable(threadId: string): Effect.Effect<boolean, SqlError.SqlError>
    /**
     * Whether Try again would send none of the person's words: the thread's latest turn failed, nothing it took is theirs,
     * and nothing of theirs waits, held or queued. All a socket may try again: what goes again at its press would count
     * as the person's word, at a time a socket chose.
     */
    retriesNothingOfTheirs(threadId: string): Effect.Effect<boolean, SqlError.SqlError>
    /** Serializes preparation and acceptance in arrival order, holding delivery until the whole burst is ready. */
    accepting<A, E, R>(threadId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R>
    /**
     * Whether a new message waits behind work already claimed on this thread
     * (`queued`) or is taken as the next turn (`now`). The window draws an
     * optimistic send from the same answer (`snapshot.accepting`).
     */
    placement(threadId: string): Effect.Effect<Accepting, SqlError.SqlError>
    /** Accepts input into the thread's queue, and delivers it when the session can take it. */
    send(input: {
      readonly envelope: CommandEnvelope
      readonly threadId: string
      readonly body: string
      readonly disposition?: Disposition
      /** Images the person sent with it, in the store already (`keepSent`): sent with its words in every turn that delivers it. */
      readonly images?: ReadonlyArray<InputImage>
      /** Files and folders the person sent with it, copied where the agent reads already (`keepFiles`): linked in every turn that delivers it. */
      readonly files?: ReadonlyArray<InputFile>
      /** Some of its words came from dictation: every turn that delivers it says so, so the agent reads past what was misheard. */
      readonly dictated?: boolean
      /** Comments on lines of the task's diff, each with the tree it was made on (decisions: desktop-app § Comments on the diff): the agent reads them after the words, the thread shows them with them. */
      readonly comments?: ReadonlyArray<KeptLineComment>
      readonly sender?: MessageSender
      readonly origin?: 'news' | 'system'
      /** Input Althar writes, such as findings to settle: delivered, but shown in the thread by what it came from, not as the person's message. */
      readonly quiet?: boolean
      /**
       * What Althar tells it that needs nothing done now, quiet: it starts no turn, and waits for no place among the agents at
       * work, but is noted, and read with the agent's next turn, whatever starts that.
       */
      readonly note?: boolean
      /** What the coordinator is told that starts one: told as its agent stops, another starts on it. The person's own words do. */
      readonly wakes?: boolean
      /** The question whose answer it tells, by its call, where the agent that asked has gone: a replay leaves the answer to it while it waits. */
      readonly answers?: string
    }): Effect.Effect<AcceptedInput, NotFound | Failure>
    /**
     * Notes what waits in a thread's queue for Althar's own turn there, so it starts none: its agent reads it with its next
     * turn. What the person said stays as it is. How many were noted.
     */
    noteQueued(threadId: string): Effect.Effect<number, unknown>
    /**
     * Asks the thread's agent to compact its context, with its own command
     * (`COMPACT`), as a turn of its own after what was said before it. It
     * never waits for a place among the agents at work: it is one call of the
     * agent's, and loads nothing here. Refused where no agent is on the thread.
     */
    compact(input: { readonly envelope: CommandEnvelope; readonly threadId: string }): Effect.Effect<void, NotFound | Failure>
    /**
     * Forgets the coordinator's conversation: its session ends (the turn it was
     * on cut short), what waits in its queue is withdrawn, and its items are
     * deleted, but for what is still open, so nothing of it can be read again
     * (`transcript`, read_thread, a handover's brief). The next message starts
     * a session afresh, briefed from the project's records. Refused for any
     * thread but a project's coordinator.
     */
    forget(input: { readonly envelope: CommandEnvelope; readonly threadId: string }): Effect.Effect<void, NotFound | Failure>
    /** Takes back a message still waiting its turn, by its thread item: the agent never reads it. One the agent has stays. */
    takeBack(input: {
      readonly envelope: CommandEnvelope
      readonly itemId: string
    }): Effect.Effect<void, NotFound | AlreadyDelivered | Failure>
    /** Undoes this delivered turn and the later conversation, restoring its worktrees and ending stale agent context. */
    undoTurn(input: {
      readonly envelope: CommandEnvelope
      readonly itemId: string
    }): Effect.Effect<UndoTurnResult, UndoRefused | NotFound | GitFailed | Failure>
    /** Changes the session's model; the session and its context carry on. */
    setModel(input: { readonly threadId: string; readonly model: string }): Effect.Effect<void, NoSession | ModelUnchanged | Failure>
    /** How hard the running session's agent thinks, from here on. */
    setEffort(input: { readonly threadId: string; readonly effort: string }): Effect.Effect<void, NoSession | EffortUnchanged | Failure>
    /**
     * The person's pick of the same agent's model or effort, as the picker makes it: recorded at once as who leads from the
     * next turn (`nextLead`, which the thread's session shows), and set on the agent in the background, once no turn runs, since
     * an agent answers one request at a time and one asked mid-turn waits for the turn to end. What it wouldn't take is said in
     * the thread, and the lead stays as it was. Where it merges with an earlier pick not yet set, the later of each wins.
     */
    chooseLead(input: {
      readonly threadId: string
      /** The agent it is a model or effort of, as the picker shows it: the one on the thread where not given. */
      readonly agentId?: string
      readonly model?: string
      readonly effort?: string
    }): Effect.Effect<'later' | 'same', NoSession | ModelUnchanged | Failure>
    /** Explicitly resumes retained input after a failed turn or a usage reset; an ordinary input-batch wake does not retry failures. */
    wake(threadId: string): Effect.Effect<void>
    kickGoal(threadId: string, revision: number, lead?: GoalLead): Effect.Effect<void>
    cancelGoalRound(threadId: string, turnId: string): Effect.Effect<void>
    readonly recoverGoals: Effect.Effect<void>
    /** Starts the startup snapshot once Runtime has installed turn gates, recording hooks and tools. */
    readonly recoverQueued: Effect.Effect<void>
    /**
     * Puts the thread's lead on another model, effort or agent from its next turn: never in the one it is in. Another agent
     * takes over as `switchAgent` hands over, with the work so far, when the next thing said to the thread is delivered; the
     * same agent's model and effort are set then. `later` where a session holds the thread and will change; `same` where it is on
     * that already; `none` where no session holds it, so the next one starts as asked.
     */
    changeLead(input: {
      readonly threadId: string
      readonly agentId: string
      readonly model?: string
      readonly effort?: string
    }): Effect.Effect<'later' | 'same' | 'none'>
    /**
     * The lead a session stands in for takes the thread back from its next turn (standIn.ts), where that session still leads
     * and stands in, and nothing was chosen for it since: whether it was queued.
     */
    giveBack(input: { readonly threadId: string; readonly sessionId: string }): Effect.Effect<boolean>
    /**
     * The person turned the agent off: every live session on it hands its thread, from its next turn, to where its work goes
     * now (Limits' `route`), as a lead the person changed does (`changeLead`), and the thread says so. A turn under way
     * finishes; none after it goes to the agent. Where nothing else can take the work, the session is left as it is.
     */
    leaveAgent(agentId: string): Effect.Effect<void>
    /** Hands the thread to another agent: a new session, briefed with the thread so far (ADR-005). */
    switchAgent(input: {
      readonly threadId: string
      readonly agentId: string
      readonly model?: string
      readonly effort?: string
      /** What the thread says of the switch, in place of who switched to whom: why it happened. */
      readonly said?: string
      /** What the loop dealt with by switching, for the workspace: an agent's usage limit, or a step gone quiet. */
      readonly about?: 'limit' | 'stall'
      /** The step attempt it hands on, for a stall: the new lead stands in until that is over (standIn.ts). */
      readonly attemptId?: string
      /** What the person said with it, and any images and files: the new agent's first turn, after its brief, and never the old one's. */
      readonly message?: {
        readonly envelope: CommandEnvelope
        readonly body: string
        readonly images?: ReadonlyArray<InputImage>
        readonly files?: ReadonlyArray<InputFile>
        /** Some of it was dictated. */
        readonly dictated?: boolean
        readonly comments?: ReadonlyArray<KeptLineComment>
        readonly sender?: MessageSender
        readonly origin?: 'news' | 'system'
      }
      /** The account it runs on, where the person picked one; else as `Limits.pick` says. */
      readonly accountId?: string
      /** The person switched, not Althar: the new agent's first turn is theirs, and goes on at once (ADR-037). */
      readonly byPerson?: boolean
    }): Effect.Effect<string, NotFound | UnknownAgent | SessionFailed | GitFailed | NoRoom | TaskRefused | Failure>
    /** Stops the turn running, if there is one, saying who stops it; the session waits for what comes next. */
    interrupt(threadId: string, by?: TurnStopper, background?: boolean): Effect.Effect<void, NoSession>
    /** Stops the thread's session, after ending its turn. */
    stop(threadId: string): Effect.Effect<void, NoSession>
    /** Stops a command the thread's session left running; it goes from the list. Nothing, where the session or the command is gone already. */
    stopBackground(threadId: string, id: string): Effect.Effect<void, AgentRequestFailed | AgentExited>
    /** Clears one that ended by itself from the list. */
    clearBackground(threadId: string, id: string): Effect.Effect<void>
    /** What one left running has printed, as far as it is read: the end of it. */
    backgroundOutput(threadId: string, id: string): Effect.Effect<{ readonly text: string; readonly dropped: number }, NotFound>
    /**
     * Runs `effect` while no agent is on the thread, and none can start on it
     * meanwhile: a finished task's folders go so (ADR-056). Null, and nothing
     * run, where one is on it.
     */
    quiet<A, E, R>(threadId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A | null, E, R>
    /** The session running on a thread, if there is one. */
    running(threadId: string): Effect.Effect<Option.Option<RunningSummary>>
    /**
     * A switch or a fresh session taking the thread over, from its start until the new session holds the thread, even where
     * the one going out has already let it go: who leads its first turn, as the switch asked and as picked meanwhile. A
     * model or effort chosen now (`chooseLead`) is that session's.
     */
    handingOver(
      threadId: string,
    ): Effect.Effect<Option.Option<{ readonly agentId: string; readonly model?: string; readonly effort?: string }>>
    /**
     * Decides something Althar does for the thread's session as one of its
     * own requests would be (ADR-013): by the rules, the coordinator or the
     * person, who sees it in the thread as any other. The session waits on it
     * as it would on its own.
     */
    askPermission(threadId: string, request: PermissionRequest): Effect.Effect<PermissionDecision, NoSession>
    /** What a command on a thread has printed so far, while it runs: its last lines, and how many came before them. */
    outputSoFar(threadId: string, itemId: string): Effect.Effect<Option.Option<OutputSoFar>>
    /**
     * Every session on a task's threads, its lead's or a step's, with whether
     * it is in a turn and whether something it left running still runs: what
     * counts toward the agents at work on this machine (workflow/busy/busy.ts). Never the
     * coordinator's.
     */
    readonly onTasks: Effect.Effect<
      ReadonlyArray<{
        readonly sessionId: string
        readonly threadId: string
        readonly taskId: string
        /** A task's reviewer, not its lead. */
        readonly reviewer: boolean
        /** One of its lead's helpers (ADR-087): a place of its own. */
        readonly helper: boolean
        /** Queued words can become a turn, rather than waiting for a failed delivery's retry or reset. */
        readonly acceptingTurns?: boolean
        readonly turnRunning: boolean
        readonly background: boolean
        /** The agent's process, where it runs as one: what its left running is a part of, and is read for CPU (workflow/busy/busy.ts). */
        readonly pid: number | null
      }>
    >
    /**
     * What a lead's or a reviewer's turns wait for before they are delivered:
     * a place among the agents at work on this machine (workflow/busy/busy.ts). `work`
     * delivers what the thread has queued; the gate runs it now, or once
     * there is a place.
     */
    /**
     * What happens as a lead's turn that delivers the person's own words
     * begins, before the agent reads them: after its task's plan, where each
     * of its worktrees stands is kept with the turn's delivery (workflow/runs/runs.ts; a
     * task is a conversation plus parts), so what the turn commits waits for
     * Ship. It is done once, and never fails the turn.
     */
    /**
     * What happens as any turn of a task's lead begins, before the agent
     * reads its prompt: what the person committed by hand since the lead's
     * last turn is held for Ship then (workflow/changes/changes.ts; a task is a conversation
     * plus parts), before the lead can commit on top of it. Never fails the
     * turn.
     */
    onLeadTurn(next: (lead: { readonly taskId: string; readonly threadId: string }) => Effect.Effect<void>): Effect.Effect<void>
    onPersonsTurn(
      next: (lead: {
        readonly taskId: string
        readonly threadId: string
        readonly sessionId: string
        readonly deliveryId: string
      }) => Effect.Effect<void>,
    ): Effect.Effect<void>
    /**
     * What a task's lead waits for before its session starts, once Busy says: the task the workspace's worker its task runs on
     * runs now, where it runs another (`WorkerHeld`), when the start returns no session ('') and the lead starts there once
     * the worker is free, with the agent it was asked for. Else what lets the worker go for others once the start ends,
     * however it ends.
     */
    gateStarts(
      gate: (lead: { readonly taskId: string; readonly threadId: string }) => Effect.Effect<Effect.Effect<void> | WorkerHeld>,
    ): Effect.Effect<void>
    /**
     * Lets an idle session go, as an idle coordinator's is: only where it is still the same session, between turns, with
     * nothing left running, no call of its own open and nothing waiting to be said to it, all looked at under the thread's
     * lock. What is said to it after starts it again. Whether it went.
     */
    retireIdle(threadId: string, sessionId: string): Effect.Effect<boolean>
    gateTurns(
      gate: (
        agent: {
          readonly taskId: string
          readonly threadId: string
          readonly sessionId: string
          readonly review: boolean
          /** One of a lead's helpers (ADR-087), by its thread: a place of its own. */
          readonly helper?: string
          /** Its first turn after the person started or switched to it: theirs, as what they say is. */
          readonly byPerson: boolean
        },
        work: (begun: Effect.Effect<void>) => Effect.Effect<void>,
      ) => Effect.Effect<boolean>,
    ): Effect.Effect<void>
    /**
     * Whether the thread's agent is still at work, though its turn has ended:
     * it left a command running, is in a call of its own, or spoke outside a
     * turn Althar sent a moment ago, as Claude Code does once something it
     * left running ends (workspace/launches/leftRunning.ts, `stillBusy`). False where no
     * session is.
     */
    busy(threadId: string): Effect.Effect<boolean>
    /**
     * Waits until the agent isn't (`idle`), or its session ends (`gone`), or
     * it is still at work once `within` has passed (`late`).
     */
    untilIdle(threadId: string, within: Duration.Duration): Effect.Effect<'idle' | 'gone' | 'late'>
    /**
     * The lead's folder moved (a worktree to Local, or back): what is said to it next starts a fresh session in the new
     * folder, handed the work so far. Nothing where no session is: the next starts there anyway.
     */
    moved(threadId: string, lead?: { readonly model?: string; readonly effort?: string }): Effect.Effect<void>
    /**
     * Holds the thread's turns while its task moves between the workspace and a worker, so none starts in the folder the move
     * brings back and closes: `turn` where one runs now (the move waits for it to end), `held` where it is held now, `none`
     * where no session holds the thread. What is said meanwhile waits; `moveDone` lets it go where the task is then.
     */
    holdForMove(threadId: string): Effect.Effect<'turn' | 'held' | 'none'>
    /** A move held for (`holdForMove`) is over, made or not: what waits is taken up, where the task is now. */
    moveDone(threadId: string): Effect.Effect<void>
    /** The project's code host moved, as Althar saw: its coordinator's copies are fetched again (DEV-324). */
    hostMoved(projectId: string): Effect.Effect<void>
  }
>()('@althar/runtime/Sessions') {
  static readonly layer: Layer.Layer<Sessions, never, Store | Reserve> = Layer.effect(
    Sessions,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const live = yield* Live
      const followUps = yield* FollowUps
      const policies = yield* Policies
      const permissions = yield* Permissions
      const questions = yield* Questions
      const failures = yield* Failures
      const accounts = yield* Accounts
      const limits = yield* Limits
      const planUsage = yield* PlanUsage
      // What Althar holds of each agent, its sign-in as checked and its models, read again after a start that failed (connectSession).
      const models = yield* Effect.serviceOption(Models)
      const installs = yield* Effect.serviceOption(Installs)
      const sessionsSql = yield* SqlClient.SqlClient
      /*
       * Claude Code's adapter says the plan's windows with the usage it streams:
       * kept for the account the session runs on, in a fiber of its own, so
       * the stream never waits on the store or the view.
       */
      /* The cost each session's agent last said, so the store is written only when it moves. */
      const costs = new Map<string, number>()
      /*
       * And the cost it says, a running total for the session (ACP's usage_update): kept on the session, as what was paid
       * per use (ADR-084).
       */
      const heardCost = (running: Running, event: SessionEvent) => {
        if (event._tag !== 'ContextUsage' || event.cost === undefined) return Effect.void
        const { amount, currency } = event.cost
        if (!Number.isFinite(amount) || amount < 0 || costs.get(running.sessionId) === amount) return Effect.void
        costs.set(running.sessionId, amount)
        return Effect.asVoid(
          Effect.forkIn(
            sessionsSql`UPDATE provider_sessions SET reported_cost = ${amount}, reported_currency = ${currency} WHERE id = ${running.sessionId}`.pipe(
              Effect.catchCause((cause) => Effect.logWarning('Could not keep what a session cost', cause)),
            ),
            sessionsScope,
          ),
        )
      }
      // What a session says of one of the person's servers, kept for Settings' tiles (agents/tools/mcpHealth.ts), under the agent the notice says keeps it.
      const heardServer = (event: SessionEvent) => {
        const server = event._tag === 'Notice' ? event.server : undefined
        if (event._tag !== 'Notice' || server === undefined) return Effect.void
        return Effect.gen(function* () {
          const io = yield* syncIo.pipe(Effect.provideService(RuntimeConfig, runtimeConfig))
          const why = [event.title, event.description ?? ''].filter((words) => words.trim() !== '').join(' ')
          if (io !== undefined) noteServerStatus(io, server.keeper, server.name, server.status, why)
        }).pipe(Effect.ignore)
      }
      /**
       * Where each of a task's several changes stands as its lead's turn starts (a task is a conversation plus parts, "Where
       * a turn's time goes": with several changes, its line says where its commits went). None for one change, or another
       * thread.
       */
      const changeHeads = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql<{ name: string; own: string | null; path: string }>`
            SELECT coalesce(w.name, w.branch) AS name, w.name AS own, w.path FROM threads t JOIN folders w ON w.task_id = t.task_id
            WHERE t.id = ${threadId} AND t.kind = 'task' AND w.access = 'write' AND w.reviewing IS NULL AND w.state = 'ready'
              AND w.branched_at IS NOT NULL
            ORDER BY w.created_at, w.rowid`
          // One change, though in several repositories, has nothing to tell apart.
          if (new Set(rows.map((row) => row.own ?? '')).size < 2) return undefined
          const heads = yield* Effect.forEach(rows, (row) =>
            git(row.path, 'rev-parse', 'HEAD').pipe(
              Effect.map((head) => ({ ...row, head })),
              Effect.orElseSucceed(() => undefined),
            ),
          )
          return heads.filter((one) => one !== undefined)
        }).pipe(Effect.orElseSucceed(() => undefined))

      const heardPlan = (running: Running, event: SessionEvent) => {
        const windows = event._tag === 'PlanWindows' ? event.windows : event._tag === 'ContextUsage' ? event.planWindows : undefined
        return Effect.andThen(
          Effect.andThen(heardServer(event), heardCost(running, event)),
          windows === undefined
            ? Effect.void
            : Effect.asVoid(Effect.forkIn(planUsage.heard(running.account.id, running.entry.definition.id, windows), sessionsScope)),
        )
      }
      const toolServer = yield* ToolServer
      // A call an agent made inside a tool of its own (OpenCode's `execute`) is kept on that tool's item in the thread.
      yield* toolServer.observe((called) =>
        keepAltharCall(
          { projectId: called.access.projectId as ProjectId, threadId: called.access.threadId, sessionId: called.access.sessionId },
          called,
        ).pipe(Effect.provideContext(context), Effect.ignore),
      )
      const setups = yield* Setups
      const runtimeConfig = yield* RuntimeConfig
      const reserve = yield* Reserve
      // A task's folder a worker kept while the workspace was away reaches the workspace's tools again by their port here.
      runtimeConfig.workers?.workspaceTools?.(toolServer.port)
      // Told each look for where what an agent left running answers, where a test watches them.
      const looked = runtimeConfig.serving ?? (() => undefined)
      const skillsConfig = runtimeConfig.skills
      const stopGrace = (yield* RuntimeConfig).stopGrace ?? Duration.seconds(10)
      // How long a task is under way after its last agent went or its lead's turn ended, before its card is read again (DEV-173).
      const betweenAgents = (yield* RuntimeConfig).betweenAgents ?? Duration.millis(BETWEEN_AGENTS_MS)
      const quietFor = (yield* RuntimeConfig).idle?.quiet ?? QUIET_FOR
      const wakeFor = (yield* RuntimeConfig).idle?.wake ?? WAKE_FOR
      const coordinatorIdle = Duration.toMillis(runtimeConfig.idle?.coordinator ?? Duration.minutes(30))
      // ACP reports context size, but not the provider's prompt-cache lifetime.
      const compactionIdle = Duration.toMillis(runtimeConfig.idle?.compaction ?? Duration.hours(1))
      const idleSweep = Duration.millis(Math.max(1, Math.min(coordinatorIdle, compactionIdle, 60_000)))
      const trailsFor = Duration.toMillis((yield* RuntimeConfig).idle?.trails ?? TRAILS_FOR)
      // The zone the person's local time is told in: the computer's, as its clock says now (kit/time/localTime.ts).
      const zoneOf = runtimeConfig.zone ?? localZone
      // Sessions live in a scope of their own, closed only after the finalizer below has stopped each one and recorded it.
      const sessionsScope = yield* Scope.fork(yield* Effect.scope, 'sequential')
      const threads = new Map<string, Running>()
      const threadMoves = makeThreadMoves(threads)
      // A flush that meets an idle retirement starts the last coordinator again once its lifecycle lock is free.
      const retired = new Set<string>()
      let wakeRetired: (threadId: string) => Effect.Effect<void> = () => Effect.void
      // What the person said as an agent stopped starts one again, once it has.
      let startOnWhatWasSaid: (threadId: string, since: number) => Effect.Effect<void> = () => Effect.void
      // Snapshot the old queue before callers can add new work. Only input never dispatched is replayable; an uncertain
      // delivery belongs to the person or its workflow. First stop intent makes Stop durable even if cancellation crashed, and
      // what waited as the thread was stopped says so itself (`stoppedIn`); what the person said after it, or after the
      // session's end, is for an agent all the same.
      const recoverable = sessionsSql<{ threadId: string; sessionId: string; inputId: string; projectId: ProjectId }>`
        SELECT t.id AS thread_id, s.id AS session_id, i.id AS input_id, t.project_id
        FROM threads t JOIN projects p ON p.id = t.project_id
        JOIN provider_sessions s ON s.id = (SELECT prior.id FROM provider_sessions prior WHERE prior.thread_id = t.id
          ORDER BY (SELECT max(f.sequence) FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = prior.id) DESC,
            prior.started_at DESC, prior.rowid DESC LIMIT 1)
        JOIN user_inputs i ON i.thread_id = t.id AND i.state = 'queued' AND i.held_for_person = 0
        WHERE t.kind IN ('coordinator', 'task') AND p.archived_at IS NULL
          AND t.waits_for_place IS NULL
          AND NOT EXISTS (SELECT 1 FROM helpers h WHERE h.thread_id = t.id)
          AND NOT EXISTS (SELECT 1 FROM tasks k WHERE k.id = t.task_id AND k.state = 'abandoned')
          AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.task_id AND r.state IN ('running', 'suspended'))
          AND NOT ${sessionsSql.unsafe(givenIn('i'))}
          AND NOT ${sessionsSql.unsafe(
            stoppedIn(
              'i',
              `(SELECT min(f.sequence) FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id)`,
            ),
          )}
          AND ((
            NOT EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id AND f.type = 'provider_session.stop_requested'
            AND (json_extract(f.payload, '$.state') <> 'completed' OR coalesce(json_extract(f.payload, '$.reason'), '') NOT IN ('shutdown', 'idle')))
            AND EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
              AND s.state IN ('completed', 'lost', 'failed') AND f.type = 'provider_session.' || s.state
              AND json_extract(f.payload, '$.reason') IN ('shutdown', 'idle', 'runtime_restarted')))
            OR (${sessionsSql.unsafe(startsIn('i'))}
              AND ${sessionsSql.unsafe(saidIn('i'))}
                > (SELECT min(f.sequence) FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
                  AND f.type IN ('provider_session.stop_requested', 'provider_session.completed', 'provider_session.lost', 'provider_session.failed'))))`
      const recovery = yield* recoverable.pipe(Effect.orDie)
      const recoveryInputs = new Set(recovery.map((one) => one.inputId))
      /* What any turn of a task's lead starts, once Changes says (onLeadTurn): until then, nothing. */
      let leadTurn = (_lead: { readonly taskId: string; readonly threadId: string }): Effect.Effect<void> => Effect.void
      /* What a lead's turn that delivers the person's words starts, once Runs says (onPersonsTurn): until then, nothing. */
      let personsTurn = (_lead: {
        readonly taskId: string
        readonly threadId: string
        readonly sessionId: string
        readonly deliveryId: string
      }): Effect.Effect<void> => Effect.void
      /* What a task's lead's session waits for before it starts, once Busy says (gateStarts): until then, nothing. */
      let startGate = (_lead: { readonly taskId: string; readonly threadId: string }): Effect.Effect<Effect.Effect<void> | WorkerHeld> =>
        Effect.succeed(Effect.void)
      /* Whether Busy gates leads' starts (`gateStarts`): another task's run on a lead's worker is then its to wait for. */
      let startsGated = false
      /* What a lead's or a reviewer's turns wait for, once Busy says (gateTurns): until then, nothing. */
      let gate = (
        _agent: {
          readonly taskId: string
          readonly threadId: string
          readonly sessionId: string
          readonly review: boolean
          readonly helper?: string
          readonly byPerson: boolean
        },
        work: (begun: Effect.Effect<void>) => Effect.Effect<void>,
      ) => Effect.as(work(Effect.void), true)
      const run = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      // A crash between file writes and the command receipt restores the saved originals before sessions can start.
      yield* run(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const pending = yield* sql<{ threadId: string }>`SELECT DISTINCT thread_id FROM turn_undo_recoveries WHERE state = 'prepared'`
          for (const row of pending)
            yield* recoverTurnUndo(row.threadId).pipe(
              Effect.catchCause((cause) => Effect.logError('An interrupted chat undo needs recovery', { threadId: row.threadId, cause })),
            )
        }),
      ).pipe(Effect.orDie)
      const inputBatches = makeInputBatches(sessionsScope, (threadId) =>
        Effect.gen(function* () {
          const running = threads.get(threadId)
          if (running === undefined || running.stopping) {
            if (retired.has(threadId)) yield* wakeRetired(threadId)
            return
          }
          const interrupting = yield* run(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              return (
                (yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND state = 'queued'
            AND disposition = 'interrupt_and_continue' LIMIT 1`).length > 0
              )
            }),
          ).pipe(Effect.orElseSucceed(() => false))
          // Said in the turn it is at, where its agent takes that, the turn goes on: held here, so no turn after it takes the
          // words meanwhile (turns/steering.ts). Otherwise, or where the agent didn't take them, it is stopped, to be told them.
          const steered = interrupting && running.turnRunning && (yield* run(steering.steer(running)))
          if (interrupting && running.turnRunning && !steered) {
            const sent = running.promptSent
            // Keep cancellation off the delivery path: an agent may not acknowledge it. Stop only this turn,
            // once its prompt has gone out, never a later turn that started while cancellation was waiting.
            yield* Effect.forkIn(
              (sent === null ? Effect.void : Deferred.await(sent)).pipe(
                Effect.timeoutOption(Duration.seconds(5)),
                Effect.andThen(
                  Effect.suspend(() =>
                    running.turnRunning && running.promptSent === sent ? Effect.ignore(running.agent.interrupt) : Effect.void,
                  ),
                ),
              ),
              sessionsScope,
            )
          }
          yield* Queue.offer(running.wake, undefined)
        }),
      )

      /** Tells watching clients what a session has left running, whole. */
      const toldBackground = (running: Running) =>
        live.publish({ _tag: 'Background', threadId: running.thread.threadId, background: [...running.background.values()].map(shownOf) })

      /** What one has printed: its file, where the agent says, else what came on its tool call. */
      const printedBy = (left: LeftRunning) => (left.outputPath !== null ? tailOf(left.outputPath) : Effect.succeed(left.printed))

      /** What its tool call printed before the agent said it left it running: in the turn still, or kept when the turn ended. */
      const printedBefore = (running: Running, itemId: string | undefined) =>
        itemId === undefined
          ? Effect.succeed('')
          : Option.match(Option.fromNullishOr(running.recording?.outputOf(itemId)), {
              onSome: (soFar) => Effect.succeed(soFar.text),
              onNone: () =>
                outputText(running.thread.threadId, itemId).pipe(
                  Effect.map((kept) => kept.text),
                  Effect.orElseSucceed(() => ''),
                ),
            })

      /** The processes a command it left running runs as, with all they started, while it runs (kit/machine/stopping.ts). */
      const treeOfLeft = (running: Running, left: LeftRunning) =>
        left.ended === null ? treeOfCommand(left.outputPath, running.connection.process?.pid) : Effect.succeed([])

      /** Stops what commands it left running run as; logs what wouldn't stop. */
      const stopTrees = (running: Running, trees: ReadonlyArray<ReadonlyArray<number>>) =>
        Effect.gen(function* () {
          const outlived = yield* stopProcesses(trees.flat())
          if (outlived.length > 0)
            yield* Effect.logWarning('What an agent left running would not stop', { pids: outlived }).pipe(
              Effect.annotateLogs({ thread: running.thread.threadId }),
            )
        })

      /**
       * The port one listens on, found from the processes it started: those
       * holding the file its output goes to (Claude Code), whose tree is its
       * own; else the agent's whole tree, where only one new port with no
       * other command left without an address is taken as it (`portFor`).
       * `known` is what the agent's tree listened on before the turn the
       * command began in, not when it was reported: Codex reports one after
       * the turn, by when a quiet server is already listening.
       */
      const listeningPort = (running: Running, left: LeftRunning, known: ReadonlySet<number>) =>
        Effect.gen(function* () {
          const held = left.outputPath === null ? [] : yield* holding(left.outputPath)
          const agent = running.connection.process?.pid
          const roots = held.length > 0 ? held : agent === undefined ? [] : [agent]
          const seen = yield* portsSeenBelow(roots)
          // Taken after the lookup, which others ran at the same time: a port is claimed by one only.
          const others = [...running.background.values()].filter((other) => other !== left)
          const claimed = new Set(others.flatMap((other) => (other.url === null ? [] : [Number(new URL(other.url).port)])))
          const rivals = others.filter((other) => other.ended === null && other.url === null).length
          const own = held.length > 0
          const port = portFor({ found: seen.ports, claimed, own, known, rivals })
          looked({
            kind: 'look',
            at: yield* Clock.currentTimeMillis,
            id: left.id,
            outputPath: left.outputPath,
            held,
            seen,
            known: [...known],
            claimed: [...claimed],
            rivals,
            own,
            port,
          })
          return port
        })

      /**
       * Reads where the agent's tree listens as its turn begins. The turn waits
       * for it, a moment, before the prompt goes: a server it starts must not
       * be in what listened before. Bounded, for a lookup that hangs.
       */
      const notingListening = (running: Running) =>
        Effect.gen(function* () {
          const agent = running.connection.process?.pid
          // Each listing as it is read, so one that runs out of time still says what it had.
          const parts: Array<PortsPart> = []
          const seen =
            agent === undefined
              ? Option.none()
              : yield* portsSeenBelow([agent], undefined, (part) => void parts.push(part)).pipe(Effect.timeoutOption(BASELINE_WITHIN))
          looked({
            kind: 'before',
            at: yield* Clock.currentTimeMillis,
            agent: agent ?? null,
            seen: Option.getOrNull(seen),
            parts,
          })
          const ports = Option.match(seen, { onNone: () => [], onSome: (one) => one.ports })
          const before = yield* Deferred.make<ReadonlySet<number>>()
          yield* Deferred.succeed(before, new Set(ports))
          running.listeningBefore = before
        })

      /**
       * Reads what one prints, now and then, and where its processes listen,
       * until what it prints says where it answers, it ends, or ten minutes
       * go by. An address from a port stands until its output says another.
       */
      const watchServing = (running: Running, id: string, before: Deferred.Deferred<ReadonlySet<number>>) =>
        Effect.gen(function* () {
          const known = yield* Deferred.await(before)
          // Why it stops looking, for whoever watches the looks (`RuntimeOptions.serving`).
          const stopped = (why: 'gone or ended' | 'found in its output' | 'out of tries') =>
            Effect.map(Clock.currentTimeMillis, (at) => looked({ kind: 'stopped', at, id, why }))
          for (let tries = 0; tries < SERVING_TRIES; tries += 1) {
            const left = running.background.get(id)
            if (left === undefined || left.ended !== null) return yield* stopped('gone or ended')
            const printed = yield* printedBy(left)
            const port =
              left.url === null && servingAt(printed) === null && tries % PORTS_EVERY === PORTS_EVERY - 1
                ? yield* listeningPort(running, left, known)
                : null
            const now = running.background.get(id)
            if (now === undefined || now.ended !== null) return yield* stopped('gone or ended')
            const found = addressOf(now, printed, port)
            if (found !== null) {
              now.url = found.url
              now.inferred = found.inferred
              yield* toldBackground(running)
              if (!found.inferred) return yield* stopped('found in its output')
            }
            yield* Effect.sleep(SERVING_EVERY)
          }
          yield* stopped('out of tries')
        })

      /** Keeps what the agent says of what it left running, from an event it streamed, in a turn or between. */
      const heardBackground = (running: Running, event: SessionEvent) =>
        run(
          Effect.gen(function* () {
            switch (event._tag) {
              case 'BackgroundStarted': {
                // The thread has its tool call already: the agent says what it left running once the call is made.
                const item = event.toolCallId === undefined ? undefined : yield* toolItem(running.sessionId, event.toolCallId)
                running.background.set(event.id, {
                  id: event.id,
                  command: commandOfCall(item?.content, event.name),
                  name: event.name,
                  toolCallId: event.toolCallId ?? null,
                  outputPath: event.outputPath ?? null,
                  printed: yield* printedBefore(running, item?.id),
                  url: null,
                  inferred: false,
                  startedAt: yield* timestamp,
                  ended: null,
                })
                // Left running, its call is no longer one the agent has open.
                if (event.toolCallId !== undefined) running.callsOpen.delete(event.toolCallId)
                yield* toldBackground(running)
                yield* Effect.forkIn(watchServing(running, event.id, running.listeningBefore), running.scope)
                return
              }
              case 'ToolCallUpdate': {
                const more = event.terminal?.output
                if (more === undefined) return
                for (const left of running.background.values())
                  if (left.toolCallId === event.toolCallId) left.printed = printedMore(left.printed, more)
                return
              }
              case 'BackgroundOutput': {
                const left = running.background.get(event.id)
                if (left !== undefined) left.outputPath = event.outputPath
                return
              }
              case 'BackgroundEnded': {
                const left = running.background.get(event.id)
                if (left === undefined) return
                // Claude Code may start a turn of its own now (ADR-022).
                running.workedAt = yield* Clock.currentTimeMillis
                if (!running.turnRunning && event.end !== 'stopped') running.wakeAt = running.workedAt
                // Stopped, it goes, whoever stopped it. Ended by itself, it stays, to say how.
                if (event.end === 'stopped') running.background.delete(event.id)
                else {
                  const code = exitCodeIn(yield* printedBy(left)) ?? (event.end === 'completed' ? 0 : null)
                  left.ended = { at: yield* timestamp, code }
                }
                return yield* toldBackground(running)
              }
              default:
                return
            }
          }),
        ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep what an agent left running', cause)))

      /**
       * Keeps that the agent is at work outside a turn Althar sent, from an
       * event it streamed between turns: it speaks, or makes a call and has
       * not finished it. Nothing says when such a turn ends, so it is taken
       * as over once the agent has said nothing for a while (`stillBusy`).
       * What it says just after its turn ended is that turn's last words,
       * heard late (`TRAILS_FOR`): no more work, unless it begins a call.
       */
      const heardWork = (running: Running, event: SessionEvent) =>
        Effect.gen(function* () {
          let begins = false
          switch (event._tag) {
            case 'AgentMessage':
            case 'AgentContent':
            case 'AgentThought':
            case 'Plan':
              break
            case 'ToolCall':
              begins = event.status === 'pending' || event.status === 'in_progress'
              if (begins) running.callsOpen.add(event.toolCallId)
              else running.callsOpen.delete(event.toolCallId)
              break
            case 'ToolCallUpdate':
              if (event.status === 'completed' || event.status === 'failed') running.callsOpen.delete(event.toolCallId)
              // What a command it left running prints isn't the agent at work.
              if ([...running.background.values()].some((left) => left.toolCallId === event.toolCallId)) return
              break
            default:
              return
          }
          const now = yield* Clock.currentTimeMillis
          // Heard before its turn is recorded as ended, or just after, it is still the turn's.
          if (!begins && (running.turnRunning || (running.turnEndedAt !== null && now - running.turnEndedAt < trailsFor))) return
          running.workedAt = now
          running.wakeAt = null
        })

      /** No agent starts, and nothing is said to one, in a project removed from Althar: a window that hadn't heard yet is told it's gone. */
      const inLiveProject = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [removed] = yield* sql<{ projectId: string }>`
            SELECT p.id AS project_id FROM threads t JOIN projects p ON p.id = t.project_id
            WHERE t.id = ${threadId} AND p.archived_at IS NOT NULL`
          if (removed !== undefined) return yield* new NotFound({ kind: 'project', id: removed.projectId })
        })

      /** An abandoned task has no agent on it until it is reopened. */
      const notAbandoned = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [abandoned] = yield* sql<{ taskId: string }>`
            SELECT k.id AS task_id FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ${threadId} AND k.state = 'abandoned'`
          if (abandoned !== undefined) return yield* new TaskRefused({ taskId: abandoned.taskId, why: 'abandoned' })
        })

      const loadThread = (
        threadId: string,
        { restoreFolders = true, reuseCoordinatorCopies = false }: { restoreFolders?: boolean; reuseCoordinatorCopies?: boolean } = {},
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [kind] = yield* sql<{ kind: string; projectId: ProjectId; projectName: string }>`
            SELECT t.kind, t.project_id, p.name AS project_name FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.id = ${threadId}`
          // A review after a merge reads a copy at the merged head, beside the task's folder: whether that folder is here or not.
          const merged = kind?.kind === 'step' ? yield* mergedReviewOf(threadId) : undefined
          if (merged !== undefined) return merged
          // A helper works in the worktree of the change it was handed, not a reviewer's copy.
          const helped = kind?.kind === 'step' ? yield* helperThreadOf(threadId) : undefined
          if (helped !== undefined) return helped
          // A finished task's folder that was removed comes back before an agent starts in it, and is set up again (ADR-056); so
          // does a Local task's, of a project brought back, whose checkout went back as the project was removed (DEV-108).
          if (restoreFolders && kind !== undefined && kind.kind !== 'coordinator') {
            const back = yield* foldersBackFor(threadId, instance.systemId)
            if (back !== null) yield* setups.begin(back)
          }
          if (kind?.kind === 'coordinator')
            return {
              role: 'coordinator',
              threadId,
              projectId: kind.projectId,
              projectName: kind.projectName,
              folder: yield* freshCopies(kind.projectId, reuseCoordinatorCopies),
            } satisfies ThreadContext as ThreadContext
          // The task's repositories, each in its worktree here, the first first.
          const repositories = yield* sql<TaskRepository>`
            SELECT b.display_name AS name, b.role, w.path AS worktree, w.branch, w.branched_at IS NOT NULL AS branched, w.base_ref,
              w.base_commit, coalesce(b.default_base_ref, w.base_ref) AS default_branch, w.toward, b.folder AS within,
              w.kind IS 'checkout' AS local, w.name AS change
            FROM threads t
            JOIN folders w ON w.task_id = t.task_id AND w.device_id = ${instance.deviceId} AND w.state = 'ready'
            JOIN repository_bindings b ON b.id = w.binding_id
            WHERE t.id = ${threadId}
            ORDER BY b.created_at, b.rowid`
          const [task] = yield* sql<{ projectId: ProjectId; taskId: string; title: string; description: string; request: string | null }>`
            SELECT t.project_id, t.task_id, k.title, k.description, k.request FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ${threadId}`
          const [first] = repositories
          if (task === undefined || first === undefined)
            return yield* new NotFound({ kind: 'task thread with a ready worktree', id: threadId })
          // A reviewer reads a throwaway copy of each of the lead's worktrees, not the worktrees themselves.
          if (kind?.kind === 'step') {
            // Its change starts where the copy meets the branch the work goes into now, as its pull request's diff does (DEV-311).
            const copies = yield* Effect.forEach(repositories, (repository) =>
              Effect.gen(function* () {
                const worktree = reviewCopyOf(repository.worktree)
                const target = yield* targetRefOf(worktree, repository)
                return { ...repository, worktree, baseCommit: yield* reviewBaseOf(worktree, target, repository.baseCommit) }
              }),
            )
            const copied = { role: 'reviewer' as const, threadId, ...task, repositories: copies, cwd: startIn(copies), leads: repositories }
            return copied satisfies ThreadContext as ThreadContext
          }
          return {
            role: 'task',
            threadId,
            ...task,
            worktree: first.worktree,
            branch: first.branch,
            baseRef: first.baseRef,
            baseCommit: first.baseCommit,
            defaultBranch: first.defaultBranch,
            repositories,
            cwd: startIn(repositories),
            ...(yield* reviewingOf(task.taskId)),
          } satisfies ThreadContext as ThreadContext
        })

      /**
       * The thread of a review after a merge, where it is one (workflow/reviews/mergeReviews.ts): its copy is at the merged head, and the change is
       * what merged since what the last review read. Undefined for any other thread.
       */
      const mergedReviewOf = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [review] = yield* sql<{ number: number | null; base: string | null; url: string; bringsBack: string | null }>`
            SELECT r.number, r.base, r.url, json_extract(r.reviewer, '$.bringsBack') AS brings_back
            FROM threads t JOIN merge_reviews r ON r.task_id = t.task_id
            WHERE t.id = ${threadId} AND t.kind = 'step' AND t.node_key = ${MERGE_REVIEW} AND r.state IN ('running', 'owed')
            ORDER BY r.state = 'running' DESC, r.updated_at DESC LIMIT 1`
          if (review === undefined) return undefined
          const repositories = yield* sql<TaskRepository>`
            SELECT b.display_name AS name, b.role, w.path AS worktree, w.branch, w.branched_at IS NOT NULL AS branched, w.base_ref,
              w.base_commit, coalesce(b.default_base_ref, w.base_ref) AS default_branch, w.toward, b.folder AS within,
              w.kind IS 'checkout' AS local
            FROM threads t
            JOIN folders w ON w.task_id = t.task_id AND w.device_id = ${instance.deviceId}
            JOIN repository_bindings b ON b.id = w.binding_id
            LEFT JOIN repository_changes c ON c.folder_id = w.id AND c.pull_request_url = ${review.url}
            WHERE t.id = ${threadId}
            ORDER BY c.id IS NULL, b.created_at, b.rowid LIMIT 1`
          const [task] = yield* sql<{ projectId: ProjectId; taskId: string; title: string; description: string; request: string | null }>`
            SELECT t.project_id, t.task_id, k.title, k.description, k.request FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ${threadId}`
          const [first] = repositories
          if (task === undefined || first === undefined) return yield* new NotFound({ kind: 'review after a merge', id: threadId })
          const copies = [{ ...first, worktree: mergeCopyOf(first.worktree, review.number), baseCommit: review.base ?? first.baseCommit }]
          return {
            role: 'reviewer',
            merged: {
              url: review.url,
              words: review.number === null ? 'the pull request' : `#${review.number}`,
              bringsBack: review.bringsBack === 'all' ? 'all' : 'major',
            },
            threadId,
            ...task,
            repositories: copies,
            cwd: startIn(copies),
          } satisfies ThreadContext as ThreadContext
        })

      /** A helper's thread, as its session reads it: its task, its change's worktree, and what it was asked. */
      const helperThreadOf = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [helper] = yield* sql<{
            name: string
            brief: string
            folderId: string | null
            copyPath: string | null
            writes: number
          }>`SELECT name, brief, folder_id, copy_path, writes FROM helpers WHERE thread_id = ${threadId}`
          if (helper === undefined) return undefined
          const repositories = yield* sql<TaskRepository>`
            SELECT b.display_name AS name, b.role, w.path AS worktree, w.branch, w.branched_at IS NOT NULL AS branched, w.base_ref,
              w.base_commit, coalesce(b.default_base_ref, w.base_ref) AS default_branch, w.toward, b.folder AS within,
              w.kind IS 'checkout' AS local, w.name AS change
            FROM threads t JOIN folders w ON w.task_id = t.task_id AND w.device_id = ${instance.deviceId} AND w.state = 'ready'
              AND w.access = 'write'
            JOIN repository_bindings b ON b.id = w.binding_id
            WHERE t.id = ${threadId} AND (${helper.folderId} IS NULL OR w.id = ${helper.folderId})
            ORDER BY b.created_at, b.rowid LIMIT 1`
          const [task] = yield* sql<{ projectId: ProjectId; taskId: string; title: string; description: string; request: string | null }>`
            SELECT t.project_id, t.task_id, k.title, k.description, k.request FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ${threadId}`
          const [found] = repositories
          if (task === undefined || found === undefined) return yield* new NotFound({ kind: 'helper with a ready worktree', id: threadId })
          // One given no change works in a copy of its own, its only folder (ADR-087, task 6).
          const first = helper.copyPath === null ? found : { ...found, worktree: helper.copyPath }
          return {
            role: 'task',
            threadId,
            ...task,
            worktree: first.worktree,
            branch: first.branch,
            baseRef: first.baseRef,
            baseCommit: first.baseCommit,
            defaultBranch: first.defaultBranch,
            repositories: helper.copyPath === null ? repositories : [first],
            cwd: first.worktree,
            review: null,
            trust: null,
            helper: {
              name: helper.name,
              brief: helper.brief,
              change: first.change ?? null,
              ...(helper.copyPath === null ? {} : { copy: true, copyOf: found.worktree, writes: helper.writes === 1 }),
            },
          } satisfies ThreadContext as ThreadContext
        })

      const sessionFact = (thread: ThreadContext, sessionId: string, revision: number, type: string, payload: unknown = {}) =>
        fact({
          projectId: thread.projectId,
          aggregateType: 'provider_session',
          aggregateId: sessionId,
          revision,
          type,
          payload,
          actorId: instance.systemId,
        })

      /** Records a new session, still starting, on the account it runs on. */
      /** A session, starting; on the model asked for, so it is named by it from the first. */
      /** `standsIn`: who it stands in for, where a usage limit handed it the thread (standIn.ts). */
      const createSession = (thread: ThreadContext, agentId: string, account: Account, model?: string, standsIn?: StandIn) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const sessionId = yield* newId(Ids.providerSession)
          yield* sql.withTransaction(
            Effect.gen(function* () {
              // Checked where the session is written: a removal is a transaction too, so it either sees this session and
              // stops it, or came first and this one never starts.
              yield* inLiveProject(thread.threadId)
              yield* sql`INSERT INTO provider_sessions ${sql.insert({
                id: sessionId,
                projectId: thread.projectId,
                threadId: thread.threadId,
                agentId,
                accountId: account.id,
                controllerGeneration: 1,
                state: 'starting',
                ...(model === undefined ? {} : { model }),
                startedAt: yield* timestamp,
              })}`
              yield* sessionFact(thread, sessionId, 1, 'provider_session.starting', {
                agentId,
                accountId: account.id,
                // On the given lead's own agent, a lead given no model of its own has none to go back to: it doesn't stand in.
                ...(standsIn === undefined || (standsIn.agentId === agentId && standsIn.model === null) ? {} : { standsIn }),
              })
            }),
          )
          return sessionId
        })

      /**
       * The images sent with each input, from the store, in order, for an
       * agent that takes images; and how many of each it doesn't get: all of
       * them where it doesn't take images, else any no longer kept.
       */
      const imagesFor = (inputIds: ReadonlyArray<string>, takes: boolean) =>
        Effect.gen(function* () {
          const images = new Map<string, Array<{ readonly data: string; readonly mimeType: string }>>()
          const withheld = new Map<string, number>()
          if (inputIds.length === 0) return { images, withheld }
          const sql = yield* SqlClient.SqlClient
          const artifacts = yield* Artifacts
          const rows = yield* sql<{ userInputId: string; sha256: string; mediaType: string }>`
            SELECT ii.user_input_id, a.sha256, a.media_type
            FROM user_input_images ii JOIN artifacts a ON a.id = ii.artifact_id
            WHERE ii.user_input_id IN ${sql.in(inputIds)} ORDER BY ii.user_input_id, ii.position`
          for (const row of rows) {
            const bytes = takes ? yield* artifacts.read(row.sha256) : null
            if (bytes === null) withheld.set(row.userInputId, (withheld.get(row.userInputId) ?? 0) + 1)
            else
              images.set(row.userInputId, [
                ...(images.get(row.userInputId) ?? []),
                { data: Buffer.from(bytes).toString('base64'), mimeType: row.mediaType },
              ])
          }
          return { images, withheld }
        })

      /**
       * The images and files the person sent with what a task was asked for,
       * in their messages to the coordinator, for the turn that gives its lead
       * its brief: the images as `imagesFor` reads them, the files copied
       * where the lead reads; and how many of each it doesn't get.
       */
      const sentWithRequest = (thread: TaskThread, takes: boolean) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const ids = (yield* sql<{ userInputId: string }>`
            SELECT user_input_id FROM task_request_inputs WHERE task_id = ${thread.taskId} ORDER BY position`).map((row) => row.userInputId)
          const sent = yield* imagesFor(ids, takes)
          const images = ids.flatMap((id) => sent.images.get(id) ?? [])
          const withheld = ids.reduce((sum, id) => sum + (sent.withheld.get(id) ?? 0), 0)
          const { files, gone } = yield* requestFilesForTurn(thread.threadId, thread.taskId)
          return { images, files, withheld, gone }
        })

      /**
       * The thread shows what a turn gives the agent where the agent reads it,
       * in the order it reads it: once the turn before has ended, not where
       * it was sent. What the person said moves to the end of the thread,
       * unless nothing but what comes after it in this turn follows it
       * already; what the coordinator passed on is said now (a lead mid-turn
       * reads it only once that turn ends, and one that isn't running only
       * once one starts). What an earlier turn gave an agent stays where that
       * one read it.
       */
      const shownWhereRead = (
        running: Running,
        deliveryId: string,
        inputs: ReadonlyArray<{ readonly id: string; readonly body: string; readonly given: number }>,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const { thread } = running
          const fresh = inputs.filter((input) => input.given === 0)
          if (fresh.length === 0) return
          const shown = yield* sql<{ id: string; userInputId: string }>`
            SELECT id, user_input_id FROM thread_items
            WHERE thread_id = ${thread.threadId} AND user_input_id IN ${sql.in(fresh.map((input) => input.id))}`
          const itemsOf = (input: { readonly id: string }) => shown.filter((item) => item.userInputId === input.id).map((item) => item.id)
          for (const [index, input] of fresh.entries()) {
            // What the coordinator passed on, by the words it is passed on with: Althar writes the input for it, as for every quiet one.
            const relayed = passedOnOf(input.body)
            if (relayed !== undefined)
              yield* addItem(
                { projectId: thread.projectId, threadId: thread.threadId, sessionId: running.sessionId, deliveryId },
                'notice',
                {
                  source: 'runtime',
                  severity: 'info',
                  title: `From ${relayed.from}:`,
                  description: relayed.words,
                  role: 'relayed',
                },
              )
            for (const itemId of itemsOf(input))
              yield* moveToEnd(thread.projectId, thread.threadId, itemId, fresh.slice(index + 1).flatMap(itemsOf))
          }
        })

      /** Whether anything waits in the thread's queue. */
      const inputWaiting = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [waiting] = yield* sql<{
            one: number
          }>`SELECT 1 AS one FROM user_inputs WHERE thread_id = ${threadId} AND state = 'queued' LIMIT 1`
          return waiting !== undefined
        })

      /** What the thread says as the lead a session stood in for takes it back from it. */
      const backSaid = (standsIn: StandIn, standIn: Running) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [on] = yield* sql<{ model: string | null }>`SELECT model FROM provider_sessions WHERE id = ${standIn.sessionId}`
          return backWords({
            given: yield* limits.named(standsIn.agentId, standsIn.model, standsIn.accountId),
            standIn: yield* limits.named(standIn.entry.definition.id, on?.model ?? null, standIn.account.id),
            ...(standsIn.why === undefined ? {} : { why: standsIn.why }),
          })
        }).pipe(Effect.orElseSucceed(() => undefined))

      /** Pending intent has a feed revision of its own; it never changes what the agent has actually accepted. */
      const setLeadChoice = (
        running: Running,
        next: Running['nextLead'],
        options?: {
          readonly after?: NonNullable<Running['nextLead']>
          readonly choice?: { readonly agentId: string; readonly model: string | null; readonly effort: string | null }
          /** The agent accepted or refused this choice; clearing for a takeover has not resolved it yet. */
          readonly resolved?: true
          readonly onlyIfEmpty?: true
          readonly goalRevision?: number
        },
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql.withTransaction(
            Effect.gen(function* () {
              if (running.stopping || threads.get(running.thread.threadId) !== running) return false
              if (options?.after !== undefined && running.nextLead !== options.after) return false
              if (options?.onlyIfEmpty === true && running.nextLead !== undefined) return false
              if (options?.goalRevision !== undefined && (yield* runnableGoal(running.thread.threadId))?.revision !== options.goalRevision)
                return false
              if (options?.choice === undefined && options?.resolved !== true && running.nextLead === next) return true
              const [session] = yield* sql<{ revision: number }>`SELECT revision FROM provider_sessions WHERE id = ${running.sessionId}`
              if (session === undefined) return yield* new NoSession({ threadId: running.thread.threadId })
              const revision = yield* bumpRevision('provider_sessions', running.sessionId, session.revision)
              yield* sessionFact(running.thread, running.sessionId, revision, 'provider_session.lead_choice_changed', {
                nextLead: next ?? null,
                ...(options?.choice === undefined ? {} : { choice: options.choice }),
                ...(options?.resolved === true ? { resolved: true } : {}),
              })
              if (running.thread.role !== 'coordinator') yield* touchTask(running.thread.taskId)
              running.nextLead = next
              return true
            }),
          )
        })

      /**
       * The same agent on another model or effort, set between turns as the composer sets them. One it won't take stays as it is,
       * said with why. Held under `leadLock` by whoever calls it, so two settings never cross.
       */
      const settleLead = (running: Running, next: { readonly model?: string; readonly effort?: string }) =>
        Effect.gen(function* () {
          running.settingLead = true
          const sql = yield* SqlClient.SqlClient
          const { threadId } = running.thread
          const [now] = yield* sql<{ model: string | null; effort: string | null }>`
              SELECT model, effort FROM provider_sessions WHERE id = ${running.sessionId}`
          const refused = (what: string, why: string) =>
            addItem({ projectId: running.thread.projectId, threadId, sessionId: running.sessionId }, 'notice', {
              source: 'runtime',
              severity: 'warning',
              title: `${running.entry.definition.name} stays on ${what} as it is: ${why}`,
            })
          const because = (error: { readonly _tag: string; readonly summary?: string }) =>
            error._tag === 'ModelUnchanged' || error._tag === 'EffortUnchanged'
              ? (error.summary ?? 'it wouldn’t change.')
              : 'it wouldn’t change.'
          if (next.model !== undefined && next.model !== now?.model)
            yield* setModel({ threadId, model: next.model }).pipe(Effect.catch((error) => refused('its model', because(error))))
          if (next.effort !== undefined && next.effort !== now?.effort)
            yield* setEffort({ threadId, effort: next.effort }).pipe(Effect.catch((error) => refused('its effort', because(error))))
        }).pipe(
          Effect.ensuring(
            Effect.sync(() => {
              running.settingLead = false
            }),
          ),
        )

      /**
       * Where a switch or a fresh session takes a thread, from the moment it begins until the new session holds it: the model
       * or effort the person picks meanwhile is that session's (`pick`), whatever happens to the one on its way out, which may
       * already be stopping or gone. The new session takes it up as it takes the thread (`adopting`), before its first turn.
       */
      const handovers = new Map<string, Handing>()

      /** A switch or a fresh session begins: from here what is picked is the incoming one's, starting from `seed`. */
      const handing = (
        threadId: string,
        from: Running | undefined,
        to: { readonly agentId: string; readonly model: string | undefined; readonly effort: string | undefined },
        seed: Running['nextLead'],
      ): Handing => {
        const holder: Handing = { from, ...to, pick: seed, adopted: undefined }
        handovers.set(threadId, holder)
        return holder
      }

      /** Done with, the switch made or given up: what is picked from here goes to whoever holds the thread. */
      const handed = (threadId: string, holder: Handing) => {
        if (handovers.get(threadId) === holder) handovers.delete(threadId)
      }

      /** The incoming session takes the thread with what was picked while it started, as the lead for its first turn. */
      const adopting = (holder: Handing) => (running: Running) => {
        handed(running.thread.threadId, holder)
        holder.adopted = holder.pick
        running.nextLead = holder.pick
        running.adoptedLead = holder.pick !== undefined
      }

      /** What the session that took the thread was given as its lead, said on it, unless it has taken it up already. */
      const adopted = (threadId: string, holder: Handing) =>
        Effect.suspend(() => {
          const pick = holder.adopted
          const running = threads.get(threadId)
          if (pick === undefined || running === undefined) return Effect.void
          return setLeadChoice(running, pick, {
            after: pick,
            choice: { agentId: pick.agentId, model: pick.model ?? null, effort: pick.effort ?? null },
          }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not say the lead a new session took up', cause)))
        })

      /**
       * A switch that couldn't be made, its session carrying on: a pick of its own agent stays its lead, set between turns; one
       * of the agent that didn't start goes with it.
       */
      const handedBack = (previous: Running, holder: Handing) =>
        Effect.suspend(() => {
          handed(previous.thread.threadId, holder)
          const pick = holder.pick
          if (pick === undefined || previous.stopping || threads.get(previous.thread.threadId) !== previous) return Effect.void
          const kept =
            pick.agentId === previous.entry.definition.id
              ? Effect.andThen(
                  setLeadChoice(previous, pick, {
                    choice: { agentId: pick.agentId, model: pick.model ?? null, effort: pick.effort ?? null },
                  }),
                  Effect.forkIn(run(applyLead(previous)), sessionsScope),
                )
              : previous.nextLead === pick
                ? setLeadChoice(previous, undefined, { after: pick, resolved: true })
                : Effect.void
          return Effect.ignore(kept)
        })

      /**
       * A pick while a switch or a fresh session takes the thread over: the incoming session's lead for its first turn, of its
       * own agent unless the picker named another (the agent going out, picked back, takes the thread again after). Shown on
       * the session going out while it still holds the thread.
       */
      const chooseHanded = (
        input: { readonly threadId: string; readonly agentId?: string; readonly model?: string; readonly effort?: string },
        holder: Handing,
      ) =>
        Effect.gen(function* () {
          const agentId = input.agentId ?? holder.pick?.agentId ?? holder.agentId
          const before = holder.pick?.agentId === agentId ? holder.pick : undefined
          const model = input.model ?? before?.model
          const effort = input.effort ?? before?.effort
          yield* checkLeadPick(input.threadId, agentId, model)
          const pick = { agentId, ...(model === undefined ? {} : { model }), ...(effort === undefined ? {} : { effort }) }
          holder.pick = pick
          const { from } = holder
          if (from !== undefined && !from.stopping && threads.get(from.thread.threadId) === from)
            yield* setLeadChoice(from, pick, { choice: { agentId, model: model ?? null, effort: effort ?? null } }).pipe(
              Effect.catchCause((cause) => Effect.logWarning('Could not say a lead picked while a session takes over', cause)),
            )
          return 'later' as const
        })

      /**
       * What the person chose of the same agent's model or effort is set on the agent, where nothing runs: the lead taken up as
       * chosen, whatever was chosen since while it was being set. A turn at work waits: it is set when the turn ends, or
       * between turns as what is said next is delivered (`deliver`).
       */
      const applyLead = (running: Running): Effect.Effect<void, never, Store> =>
        running.leadLock
          .withPermits(1)(
            Effect.gen(function* () {
              // Read under the lock, as what was chosen last: a turn that began, or was being delivered, while this waited has it.
              for (;;) {
                // Being handed to another session, what was chosen is that one's (`handovers`), never set on this one on its way out.
                if (
                  running.turnRunning ||
                  running.leadHeld ||
                  running.stopping ||
                  running.handover === 'under_way' ||
                  threads.get(running.thread.threadId) !== running
                )
                  return
                const next = running.nextLead
                if (next === undefined || next.agentId !== running.entry.definition.id) return
                yield* settleLead(running, next)
                // Taken up once set, or refused: until then the thread says it leads from here. Chosen again meanwhile, that one next.
                if (yield* setLeadChoice(running, undefined, { after: next, resolved: true })) return
              }
            }),
          )
          .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not set the lead as chosen', cause)))

      /**
       * Another agent takes over a lead between turns, as it was changed: the same hand-over as the composer's, with what waits
       * for the lead going to the new agent. One that can't start leaves the lead as it is, said.
       */
      const takeOver = (
        previous: Running,
        next: { readonly agentId: string; readonly model?: string; readonly effort?: string },
      ): Effect.Effect<void, never, Store> =>
        Effect.gen(function* () {
          // The lead a stand-in stood in for, taking the thread back as Althar queued it (`giveBack`): said now it does.
          const standing = Option.getOrUndefined(
            yield* standInOf(previous.sessionId, limits.sameModel).pipe(Effect.orElseSucceed(() => Option.none<StandIn>())),
          )
          const back =
            standing !== undefined && standing.agentId === next.agentId && (next.model === undefined || next.model === standing.model)
              ? yield* backSaid(standing, previous)
              : undefined
          return yield* switchAgent({
            threadId: previous.thread.threadId,
            ...next,
            ...(back === undefined ? {} : { said: back, about: standing?.why === 'stall' ? ('stall' as const) : ('limit' as const) }),
          })
        }).pipe(
          Effect.catchCause((cause) =>
            Effect.andThen(
              Effect.logWarning('Could not hand a lead to the agent it was changed to', cause),
              Effect.suspend(() => {
                if (threads.get(previous.thread.threadId) !== previous) return Effect.void
                previous.handover = 'none'
                return Effect.andThen(
                  setLeadChoice(previous, undefined, { resolved: true, onlyIfEmpty: true }),
                  Effect.andThen(
                    addItem(
                      { projectId: previous.thread.projectId, threadId: previous.thread.threadId, sessionId: previous.sessionId },
                      'notice',
                      {
                        source: 'runtime',
                        severity: 'warning',
                        title: `${previous.entry.definition.name} carries on: the agent it was changed to couldn’t start.`,
                      },
                    ),
                    Queue.offer(previous.wake, undefined),
                  ),
                )
              }),
            ),
          ),
          Effect.catchCause((cause) => Effect.logWarning('Could not say a lead stayed as it was', cause)),
          Effect.asVoid,
        )
      const steering = makeSteering({
        imagesFor,
        instance,
        personsTurn: (lead) => personsTurn(lead),
        shownWhereRead,
        threads,
      })
      const { deliveries, freshCopies, hostMoved, placement, undoing } = makeSessionTurns({
        get accountLimited(): SessionTurnsDependencies['accountLimited'] {
          return accountLimited
        },
        applyLead,
        get asideState(): SessionTurnsDependencies['asideState'] {
          return asideState
        },
        background: yield* Background,
        reserve,
        betweenAgents,
        changeHeads,
        compactionIdle,
        get afterCompaction(): SessionTurnsDependencies['afterCompaction'] {
          return afterCompaction
        },
        followUps,
        // Callbacks can be registered after the layer starts. Turns use the current callback.
        get gate(): SessionTurnsDependencies['gate'] {
          return gate
        },
        get handOver(): SessionTurnsDependencies['handOver'] {
          return handOver
        },
        heardBackground,
        heardPlan,
        imagesFor,
        inputBatches,
        inputWaiting,
        instance,
        get leadTurn(): SessionTurnsDependencies['leadTurn'] {
          return leadTurn
        },
        limits,
        live,
        loadThread,
        notingListening,
        get personsTurn(): SessionTurnsDependencies['personsTurn'] {
          return personsTurn
        },
        run,
        sentWithRequest,
        sessionsScope,
        setLeadChoice,
        settleLead,
        setups,
        shownWhereRead,
        signedIn: signedRemote(yield* Effect.serviceOption(Connections)),
        leaveOff: (running) => leaveOne(running, true),
        takeOver,
        get taskBrief(): SessionTurnsDependencies['taskBrief'] {
          return taskBrief
        },
        threads,
        zoneOf,
      })

      /** A usage limit belongs to the account the session runs on (docs/architecture/03, ADR-012), not the agent. */
      const accountLimited = (running: Running, resetsAt: string | undefined) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const agentId = running.entry.definition.id
          const accountId = running.account.id
          // A cached reading may still say 98% when the turn runs out. Read the account before publishing its limit so
          // steering can wait for the real reset; provider failures retain the last reading and never hide the turn's error.
          if (resetsAt === undefined)
            yield* planUsage
              .refresh([accountId], true)
              .pipe(Effect.catch((error) => Effect.logWarning('Could not refresh usage after a limit', error)))
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const [known] = yield* sql<{
                id: string
              }>`SELECT id FROM principals WHERE account_id = ${accountId} ORDER BY observed_at DESC LIMIT 1`
              const principalId = known?.id ?? (yield* newId(Ids.principal))
              if (known === undefined) {
                yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId, accountId, deviceId: instance.deviceId, subjectHint: `${running.entry.definition.name} sign-in`, authMode: 'vendor_cli', observedAt: yield* timestamp })}`
              }
              const id = yield* newId(Ids.accountStatus)
              yield* sql`INSERT INTO account_statuses ${sql.insert({
                id,
                principalId,
                state: 'limited',
                windows: JSON.stringify([{ kind: 'usage', ...(resetsAt === undefined ? {} : { resetsAt }) }]),
                source: 'error',
                observedAt: yield* timestamp,
              })}`
              // The account's, which serves every project: on the workspace's log, which every project's screens hear.
              yield* fact({
                aggregateType: 'account_status',
                aggregateId: id,
                revision: 1,
                type: 'account_status.limited',
                payload: { agentId, accountId, resetsAt },
                actorId: instance.systemId,
              })
            }),
          )
        })

      const { activate, beforeTakingOver, busyNow, callOffWaits, connectSession, startCall, stopRunning, underWay, unlessCalledOff } =
        makeSessionConnections({
          accounts,
          get asideState(): SessionConnectionsDependencies['asideState'] {
            return asideState
          },
          betweenAgents,
          deliveries,
          failures,
          followUps,
          heardBackground,
          heardPlan,
          heardWork,
          instance,
          limits,
          live,
          permissions,
          policies,
          questions,
          refreshAgent: (agentId) => Option.match(models, { onNone: () => Effect.void, onSome: (known) => known.refresh(agentId) }),
          install: (definition) =>
            Option.match(installs, {
              onNone: () => Effect.succeed(false),
              onSome: (service) => service.install(definition).pipe(Effect.as(true)),
            }),
          modelGone: (accountId, model) =>
            Option.match(models, { onNone: () => Effect.void, onSome: (known) => known.gone(accountId, model) }),
          listedLately: (agentId, model) =>
            Option.match(models, {
              onNone: () => Effect.succeed(false),
              onSome: (known) =>
                known.catalog.pipe(
                  Effect.map(
                    (catalog) => catalog.find((one) => one.agentId === agentId)?.models.some((one) => isModel(model, one.id)) ?? false,
                  ),
                  Effect.orElseSucceed(() => false),
                ),
            }),
          quietFor,
          signInFault: planUsage.signInFault,
          run,
          runtimeConfig,
          sessionFact,
          sessionsScope,
          sessionsSql,
          setups,
          startOnWhatWasSaid: (threadId, since) => startOnWhatWasSaid(threadId, since),
          skillsConfig,
          stopGrace,
          stopTrees,
          threads,
          toolServer,
          treeOfLeft,
          wakeFor,
        })

      /** Start, switch and stop on one thread happen one at a time. */
      const locks = makeKeyedLock()
      const exclusive = locks.withLock

      /** Each thread's stops so far: a start's wait for its model ends at one counted since it was asked for, and nothing is handed on after (`elsewhereIfGone`). */
      const stops = new Map<string, number>()
      const stopsOf = (threadId: string) => stops.get(threadId) ?? 0
      const stoppedSince = (threadId: string, since: number) => stopsOf(threadId) !== since
      /**
       * What the person said, from their window or a paired device, that a turn took and gave back as its service was out of
       * reach: kept on the input (`held_for_person`), it waits for their own word, whatever starts or resumes the thread
       * (decisions: foundations, "A socket's message past what the person said and was held"). Every session leaves it aside.
       */
      const heldForPerson = (threadId: string) =>
        Effect.map(
          sessionsSql<{ id: string }>`
            SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND state = 'queued' AND held_for_person = 1`,
          (rows) => rows.map((one) => one.id),
        )

      const neverStarted = makeNeverStarted({
        background: yield* Background,
        reserve,
        sessionFact,
        sessionsScope,
        holds: (threadId) => threads.get(threadId)?.sessionId,
      })

      const startLocked = (
        input: {
          readonly threadId: string
          readonly agentId: string
          readonly model?: string
          readonly effort?: string
          readonly accountId?: string
          readonly recovering?: string
          readonly goalRevision?: number
          /** Asked to go on with a turn that was cut short: a chat's start then goes on at once (`openingBrief`). */
          readonly goesOn?: boolean
          /** Who it stands in for, as the session it starts again after did. */
          readonly standsIn?: StandIn
          /** The thread's stops counted as its start was asked for (`stopsOf`). */
          readonly stopsSince?: number
          /** Handed the work as another agent stopped listing its model: a stop counted since starts nothing. */
          readonly handedOn?: boolean
          /**
           * Started again from what the thread kept (`startLast`), not asked for now: waiting, it keeps nothing new. `seen` is
           * the agent a start that waited for its worker was asked for, as `startLast` read it (`keptOf`), or null for none.
           */
          readonly again?: { readonly seen: string | null }
        },
        created?: Deferred.Deferred<string>,
      ) =>
        exclusive(
          input.threadId,
          Effect.suspend(() => {
            // What lets the lead's worker go for others once this start ends (`gateStarts`).
            let release: Effect.Effect<void> = Effect.void
            // Its stop's call-off, held from here until it ends (`startCall`).
            let done = () => {}
            // The session this start made, until the thread is its own.
            let unstarted: Unstarted | undefined
            return Effect.gen(function* () {
              const since = input.stopsSince ?? stopsOf(input.threadId)
              if (input.handedOn === true && stoppedSince(input.threadId, since)) return yield* stoppedStart(input.agentId)
              const current = threads.get(input.threadId)
              if (current !== undefined) {
                // A live request may have resumed it before startup recovery took the lock. That already owns the queue.
                if (input.recovering !== undefined) return current.sessionId
                return yield* new SessionRunning({ threadId: input.threadId })
              }
              // Under way from here: its stop calls it off, whatever it waits on, and answers without this lock (`stop`).
              const stopped = () => stoppedSince(input.threadId, since)
              const call = yield* startCall(input.threadId, stopped, true)
              done = call.done
              const stillWanted = Effect.suspend(() => (stopped() ? stoppedStart(input.agentId) : Effect.void))
              if (
                input.recovering !== undefined &&
                !(yield* recoverable).some(
                  (one) => one.threadId === input.threadId && one.sessionId === input.recovering && recoveryInputs.has(one.inputId),
                )
              )
                return input.recovering
              const goalStillActive = Effect.gen(function* () {
                if (input.goalRevision !== undefined && (yield* runnableGoal(input.threadId))?.revision !== input.goalRevision)
                  return yield* new SessionFailed({
                    agentId: input.agentId,
                    reason: 'The goal changed before the lead started.',
                    summary: 'The goal changed before the lead started.',
                  })
              })
              yield* goalStillActive
              yield* inLiveProject(input.threadId)
              yield* notAbandoned(input.threadId)
              const thread = yield* loadThread(input.threadId)
              // A lead on the home's worker that runs another task now waits for it (workflow/busy/busy.ts): it starts there once it is free,
              // with the agent asked for now, kept until then.
              if (thread.role === 'task' && input.recovering === undefined) {
                // Asked for another agent since `startLast` read what was kept, as the window does while it waits: read
                // again, under this lock, so what was asked last starts.
                if (input.again !== undefined && (yield* keptOf(input.threadId)) !== input.again.seen) return PICK_CHANGED
                const claim = yield* Effect.uninterruptible(
                  Effect.tap(startGate({ taskId: thread.taskId, threadId: input.threadId }), (let_) =>
                    Effect.sync(() => {
                      if (Effect.isEffect(let_)) release = let_
                    }),
                  ),
                )
                // Stopped as it was let through, it keeps nothing to start later either.
                yield* stillWanted
                if (!Effect.isEffect(claim)) {
                  if (input.again === undefined) yield* keepAsked(input)
                  yield* sayHeldBy(input.threadId, thread.projectId, claim)
                  return ''
                }
                // Only what this start takes up goes: asked for now, it is the newest; started again, what it read.
                yield* dropAsked(input.threadId, input.again === undefined ? undefined : input.again.seen)
              }
              const sql = yield* SqlClient.SqlClient
              const [recovery] =
                yield* sql`SELECT 1 FROM turn_undo_recoveries WHERE thread_id = ${input.threadId} AND state = 'prepared' LIMIT 1`
              if (recovery !== undefined)
                return yield* new SessionFailed({
                  agentId: input.agentId,
                  reason: 'A chat undo recovery is still prepared.',
                  summary:
                    'An interrupted chat undo needs recovery. Keep or move later file edits, then retry Undo from here before starting the agent.',
                })
              const entry = yield* (yield* Agents).get(input.agentId)
              const [slept] =
                thread.role === 'coordinator' && input.accountId === undefined
                  ? yield* sql<{ accountId: string | null }>`
                  SELECT s.account_id FROM provider_sessions s
                  WHERE s.id = (SELECT id FROM provider_sessions WHERE thread_id = ${input.threadId}
                    ORDER BY started_at DESC, rowid DESC LIMIT 1)
                    AND s.agent_id = ${entry.definition.id}
                    AND EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
                      AND f.type = 'provider_session.stop_requested' AND json_extract(f.payload, '$.reason') = 'idle')`
                  : []
              const account = yield* limits.pick({
                agentId: entry.definition.id,
                projectId: thread.projectId,
                threadId: input.threadId,
                ...accountOf(input),
                ...(slept?.accountId == null ? {} : { preferAccountId: slept.accountId }),
                ...(input.model === undefined ? {} : { model: input.model }),
              })
              const given =
                input.recovering === undefined
                  ? []
                  : (yield* sessionsSql<{ id: string }>`
              SELECT i.id FROM user_inputs i WHERE i.thread_id = ${input.threadId} AND i.state IN ('queued', 'noted')
                AND ${sessionsSql.unsafe(givenIn('i'))}`).map((one) => one.id)
              // What was held for the person waits aside, whoever starts it: only their own word lets it go.
              const held = yield* heldForPerson(input.threadId)
              const blocked = input.recovering === undefined && held.length === 0 ? undefined : new Set([...given, ...held])
              yield* stillWanted
              // The coordinator's brief reads the project's records and its copies, and nothing of the session: it is written while
              // the agent starts, which takes longer, so the person's first words to it wait for neither twice.
              const briefing =
                thread.role === 'coordinator' ? yield* Effect.forkChild(openingBrief(thread, { kind: 'start' }, false)) : undefined
              const sessionId = yield* createSession(thread, entry.definition.id, account, input.model, input.standsIn).pipe(
                Effect.onError(() => (briefing === undefined ? Effect.void : Fiber.interrupt(briefing))),
              )
              if (created !== undefined) yield* Deferred.succeed(created, sessionId)
              unstarted = { thread, sessionId, agent: entry.definition, model: input.model, effort: input.effort }
              const connected = yield* connectSession(thread, sessionId, entry, account, input.model, input.effort, call).pipe(
                Effect.onError(() => (briefing === undefined ? Effect.void : Fiber.interrupt(briefing))),
              )
              // Every session starts from a brief (ADR-005), even the first on a task.
              const writing = briefing === undefined ? openingBrief(thread, { kind: 'start' }, input.goesOn === true) : Fiber.join(briefing)
              // Stopped as its brief is written: it isn't waited for, and the session never takes the thread.
              const brief = yield* writing.pipe(
                unlessCalledOff(call, input.agentId),
                Effect.tap(() => goalStillActive),
                Effect.onError(() => (briefing === undefined ? Effect.void : Fiber.interrupt(briefing))),
                beforeTakingOver(connected),
              )
              const activated = yield* activate(
                connected,
                {
                  ...brief,
                  closing: thread.role === 'reviewer' ? 'Review the change.' : 'Start on the task.',
                  ...(input.goalRevision === undefined ? {} : { onlyForGoal: true }),
                },
                blocked,
                undefined,
                call,
              )
              unstarted = undefined
              retired.delete(input.threadId)
              return activated
            }).pipe(
              Effect.onError((cause) => Effect.suspend(() => (unstarted === undefined ? Effect.void : neverStarted(unstarted, cause)))),
              Effect.ensuring(
                Effect.andThen(
                  Effect.sync(() => done()),
                  Effect.suspend(() => release),
                ),
              ),
            )
          }),
        )

      /** Starts that wait for their worker, by thread, however many: a stop calls every one off (`stop`). */
      const workerWaits = new Map<string, Set<Deferred.Deferred<void>>>()

      /**
       * Says in the thread that its lead waits for its worker, which another task runs (`gateStarts`), as a wait for it says
       * (`waitForWorker`): once for as long as it waits, so its message isn't unsent (read/queries/queries.ts).
       */
      const sayHeldBy = (threadId: string, projectId: ProjectId, { workerId, heldBy, full }: WorkerHeld) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [held] = yield* sql<{ title: string }>`SELECT title FROM tasks WHERE id = ${heldBy}`
          const hold: WorkerHold =
            full === undefined ? { kind: 'busy' } : full === 'updating' ? { kind: 'updating' } : { kind: 'full', ...full }
          const words = waitWords(runtimeConfig.workers, projectId, workerId, hold, held, false)
          const [last] = yield* sql<{ title: string | null; waits: string | null }>`
            SELECT json_extract(content, '$.title') AS title, json_extract(content, '$.waitsForWorker') AS waits FROM thread_items
            WHERE thread_id = ${threadId} AND kind = 'notice' ORDER BY sequence DESC LIMIT 1`
          if (last?.waits === workerId && last.title === words.title) return
          yield* sayWaiting({ projectId, threadId }, workerId, words)
        })

      /**
       * Calls off a lead's start that waits for its worker in Up next (`gateStarts`), as a stop does a wait for it: what it
       * was asked for goes, it waits no more, and the thread says it was stopped, so what waited shows as unsent. Whether one
       * waited.
       */
      const callOffHeld = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ projectId: ProjectId; taskId: string; waits: string | null }>`
            SELECT project_id, task_id, waits_for_place AS waits FROM threads WHERE id = ${threadId} AND kind = 'task'`
          if (row === undefined || threads.has(threadId)) return false
          const asked = askedOf(yield* keptOf(threadId))
          if (asked === undefined && (row.waits === null || (yield* taskWorker(row.taskId)) === null)) return false
          yield* dropAsked(threadId)
          yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${threadId}`
          const [last] =
            asked === undefined
              ? yield* sql<{ agentId: string }>`
                  SELECT agent_id FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at DESC, rowid DESC LIMIT 1`
              : []
          const agentId = asked?.agentId ?? last?.agentId
          if (agentId === undefined) return true
          const name = yield* (yield* Agents).get(agentId).pipe(
            Effect.map((entry) => entry.definition.name),
            Effect.orElseSucceed(() => agentId),
          )
          yield* addItem({ projectId: row.projectId, threadId }, 'notice', {
            source: 'runtime',
            severity: 'error',
            title: `${name} couldn't start.`,
            description: 'Stopped while it waited for its worker.',
            startFailed: { agentId, model: asked?.model ?? null, effort: asked?.effort ?? null },
          })
          return true
        })

      /** A start another agent's takeover makes, whose worker another run took meanwhile: said as a start that failed. */
      const takenWords = (taken: WorkerTaken) =>
        Effect.fail(new SessionFailed({ agentId: '', reason: taken.reason, summary: `${taken.reason} Try again once it is free.` }))

      /**
       * Waits, before a lead's start takes its thread's lock, while its worker can't take it, and then holds the worker for
       * the task's folder until the start is under way there (`reserve`), so another start can't take it in between.
       * What holds it: another task's run (the thread names that task), a run of its own it hasn't said has stopped, or a
       * worker not connected, for a while. A run the worker holds that no lead here holds any more is stopped, as the
       * worker is asked to (`settle`). Nothing waits where the run holding it is this thread's own live session's, as
       * another agent takes the thread over. A stop calls the wait off, and an abandoned task's ends it.
       */
      const waitForWorker = (threadId: string, agentId: string, waiting?: Deferred.Deferred<void>, toGate = false) =>
        Effect.gen(function* () {
          const platform = runtimeConfig.workers
          if (platform === undefined) return undefined
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ taskId: string; projectId: ProjectId }>`
            SELECT task_id, project_id FROM threads WHERE id = ${threadId} AND kind = 'task'`
          if (row === undefined) return undefined
          const workerId = yield* taskWorker(row.taskId)
          if (workerId === null) return undefined
          const thread = yield* loadThread(threadId, { restoreFolders: false })
          if (thread.role !== 'task' || thread.helper !== undefined) return undefined
          const [folder] = yield* sql<{ id: string }>`
            SELECT id FROM folders WHERE task_id = ${row.taskId} AND access = 'write' AND path = ${thread.worktree}`
          const { every, away, sayAfter } = { ...WORKER_WAIT, ...runtimeConfig.workerWait }
          const since = yield* Clock.currentTimeMillis
          const calledOff = yield* Deferred.make<void>()
          const waits = workerWaits.get(threadId) ?? new Set()
          waits.add(calledOff)
          workerWaits.set(threadId, waits)
          return yield* Effect.gen(function* () {
            let said: string | undefined
            for (;;) {
              if (yield* Deferred.isDone(calledOff))
                return yield* new SessionFailed({
                  agentId,
                  reason: 'Stopped while it waited for its worker.',
                  summary: 'Stopped while it waited for its worker.',
                })
              yield* notAbandoned(threadId)
              const hold = holdOn(platform, row.projectId, workerId, folder?.id)
              const waited = (yield* Clock.currentTimeMillis) - since
              if (hold === undefined) {
                if (platform.reserve === undefined || folder === undefined) return undefined
                const release = platform.reserve(workerId, folder.id)
                if (release !== undefined) return release
              } else {
                // Not connected for longer than a reconnect takes: the start gives up, saying why and where to see more.
                if (hold.kind === 'away' && waited >= Duration.toMillis(away)) {
                  const words = awayWords(workerNameFor(runtimeConfig.workers, row.projectId, workerId), hold)
                  return yield* new SessionFailed({ agentId, reason: words, summary: words })
                }
                const [held] =
                  hold.folderId === undefined
                    ? []
                    : yield* sql<{ taskId: string; title: string }>`
                        SELECT t.id AS task_id, t.title FROM folders w JOIN tasks t ON t.id = w.task_id WHERE w.id = ${hold.folderId}`
                const own = held !== undefined && held.taskId === row.taskId
                // Its own task's folder, open there for its live session or a command the person ran: the start joins it.
                if (
                  own &&
                  (threads.has(threadId) || platform.holds?.({ workerId, projectId: row.projectId, worktree: thread.worktree }) === true)
                )
                  return undefined
                // Another task's run, where Busy gates starts: the lead waits for it in Up next (`gateStarts`), not here.
                if (toGate && startsGated && hold.kind === 'busy' && held !== undefined && !own) return undefined
                if (waiting !== undefined) yield* Deferred.succeed(waiting, undefined)
                // Held by a run no lead here holds any more: the worker is asked to stop it, and confirms it, or reconciles it.
                if (hold.kind === 'busy' && platform.settle?.(workerId) === true)
                  yield* Effect.logInfo('Stopping a worker run no lead holds').pipe(
                    Effect.annotateLogs({ thread: threadId, worker: workerId }),
                  )
                if (waited >= Duration.toMillis(sayAfter)) {
                  const words = waitWords(runtimeConfig.workers, row.projectId, workerId, hold, held, own)
                  if (words.title !== said) {
                    said = words.title
                    yield* Effect.logInfo('Waiting for the worker').pipe(
                      Effect.annotateLogs({ thread: threadId, worker: workerId, hold: hold.kind }),
                    )
                    yield* sayWaiting({ projectId: row.projectId, threadId }, workerId, words)
                  }
                }
              }
              yield* Effect.raceFirst(Effect.sleep(every), Deferred.await(calledOff))
            }
          }).pipe(
            Effect.ensuring(
              Effect.sync(() => {
                waits.delete(calledOff)
                if (waits.size === 0 && workerWaits.get(threadId) === waits) workerWaits.delete(threadId)
              }),
            ),
          )
        })

      /**
       * A lead's start, once its worker can take it (`waitForWorker`), outside its thread's lock, so a stop or an abandon
       * goes through meanwhile, and what the start reads of its task it reads once the wait is over. Turned away only because
       * another run took the worker first, it waits again.
       */
      const startOn = (
        input: Parameters<typeof startLocked>[0],
        created?: Deferred.Deferred<string>,
        waiting?: Deferred.Deferred<void>,
      ) => {
        // Turned away by the worker after Busy let it start, it waits here: Busy and the worker disagree, so asking Busy
        // again would only be let start and turned away again.
        const attempt = (toGate: boolean) =>
          Effect.gen(function* () {
            const release = yield* waitForWorker(input.threadId, input.agentId, waiting, toGate)
            return yield* startLocked(input, created).pipe(Effect.ensuring(Effect.sync(() => release?.())))
          })
        const again: (
          toGate: boolean,
        ) => Effect.Effect<
          Effect.Success<ReturnType<typeof attempt>>,
          Exclude<Effect.Error<ReturnType<typeof attempt>>, WorkerTaken>,
          Effect.Services<ReturnType<typeof attempt>>
        > = (toGate) => attempt(toGate).pipe(Effect.catchTag('WorkerTaken', () => Effect.suspend(() => again(false))))
        return again(true)
      }

      /** Where a lead's start that waits for its worker keeps the agent it was asked for, by its thread. */
      const askedKey = (threadId: string) => `lead.waits:${threadId}`
      const keepAsked = (input: Parameters<typeof startOn>[0]) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const value = JSON.stringify({
            agentId: input.agentId,
            ...(input.model === undefined ? {} : { model: input.model }),
            ...(input.effort === undefined ? {} : { effort: input.effort }),
            ...(input.accountId === undefined ? {} : { accountId: input.accountId }),
          })
          const at = yield* timestamp
          yield* sql`
            INSERT INTO settings ${sql.insert({ key: askedKey(input.threadId), value, updatedAt: at })}
            ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
        })
      /** What was kept, as one value that changes whenever it does: its time and what it says; null for none. */
      const keptOf = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ value: string; updatedAt: string }>`
            SELECT value, updated_at FROM settings WHERE key = ${askedKey(threadId)}`
          return row === undefined ? null : `${row.updatedAt}\n${row.value}`
        })
      /** Lets what was kept go: all of it, or only where it is still what was read (`keptOf`). */
      const dropAsked = (threadId: string, only?: string | null) =>
        Effect.gen(function* () {
          if (only === null) return
          const sql = yield* SqlClient.SqlClient
          if (only === undefined) return yield* sql`DELETE FROM settings WHERE key = ${askedKey(threadId)}`
          const cut = only.indexOf('\n')
          yield* sql`DELETE FROM settings WHERE key = ${askedKey(threadId)}
            AND updated_at = ${only.slice(0, cut)} AND value = ${only.slice(cut + 1)}`
        })
      /** The agent a lead's start that waited for its worker was asked for, and when, read from what was kept. */
      const askedOf = (kept: string | null) => {
        if (kept === null) return undefined
        const cut = kept.indexOf('\n')
        const asked = JSON.parse(kept.slice(cut + 1)) as {
          readonly agentId: string
          readonly model?: string
          readonly effort?: string
          readonly accountId?: string
        }
        return { ...asked, at: kept.slice(0, cut) }
      }

      /*
       * A message is taken back only while it waits: not once a turn has it.
       * A turn takes its input in a transaction that checks it still waits,
       * and this one checks no turn has it, so the two can't both have it.
       */
      const takeBack = (input: { readonly envelope: CommandEnvelope; readonly itemId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const commands = yield* Commands
          const [item] = yield* sql<{
            inputId: string
            projectId: ProjectId
          }>`SELECT user_input_id AS input_id, project_id FROM thread_items WHERE id = ${input.itemId} AND user_input_id IS NOT NULL`
          if (item === undefined) return yield* new NotFound({ kind: 'thread item', id: input.itemId })
          yield* commands.execute({
            envelope: input.envelope,
            projectId: item.projectId,
            result: Schema.Void,
            handle: Effect.gen(function* () {
              const { actorId, commandId } = input.envelope
              if (!(yield* withdrawInput(item.inputId, item.projectId, { actorId, commandId })))
                return yield* new AlreadyDelivered({ itemId: input.itemId })
            }),
          })
        })

      /** Withdraws an input that waits still, and that no turn has: whether it did. */
      const withdrawInput = (inputId: string, projectId: ProjectId, by: Pick<Parameters<typeof fact>[0], 'actorId' | 'commandId'>) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [waiting] = yield* sql<{ id: string }>`
            SELECT u.id FROM user_inputs u
            WHERE u.id = ${inputId} AND u.state = 'queued'
              AND NOT EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
                WHERE di.user_input_id = u.id AND d.state = 'pending')`
          if (waiting === undefined) return false
          const revision = yield* change('user_inputs', inputId, { state: 'withdrawn' })
          yield* fact({ projectId, aggregateType: 'user_input', aggregateId: inputId, revision, type: 'user_input.withdrawn', ...by })
          return true
        })

      // Always inserts `queued`. Whether the window draws that as the composer
      // queue or as sent is `placement`: delivery claims the row now, or leaves
      // it waiting behind a turn, a start, a handover, a compaction, or a place.
      const send = (input: {
        readonly envelope: CommandEnvelope
        readonly threadId: string
        readonly body: string
        readonly disposition?: Disposition
        readonly images?: ReadonlyArray<InputImage>
        readonly files?: ReadonlyArray<InputFile>
        readonly dictated?: boolean
        /** Comments on lines of the task's diff (decisions: desktop-app § Comments on the diff): the agent reads them after the words; the thread shows them beside them. */
        readonly comments?: ReadonlyArray<KeptLineComment>
        readonly canvasComments?: ReadonlyArray<SentCanvasComment>
        readonly sender?: MessageSender
        readonly origin?: 'news' | 'system'
        readonly quiet?: boolean
        readonly note?: boolean
        readonly wakes?: boolean
        readonly answers?: string
      }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const commands = yield* Commands
          const artifacts = yield* Artifacts
          const images = input.images ?? []
          const files = input.files ?? []
          const disposition = input.disposition ?? 'after_current'
          const undo = undoing.get(input.threadId)
          if (undo !== undefined) yield* Deferred.await(undo)
          const [thread] = yield* sql<{ projectId: ProjectId }>`SELECT project_id FROM threads WHERE id = ${input.threadId}`
          if (thread === undefined) return yield* new NotFound({ kind: 'thread', id: input.threadId })
          const before = threads.get(input.threadId)
          let acceptedNow = false
          // The person's word: what waits on it hears it as they send, not when a turn takes it up. Althar's own words, what other
          // tasks' leads and the coordinator pass on, and a socket's message are not the person's: a socket's goes on its own.
          const personSays = input.quiet !== true && (input.sender?.kind === 'window' || input.sender?.kind === 'paired_device')
          // What follows from it is owed with it (store/records/followUps.ts): a launch that stops before it is done leaves it to the next.
          let owed: Owed<PersonSaid> | undefined
          const accepted = yield* commands
            .execute({
              envelope: input.envelope,
              projectId: thread.projectId,
              result: AcceptedInput,
              handle: Effect.gen(function* () {
                // In the command's transaction, so a removal either came first or sees what was said.
                yield* inLiveProject(input.threadId)
                const inputId = yield* newId(Ids.userInput)
                const [next] = yield* sql<{
                  sequence: number
                }>`SELECT coalesce(max(sequence), 0) + 1 AS sequence FROM user_inputs WHERE thread_id = ${input.threadId}`
                const sequence = next?.sequence ?? 1
                yield* sql`INSERT INTO user_inputs ${sql.insert({
                  id: inputId,
                  projectId: thread.projectId,
                  threadId: input.threadId,
                  sequence,
                  commandId: input.envelope.commandId,
                  disposition,
                  // What the agent reads: the person's words, then their comments on the diff, each with its file, lines and code.
                  body: withLineComments(input.body, input.comments ?? []),
                  dictated: input.dictated === true ? 1 : 0,
                  senderKind: input.quiet === true ? 'internal' : (input.sender?.kind ?? 'internal'),
                  senderDeviceId: input.sender?.kind === 'paired_device' ? input.sender.deviceId : null,
                  inputOrigin: input.origin ?? 'system',
                  // What Althar writes quietly is its own, whoever's command it came with: the person's words are only what they say.
                  authorActorId: input.quiet === true ? instance.systemId : input.envelope.actorId,
                  // A note waits for the agent's next turn rather than starting one: only Althar's own, quiet words are noted.
                  state: input.note === true && input.quiet === true ? 'noted' : 'queued',
                  acceptedAt: yield* timestamp,
                })}`
                if (input.answers !== undefined) yield* answerQueued(input.answers, inputId)
                // Its images, in order, each an artifact the input refers to; their bytes are in the store already.
                const kept = yield* Effect.forEach(images, (image, index) =>
                  Effect.gen(function* () {
                    const artifact = {
                      projectId: thread.projectId,
                      sha256: image.sha256,
                      size: image.size,
                      mediaType: image.mediaType,
                      kind: 'image' as const,
                      // A screenshot can show anything on the screen.
                      sensitivity: 'may_contain_secrets' as const,
                    }
                    const artifactId = yield* artifacts.record({ ...artifact, subject: { type: 'user_input', id: inputId, role: 'image' } })
                    yield* sql`INSERT INTO user_input_images ${sql.insert({ projectId: thread.projectId, userInputId: inputId, position: index + 1, artifactId })}`
                    return { artifact, picture: { artifactId, ...image, bytes: image.size } }
                  }),
                )
                // Its comments on canvases, kept with it and nowhere before (ADR-104): until now each was only the person's draft.
                if (input.canvasComments !== undefined && input.canvasComments.length > 0)
                  yield* keepComments({
                    projectId: thread.projectId,
                    threadId: input.threadId,
                    inputId,
                    actorId: input.envelope.actorId,
                    comments: input.canvasComments,
                  })
                // Its files, in order, each by where its copy is; the copies are there already.
                for (const [index, file] of files.entries())
                  yield* sql`INSERT INTO user_input_files ${sql.insert({
                    projectId: thread.projectId,
                    userInputId: inputId,
                    position: index + 1,
                    name: file.name,
                    kind: file.kind,
                    mediaType: file.mediaType,
                    bytes: file.bytes,
                    entries: file.entries,
                    path: file.path,
                  })}`
                if (input.quiet !== true) {
                  const itemId = yield* addItem(
                    { projectId: thread.projectId, threadId: input.threadId },
                    'user_message',
                    {
                      text: input.body,
                      sender: input.sender ?? { kind: 'internal' },
                      // As a picture an agent hands back is kept on its item: what it is, and its digest.
                      ...(kept.length === 0
                        ? {}
                        : {
                            pictures: kept.map(({ picture }) => ({
                              artifactId: picture.artifactId,
                              sha256: picture.sha256,
                              mediaType: picture.mediaType,
                              bytes: picture.bytes,
                              width: picture.width,
                              height: picture.height,
                              name: picture.name,
                            })),
                          }),
                      ...(files.length === 0 ? {} : { files: files.map((file, index) => ({ id: keptId(inputId, index + 1), ...file })) }),
                      ...(input.comments === undefined || input.comments.length === 0 ? {} : { comments: input.comments }),
                    },
                    { userInputId: inputId },
                  )
                  // The item names them too, so it is one of what refers to them.
                  for (const { artifact } of kept)
                    yield* artifacts.record({ ...artifact, subject: { type: 'thread_item', id: itemId, role: 'image' } })
                }
                yield* fact({
                  projectId: thread.projectId,
                  aggregateType: 'user_input',
                  aggregateId: inputId,
                  revision: 1,
                  type: disposition === 'interrupt_and_continue' ? 'user_input.interrupt_requested' : 'user_input.accepted',
                  payload: {
                    disposition,
                    sequence,
                    ...(images.length === 0 ? {} : { images: images.map((image) => image.sha256) }),
                    ...(files.length === 0 ? {} : { files: files.length }),
                    ...(personSays || input.wakes !== true ? {} : { wakes: true }),
                  },
                  actorId: input.envelope.actorId,
                  commandId: input.envelope.commandId,
                })
                // The person's own word lets go of what was held for them: it goes with this, as theirs.
                if (personSays) yield* releaseHeld(input.threadId, input.envelope.actorId)
                acceptedNow = true
                if (personSays) owed = yield* followUps.owe(thread.projectId, { _tag: 'PersonSaid', threadId: input.threadId, inputId })
                return { inputId, sequence }
              }),
            })
            .pipe(
              // Not accepted after all: what it owed is let go.
              Effect.onError(() => (owed === undefined ? Effect.void : followUps.drop(owed))),
            )
          // Only a newly accepted message can resume a held turn or answer a wait.
          if (!acceptedNow) return accepted
          const running = threads.get(input.threadId)
          if (running !== undefined) running.idleTouchedAt = yield* Clock.currentTimeMillis
          // The person's word, said now, from their window or a paired device (`personSays`): what was held for them goes with
          // it, and what waits on it hears it as they send, not when a turn takes it up. Althar's own words, what other tasks'
          // leads and the coordinator pass on, and a socket's message are not the person's: a socket's goes on its own
          // (turns/turns.ts).
          if (running !== undefined && personSays) {
            running.blockedInputs = undefined
            if (running.deliveryHeld === 'transient' || running.deliveryHeld === 'recovery') running.deliveryHeld = null
          }
          // Said as its agent stopped, it starts one again: as that ends (`supervise`), or here where that is over already.
          if (personSays || input.wakes === true) {
            const since = stopsOf(input.threadId)
            if (running !== undefined) running.saidAt = since
            else if (before !== undefined) yield* startOnWhatWasSaid(input.threadId, since)
          }
          // The person's word, said now, and what follows from it given in the same step.
          const words = owed
          if (words !== undefined) yield* Effect.uninterruptible(Effect.andThen(followUps.release(words), live.publish(words.end)))
          return accepted
        }).pipe((effect) => inputBatches.hold(input.threadId, effect))

      const setModel = (input: { readonly threadId: string; readonly model: string }) =>
        Effect.gen(function* () {
          const running = threads.get(input.threadId)
          if (running === undefined) return yield* new NoSession({ threadId: input.threadId })
          const { definition } = running.entry
          const worker = yield* leadWorker(input.threadId)
          const refusal = worker?.refuses({ agentId: definition.id, model: input.model })
          if (refusal !== undefined) return yield* new ModelUnchanged({ agentId: definition.id, model: input.model, summary: refusal })
          const was = optionValue(yield* running.agent.options, definition.options.effort)
          yield* running.agent
            .setOption(definition.options.model, input.model)
            .pipe(
              Effect.mapError(
                (error) => new ModelUnchanged({ agentId: definition.id, model: input.model, summary: agentSaid(error) ?? error.message }),
              ),
            )
          // It keeps its effort where the model offers it, as most agents do by themselves; else the person's default for it, or its own.
          yield* settleEffort(definition, running.agent, was)
          const options = yield* running.agent.options
          // What the agent says it is on now, which is what the thread says too, whatever was asked for.
          const model = optionValue(options, definition.options.model) ?? input.model
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const revision = yield* change('provider_sessions', running.sessionId, {
                model,
                effort: optionValue(options, definition.options.effort),
              })
              yield* sessionFact(running.thread, running.sessionId, revision, 'provider_session.model_changed', {
                model,
                ...(model === input.model ? {} : { asked: input.model }),
              })
            }),
          )
          yield* addItem({ projectId: running.thread.projectId, threadId: input.threadId, sessionId: running.sessionId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            title: `Model changed to ${modelNamed(definition, options, model)}.`,
          })
        })

      const setEffort = (input: { readonly threadId: string; readonly effort: string }) =>
        Effect.gen(function* () {
          const running = threads.get(input.threadId)
          if (running === undefined) return yield* new NoSession({ threadId: input.threadId })
          const { definition } = running.entry
          const unchanged = (summary: string) => new EffortUnchanged({ agentId: definition.id, effort: input.effort, summary })
          if (definition.options.effort === undefined) return yield* unchanged('It offers no choice of effort.')
          const options = yield* running.agent
            .setOption(definition.options.effort, input.effort)
            .pipe(Effect.mapError((error) => unchanged(agentSaid(error) ?? error.message)))
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const revision = yield* change('provider_sessions', running.sessionId, {
                effort: optionValue(options, definition.options.effort),
              })
              yield* sessionFact(running.thread, running.sessionId, revision, 'provider_session.effort_changed', { effort: input.effort })
            }),
          )
          const named = options
            .find((option) => option.id === definition.options.effort)
            ?.choices.find((choice) => choice.value === input.effort)
          yield* addItem({ projectId: running.thread.projectId, threadId: input.threadId, sessionId: running.sessionId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            title: `Effort changed to ${(named?.name ?? input.effort).toLowerCase()}.`,
          })
        })
      const { afterCompaction, asideState, handoverBrief, leftUndone, openingBrief, reviewingOf, taskBrief, turnAt } = makeSessionBriefs({
        instance,
        policies,
        threads,
      })

      /**
       * Hands the thread to another agent. The new agent is started first; only
       * once it is ready is the old one stopped, so a switch that fails leaves
       * the old agent working. The brief is written after the old one stops, so
       * it holds everything the old one did. What the person said with the
       * switch is queued once the old one has stopped, so it is the new one's
       * first turn, after the brief, and never the old one's.
       */
      /**
       * Who a session Althar hands the thread to, for a usage limit or a step gone without its report, stands in for: the lead
       * the previous one stood in for, where it did, on the same terms; else the previous one itself, as it ran, until its
       * reset or the end of the step it failed (`attemptId`). None where it is the same lead again (started afresh, or on
       * another of its accounts) or the one it stood in for taking the thread back.
       */
      const standInFor = (
        previous: Running,
        projectId: string,
        agentId: string,
        model: string | undefined,
        why: 'limit' | 'stall',
        attemptId: string | undefined,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [was] = yield* sql<{ model: string | null; effort: string | null }>`
            SELECT model, effort FROM provider_sessions WHERE id = ${previous.sessionId}`
          const kept = Option.getOrUndefined(yield* standInOf(previous.sessionId, limits.sameModel))
          const given = kept ?? {
            agentId: previous.entry.definition.id,
            model: was?.model ?? null,
            effort: was?.effort ?? null,
            accountId: previous.account.id,
          }
          if (given.agentId === agentId && (model === undefined || model === given.model)) return undefined
          if (kept !== undefined) return kept
          if (why === 'stall') return { ...given, until: null, why, ...(attemptId === undefined ? {} : { attemptId }) } satisfies StandIn
          const out = yield* given.accountId === null ? limits.out(given.agentId, projectId) : limits.outAccount(given.accountId)
          if (Option.isSome(out)) return { ...given, until: out.value.until } satisfies StandIn
          // Handed on while only nearly out, it isn't out at all: it is back once its window resets, not at once.
          const low = yield* limits.nearlyOut(given.agentId, projectId, given.model ?? undefined)
          const until =
            Option.getOrUndefined(low)?.resetsAt ??
            new Date((yield* Clock.currentTimeMillis) + Duration.toMillis(Duration.hours(1))).toISOString()
          return { ...given, until, why: 'low' } satisfies StandIn
        })

      /** Whether the lead a session stands in for is back: its usage again, or the step it failed over (standIn.ts). */
      const backFrom = (standsIn: StandIn, projectId: string) => isBack(standsIn, (one) => limits.spent(one, projectId))

      const switchOn = (input: {
        readonly threadId: string
        readonly agentId: string
        readonly model?: string
        readonly effort?: string
        readonly said?: string
        readonly about?: 'limit' | 'stall'
        readonly attemptId?: string
        readonly accountId?: string
        readonly message?: {
          readonly envelope: CommandEnvelope
          readonly body: string
          readonly images?: ReadonlyArray<InputImage>
          readonly files?: ReadonlyArray<InputFile>
          readonly dictated?: boolean
          readonly comments?: ReadonlyArray<KeptLineComment>
          readonly sender?: MessageSender
          readonly origin?: 'news' | 'system'
        }
        readonly byPerson?: boolean
        /** As `startLocked`'s. */
        readonly stopsSince?: number
        readonly handedOn?: boolean
      }) =>
        exclusive(
          input.threadId,
          Effect.gen(function* () {
            const since = input.stopsSince ?? stopsOf(input.threadId)
            if (input.handedOn === true && stoppedSince(input.threadId, since)) return yield* stoppedStart(input.agentId)
            yield* notAbandoned(input.threadId)
            const thread = yield* loadThread(input.threadId, { reuseCoordinatorCopies: input.about === 'limit' })
            const entry = yield* (yield* Agents).get(input.agentId)
            const previous = threads.get(input.threadId)
            const from = previous?.entry.definition.name
            const previousHandover = previous?.handover
            const account = yield* limits.pick({
              agentId: entry.definition.id,
              projectId: thread.projectId,
              threadId: input.threadId,
              ...accountOf(input),
              ...(input.model === undefined ? {} : { model: input.model }),
            })
            // Another agent or model takes the thread, not the same one on another of its accounts: always said in the window.
            const [was] =
              previous === undefined
                ? []
                : yield* (yield* SqlClient.SqlClient)<{ model: string | null }>`
                    SELECT model FROM provider_sessions WHERE id = ${previous.sessionId}`
            const moved =
              previous === undefined ||
              previous.entry.definition.id !== entry.definition.id ||
              (input.model !== undefined && input.model !== was?.model)
            // A usage limit or a failed step hands the lead on for a while: the new one stands in for the lead the task was given,
            // which takes it back. Chosen (no `about`), it leads as chosen.
            const standsIn =
              input.about !== undefined && previous !== undefined
                ? yield* standInFor(previous, thread.projectId, entry.definition.id, input.model, input.about, input.attemptId)
                : undefined
            // Starting a replacement can take arbitrarily long. Future input belongs to it from here, while the old turn may finish,
            // and so does a model or effort the person picks meanwhile. One picked as a delivery began this switch is its already.
            const holder = handing(
              input.threadId,
              previous,
              { agentId: entry.definition.id, model: input.model, effort: input.effort },
              previousHandover === 'under_way' ? previous?.nextLead : undefined,
            )
            if (previous !== undefined) previous.handover = 'under_way'
            // Under way from here, as a start is: its stop calls it off and answers without this lock (`startCall`).
            const call = yield* startCall(input.threadId, () => stoppedSince(input.threadId, since), true)
            // What the person said with it, once that waits in the thread.
            let saidInput: string | undefined
            return yield* Effect.gen(function* () {
              const sessionId = yield* createSession(thread, entry.definition.id, account, input.model, standsIn)
              const connected = yield* connectSession(thread, sessionId, entry, account, input.model, input.effort, call).pipe(
                Effect.catchTag('WorkerTaken', takenWords),
              )
              const brief = yield* Effect.gen(function* () {
                const cut = previous === undefined ? undefined : yield* turnAt(previous)
                if (previous !== undefined) yield* stopRunning(previous, { state: 'superseded', by: sessionId })
                const options = yield* connected.agent.options
                const to = optionValue(options, entry.definition.options.model)
                // The same agent again says what changed: its model, or nothing but a fresh session.
                const same =
                  previous === undefined || previous.entry.definition.id !== entry.definition.id
                    ? undefined
                    : was?.model != null && to !== null && was.model !== to
                      ? `Switched from ${modelNamed(entry.definition, options, was.model)} to ${modelNamed(entry.definition, options, to)}.`
                      : `Started ${entry.definition.name} afresh.`
                yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
                  source: 'runtime',
                  severity: 'info',
                  title:
                    input.said ??
                    same ??
                    (from === undefined ? `${entry.definition.name} takes over.` : `Switched from ${from} to ${entry.definition.name}.`),
                  // Another model takes the thread: always shown, whatever made the switch (never a silent one).
                  ...(input.about === undefined ? {} : { about: input.about, ...(moved ? { handover: true } : {}) }),
                })
                if (input.message !== undefined) {
                  const accepted = yield* send({
                    envelope: input.message.envelope,
                    threadId: input.threadId,
                    body: input.message.body,
                    ...(input.message.images === undefined ? {} : { images: input.message.images }),
                    ...(input.message.files === undefined ? {} : { files: input.message.files }),
                    ...(input.message.dictated === true ? { dictated: true } : {}),
                    ...(input.message.comments === undefined ? {} : { comments: input.message.comments }),
                    ...(input.message.sender === undefined ? {} : { sender: input.message.sender }),
                    ...(input.message.origin === undefined ? {} : { origin: input.message.origin }),
                  })
                  saidInput = accepted.inputId
                }
                // The one before gone by now, only Althar's own switch (`about`) carries on what it left: the person's is a start.
                const carries = previous !== undefined || input.about !== undefined
                const goesOn = carries && (yield* leftUndone(input.threadId, previous, cut))
                return yield* openingBrief(thread, { kind: 'takeover', from }, goesOn).pipe(unlessCalledOff(call, input.agentId))
              }).pipe(beforeTakingOver(connected))
              // The person's switch lets go of what was held for them, for the new agent; anyone else's leaves it aside.
              if (input.byPerson === true) yield* releaseHeld(input.threadId, input.message?.envelope.actorId ?? instance.personId)
              const held = input.byPerson === true ? [] : yield* heldForPerson(input.threadId)
              const started = yield* activate(
                connected,
                {
                  ...brief,
                  closing: 'Carry on with the task from where it stands.',
                  ...(input.byPerson === true ? { byPerson: true } : {}),
                },
                input.byPerson === true
                  ? undefined
                  : held.length === 0
                    ? previous?.blockedInputs
                    : new Set([...(previous?.blockedInputs ?? []), ...held]),
                adopting(holder),
                call,
              )
              yield* adopted(input.threadId, holder)
              return started
            }).pipe(
              // Its answer gives the words back to who said them, to say again: waiting here too, they would go twice. One cut
              // short as Althar quits has no answer, and they wait for the next launch.
              Effect.tapCause((cause) =>
                saidInput === undefined || Cause.hasInterruptsOnly(cause)
                  ? Effect.void
                  : Effect.flatMap(SqlClient.SqlClient, (sql) =>
                      sql.withTransaction(withdrawInput(saidInput!, thread.projectId, { actorId: instance.systemId })),
                    ).pipe(
                      Effect.catchCause((failed) =>
                        Effect.logWarning('Could not take back what was said with a switch that failed', failed),
                      ),
                    ),
              ),
              Effect.onError(() =>
                Effect.suspend(() => {
                  handed(input.threadId, holder)
                  if (previous === undefined || threads.get(input.threadId) !== previous || previous.stopping) return Effect.void
                  // Stopped as it switched, its stop having answered: the lead it would have handed back to stops instead.
                  if (call.stopped()) return stopRunning(previous, { state: 'completed', reason: 'stopped' })
                  previous.handover = previousHandover ?? 'none'
                  // The lead carries on as it was, with what was picked of its own agent meanwhile.
                  return Effect.andThen(handedBack(previous, holder), Effect.asVoid(Queue.offer(previous.wake, undefined)))
                }),
              ),
              Effect.ensuring(Effect.sync(call.done)),
            )
          }),
        )

      /** Starts a replacement between turns when the agent lost its session or its work moved to another folder. */
      const handOver = (previous: Running, reason: { readonly lost: string } | 'moved'): Effect.Effect<void, never, Store> => {
        // Where it is handed to, once that begins; and its stop's call-off, once it holds the lock (`startCall`).
        let holder: Handing | undefined
        let done = () => {}
        const threadId = previous.thread.threadId
        const since = stopsOf(threadId)
        const stopped = () => stoppedSince(threadId, since)
        return exclusive(
          threadId,
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            // Stopped or switched while it waited: nothing is left to hand over.
            if (threads.get(previous.thread.threadId) !== previous || previous.stopping || stopped()) return
            const call = yield* startCall(threadId, stopped, true)
            done = call.done
            if (previous.thread.role === 'reviewer') {
              if (reason !== 'moved') yield* cannotCarryOn(previous, reason.lost)
              return
            }
            // Read the task as it stands now, including any move, branch or pull request.
            const thread = previous.thread.role === 'task' ? yield* loadThread(previous.thread.threadId) : previous.thread
            const [session] = yield* sql<{ model: string | null; effort: string | null }>`
              SELECT model, effort FROM provider_sessions WHERE id = ${previous.sessionId}`
            // Moved to where its model isn't offered, it starts on the one the person picked for there.
            const picked = reason === 'moved' ? previous.movedLead : undefined
            const model = picked?.model ?? session?.model ?? undefined
            const effort = picked?.effort ?? session?.effort ?? undefined
            // Written first: the old session takes no more turns, so the record already holds everything it did.
            const brief = yield* (
              thread.role === 'coordinator'
                ? Effect.map(handoverBrief(thread), (text) => ({ text }))
                : Effect.flatMap(leftUndone(thread.threadId, previous), (goesOn) =>
                    openingBrief(thread, { kind: 'handover', lost: reason !== 'moved' }, goesOn),
                  )
            ).pipe(unlessCalledOff(call, previous.entry.definition.id))
            // Its agent turned off since, the fresh session starts where its work goes now, never on that agent again.
            const away = yield* freshRoute(
              previous.entry.definition.id,
              model,
              thread.projectId,
              (yield* leadWorker(thread.threadId))?.accepts,
            )
            if (away !== undefined && 'refused' in away) return yield* cannotCarryOn(previous, away.refused)
            const fresh =
              away === undefined
                ? { entry: previous.entry, account: previous.account, model, effort, said: undefined }
                : {
                    ...away,
                    entry: yield* (yield* Agents).get(away.agentId),
                    account: yield* accounts.get(away.accountId),
                    effort: undefined,
                  }
            // Started afresh, a stand-in still stands in for the lead it was given.
            const standsIn = Option.getOrUndefined(yield* standInOf(previous.sessionId, limits.sameModel))
            // A model or effort the person picks while it starts is the fresh session's, as is one picked as this began.
            const to = handing(
              previous.thread.threadId,
              previous,
              { agentId: fresh.entry.definition.id, model: fresh.model, effort: fresh.effort },
              previous.nextLead,
            )
            holder = to
            const sessionId = yield* createSession(thread, fresh.entry.definition.id, fresh.account, fresh.model, standsIn)
            const connected = yield* connectSession(thread, sessionId, fresh.entry, fresh.account, fresh.model, fresh.effort, call).pipe(
              Effect.catchTag('WorkerTaken', takenWords),
            )
            yield* Effect.andThen(
              stopRunning(previous, { state: 'superseded', by: sessionId }),
              addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
                source: 'runtime',
                severity: 'info',
                title:
                  fresh.said ??
                  (reason === 'moved'
                    ? `Started ${previous.entry.definition.name} afresh in its new folder.`
                    : startedAfreshWords(previous.entry.definition.name)),
              }),
            ).pipe(beforeTakingOver(connected))
            yield* activate(
              connected,
              {
                ...brief,
                closing:
                  thread.role === 'coordinator'
                    ? 'Carry the conversation on from where it stands.'
                    : 'Carry on with the task from where it stands.',
                starting: 'handover',
              },
              previous.blockedInputs,
              adopting(to),
              call,
            )
            yield* adopted(previous.thread.threadId, to)
          }).pipe(Effect.ensuring(Effect.sync(() => done()))),
        ).pipe(
          Effect.catchCause((cause) =>
            Effect.andThen(
              Effect.logWarning('Could not hand a session to a fresh one', cause),
              Effect.suspend(() => {
                if (holder !== undefined) handed(previous.thread.threadId, holder)
                if (threads.get(previous.thread.threadId) !== previous) return Effect.void
                // Stopped as it was handed over, its stop having answered: it stops, as the stop asked.
                if (stopped()) return exclusive(threadId, stopRunning(previous, { state: 'completed', reason: 'stopped' }))
                // Lost, it can't carry on: it stops, and the person is told.
                if (reason !== 'moved') return exclusive(previous.thread.threadId, cannotCarryOn(previous, reason.lost))
                // Startup failed and already said why. Keep the messages queued for a later attempt in the new folder, and what
                // was picked for it meanwhile.
                previous.moved = true
                previous.handover = 'none'
                return holder === undefined ? Effect.void : handedBack(previous, holder)
              }),
            ),
          ),
        )
      }

      /**
       * The person turned the agent off: each live session on it hands its thread to where its work goes now, from its next
       * turn (`changeLead`'s way), saying so. One with nowhere to go is left as it is.
       */
      const leaveAgent = (agentId: string) =>
        Effect.forEach(
          [...threads.values()].filter((running) => running.entry.definition.id === agentId && !running.stopping),
          (running) => leaveOne(running, false),
          { discard: true },
        )

      /**
       * One live session on an agent turned off: its thread handed on from its next turn to where its work goes now, saying so;
       * whether it was. Where nothing can take it and `saying`, as a turn waits on it, the thread says that once instead.
       */
      const leaveOne = (running: Running, saying: boolean) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const agentId = running.entry.definition.id
          const at = { projectId: running.thread.projectId, threadId: running.thread.threadId, sessionId: running.sessionId }
          const [now] = yield* sql<{ model: string | null }>`SELECT model FROM provider_sessions WHERE id = ${running.sessionId}`
          const { input, said, refused } = yield* routed(
            { threadId: running.thread.threadId, agentId, ...(now?.model == null ? {} : { model: now.model }) },
            true,
          )
          if (input.agentId === agentId) {
            if (saying && refused !== undefined)
              yield* addItem(at, 'notice', { source: 'runtime', severity: 'warning', title: refused, handover: true })
            return false
          }
          const next = { agentId: input.agentId, ...(input.model === undefined ? {} : { model: input.model }) }
          const queued = yield* setLeadChoice(running, next, {
            choice: { agentId: input.agentId, model: input.model ?? null, effort: null },
          })
          if (queued && said !== undefined)
            yield* addItem(at, 'notice', { source: 'runtime', severity: 'info', title: said, handover: true })
          return queued
        }).pipe(
          Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not move a session off an agent turned off', cause), false)),
        )

      /**
       * A lost session that isn't started afresh: the turn's failure, said
       * plainly with the agent's own words under it, and the session
       * stopped, so Try again starts a fresh one rather than send to it again.
       */
      const cannotCarryOn = (previous: Running, said: string) =>
        Effect.gen(function* () {
          const { thread } = previous
          const name = previous.entry.definition.name
          yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId: previous.sessionId }, 'notice', {
            source: 'agent',
            severity: 'error',
            title: lostWords(name),
            ...(said === '' ? {} : { description: said }),
            failure: 'session_lost',
          })
          yield* stopRunning(previous, { state: 'completed', reason: 'settled' })
        }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not stop a lost session', cause)))

      // Quitting stops every session the way `stop` does: the turn ends, the process stops, and both are recorded.
      yield* Effect.addFinalizer(() =>
        Effect.andThen(
          reserve.leaving,
          Effect.forEach(
            [...threads.values()],
            (running) =>
              Effect.ignore(stopRunning(running, { state: 'completed', reason: 'shutdown' }).pipe(Effect.timeout(Duration.seconds(15)))),
            { concurrency: 'unbounded', discard: true },
          ),
        ),
      )

      const { placeOf, leadWorker, checkLeadPick } = makeThreadPlace({
        workers: runtimeConfig.workers,
        liveSession: (threadId) => threads.get(threadId)?.sessionId,
      })

      /**
       * Where a session asked for on a model the person turned off for its agent starts: the same model through another
       * agent with room, never another model unasked; only where none has it, the agent's strongest other model. Either way
       * the thread says so plainly. One already on the thread is left as it is, unless it is being replaced (`replacing`).
       * A review never goes to the lead it reviews.
       */
      const routed = <
        I extends { readonly threadId: string; readonly agentId: string; readonly model?: string; readonly accountId?: string },
      >(
        input: I,
        replacing: boolean,
      ) =>
        Effect.gen(function* () {
          if (!replacing && threads.has(input.threadId)) return { input, said: undefined }
          const thread = yield* placeOf(input.threadId)
          if (thread === undefined) return { input, said: undefined }
          const { lead } = thread
          const worker = yield* leadWorker(input.threadId)
          // A disconnected worker already has a wait path. Its readiness is checked when it comes back.
          if (worker?.connected === false && !replacing) return { input, said: undefined }
          const way = yield* limits.route({
            ...(worker === undefined ? {} : { accepts: worker.accepts }),
            agentId: input.agentId,
            model: input.model ?? null,
            projectId: thread.projectId,
            ...(lead === undefined ? {} : { reviewing: lead }),
          })
          if (way.kind === 'here') return { input, said: undefined }
          const from = yield* limits.named(input.agentId, input.model ?? null)
          const { model: _model, accountId: _account, ...rest } = input
          if (way.kind === 'elsewhere') {
            const moved = {
              ...rest,
              agentId: way.to.agentId,
              accountId: way.to.accountId,
              ...(way.to.model === null ? {} : { model: way.to.model }),
            } as I
            return { input: moved, said: (yield* routedWords(limits, from, way)).said }
          }
          // Off, and no other free to take the work: it doesn't start, saying so, and never asks to sign in to it.
          if (way.kind === 'off') return { input, said: undefined, refused: (yield* routedWords(limits, from, way)).refused ?? OFF_WAITS }
          const unavailable = worker?.refuses({ agentId: input.agentId, model: input.model ?? null })
          if (unavailable !== undefined) return { input, said: undefined, refused: unavailable }
          const instead = yield* limits.modelFor({
            ...(worker === undefined ? {} : { accepts: worker.accepts }),
            agentId: input.agentId,
            projectId: thread.projectId,
            ...(lead === undefined ? {} : { reviewing: lead }),
          })
          // A review with no model left but the lead's own doesn't start: on the agent's default, it could be the lead itself.
          if (lead !== undefined && instead === null)
            return {
              input,
              said: undefined,
              refused: `${routeWords({ from })} A review never goes to the lead it reviews, so it waits until another model is free.`,
            }
          const to = instead === null ? undefined : yield* limits.named(input.agentId, instead)
          const kept = {
            ...rest,
            ...(input.accountId === undefined ? {} : { accountId: input.accountId }),
            ...(instead === null ? {} : { model: instead }),
          } as I
          return { input: kept, said: routeWords({ from, ...(to === undefined ? {} : { to: { ...to, otherModel: true } }) }) }
        }).pipe(
          Effect.catchCause((cause) =>
            Effect.as(Effect.logWarning('Could not read where a model runs; starting as asked', cause), { input, said: undefined }),
          ),
          Effect.map((way): { readonly input: I; readonly said: string | undefined; readonly refused?: string } => way),
        )

      /** A session started where its model runs (`routed`), the thread saying where that isn't where it was asked for. */
      const start = (asked: Parameters<typeof startOn>[0], created?: Deferred.Deferred<string>, waiting?: Deferred.Deferred<void>) =>
        Effect.gen(function* () {
          const since = asked.stopsSince ?? stopsOf(asked.threadId)
          const { input, said, refused } = yield* routed(asked, false)
          if (refused !== undefined) return yield* new SessionFailed({ agentId: input.agentId, reason: refused, summary: refused })
          const sessionId = yield* startOn({ ...input, stopsSince: since }, created, waiting).pipe(
            Effect.catchTag('SessionFailed', (failed) => elsewhereIfGone(input, failed, since, (moved) => startOn(moved, created))),
          )
          if (said !== undefined && sessionId !== PICK_CHANGED) yield* sayRouted(input.threadId, sessionId, said)
          return sessionId
        })

      /**
       * A start whose agent stopped listing its model, and still didn't when asked again a while (`modelGone`,
       * sessionConnections.ts): the same model through another agent with room, never one the person turned it off for, nor
       * another model unasked, and never the lead a review reviews; the thread says so. One that doesn't list it either goes
       * on to the next, the first failure's words kept. Where none has it, or its thread was stopped meanwhile, the start fails
       * saying what happened, and its step asks the person. Any other failure stays as it is.
       */
      const elsewhereIfGone = <
        I extends { readonly threadId: string; readonly agentId: string; readonly model?: string; readonly accountId?: string },
        E,
        R,
      >(
        input: I,
        failed: SessionFailed,
        since: number,
        again: (moved: I) => Effect.Effect<string, E, R>,
      ) =>
        Effect.gen(function* () {
          const model = failed.modelGone
          if (model === undefined) return yield* failed
          const thread = yield* placeOf(input.threadId).pipe(Effect.orElseSucceed(() => undefined))
          const worker = yield* leadWorker(input.threadId).pipe(Effect.orElseSucceed(() => undefined))
          const tried: Array<string> = []
          const failing = (more: string) =>
            new SessionFailed({ agentId: failed.agentId, reason: failed.reason, summary: `${failed.summary} ${more}`, modelGone: model })
          for (;;) {
            if (stopsOf(input.threadId) !== since) return yield* failed
            const way =
              thread === undefined
                ? undefined
                : yield* limits
                    .route({
                      agentId: input.agentId,
                      model,
                      projectId: thread.projectId,
                      gone: true,
                      besides: tried,
                      ...(worker === undefined ? {} : { accepts: worker.accepts }),
                      ...(thread.lead === undefined ? {} : { reviewing: thread.lead }),
                    })
                    .pipe(
                      Effect.map((found) => (found.kind === 'elsewhere' ? found.to : undefined)),
                      Effect.catchCause((cause) =>
                        Effect.as(Effect.logWarning('Could not look for another agent with a model gone from its own', cause), undefined),
                      ),
                    )
            const names = yield* Effect.forEach(tried, (agentId) =>
              Effect.map(limits.named(agentId, null), (one) => one.agent).pipe(Effect.orElseSucceed(() => agentId)),
            )
            if (way === undefined)
              return yield* failing(
                names.length === 0
                  ? 'No other agent with room offers it.'
                  : `${names.join(' and ')} stopped listing it too, and no other agent with room offers it.`,
              )
            const { model: _model, accountId: _account, ...rest } = input
            // Its start counts stops from the first one's, and starts nothing once one came (`startLocked`).
            const moved = {
              ...rest,
              agentId: way.agentId,
              accountId: way.accountId,
              ...(way.model === null ? {} : { model: way.model }),
              stopsSince: since,
              handedOn: true,
            } as unknown as I
            const to = yield* limits
              .named(way.agentId, way.model, way.accountId)
              .pipe(Effect.orElseSucceed(() => ({ agent: way.agentId, model: way.model })))
            const started = yield* Effect.exit(again(moved))
            if (started._tag === 'Failure') {
              const error = Cause.findErrorOption(started.cause)
              const other = Option.isSome(error) && error.value instanceof SessionFailed ? error.value : undefined
              if (stopsOf(input.threadId) !== since) return yield* failed
              // That one refused it too, as gone from its list or as never offered by what Althar knew: on to the next.
              if (other?.modelGone !== undefined || other?.modelRefused !== undefined) {
                tried.push(way.agentId)
                continue
              }
              return yield* failing(
                `${to.agent} couldn't take it over: ${other === undefined ? summarize(started.cause) : other.summary}`.trim(),
              )
            }
            // Named as the agent taking it over lists it: the one it went from no longer does.
            const from = yield* limits.named(input.agentId, null).pipe(Effect.orElseSucceed(() => ({ agent: input.agentId })))
            yield* sayRouted(input.threadId, started.value, goneWords({ from: { agent: from.agent, model: to.model ?? model }, to }))
            return started.value
          }
        })

      /** Whether a thread's task runs on a worker: its lead's start there may wait for it. */
      const onWorker = (threadId: string) =>
        Effect.gen(function* () {
          if (runtimeConfig.workers === undefined) return false
          const sql = yield* SqlClient.SqlClient
          const [thread] = yield* sql<{ taskId: string }>`SELECT task_id FROM threads WHERE id = ${threadId} AND kind = 'task'`
          return thread !== undefined && (yield* taskWorker(thread.taskId)) !== null
        })

      /**
       * The person's own start, as `start`, answered without waiting for a worker another run holds: on a worker, it goes on
       * in the background once its session is recorded or it waits for the worker, the thread saying for whom
       * (`waitForWorker`). What fails before then fails here, as a start does.
       */
      const startAside = (asked: Parameters<typeof startOn>[0]) =>
        Effect.gen(function* () {
          const created = yield* Deferred.make<string>()
          const waiting = yield* Deferred.make<void>()
          const starting = start(asked, created, waiting).pipe(Effect.tapError((error) => unstarted(asked, created, error)))
          if (!(yield* onWorker(asked.threadId))) return yield* starting
          const background = yield* Effect.forkIn(
            starting.pipe(
              Effect.tapCause((cause) =>
                Effect.flatMap(Deferred.isDone(created), (detached) =>
                  detached && !Cause.hasInterruptsOnly(cause)
                    ? Effect.logWarning('A start that waited for its worker did not start', cause)
                    : Effect.void,
                ),
              ),
            ),
            sessionsScope,
          )
          // Answered once its session is recorded, or once it waits for its worker, with no session yet.
          return yield* Effect.raceFirst(
            Fiber.join(background),
            Effect.raceFirst(Deferred.await(created), Effect.as(Deferred.await(waiting), '')),
          )
        })

      /**
       * The person's start that failed before its session was recorded, as where the model asked for isn't offered: said in
       * the thread as a start that failed, with what it was started on, so what waits for it shows as unsent and Try again
       * starts it so again. One that failed after says so itself (sessionConnections.ts).
       */
      const unstarted = (asked: Parameters<typeof startOn>[0], created: Deferred.Deferred<string>, error: unknown) =>
        Effect.gen(function* () {
          // Any refusal of a thread that is there is said, a model or account no longer offered included; one running isn't one.
          if ((yield* Deferred.isDone(created)) || error instanceof SessionRunning) return
          const sql = yield* SqlClient.SqlClient
          const [thread] = yield* sql<{ projectId: ProjectId }>`SELECT project_id FROM threads WHERE id = ${asked.threadId}`
          if (thread === undefined) return
          const name = yield* (yield* Agents).get(asked.agentId).pipe(
            Effect.map((entry) => entry.definition.name),
            Effect.orElseSucceed(() => asked.agentId),
          )
          const said = error instanceof SessionFailed ? error.summary : words(error, (agentId) => agentId).message
          yield* addItem({ projectId: thread.projectId, threadId: asked.threadId }, 'notice', {
            source: 'runtime',
            severity: 'error',
            title: `${name} couldn't start.`,
            ...(said === '' ? {} : { description: said }),
            startFailed: { agentId: asked.agentId, model: asked.model ?? null, effort: asked.effort ?? null },
          })
        }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not say a start failed', cause)))

      /** Another agent taking the thread over, where its model runs (`routed`), as `start`. */
      const switchAgent = (asked: Parameters<typeof switchOn>[0]) =>
        Effect.gen(function* () {
          const since = stopsOf(asked.threadId)
          const { input, said, refused } = yield* routed(asked, true)
          if (refused !== undefined) return yield* new SessionFailed({ agentId: input.agentId, reason: refused, summary: refused })
          const sessionId = yield* switchOn({ ...input, stopsSince: since }).pipe(
            Effect.catchTag('SessionFailed', (failed) => elsewhereIfGone(input, failed, since, switchOn)),
          )
          if (said !== undefined) yield* sayRouted(input.threadId, sessionId, said)
          return sessionId
        })

      const sayRouted = (threadId: string, sessionId: string, said: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [thread] = yield* sql<{ projectId: ProjectId }>`SELECT project_id FROM threads WHERE id = ${threadId}`
          if (thread === undefined) return
          yield* addItem({ projectId: thread.projectId, threadId, sessionId }, 'notice', {
            source: 'runtime',
            severity: said.includes('a different model') || said.includes('no other agent') ? 'warning' : 'info',
            title: said,
            handover: true,
          })
        })

      const startLastOnce = (threadId: string, recovering?: string, goalRevision?: number, goesOn = false, stopsSince?: number) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [last] = yield* sql<{
            id: string
            projectId: ProjectId
            agentId: string
            accountId: string | null
            model: string | null
            effort: string | null
            startedAt: string
          }>`
            SELECT s.id, s.project_id, s.agent_id, s.account_id, s.model, s.effort, s.started_at
            FROM provider_sessions s
            WHERE s.thread_id = ${threadId}
            ORDER BY (SELECT max(f.sequence) FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id) DESC,
              s.started_at DESC, s.rowid DESC LIMIT 1`
          if (last === undefined) return false
          // Start on the same effective team every view shows, including a pick made after a prior change to its plan.
          const [changed] = yield* sql<{ at: string | null; agentId: string | null; model: string | null; effort: string | null }>`
            SELECT coalesce(json_extract(p.parameters, '$.leadChanged'), p.proposed_at) AS at, json_extract(s.value, '$.agentId') AS agent_id,
              json_extract(s.value, '$.model') AS model, json_extract(s.value, '$.effort') AS effort
            FROM threads t JOIN task_plans p ON p.task_id = t.task_id AND p.state IN ('proposed', 'accepted'),
              json_each(p.parameters, '$.steps') s
            WHERE t.id = ${threadId} AND t.kind = 'task' AND json_extract(s.value, '$.key') = 'implement'
            ORDER BY p.proposed_at DESC LIMIT 1`
          // A start that waited for its worker starts with the agent it was asked for, unless its lead was changed since.
          const kept = yield* keptOf(threadId)
          const again = { seen: kept }
          const asked = askedOf(kept)
          if (asked !== undefined && asked.at >= last.startedAt && (changed?.at == null || asked.at >= changed.at)) {
            if (
              (yield* start({
                threadId,
                agentId: asked.agentId,
                again,
                ...(recovering === undefined ? {} : { recovering }),
                ...(goalRevision === undefined ? {} : { goalRevision }),
                ...(stopsSince === undefined ? {} : { stopsSince }),
                goesOn,
                ...(asked.model === undefined ? {} : { model: asked.model }),
                ...(asked.effort === undefined ? {} : { effort: asked.effort }),
                ...(asked.accountId === undefined ? {} : { accountId: asked.accountId }),
              })) === PICK_CHANGED
            )
              return PICK_CHANGED
            return true
          }
          const live = threads.get(threadId)
          const planned = changed?.agentId != null
          // With no plan to name one, the last on the thread, on what was picked of it that it never took: a session that ended
          // in the middle of a turn, as Althar quit or crashed, ended before its pick.
          const team =
            changed?.agentId == null
              ? yield* teamLeadOf(
                  threadId,
                  {
                    key: 'implement',
                    agentId: last.agentId,
                    model: last.model,
                    ...(last.effort === null ? {} : { effort: last.effort }),
                    skipped: false,
                  },
                  null,
                  { sessionId: last.id, nextLead: live?.sessionId === last.id ? live.nextLead : undefined },
                )
              : yield* teamLeadOf(
                  threadId,
                  {
                    key: 'implement',
                    agentId: changed.agentId,
                    model: changed.model,
                    ...(changed.effort === null ? {} : { effort: changed.effort }),
                    skipped: false,
                  },
                  changed.at,
                  threads.get(threadId),
                )
          // The last lead stood in for the one a usage limit stopped (standIn.ts): that one leads again where it has usage again,
          // after a stop or a restart too; else the stand-in carries on standing in.
          const standing =
            !planned || (team.agentId === last.agentId && team.model === last.model)
              ? Option.getOrUndefined(yield* standInOf(last.id, limits.sameModel))
              : undefined
          // Queued back to the lead it stood in for as it stopped, it stands in still: nobody picked another since.
          const on = standing !== undefined && !planned ? last : team
          // Queued back by `giveBack` before the stop, it is still standing in: the given lead starts, as it would have.
          if (standing !== undefined && (yield* backFrom(standing, last.projectId))) {
            const standingStarted = yield* start({
              threadId,
              agentId: standing.agentId,
              again,
              ...(recovering === undefined ? {} : { recovering }),
              ...(goalRevision === undefined ? {} : { goalRevision }),
              ...(stopsSince === undefined ? {} : { stopsSince }),
              goesOn,
              ...(standing.model === null ? {} : { model: standing.model }),
              ...(standing.effort === null ? {} : { effort: standing.effort }),
            })
            if (standingStarted === PICK_CHANGED) return PICK_CHANGED
            yield* addItem({ projectId: last.projectId, threadId }, 'notice', {
              source: 'runtime',
              severity: 'info',
              title: backWords({
                given: yield* limits.named(standing.agentId, standing.model, standing.accountId),
                standIn: yield* limits.named(last.agentId, last.model, last.accountId),
                ...(standing.why === undefined ? {} : { why: standing.why }),
              }),
              about: standing.why === 'stall' ? 'stall' : 'limit',
              handover: true,
            })
            return true
          }
          const started = yield* start({
            threadId,
            agentId: on.agentId,
            again,
            ...(recovering === undefined ? {} : { recovering }),
            ...(goalRevision === undefined ? {} : { goalRevision }),
            ...(stopsSince === undefined ? {} : { stopsSince }),
            goesOn,
            ...(on.model === null ? {} : { model: on.model }),
            ...(on.effort == null ? {} : { effort: on.effort }),
            ...(standing === undefined ? {} : { standsIn: standing }),
          })
          return started === PICK_CHANGED ? PICK_CHANGED : true
        })
      /**
       * Starts the agent last on the thread again (`startLastOnce`): read again from the start where the agent the person
       * asked for changed between reading it and starting, as a start the window made meanwhile keeps one. Given `stopsSince`,
       * the thread's stops counted as it was asked for, one counted since starts nothing.
       */
      const startLast = (threadId: string, recovering?: string, goalRevision?: number, goesOn = false, stopsSince?: number) =>
        Effect.gen(function* () {
          for (;;) {
            const started = yield* startLastOnce(threadId, recovering, goalRevision, goesOn, stopsSince)
            if (started !== PICK_CHANGED) return started
          }
        })

      /** Says in its thread that what waits there started no agent. */
      const sayWaits = (one: { readonly projectId: ProjectId; readonly threadId: string }) =>
        run(
          addItem({ projectId: one.projectId, threadId: one.threadId }, 'notice', {
            source: 'runtime',
            severity: 'error',
            title: 'The waiting message could not resume.',
            description: 'Start the agent again to carry on. Your message is still queued.',
          }),
        ).pipe(Effect.ignore)

      const startingAgain = yield* Background
      startOnWhatWasSaid = (threadId, since) =>
        Effect.asVoid(
          startingAgain.fork(
            'Sessions.startAgain',
            Effect.gen(function* () {
              const waits = (yield* recoverable).find((one) => one.threadId === threadId)
              if (stopsOf(threadId) !== since || waits === undefined) return
              yield* run(startLast(threadId)).pipe(
                Effect.catchTag('SessionRunning', () => Effect.void),
                Effect.catchCause((cause) =>
                  Effect.gen(function* () {
                    yield* Effect.logWarning('Could not start an agent on what was said as the last one stopped', cause)
                    // Stopped or started meanwhile, there is nothing to say; and a session that was made says why it couldn't start.
                    if (stopsOf(threadId) !== since || threads.has(threadId)) return
                    if ((yield* recoverable).some((one) => one.threadId === threadId && one.sessionId === waits.sessionId))
                      yield* sayWaits(waits)
                  }),
                ),
              )
            }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not read what waits on a thread', cause))),
            sessionsScope,
          ),
        )

      wakeRetired = (threadId) =>
        Effect.asVoid(
          Effect.forkIn(
            run(Effect.flatMap(inputWaiting(threadId), (waiting) => (waiting ? startLast(threadId) : Effect.succeed(false)))).pipe(
              Effect.catchTag('SessionRunning', () => Effect.succeed(true)),
              Effect.catchCause((cause) =>
                Cause.hasInterruptsOnly(cause)
                  ? Effect.interrupt
                  : Effect.andThen(
                      Effect.logWarning('Could not wake an idle coordinator', { threadId, cause }),
                      run(
                        Effect.gen(function* () {
                          if (threads.has(threadId) || !(yield* inputWaiting(threadId))) return
                          const { projectId } = yield* loadThread(threadId)
                          const failure = Option.getOrUndefined(Cause.findErrorOption(cause))
                          const next = failure instanceof SessionFailed ? failure.summary : 'Send another message to try again.'
                          yield* addItem({ projectId, threadId }, 'notice', {
                            source: 'runtime',
                            severity: 'error',
                            title: 'The coordinator couldn’t start.',
                            description: `${next} Your earlier message is still queued.`,
                          })
                        }),
                      ).pipe(Effect.catchCause((error) => Effect.logWarning('Could not record the coordinator’s wake failure', error))),
                    ),
              ),
            ),
            sessionsScope,
          ),
        )

      // The lock serializes retirement with starts and handovers. Mark it before the final queue check so a message
      // accepted during shutdown arranges a fresh session as soon as its input burst is flushed.
      const retire = (running: Running) =>
        exclusive(
          running.thread.threadId,
          Effect.gen(function* () {
            const threadId = running.thread.threadId
            const now = yield* Clock.currentTimeMillis
            // Another fiber can start a handover while the store or the busy check is read.
            const handingOver = () => running.handover === 'under_way'
            if (
              threads.get(threadId) !== running ||
              running.thread.role !== 'coordinator' ||
              running.stopping ||
              now - idleSince(running) < coordinatorIdle ||
              running.leadHeld ||
              running.settingLead ||
              handingOver() ||
              running.deliveryHeld !== null ||
              [...running.background.values()].some((left) => left.ended === null) ||
              running.callsOpen.size > 0 ||
              inputBatches.pending(threadId)
            )
              return
            if ((yield* busyNow(threadId)) || (yield* inputWaiting(threadId))) return
            if (
              inputBatches.pending(threadId) ||
              running.turnRunning ||
              running.leadHeld ||
              running.settingLead ||
              handingOver() ||
              running.deliveryHeld !== null ||
              now - idleSince(running) < coordinatorIdle ||
              running.callsOpen.size > 0 ||
              [...running.background.values()].some((left) => left.ended === null)
            )
              return
            running.stopping = true
            retired.add(threadId)
            const waiting = yield* inputWaiting(threadId).pipe(
              Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not check an idle coordinator’s queue', cause), true)),
            )
            if (
              inputBatches.pending(threadId) ||
              waiting ||
              running.leadHeld ||
              running.settingLead ||
              handingOver() ||
              running.deliveryHeld !== null ||
              now - idleSince(running) < coordinatorIdle ||
              running.callsOpen.size > 0 ||
              [...running.background.values()].some((left) => left.ended === null) ||
              (yield* busyNow(threadId))
            ) {
              running.stopping = false
              retired.delete(threadId)
              yield* Queue.offer(running.wake, undefined)
              return
            }
            if (runtimeConfig.idle?.beforeCoordinatorStop !== undefined) yield* runtimeConfig.idle.beforeCoordinatorStop(threadId)
            yield* stopRunning(running, { state: 'completed', reason: 'idle' })
          }),
        )
      /** An idle session let go for what waits (`retireIdle`), looked at again under the thread's lock. */
      const retireIdle = (threadId: string, sessionId: string) =>
        exclusive(
          threadId,
          Effect.gen(function* () {
            const running = threads.get(threadId)
            if (running === undefined) return false
            const quiet = () =>
              threads.get(threadId) === running &&
              running.sessionId === sessionId &&
              !running.stopping &&
              !running.turnRunning &&
              !running.leadHeld &&
              !running.settingLead &&
              running.handover !== 'under_way' &&
              running.deliveryHeld === null &&
              running.callsOpen.size === 0 &&
              ![...running.background.values()].some((left) => left.ended === null) &&
              !inputBatches.pending(threadId)
            if (!quiet() || (yield* busyNow(threadId)) || (yield* inputWaiting(threadId)) || !quiet()) return false
            running.stopping = true
            retired.add(threadId)
            // Said to meanwhile: it stays.
            if ((yield* inputWaiting(threadId)) || inputBatches.pending(threadId)) {
              running.stopping = false
              retired.delete(threadId)
              yield* Queue.offer(running.wake, undefined)
              return false
            }
            if (runtimeConfig.idle?.beforeCoordinatorStop !== undefined) yield* runtimeConfig.idle.beforeCoordinatorStop(threadId)
            yield* stopRunning(running, { state: 'completed', reason: 'idle' })
            return true
          }),
        )
      yield* (yield* Background).every(
        'Sessions.idle',
        idleSweep,
        Effect.flatMap(Clock.currentTimeMillis, (now) =>
          Effect.forEach(
            [...threads.values()],
            (one) =>
              run(
                Effect.gen(function* () {
                  if (one.turnRunning || one.leadHeld) return
                  if (canCompactWhileIdle(one)) {
                    // A full coordinator stays awake through the cache window so it can compact before retiring.
                    if (!idleCompactionDue(one, now, compactionIdle)) return
                    if (one.thread.role !== 'coordinator' || Option.isNone(yield* limits.outAccount(one.account.id))) {
                      yield* Queue.offer(one.wake, undefined)
                      return
                    }
                  }
                  if (one.thread.role === 'coordinator') yield* retire(one)
                }),
              ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not check an idle session', cause))),
            { concurrency: 'unbounded', discard: true },
          ),
        ),
        { scope: sessionsScope },
      )

      const wakeGoal = (running: Running, revision: number, lead?: GoalLead) =>
        Effect.gen(function* () {
          const { threadId } = running.thread
          if ((yield* runnableGoal(threadId))?.revision !== revision) return
          // One on its way out takes nothing up: once it has gone, another does.
          if (running.stopping) {
            yield* Deferred.await(running.ended)
            return yield* kickGoal(threadId, revision, lead)
          }
          if (running.deliveryHeld === 'transient' && running.heldTurn !== undefined) {
            const sql = yield* SqlClient.SqlClient
            const [held] = yield* sql<{ goalRound: number }>`SELECT goal_round FROM turn_deliveries WHERE id = ${running.heldTurn}`
            if (held?.goalRound === 1 && (yield* runnableGoal(threadId))?.revision === revision) running.deliveryHeld = null
          }
          if (lead !== undefined && (running.entry.definition.id !== lead.agentId || lead.model !== undefined || lead.effort !== undefined))
            yield* setLeadChoice(running, lead, {
              goalRevision: revision,
              choice: { agentId: lead.agentId, model: lead.model ?? null, effort: lead.effort ?? null },
            })
          yield* Queue.offer(running.wake, undefined)
        })

      const kickGoal = (threadId: string, revision: number, lead?: GoalLead): Effect.Effect<void, never, Store> =>
        Effect.gen(function* () {
          const goal = yield* runnableGoal(threadId)
          if (goal?.revision !== revision) return
          if (goal.rounds >= goal.roundLimit) return yield* endGoalRound(threadId, revision, null)
          const running = threads.get(threadId)
          if (running !== undefined) return yield* wakeGoal(running, revision, lead)
          if (lead !== undefined) yield* start({ threadId, goalRevision: revision, ...lead })
          else if (!(yield* startLast(threadId, undefined, revision))) {
            const saved = yield* goalLaunchChoice(threadId)
            if (saved === undefined) yield* endGoalRound(threadId, revision, 'Choose a lead, then resume the goal.')
            else yield* start({ threadId, goalRevision: revision, ...saved })
          }
        }).pipe(
          Effect.catchTag('SessionRunning', () =>
            Effect.suspend(() => {
              const running = threads.get(threadId)
              return running === undefined ? Effect.void : wakeGoal(running, revision, lead)
            }),
          ),
          Effect.catchCause((cause) =>
            Effect.gen(function* () {
              if (threads.has(threadId) || (yield* runnableGoal(threadId))?.revision !== revision) return
              yield* Effect.logWarning('Could not start the goal’s lead', cause)
              yield* endGoalRound(threadId, revision, 'The lead could not start. Check its connection and resume the goal.')
            }).pipe(Effect.ignore),
          ),
        )

      const recoverGoals = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const active = yield* sql<{ threadId: string; revision: number }>`
          SELECT g.thread_id, g.generation AS revision FROM thread_goals g
          JOIN threads t ON t.id = g.thread_id
          WHERE g.status = 'active'
            AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.task_id AND r.state = 'running')`
        yield* Effect.forkIn(
          run(Effect.forEach(active, (goal) => kickGoal(goal.threadId, goal.revision), { discard: true })),
          sessionsScope,
        )
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not recover goals', cause)))

      let recovering = false
      const recoverQueued = Effect.suspend(() => {
        if (recovering) return Effect.void
        recovering = true
        return Effect.asVoid(
          Effect.forkIn(
            Effect.forEach(
              [...new Map(recovery.map((one) => [one.threadId, one])).values()],
              (one) =>
                run(startLast(one.threadId, one.sessionId)).pipe(
                  Effect.catchCause((cause) =>
                    Effect.andThen(Effect.logWarning('Could not resume queued input after restart', cause), sayWaits(one)),
                  ),
                ),
              { discard: true },
            ),
            sessionsScope,
          ),
        )
      })

      /**
       * Tries again what failed on a thread, unless it is stopped after: the stop calls it off from here, whatever is read
       * first, and nothing said is let go or put back in line.
       */
      const tryAgain = (threadId: string, byPerson = false) =>
        Effect.suspend(() => {
          const since = stopsOf(threadId)
          return Effect.acquireUseRelease(
            startCall(threadId, () => stoppedSince(threadId, since)),
            ({ stopped }) => tryAgainSince(threadId, byPerson, since, stopped),
            ({ done }) => Effect.sync(done),
          )
        })

      const tryAgainSince = (threadId: string, byPerson: boolean, since: number, stopped: () => boolean) =>
        Effect.gen(function* () {
          const retry = yield* retryOf(threads, threadId)
          const { last, retryable } = retry
          if (!retryable) return false
          const sql = yield* SqlClient.SqlClient
          const stillWanted = Effect.suspend(() => (stopped() ? stoppedStart(retry.agentId) : Effect.void))
          // The person's own Try again lets go what was held for them, before anything starts; anyone else's leaves it aside.
          if (byPerson) yield* sql.withTransaction(Effect.andThen(stillWanted, releaseHeld(threadId, instance.personId)))
          const aside = byPerson
            ? undefined
            : yield* Effect.map(heldForPerson(threadId), (ids) => (ids.length === 0 ? undefined : new Set(ids)))
          if ('started' in retry && retry.started !== undefined) {
            yield* start({ threadId, ...retry.started, stopsSince: since })
            return true
          }
          const previous = threads.get(threadId)
          // A stop with nothing to stop, before it, calls off no turn of it.
          if (previous !== undefined) previous.stopNext = undefined
          if (previous?.deliveryHeld === 'recovery') {
            previous.blockedInputs = aside
            previous.deliveryHeld = null
            yield* Queue.offer(previous.wake, undefined)
            return true
          }
          // A lost idle session, including an error kept by an older version: start afresh from the thread's record.
          // One cut short goes on; after one that was done, a chat waits for what is asked next. A compaction asks for nothing of
          // a chat's work, however it ended: tried again, it only compacts. Nor is there anything to go on with once what a turn
          // was asked went back to the queue, or was taken back from there, or the person interrupted it; and a goal asks for its own rounds.
          const own = last !== undefined && last.compacting === 0 && last.back === 0 && last.goalRound === 0 && last.stopped === 0
          const goesOn = own && last.state !== 'completed'
          if (last?.state !== 'failed') return yield* startLast(threadId, undefined, undefined, goesOn, since)
          // Its input, including news, unless it waits already, as after a usage limit or a lost connection. Tried again by
          // anyone but the person, what they said in it is held for them, and goes only at their own word.
          const said = yield* sql<{ id: string; theirs: number }>`
            SELECT i.id, (a.kind = 'person' AND i.sender_kind IN ('window', 'paired_device')) AS theirs
            FROM turn_delivery_inputs di JOIN user_inputs i ON i.id = di.user_input_id JOIN actors a ON a.id = i.author_actor_id
            WHERE di.delivery_id = ${last.id} AND i.state NOT IN ('queued', 'withdrawn')`
          const holds = byPerson ? [] : said.filter((input) => input.theirs === 1).map((input) => input.id)
          yield* sql.withTransaction(
            Effect.andThen(
              stillWanted,
              Effect.forEach(
                said,
                (input) =>
                  Effect.gen(function* () {
                    const revision = yield* change('user_inputs', input.id, {
                      state: 'queued',
                      ...(holds.includes(input.id) ? { heldForPerson: 1 } : {}),
                    })
                    yield* fact({
                      projectId: last.projectId,
                      aggregateType: 'user_input',
                      aggregateId: input.id,
                      revision,
                      type: 'user_input.requeued',
                      actorId: instance.personId,
                    })
                  }),
                { discard: true },
              ),
            ),
          )
          // Back in the queue, it asks for itself, and for nothing if it is taken back from there: only a request that came with
          // the brief is the brief's to ask again.
          const briefAsks = goesOn && said.length === 0
          const running = threads.get(threadId)
          if (running !== undefined && !running.stopping) {
            running.blockedInputs = aside === undefined && holds.length === 0 ? undefined : new Set([...(aside ?? []), ...holds])
            running.deliveryHeld = null
            if (running.retryBrief !== undefined) running.brief = running.retryBrief
            // Asked to go on, as `startLast` is below: a chat's session that waited for the person's words waits no longer.
            if (briefAsks && running.brief?.waitsForWords === true) {
              const { waitsForWords: _, ...brief } = running.brief
              running.brief = brief
            }
            yield* Queue.offer(running.wake, undefined)
          } else return yield* startLast(threadId, undefined, undefined, briefAsks, since)
          return true
        })

      return Sessions.of({
        recoverGoals: run(recoverGoals),
        kickGoal: (threadId, revision, lead) => Effect.asVoid(Effect.forkIn(run(kickGoal(threadId, revision, lead)), sessionsScope)),
        cancelGoalRound: (threadId, turnId) =>
          Effect.asVoid(
            Effect.forkIn(
              Effect.suspend(() => {
                const running = threads.get(threadId)
                if (running?.goalRoundTurn !== turnId || running.promptSent === null) return Effect.void
                return Deferred.await(running.promptSent).pipe(
                  Effect.timeoutOption(Duration.seconds(5)),
                  Effect.andThen(
                    Effect.suspend(() =>
                      running.goalRoundTurn === turnId && threads.get(threadId) === running
                        ? Effect.ignore(running.agent.interrupt)
                        : Effect.void,
                    ),
                  ),
                )
              }),
              sessionsScope,
            ),
          ),
        recoverQueued,
        start: ({ waitsAside, ...input }) => run(waitsAside === true ? startAside(input) : start(input)),
        startLast: (threadId) => run(startLast(threadId)),
        tryAgain: (threadId, byPerson) => run(tryAgain(threadId, byPerson)),
        retryable: (threadId) => run(Effect.map(retryOf(threads, threadId), (retry) => retry.retryable)),
        retriesNothingOfTheirs: (threadId) => run(retriesNothingOfTheirs(threadId)),
        accepting: inputBatches.accepting,
        placement: (threadId) => run(placement(threadId)),
        send: (input) => run(send(input)),
        noteQueued: (threadId) =>
          run(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const [thread] = yield* sql<{ projectId: ProjectId }>`SELECT project_id FROM threads WHERE id = ${threadId}`
              if (thread === undefined) return 0
              const waiting = yield* sql<{ id: string }>`
                SELECT i.id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                WHERE i.thread_id = ${threadId} AND i.state = 'queued' AND a.kind <> 'person' AND i.body <> ${COMPACT}`
              yield* sql.withTransaction(
                Effect.forEach(
                  waiting,
                  (input) =>
                    Effect.gen(function* () {
                      const revision = yield* change('user_inputs', input.id, { state: 'noted' })
                      yield* fact({
                        projectId: thread.projectId,
                        aggregateType: 'user_input',
                        aggregateId: input.id,
                        revision,
                        type: 'user_input.noted',
                        actorId: instance.systemId,
                      })
                    }),
                  { discard: true },
                ),
              )
              return waiting.length
            }),
          ),
        compact: (input) =>
          run(
            Effect.gen(function* () {
              if (!threads.has(input.threadId)) return yield* new NotFound({ kind: 'agent on the thread', id: input.threadId })
              yield* send({ envelope: input.envelope, threadId: input.threadId, body: COMPACT, disposition: 'after_current', quiet: true })
            }),
          ),
        forget: (input) =>
          run(
            exclusive(
              input.threadId,
              Effect.gen(function* () {
                // Only a project's coordinator forgets: a task's lead is stopped by Stop, not by this.
                yield* coordinatorRow(input.threadId)
                const running = threads.get(input.threadId)
                if (running !== undefined) yield* stopRunning(running, { state: 'completed', reason: 'stopped' })
                yield* forgetItems({ envelope: input.envelope, threadId: input.threadId, ended: running !== undefined })
              }),
            ),
          ),
        takeBack: (input) => run(takeBack(input)),
        undoTurn: (input) =>
          run(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const [item] = yield* sql<{ threadId: string }>`SELECT thread_id FROM thread_items WHERE id = ${input.itemId}`
              if (item === undefined) return yield* new NotFound({ kind: 'message', id: input.itemId })
              return yield* exclusive(
                item.threadId,
                Effect.gen(function* () {
                  const [receipt] =
                    yield* sql`SELECT 1 FROM command_receipts WHERE actor_id = ${input.envelope.actorId} AND command_id = ${input.envelope.commandId}`
                  if (receipt !== undefined) return yield* undoConversation(input)
                  const target = yield* undoTarget(input.itemId)
                  yield* canUndoTask(target.taskId, target.threadId)
                  const running = threads.get(item.threadId)
                  if (running !== undefined && (running.turnRunning || running.background.size > 0 || running.callsOpen.size > 0))
                    return yield* UndoRefused.of('stop_first')
                  const gate = yield* Deferred.make<void>()
                  undoing.set(item.threadId, gate)
                  return yield* Effect.gen(function* () {
                    if (running !== undefined) yield* stopRunning(running, { state: 'completed', reason: 'stopped' })
                    yield* pauseGoal(item.threadId, 'The conversation was undone. Check the work before resuming.')
                    yield* recoverTurnUndo(item.threadId)
                    const undone = yield* undoConversation(input)
                    yield* permissions.forgetAllowed(target)
                    return undone
                  }).pipe(
                    Effect.ensuring(
                      Effect.andThen(
                        Effect.sync(() => undoing.delete(item.threadId)),
                        Deferred.succeed(gate, undefined),
                      ),
                    ),
                  )
                }),
              )
            }),
          ),
        setModel: (input) => run(setModel(input)),
        setEffort: (input) => run(setEffort(input)),
        chooseLead: (input) =>
          run(
            Effect.gen(function* () {
              // While a switch or a fresh session takes the thread over, the pick is for that session, until it holds the thread.
              const holder = handovers.get(input.threadId)
              if (holder !== undefined) return yield* chooseHanded(input, holder)
              const running = threads.get(input.threadId)
              if (running === undefined || running.stopping) return yield* new NoSession({ threadId: input.threadId })
              const sql = yield* SqlClient.SqlClient
              const result = yield* sql.withTransaction(
                Effect.gen(function* () {
                  const [now] = yield* sql<{ model: string | null; effort: string | null }>`
                SELECT model, effort FROM provider_sessions WHERE id = ${running.sessionId}`
                  // Of the agent it is on, unless the picker named another: that one takes over as what is said next is delivered.
                  const agentId = input.agentId ?? running.entry.definition.id
                  const own = agentId === running.entry.definition.id
                  const on = own ? now : undefined
                  // What was chosen before and isn't set yet stands, but for what is chosen now.
                  const before = running.nextLead?.agentId === agentId ? running.nextLead : undefined
                  const model = input.model ?? before?.model
                  const effort = input.effort ?? before?.effort
                  if (!own || model !== undefined) yield* checkLeadPick(input.threadId, agentId, model)
                  const same = own && (model === undefined || model === now?.model) && (effort === undefined || effort === now?.effort)
                  // Back on what it is on, with nothing being set: nothing is left to take up. While one is being set it is kept, so it
                  // is set back after.
                  const next =
                    same && !running.settingLead
                      ? undefined
                      : {
                          agentId,
                          ...(model === undefined ? {} : { model }),
                          ...(effort === undefined ? {} : { effort }),
                        }
                  if (
                    !(yield* setLeadChoice(running, next, {
                      choice: {
                        agentId,
                        model: model ?? on?.model ?? null,
                        effort: effort ?? on?.effort ?? null,
                      },
                    }))
                  )
                    return yield* new NoSession({ threadId: input.threadId })
                  return same ? ('same' as const) : ('later' as const)
                }),
              )
              if (running.nextLead !== undefined) yield* Effect.forkIn(run(applyLead(running)), sessionsScope)
              return result
            }),
          ),
        wake: (threadId) =>
          Effect.suspend(() => {
            const running = threads.get(threadId)
            if (running === undefined) return Effect.void
            if (running.deliveryHeld === 'transient') running.deliveryHeld = null
            return Queue.offer(running.wake, undefined).pipe(Effect.asVoid)
          }),
        changeLead: (input) =>
          run(
            Effect.gen(function* () {
              const running = threads.get(input.threadId)
              if (running === undefined || running.stopping) return 'none' as const
              const sql = yield* SqlClient.SqlClient
              return yield* sql.withTransaction(
                Effect.gen(function* () {
                  const [now] = yield* sql<{ model: string | null; effort: string | null }>`
                SELECT model, effort FROM provider_sessions WHERE id = ${running.sessionId}`
                  const same =
                    running.entry.definition.id === input.agentId &&
                    (input.model === undefined || input.model === now?.model) &&
                    (input.effort === undefined || input.effort === now?.effort)
                  const next = same
                    ? undefined
                    : {
                        agentId: input.agentId,
                        ...(input.model === undefined ? {} : { model: input.model }),
                        ...(input.effort === undefined ? {} : { effort: input.effort }),
                      }
                  const sameAgent = running.entry.definition.id === input.agentId
                  if (
                    !(yield* setLeadChoice(running, next, {
                      choice: {
                        agentId: input.agentId,
                        model: input.model ?? (sameAgent ? (now?.model ?? null) : null),
                        effort: input.effort ?? (sameAgent ? (now?.effort ?? null) : null),
                      },
                    }))
                  )
                    return 'none' as const
                  return same ? ('same' as const) : ('later' as const)
                }),
              )
            }).pipe(Effect.orDie),
          ),
        giveBack: (input) =>
          run(
            Effect.gen(function* () {
              const running = threads.get(input.threadId)
              if (running === undefined) return false
              const sql = yield* SqlClient.SqlClient
              // Its model turned off on the stand-in's own agent, the given lead comes back as that model through another agent
              // with room, as any session started on it would (`routed`); none has it, the stand-in carries on.
              const asked = Option.getOrUndefined(yield* standInOf(input.sessionId, limits.sameModel))
              const way =
                asked !== undefined && asked.agentId === running.entry.definition.id && asked.model !== null
                  ? yield* limits.route({ agentId: asked.agentId, model: asked.model, projectId: running.thread.projectId })
                  : ({ kind: 'here' } as const)
              if (way.kind === 'none' || way.kind === 'off') return false
              // The lead given turned off since, as a whole: the stand-in carries on, rather than hand the thread to a third.
              if ((way.kind === 'elsewhere' && way.off !== undefined) || (asked !== undefined && (yield* isAgentOff(asked.agentId))))
                return false
              // One transaction: the stand-in still the lead, still standing in, and nothing chosen for it since, as the lead given
              // back is queued; a choice made meanwhile (chooseLead, changeLead) is never overwritten. No `choice` is recorded, so
              // the stand-in stays one until the given lead has started (`takeOver`), and a stop or restart before still gives it back.
              const queued = yield* sql.withTransaction(
                Effect.gen(function* () {
                  if (running.stopping || running.sessionId !== input.sessionId || running.handover !== 'none') return undefined
                  if (threads.get(input.threadId) !== running || running.nextLead !== undefined) return undefined
                  const standsIn = Option.getOrUndefined(yield* standInOf(input.sessionId, limits.sameModel))
                  if (standsIn === undefined || standsIn.agentId !== asked?.agentId || standsIn.model !== asked.model) return undefined
                  // The effort it was given goes with it either way, as `routed` keeps a session's.
                  const next = {
                    ...(way.kind === 'elsewhere'
                      ? { agentId: way.to.agentId, ...(way.to.model === null ? {} : { model: way.to.model }) }
                      : { agentId: standsIn.agentId, ...(standsIn.model === null ? {} : { model: standsIn.model }) }),
                    ...(standsIn.effort === null ? {} : { effort: standsIn.effort }),
                  }
                  return (yield* setLeadChoice(running, next, { onlyIfEmpty: true })) ? standsIn : undefined
                }),
              )
              if (queued === undefined) return false
              if (way.kind === 'elsewhere') {
                // Handed to another agent between turns (`takeOver`): said here, as that agent isn't the one it stood in for.
                const said = routeWords({
                  from: yield* limits.named(queued.agentId, queued.model),
                  to: yield* limits.named(way.to.agentId, way.to.model),
                })
                yield* addItem({ projectId: running.thread.projectId, threadId: input.threadId }, 'notice', {
                  source: 'runtime',
                  severity: 'info',
                  title: said,
                  about: queued.why === 'stall' ? 'stall' : 'limit',
                  handover: true,
                })
                return true
              }
              // The same agent on its own model again is set between turns, with no hand-over to say it: said here.
              if (queued.agentId === running.entry.definition.id) {
                const said = yield* backSaid(queued, running)
                if (said !== undefined)
                  yield* addItem({ projectId: running.thread.projectId, threadId: input.threadId }, 'notice', {
                    source: 'runtime',
                    severity: 'info',
                    title: said,
                    about: queued.why === 'stall' ? 'stall' : 'limit',
                    handover: true,
                  })
                yield* Effect.forkIn(run(applyLead(running)), sessionsScope)
              }
              return true
            }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not give a lead back', cause), false))),
          ),
        switchAgent: (input) => run(switchAgent(input)),
        leaveAgent: (agentId) => run(leaveAgent(agentId)),
        hostMoved: (projectId) => run(hostMoved(projectId)),
        ...threadMoves,
        interrupt: (threadId, by, background = false) =>
          Effect.gen(function* () {
            // Who stops a turn running, before anything is waited for: a stop asked meanwhile isn't the first.
            const now = threads.get(threadId)
            if (now?.turnRunning === true) now.stoppedBy ??= by
            // Where the thread's line stands as the person stops it. Not known, all that comes counts as said before.
            const after =
              by !== 'person'
                ? undefined
                : yield* sessionsSql<{ after: number }>`
                    SELECT coalesce(max(sequence), 0) AS after FROM user_inputs WHERE thread_id = ${threadId}`.pipe(
                    Effect.map((rows) => rows[0]?.after ?? 0),
                    Effect.orElseSucceed(() => Number.MAX_SAFE_INTEGER),
                  )
            const running = threads.get(threadId)
            if (running === undefined) return yield* new NoSession({ threadId })
            // Their stop of a turn yet to begin calls that one off, and of one whose prompt hasn't gone out, that prompt.
            if (after !== undefined) {
              if (running.turnRunning) running.calledOff = { after }
              else running.stopNext = { after, readied: running.leadHeld }
              // Its prompt hasn't begun to go out: called off, there is nothing of it to cancel.
              if (running.turnRunning && running.promptSent === null) {
                running.stoppedBy ??= by
                return
              }
            }
            // Who stops a turn running: its end says so, and the person's stop in the thread. The first stop's cancellation is
            // the one the agent answers, so a stop asked while it is still answering it (the person's Stop after a stall's,
            // or the other way about) never takes its cause.
            if (by !== undefined && running.turnRunning && running.stoppedBy === undefined) running.stoppedBy = by
            // Asked to stop before the prompt has reached the agent, there is nothing to cancel yet: the agent would take
            // the stop for the turn before this one, or lose it, while its prompt goes on. Wait until it has the prompt.
            const sent = running.promptSent
            const wasRunning = running.turnRunning
            const cancel = (sent === null ? Effect.void : Deferred.await(sent)).pipe(
              // A stop never waits longer than a turn's start would: a prompt that never went out has nothing to cancel.
              Effect.timeoutOption(Duration.seconds(5)),
              Effect.flatMap((ready) =>
                Effect.suspend(() =>
                  Option.isSome(ready) &&
                  threads.get(threadId) === running &&
                  running.promptSent === sent &&
                  running.turnRunning === wasRunning
                    ? Effect.ignore(running.agent.interrupt)
                    : Effect.void,
                ),
              ),
            )
            yield* background ? Effect.forkIn(cancel, running.scope) : cancel
          }),
        stop: (threadId) =>
          Effect.gen(function* () {
            // Every start waiting for its worker, under way (its worker's setup, its brief) or for its agent to list its model again,
            // is called off at once, without its thread's lock, which the first holds none of; nothing it would hand on starts.
            stops.set(threadId, stopsOf(threadId) + 1)
            const waits = [...(workerWaits.get(threadId) ?? [])]
            const listing = yield* callOffWaits(threadId)
            const held = yield* run(callOffHeld(threadId)).pipe(
              Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not call off a start waiting for its worker', cause), false)),
            )
            const waiting = waits.length === 0 && !listing && !held ? undefined : waits
            for (const one of waits) yield* Deferred.succeed(one, undefined)
            // A stop also cancels startup recovery that has not yet acquired this thread's lock.
            for (const one of recovery) if (one.threadId === threadId) recoveryInputs.delete(one.inputId)
            // Kept on what waits, however far this gets, so no launch carries it on: with no session there to have been stopped, as
            // one starts, and stopped again after more was said, its session's own stop says too little.
            yield* run(keepStopped(threadId))
            // A start holding the lock now, called off above, stops what it started itself: the stop doesn't wait for it.
            if (underWay(threadId)) return
            return yield* exclusive(
              threadId,
              Effect.suspend(() => {
                const running = threads.get(threadId)
                return running === undefined
                  ? waiting === undefined
                    ? Effect.fail(new NoSession({ threadId }))
                    : Effect.void
                  : stopRunning(running, { state: 'completed', reason: 'stopped' })
              }),
            )
          }),
        quiet: (threadId, effect) =>
          exclusive(
            threadId,
            Effect.suspend(() => (threads.has(threadId) ? Effect.succeed(null) : effect)),
          ),
        running: (threadId) =>
          Effect.sync(() => {
            const running = threads.get(threadId)
            return running === undefined ? Option.none() : Option.some(summaryOf(running))
          }),
        handingOver: (threadId) =>
          Effect.sync(() => {
            const holder = handovers.get(threadId)
            if (holder === undefined) return Option.none()
            const { pick } = holder
            // Another agent picked back takes the thread as picked; the incoming one starts as it was asked to, but for what is picked.
            if (pick !== undefined && pick.agentId !== holder.agentId) return Option.some(pick)
            const model = pick?.model ?? holder.model
            const effort = pick?.effort ?? holder.effort
            return Option.some({
              agentId: holder.agentId,
              ...(model === undefined ? {} : { model }),
              ...(effort === undefined ? {} : { effort }),
            })
          }),
        askPermission: (threadId, request) =>
          Effect.suspend(() => {
            const running = threads.get(threadId)
            return running === undefined ? Effect.fail(new NoSession({ threadId })) : permissions.decide(running.requestContext, request)
          }),
        stopBackground: (threadId, id) =>
          Effect.gen(function* () {
            const running = threads.get(threadId)
            const left = running?.background.get(id)
            if (running === undefined || left === undefined) return
            // Ended by itself, there is nothing to stop. Gone already as the agent tells it, it goes from the list all the same.
            // Stopped through the agent, which ends its shell only: what the shell started is stopped after it (kit/machine/stopping.ts).
            if (left.ended === null) {
              const tree = yield* treeOfLeft(running, left)
              yield* running.agent.stopBackground(id).pipe(Effect.ensuring(stopTrees(running, [tree])))
            }
            running.background.delete(id)
            yield* toldBackground(running)
          }),
        clearBackground: (threadId, id) =>
          Effect.gen(function* () {
            const running = threads.get(threadId)
            if (running === undefined || running.background.get(id)?.ended == null) return
            running.background.delete(id)
            yield* toldBackground(running)
          }),
        backgroundOutput: (threadId, id) =>
          Effect.gen(function* () {
            const left = threads.get(threadId)?.background.get(id)
            if (left === undefined) return yield* Effect.fail(new NotFound({ kind: 'background command', id }))
            return { text: uncoloured(yield* printedBy(left)), dropped: 0 }
          }),
        outputSoFar: (threadId, itemId) => Effect.sync(() => Option.fromNullishOr(threads.get(threadId)?.recording?.outputOf(itemId))),
        busy: (threadId) => busyNow(threadId),
        untilIdle: (threadId, within) =>
          Effect.gen(function* () {
            const give = Duration.toMillis(within)
            const began = yield* Clock.currentTimeMillis
            // In memory, and only while a round waits on it: looked at often enough that a short quiet is noticed.
            const every = Duration.min(IDLE_EVERY, quietFor)
            for (;;) {
              if (!threads.has(threadId)) return 'gone' as const
              if (!(yield* busyNow(threadId))) return 'idle' as const
              if ((yield* Clock.currentTimeMillis) - began >= give) return 'late' as const
              yield* Effect.sleep(every)
            }
          }),
        gateTurns: (next) =>
          Effect.sync(() => {
            gate = next
          }),
        gateStarts: (next) =>
          Effect.sync(() => {
            startGate = next
            startsGated = true
          }),
        retireIdle: (threadId, sessionId) =>
          run(retireIdle(threadId, sessionId)).pipe(
            Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not let an idle session go', cause), false)),
          ),
        onLeadTurn: (next) =>
          Effect.sync(() => {
            leadTurn = next
          }),
        onPersonsTurn: (next) =>
          Effect.sync(() => {
            personsTurn = next
          }),
        onTasks: Effect.sync(() =>
          [...threads.values()].flatMap((running) =>
            running.thread.role === 'coordinator'
              ? []
              : [
                  {
                    sessionId: running.sessionId,
                    threadId: running.thread.threadId,
                    taskId: running.thread.taskId,
                    reviewer: running.thread.role === 'reviewer',
                    helper: running.thread.role === 'task' && running.thread.helper !== undefined,
                    turnRunning: running.turnRunning,
                    acceptingTurns: !running.stopping && running.handover !== 'under_way' && running.deliveryHeld === null,
                    background: [...running.background.values()].some((left) => left.ended === null),
                    pid: running.connection.process?.pid ?? null,
                  },
                ],
          ),
        ),
      })
    }),
  )
}
