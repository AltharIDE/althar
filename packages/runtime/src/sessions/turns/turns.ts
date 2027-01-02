import type { PromptFile } from '@althar/provider-adapters'
import { type ActorId, Ids, newId, type ProjectId } from '@althar/domain'
import { type Ledger, type RevisionConflict, type RowNotFound, bumpRevision } from '@althar/persistence-sqlite'
import type { SessionEvent } from '@althar/provider-adapters'
import { Cause, Clock, Deferred, Duration, Effect, Exit, Option, Queue, type Schema, type Scope, Stream } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'
import { acceptingOf } from '../input/admission'
import type { Artifacts } from '../../store/artifacts/artifacts'
import { touchCard, touchTask } from '../../store/threads/cards'
import { COMPACT, contextFull } from '../briefs/compact'
import { Agents, type RuntimeConfig } from '../../store/instance/config'
import { type CoordinatorFolder, coordinatorFolder, type SignedIn } from '../../workspace/worktrees/coordinatorFolder'
import { coordinatorNews, modelNamer } from '../briefs/coordinatorNews'
import type { GitFailed, NoRoom, NoSession, NotFound, TaskRefused } from '../../kit/errors/errors'
import { contained } from '../../store/instance/failures'
import type { FollowUps, Owed, TurnEnd, TurnStart } from '../../store/records/followUps'
import { git } from '../../kit/git/git'
import type { makeInputBatches } from '../input/inputBatches'
import type { Instance, InstanceInfo } from '../../store/instance/instance'
import type { Limits, Out } from '../../agents/accounts/limits'
import { isAgentOff } from '../../agents/models/preferences'
import type { Live } from '../../store/instance/live'
import { localTimeWords, timeAgain, timeAgainLine, timeLine } from '../../kit/time/localTime'
import { givesInstructions, instructionsChanged, instructionsInBrief } from '../../policy/instructions'
import { outOfRoom } from '../../kit/errors/diskFull'
import { FULL_WORDS, type Reserve } from '../../store/instance/reserve'
import { change, fact, timestamp } from '../../store/records/records'
import { filesForTurn } from '../input/sentFiles'
import {
  COPIES_FRESH,
  INTERRUPTED,
  type Brief,
  type Running,
  STREAM_EVERY,
  type Store,
  TakenBack,
  type TaskThread,
  type ThreadContext,
  type Why,
  asTold,
  compactedWords,
  errorClassOf,
  foldersOf,
  heardContext,
  idleCompactionDue,
  markCompacted,
  promptFor,
  sentWithWords,
} from '../state'
import type { Setups } from '../../workspace/launches/setups'
import { addItem, compactedSpan, recorder } from '../../store/threads/threads'
import { endGoalRound, goalBrief, runnableGoal, startGoalRound } from '../threadGoals'
import { toolClock } from './times'
import type { BackgroundService } from '../../kit/background/background'
import { checkpointAfterTurn, checkpointBeforeTurn } from './undo'

/**
 * Whether a waiting input is the person's word: what they said from their window or a paired device. A socket's message,
 * though by the person's actor, gives none of it (decisions: foundations, "A client on the local socket can never give
 * the person's word"), nor does Althar's own.
 */
const personsWord = (input: { readonly author: string; readonly senderKind: string }) =>
  input.author === 'person' && (input.senderKind === 'window' || input.senderKind === 'paired_device')

/**
 * What was held for the person (`held_for_person`), let go by their own word: their message, their Try again or their
 * switch. It goes next, as theirs; each says so, so every window reads it as on its way again.
 */
export const releaseHeld = (threadId: string, actorId: ActorId) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const held = yield* sql<{ id: string; projectId: ProjectId }>`
      SELECT id, project_id FROM user_inputs WHERE thread_id = ${threadId} AND held_for_person = 1`
    for (const one of held) {
      const revision = yield* change('user_inputs', one.id, { heldForPerson: 0 })
      yield* fact({
        projectId: one.projectId,
        aggregateType: 'user_input',
        aggregateId: one.id,
        revision,
        type: 'user_input.released',
        actorId,
      })
    }
  })

export interface SessionTurnsDependencies {
  readonly accountLimited: (
    running: Running,
    resetsAt: string | undefined,
  ) => Effect.Effect<void, SqlError.SqlError | Schema.SchemaError, SqlClient.SqlClient | Ledger | SecureRandom.SecureRandom>
  readonly applyLead: (running: Running) => Effect.Effect<void, never, Store>
  readonly asideState: (
    taskId: string,
  ) => Effect.Effect<{ aside: boolean; brought: boolean; unsaid: boolean }, SqlError.SqlError, SqlClient.SqlClient>
  /** The runtime's background work by name: the coordinator's copies made fresh as its turn ends. */
  readonly background: BackgroundService
  readonly betweenAgents: Duration.Duration
  readonly compactionIdle: number
  readonly changeHeads: (
    threadId: string,
  ) => Effect.Effect<{ head: string; name: string; own: string | null; path: string }[] | undefined, never, SqlClient.SqlClient>
  readonly afterCompaction: (thread: ThreadContext) => Effect.Effect<string | null, SqlError.SqlError, Store>
  /** What follows from a turn's end, owed as it ends and given as Live says so. */
  readonly followUps: FollowUps['Service']
  readonly gate: (
    _agent: {
      readonly taskId: string
      readonly threadId: string
      readonly sessionId: string
      readonly review: boolean
      readonly helper?: string
      readonly byPerson: boolean
    },
    work: (begun: Effect.Effect<void>) => Effect.Effect<void>,
  ) => Effect.Effect<boolean>
  readonly handOver: (previous: Running, reason: { readonly lost: string } | 'moved') => Effect.Effect<void, never, Store>
  readonly heardBackground: (running: Running, event: SessionEvent) => Effect.Effect<void>
  readonly heardPlan: (running: Running, event: SessionEvent) => Effect.Effect<void>
  readonly imagesFor: (
    inputIds: ReadonlyArray<string>,
    takes: boolean,
  ) => Effect.Effect<
    { images: Map<string, { readonly data: string; readonly mimeType: string }[]>; withheld: Map<string, number> },
    SqlError.SqlError,
    SqlClient.SqlClient | Artifacts
  >
  readonly inputBatches: ReturnType<typeof makeInputBatches>
  readonly inputWaiting: (threadId: string) => Effect.Effect<boolean, SqlError.SqlError, SqlClient.SqlClient>
  readonly instance: InstanceInfo
  readonly leadTurn: (_lead: { readonly taskId: string; readonly threadId: string }) => Effect.Effect<void>
  readonly limits: Limits['Service']
  readonly live: Live['Service']
  readonly loadThread: (
    threadId: string,
    options?: { restoreFolders?: boolean },
  ) => Effect.Effect<
    ThreadContext,
    SqlError.SqlError | GitFailed | NoRoom | NotFound | Schema.SchemaError | RowNotFound | RevisionConflict | TaskRefused,
    SqlClient.SqlClient | RuntimeConfig | Ledger | SecureRandom.SecureRandom | Instance
  >
  readonly notingListening: (running: Running) => Effect.Effect<void>
  readonly personsTurn: (_lead: {
    readonly taskId: string
    readonly threadId: string
    readonly sessionId: string
    readonly deliveryId: string
  }) => Effect.Effect<void>
  readonly reserve: Reserve['Service']
  readonly run: <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.Effect<A, E>
  readonly sentWithRequest: (
    thread: TaskThread,
    takes: boolean,
  ) => Effect.Effect<
    { images: { readonly data: string; readonly mimeType: string }[]; files: PromptFile[]; withheld: number; gone: number },
    SqlError.SqlError | NotFound,
    SqlClient.SqlClient | RuntimeConfig | Artifacts | Instance
  >
  readonly sessionsScope: Scope.Closeable
  readonly setLeadChoice: (
    running: Running,
    next: Running['nextLead'],
    options?: {
      readonly after?: NonNullable<Running['nextLead']>
      readonly choice?: { readonly agentId: string; readonly model: string | null; readonly effort: string | null }
      readonly resolved?: true
      readonly onlyIfEmpty?: true
    },
  ) => Effect.Effect<
    boolean,
    SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict | NoSession,
    SqlClient.SqlClient | Ledger
  >
  readonly settleLead: (
    running: Running,
    next: { readonly model?: string; readonly effort?: string },
  ) => Effect.Effect<void, SqlError.SqlError | Schema.SchemaError, SqlClient.SqlClient | Ledger | SecureRandom.SecureRandom>
  readonly setups: Setups['Service']
  /** Althar's own way to a remote of a repository, signed in, where a connection reaches its host: the coordinator's copies are fetched by it where the person's git can't reach the host. */
  readonly signedIn: SignedIn
  readonly shownWhereRead: (
    running: Running,
    deliveryId: string,
    inputs: ReadonlyArray<{ readonly id: string; readonly body: string; readonly given: number }>,
  ) => Effect.Effect<
    void,
    SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict,
    SqlClient.SqlClient | Ledger | SecureRandom.SecureRandom
  >
  /**
   * Its agent turned off: its thread handed on from its next turn to where its work goes now, as `leaveAgent` does, whether
   * it was; where nothing can take it, the thread says so once.
   */
  readonly leaveOff: (running: Running) => Effect.Effect<boolean, never, Store>
  readonly takeOver: (
    previous: Running,
    next: { readonly agentId: string; readonly model?: string; readonly effort?: string },
  ) => Effect.Effect<void, never, Store>
  readonly taskBrief: (thread: TaskThread, why: Why, replayed?: boolean) => Effect.Effect<string, SqlError.SqlError, Store>
  readonly threads: Map<string, Running>
  readonly zoneOf: () => string
}

/** Why a turn failed whose answer the store had no room for. */
const DISK_FULL = 'disk_full'

/** From which failure in a row to write a brief the thread says so: the third, some three seconds on. One that passes isn't worth a word. */
const BRIEF_FAILS_SAID = 3

/** How often a turn that couldn't be recorded as delivered is tried again before it waits for something else to wake it. */
const RECORDED_TRIES = 8

/** How long what couldn't be recorded rests once `failed` tries before this one failed too: a second, then twice as long each time, up to a minute. */
const restAfter = (failed: number) => Duration.seconds(Math.min(60, 2 ** Math.min(failed, 6)))

export const makeSessionTurns = (dependencies: SessionTurnsDependencies) => {
  const {
    applyLead,
    background,
    betweenAgents,
    compactionIdle,
    changeHeads,
    followUps,
    heardBackground,
    heardPlan,
    imagesFor,
    inputBatches,
    inputWaiting,
    instance,
    limits,
    live,
    loadThread,
    notingListening,
    reserve,
    run,
    sentWithRequest,
    sessionsScope,
    setLeadChoice,
    settleLead,
    setups,
    shownWhereRead,
    signedIn,
    takeOver,
    threads,
    zoneOf,
  } = dependencies

  /*
   * Each project's coordinator copies (workspace/worktrees/coordinatorFolder.ts), as a turn reads them: when they were last
   * made fresh with no turn of the coordinator's since, which may have written in them, nor a merge or a push Althar made
   * or heard of on the project's code host (null where either may have); the refresh under way, which a turn waits for
   * rather than making its own; how many times the host moved, so a refresh it moved during isn't taken for fresh; whether
   * a turn reads them now, when nothing makes them again under it; how they were last made, and what the coordinator was
   * last told of a host that didn't answer. So a turn goes out at once where the person took longer to answer than the copies took to
   * make, as they nearly always do; they are never older than COPIES_FRESH, nor from before a merge or a push Althar
   * recorded (DEV-324).
   */
  const copiesOf = new Map<
    string,
    {
      at: number | null
      under: Deferred.Deferred<void> | undefined
      moved: number
      reading: boolean
      made: CoordinatorFolder | undefined
      told: string | null
    }
  >()

  const copiesState = (projectId: string) => {
    const known = copiesOf.get(projectId)
    if (known !== undefined) return known
    const made = { at: null, under: undefined, moved: 0, reading: false, made: undefined, told: null }
    copiesOf.set(projectId, made)
    return made
  }

  /** The coordinator's copies made fresh, and known to be so, unless the host moved as they were made: its fetch may be from before. */
  const makeCopies = (projectId: string) =>
    Effect.gen(function* () {
      const state = copiesState(projectId)
      const moved = state.moved
      state.at = null
      const folder = yield* coordinatorFolder(projectId, signedIn)
      const now = yield* Clock.currentTimeMillis
      state.at = state.moved === moved ? now : null
      state.made = folder
      return folder
    })

  /** Reserve the copies before starting a refresh, and release whoever is waiting once it ends. */
  const claimRefresh = (state: ReturnType<typeof copiesState>) => {
    const done = Deferred.makeUnsafe<void>()
    state.under = done
    return Effect.sync(() => {
      state.under = undefined
      Deferred.doneUnsafe(done, Exit.void)
    })
  }

  /** Joins any refresh underway. A turn or usage takeover can use what that refresh made if it still holds. */
  const freshCopies = (projectId: string, reuse = true) =>
    Effect.uninterruptibleMask((restore) =>
      Effect.gen(function* () {
        const state = copiesState(projectId)
        let now: number
        for (;;) {
          now = yield* Clock.currentTimeMillis
          if (state.under === undefined) break
          yield* restore(Deferred.await(state.under))
        }
        if (reuse && state.made !== undefined && state.at !== null && now - state.at <= COPIES_FRESH) return state.made
        const done = claimRefresh(state)
        const build = Effect.gen(function* () {
          let folder = yield* makeCopies(projectId)
          while (state.at === null) folder = yield* makeCopies(projectId)
          return folder
        })
        return yield* restore(build).pipe(Effect.ensuring(done))
      }),
    )

  /**
   * The coordinator's copies made fresh in the background, while no turn reads them: again where the host moved as they
   * were made, until it didn't or a turn begins, which makes them itself.
   */
  const refreshed = (projectId: string): Effect.Effect<void, never, Store> =>
    Effect.gen(function* () {
      const state = copiesState(projectId)
      const moved = state.moved
      yield* makeCopies(projectId).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not refresh the coordinator folder', cause)))
      if (state.moved !== moved && !state.reading) yield* refreshed(projectId)
    })

  /** Starts making the copies fresh in the background, by name; a turn that comes before it is over waits for it. */
  const refreshing = (projectId: string, name: string) =>
    Effect.uninterruptible(
      Effect.suspend(() => {
        const state = copiesState(projectId)
        if (state.under !== undefined) return Effect.void
        const done = claimRefresh(state)
        return Effect.asVoid(background.fork(name, Effect.ensuring(Effect.interruptible(refreshed(projectId)), done), sessionsScope))
      }),
    )

  /**
   * The project's code host moved, as Althar saw: a merge or a push it made or heard of. The coordinator's copies may be from
   * before it: made fresh again now, in the background, where its session is here and no turn of its reads them, and
   * otherwise before its next turn. One under way is made again as it ends; a turn reading them is never written under.
   */
  const hostMoved = (projectId: string) =>
    Effect.gen(function* () {
      const state = copiesState(projectId)
      state.moved += 1
      state.at = null
      const here = [...threads.values()].some((running) => running.thread.role === 'coordinator' && running.thread.projectId === projectId)
      if (!here || state.reading || state.under !== undefined) return
      yield* refreshing(projectId, 'Sessions.copiesMoved')
    })

  /** Before a coordinator's turn: its copies as its last turn's end made them, or made fresh now; this turn may write in them. */
  const copiesReady = (projectId: string) =>
    Effect.gen(function* () {
      const state = copiesState(projectId)
      state.reading = true
      yield* freshCopies(projectId).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not refresh the coordinator folder', cause)))
      state.at = null
    })

  /**
   * What a coordinator's turn is told of copies whose host didn't answer as they were made: that they may be out of date,
   * and as of when. Null where every host answered.
   */
  const copiesSaid = (projectId: string, zone: string) => {
    const stale = (copiesState(projectId).made?.repositories ?? []).filter((one) => one.hosted && one.fetched !== 'all')
    if (stale.length === 0) return null
    return stale
      .map((one) => {
        const since =
          one.lastFetched === null
            ? 'as this computer has them, which Althar never fetched'
            : `as Althar last fetched them, on ${localTimeWords(one.lastFetched, zone)}`
        return one.fetched === 'base'
          ? `(${one.name}'s host didn't answer the person's git as its copy was made: the copy is at ${one.base} as the host has it now, fetched with Althar's own sign-in, but its remote's other branches are ${since}, and may be out of date.)`
          : `(${one.name}'s host didn't answer as its copy was made: the copy and its remote's branches are ${since}, and may be out of date. read_pull_request reads the host as it is now.)`
      })
      .join('\n')
  }

  /** A turn of the coordinator's no longer reads its copies: one taken back before it went out, or a loop of them over. */
  const copiesLeft = (projectId: string) =>
    Effect.sync(() => {
      copiesState(projectId).reading = false
    })

  /** As a coordinator's turn ends: its copies made fresh again for the next, in the background. */
  const copiesAfter = (projectId: string) =>
    Effect.gen(function* () {
      copiesState(projectId).reading = false
      yield* refreshing(projectId, 'Sessions.copiesAfter')
    })

  /**
   * What an aside's lead is told with its next turn once the aside became work and left Scratch: a lead's whole brief, where
   * its worktree stands now and what its sandbox lets through, but not the thread, which it has. Once; null while it is an
   * aside still.
   */
  const workBrief = (running: Running, was: TaskThread, told: NonNullable<Running['aside']>) =>
    Effect.gen(function* () {
      if ((yield* dependencies.asideState(was.taskId)).aside) return null
      running.aside = undefined
      const reread = yield* loadThread(was.threadId).pipe(Effect.orElseSucceed(() => was))
      return [
        "This aside is a task now, on the board: what you do from here is a task's work, as a lead does it.",
        yield* dependencies.taskBrief(reread.role === 'task' ? reread : was, { kind: 'start' }, false),
        ...(told.sandbox === null ? [] : [told.sandbox]),
      ].join('\n\n')
    }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not brief an aside that became work', cause), null)))

  /**
   * A brief as its turn is made: a chat's carried on is written here, from the thread as it stands after the queue was read,
   * so what the turn says itself is never in the thread so far too, and what its session was given goes after it. Any other
   * is written already.
   */
  const asItStands = (thread: ThreadContext, { carriesOn, ...brief }: Brief): Effect.Effect<Brief, SqlError.SqlError, Store> =>
    carriesOn === undefined || thread.role !== 'task'
      ? Effect.succeed(brief)
      : dependencies
          .taskBrief(thread, carriesOn)
          .pipe(Effect.map((text) => ({ ...brief, text: [text, ...(brief.given ?? [])].join('\n\n') })))

  /**
   * A brief that couldn't be written as its turn was made: no turn goes out without it. What waits stays queued and the brief
   * stays the session's, and the session is woken to try again, after a second at first and at most half a minute, since no
   * turn is recorded as failed that Try again could act on. One that lasts is said in the thread, once, so the person can
   * tell what their message waits for.
   */
  const briefAgain = (running: Running, cause: Cause.Cause<unknown>) =>
    Effect.gen(function* () {
      const failed = (running.briefFailed ?? 0) + 1
      running.briefFailed = failed
      yield* Effect.logWarning('Could not write a chat’s brief as its turn was made; trying again', cause)
      if (failed >= BRIEF_FAILS_SAID && running.briefFailedSaid !== true)
        yield* addItem({ projectId: running.thread.projectId, threadId: running.thread.threadId, sessionId: running.sessionId }, 'notice', {
          source: 'runtime',
          severity: 'warning',
          title: "Althar can't read this chat's history right now.",
          description: `What waits here is still queued: ${running.entry.definition.name} would get it without the conversation so far. Althar keeps trying, and sends it once it can.`,
        }).pipe(
          Effect.andThen(Effect.sync(() => (running.briefFailedSaid = true))),
          // Said with the next try instead, where the record can't be written either.
          Effect.catchCause((said) => Effect.logWarning('Could not say a chat’s history can’t be read', said)),
        )
      // One wait at a time: a message meanwhile is a try of its own, and the wait under way still ends in one.
      if (running.briefRetrying === true) return
      running.briefRetrying = true
      yield* background.fork(
        'Sessions.briefAgain',
        Effect.andThen(
          Effect.sleep(Duration.seconds(Math.min(30, 2 ** (failed - 1)))),
          Effect.suspend(() => {
            running.briefRetrying = undefined
            return running.stopping ? Effect.void : Effect.asVoid(Queue.offer(running.wake, undefined))
          }),
        ),
        running.scope,
      )
    })

  /** Whether its brief starts no turn by itself: an aside's opened with + and a chat's started again wait for a message or a goal. */
  const waitsToBeAsked = (running: Running) => running.waitsForWords === true || running.brief?.waitsForWords === true

  /** Whether a move holds the thread now (`holdForMove`), read afresh after a wait. */
  const movingNow = (running: Running) => running.moving === true

  const undoing = new Map<string, Deferred.Deferred<void>>()

  const idleDue = (running: Running) => Effect.map(Clock.currentTimeMillis, (now) => idleCompactionDue(running, now, compactionIdle))

  /** Delivers queued input, or a separate idle compaction, and records the turn to its end. */
  const deliver = (running: Running, autoCompact = false) =>
    Effect.gen(function* () {
      if (undoing.has(running.thread.threadId)) return false
      const sql = yield* SqlClient.SqlClient
      const { thread } = running
      if ((yield* sql`SELECT 1 FROM turn_undo_recoveries WHERE thread_id = ${thread.threadId} AND state = 'prepared' LIMIT 1`).length > 0)
        return false
      // A session being replaced takes no more turns. Keep queued inputs for the replacement. Nor while its task moves: what
      // waits goes where the task is once the move is over (`holdForMove`).
      if (running.stopping || running.handover === 'under_way' || running.moving === true || threads.get(thread.threadId) !== running)
        return false
      const idleCanStart = Effect.gen(function* () {
        if (inputBatches.pending(thread.threadId) || !(yield* idleDue(running)) || (yield* inputWaiting(thread.threadId))) return false
        return thread.role !== 'task' || (yield* runnableGoal(thread.threadId)) === null
      })
      if (autoCompact && !(yield* idleCanStart)) return false
      // A model or effort chosen from here is kept for the turn after this one: it is the lead as it stands now that goes out.
      running.leadHeld = true
      // A move held for while it got here (an idle compaction's look waits) takes it: nothing is delivered under it.
      if (movingNow(running)) return false
      if (!autoCompact) {
        // A stop ends the wait: a message may be long in coming, as while its attachments are made ready.
        yield* Effect.raceFirst(inputBatches.ready(thread.threadId), Deferred.await(running.stopRecorded))
        if (running.stopping) return false
      }
      // From here to its prompt going out is the turn getting ready, which its timings keep (times.ts).
      const readying = yield* Clock.currentTimeMillis
      // A lead changed meanwhile takes up what is said to it now, between turns: another agent takes over with it. A session's
      // first turn, its brief, takes up the lead picked while it started (`adopt`), though nothing else waits.
      const waitsForWords = waitsToBeAsked(running)
      const briefing = running.adoptedLead === true && running.brief !== undefined && !waitsForWords
      const availableGoal = thread.role === 'task' && thread.helper === undefined ? yield* runnableGoal(thread.threadId) : null
      if (availableGoal !== null && availableGoal.rounds >= availableGoal.roundLimit)
        yield* endGoalRound(thread.threadId, availableGoal.revision, null)
      const goal = availableGoal !== null && availableGoal.rounds < availableGoal.roundLimit ? availableGoal : null
      const hasWork = () => (goal !== null ? Effect.succeed(true) : inputWaiting(thread.threadId))
      if (running.nextLead !== undefined && (briefing || (yield* hasWork()))) {
        const next = running.nextLead
        if (next.agentId !== running.entry.definition.id) {
          if (!(yield* setLeadChoice(running, undefined, { after: next }))) return true
          running.handover = 'under_way'
          yield* Effect.forkIn(run(takeOver(running, next)), sessionsScope)
          return false
        }
        // Under the lock, and again for whatever is chosen while it is being set: the turn begins on the last choice.
        yield* running.leadLock.withPermits(1)(
          Effect.gen(function* () {
            for (let current = running.nextLead; current !== undefined && current.agentId === running.entry.definition.id;) {
              yield* settleLead(running, current)
              if (yield* setLeadChoice(running, undefined, { after: current, resolved: true })) return
              current = running.nextLead
            }
          }),
        )
      }
      // Its agent turned off: no turn goes to it. What waits is handed on, as a lead the person changed is; where nothing can
      // take it, or its handover failed, it stays queued, for the agent turned on again or another the person hands it to.
      if (running.handover === 'none' && (yield* hasWork())) {
        if (yield* isAgentOff(running.entry.definition.id)) {
          if (running.offTried === true) return false
          running.offTried = true
          return yield* dependencies.leaveOff(running)
        }
        running.offTried = false
      }
      // Its folder moved: a fresh session there takes up what is said now, handed the work so far.
      if (running.moved && running.handover === 'none' && (yield* hasWork())) {
        running.moved = false
        running.handover = 'under_way'
        yield* Effect.forkIn(run(dependencies.handOver(running, 'moved')), sessionsScope)
        return false
      }
      const waiting = yield* sql<{
        id: string
        sequence: number
        body: string
        disposition: string
        dictated: number
        author: string
        shown: number
        given: number
        cutBy: string | null
        senderKind: string
        inputOrigin: string
        state: string
      }>`
            SELECT i.id, i.sequence, i.body, i.disposition, i.dictated, i.sender_kind, i.input_origin, i.state, a.kind AS author,
              EXISTS (SELECT 1 FROM thread_items ti WHERE ti.user_input_id = i.id) AS shown,
              -- An earlier turn gave it to an agent already: the thread shows it where that one read it.
              EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
                WHERE di.user_input_id = i.id AND d.delivered_at IS NOT NULL) AS given,
              (SELECT s.agent_id FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
                JOIN provider_sessions s ON s.id = d.provider_session_id
                WHERE di.user_input_id = i.id AND d.error_class = 'usage_limit' ORDER BY d.requested_at DESC LIMIT 1) AS cut_by
            FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
            WHERE i.thread_id = ${thread.threadId} AND i.state IN ('queued', 'noted')
            ORDER BY i.sequence`
      // While connecting, send has no Running to update. The person's word accepted meanwhile, from their window or a paired
      // device, is the durable resume request: it survives another restart, while previously dispatched person input, what
      // the person said that waits for their word again, quiet news and a socket's message never authorize replay.
      if (
        running.blockedInputs !== undefined &&
        waiting.some((input) => personsWord(input) && input.given === 0 && !running.blockedInputs?.has(input.id))
      ) {
        // What was held for them goes with their word, as theirs: no longer held, as a usage limit putting it back would keep it.
        yield* releaseHeld(thread.threadId, instance.personId)
        running.blockedInputs = undefined
        if (running.deliveryHeld === 'transient' || running.deliveryHeld === 'recovery') running.deliveryHeld = null
      }
      const queued = waiting.filter((input) => !running.blockedInputs?.has(input.id))
      // Compacting the agent's context is a turn of its own, said bare as the agent's own command: what was said before it goes
      // first, and what after, next. A brief not yet read waits for the turn after, so nothing is left behind it.
      // Notes before it start nothing, so they wait for the turn after it.
      const compactAt = queued.findIndex((input) => input.body === COMPACT)
      const beforeCompact = compactAt === -1 ? queued : queued.slice(0, compactAt)
      const manualCompact = compactAt >= 0 && beforeCompact.every((input) => input.state === 'noted')
      if (autoCompact && (goal !== null || waiting.some((input) => input.state === 'queued'))) return false
      const compacting = manualCompact || autoCompact
      const selected = autoCompact ? [] : manualCompact ? queued.slice(compactAt, compactAt + 1) : beforeCompact
      const before = running.context
      // Notes alone start no turn: they are read with the next one, whatever starts it.
      const asking = autoCompact || selected.some((input) => input.state === 'queued')
      // Starting for an unsent message doesn't authorize another queued input, or a brief alone if that message was withdrawn.
      if (!asking && running.blockedInputs !== undefined) {
        if (waiting.some((input) => input.state === 'queued' && running.blockedInputs?.has(input.id))) running.deliveryHeld = 'recovery'
        running.stopNext = undefined
        return false
      }
      const activeGoal = compacting ? null : goal
      const goalRound = activeGoal !== null && !asking
      const nothing = !asking && !goalRound && (running.brief === undefined || running.brief.onlyForGoal === true)
      // An aside opened with + waits for the person's first message or goal, and a chat started again for the next: what its
      // brief replays was asked before. The coordinator only answers messages.
      if (nothing || (!asking && (thread.role === 'coordinator' || (waitsForWords && !goalRound)))) {
        // A stop asked for meanwhile had nothing to stop.
        running.stopNext = undefined
        return false
      }
      // The images the person sent with each, read from the store for this turn: only an agent that takes images is sent them.
      const sent = yield* imagesFor(
        selected.map((input) => input.id),
        running.connection.info.images,
      )
      // And the files, linked where their copies are.
      const linked = yield* filesForTurn(selected.map((input) => input.id))
      // What an agent out of usage was given goes on with word of that, by the name of the agent it went to.
      const agents = yield* Agents
      const inputs = selected.map(({ cutBy, ...input }) => {
        const by = cutBy === null ? undefined : (agents.list.find((entry) => entry.definition.id === cutBy)?.definition.name ?? cutBy)
        const withheld = sent.withheld.get(input.id) ?? 0
        const filesGone = linked.gone.get(input.id) ?? 0
        return {
          ...input,
          ...(by === undefined ? {} : { cutShort: by }),
          ...(withheld === 0 ? {} : { withheld }),
          ...(filesGone === 0 ? {} : { filesGone }),
        }
      })
      // A compaction says nothing of the brief: that is read with the next turn.
      const written = yield* Effect.exit(
        compacting || running.brief === undefined ? Effect.succeed(undefined) : asItStands(thread, running.brief),
      )
      if (Exit.isFailure(written)) {
        if (Cause.hasInterruptsOnly(written.cause)) return yield* Effect.failCause(written.cause)
        yield* briefAgain(running, written.cause)
        return false
      }
      running.briefFailed = undefined
      running.briefFailedSaid = undefined
      const briefOf = written.value
      // Its copies of the repositories are fresh for each turn: made so as its last turn ended, while the person read and wrote,
      // or now, where they weren't; offline, it reads what it has.
      const copying = yield* Clock.currentTimeMillis
      const readsCopies = thread.role === 'coordinator' && !compacting
      if (readsCopies) yield* copiesReady(thread.projectId)
      const copies = readsCopies ? (yield* Clock.currentTimeMillis) - copying : undefined
      // An aside that became work since its last turn is told, once, what a task's lead does: the brief it started without.
      const becameWork =
        thread.role === 'task' && running.aside !== undefined && running.brief === undefined && !compacting
          ? yield* workBrief(running, thread, running.aside)
          : null
      const brief = briefOf
      const compacted = compacting ? undefined : running.compacted
      const records =
        compacted !== undefined && brief === undefined && becameWork === null
          ? yield* Effect.flatMap(
              thread.role === 'task' ? loadThread(thread.threadId, { restoreFolders: false }) : Effect.succeed(thread),
              dependencies.afterCompaction,
            ).pipe(
              Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not refresh Althar records after compaction', cause), null)),
            )
          : null
      // The lead is told how its worktrees were set up, in its brief.
      const setUp = thread.role === 'task' && brief !== undefined ? yield* setups.told(thread.taskId) : null
      // And sent the images and files the person sent with what they asked for, with the brief, as with a message of theirs.
      const asked =
        thread.role === 'task' && brief !== undefined
          ? yield* sentWithRequest(thread, running.connection.info.images).pipe(
              Effect.catchCause((cause) =>
                Effect.as(Effect.logWarning('Could not read what the person sent with what they asked for', cause), null),
              ),
            )
          : null
      // A lead and the coordinator are told the person's local date, time and zone from the computer's clock as the turn is
      // made, not as the session started (the coordinator's brief waits for the person's first words): once, in the brief,
      // and again first in the turn after a long gap, a new day or a compaction (kit/time/localTime.ts).
      const knowsTime = thread.role === 'coordinator' || (thread.role === 'task' && thread.helper === undefined)
      const timeNow = yield* Clock.currentTimeMillis
      const zone = zoneOf()
      const timeBefore = running.timeTold
      const timeNews =
        knowsTime && brief === undefined && !compacting && timeAgain(timeBefore, running.turnEndedAt, timeNow, zone)
          ? timeAgainLine(timeNow, zone)
          : null
      // Where a host didn't answer as its copies were made, the coordinator is told they may be out of date: as they become so,
      // or as of another time, and again with its brief or after a compaction, rather than every turn they stay so.
      const copiesNote = readsCopies ? copiesSaid(thread.projectId, zone) : null
      const copiesNews =
        copiesNote !== null && (copiesNote !== copiesState(thread.projectId).told || brief !== undefined || records !== null)
          ? copiesNote
          : null
      // A lead and the coordinator follow the person's own instructions from the turn after the person changes them
      // (policy/instructions.ts): read as the turn is made, given whole with the brief, the records after a compaction or the
      // brief of work an aside became, and otherwise first in the turn as they change. A brief made before they changed, as
      // the coordinator's waiting for the person's first words, is told them too.
      const instructionsBefore = running.instructionsTold
      const instructionsNow =
        knowsTime && !compacting
          ? yield* instructionsInBrief({ projectId: thread.projectId }).pipe(
              Effect.catchCause((cause) =>
                Effect.as(Effect.logWarning('Could not read the person’s instructions', cause), instructionsBefore),
              ),
            )
          : undefined
      const instructionsNews =
        instructionsNow === undefined || records !== null || becameWork !== null
          ? null
          : brief !== undefined
            ? givesInstructions(brief.text, instructionsNow)
              ? null
              : instructionsChanged(instructionsNow)
            : instructionsNow === instructionsBefore || (instructionsBefore === undefined && instructionsNow === null)
              ? null
              : // Not told them since a compaction that gave no records (a review's lead), they're given as they stand.
                instructionsBefore === undefined
                ? instructionsNow
                : instructionsChanged(instructionsNow)
      const withRecords = (...news: Array<string | null>) =>
        [timeNews, records, copiesNews, instructionsNews, ...news].filter((part) => part !== null).join('\n\n') || null
      const added = [setUp, asked === null ? null : sentWithWords(asked), knowsTime ? timeLine(timeNow, zone) : null].filter(
        (said) => said !== null && said !== '',
      )
      const briefed = brief === undefined || added.length === 0 ? brief : { ...brief, text: [brief.text, ...added].join('\n\n') }
      // The coordinator is told what became of its plans in its models' names, which are read first: asking an agent may take a while.
      const named =
        thread.role === 'coordinator' && !compacting
          ? yield* modelNamer.pipe(
              Effect.catchCause((cause) =>
                Effect.as(Effect.logWarning('Could not read the models to name for the coordinator', cause), null),
              ),
            )
          : null
      const turnId = yield* newId(Ids.turnDelivery)
      const words = promptFor(inputs, briefed, withRecords(becameWork))
      // What the goal's brief says of the latest message: the person's only where they sent it, from the window or a paired device.
      const latest = inputs.filter((input) => input.state === 'queued').at(-1)
      const personsLatest = latest !== undefined && personsWord(latest)
      const withGoal = activeGoal === null ? words : `${goalBrief(activeGoal, goalRound, turnId, personsLatest)}\n\n${words}`
      let prompt = compacting ? COMPACT : asTold(running.entry.definition, withGoal)
      const [session] = yield* sql<{
        model: string | null
        effort: string | null
      }>`SELECT model, effort FROM provider_sessions WHERE id = ${running.sessionId}`
      // With no room for it, it waits here until there is: nothing of it is lost, and it goes by itself.
      const claimed = yield* reserve
        .kept(
          sql.withTransaction(
            Effect.gen(function* () {
              // A message may have been withdrawn, or another arrived while the prompt was prepared.
              // Read the whole burst again, including attachments still being prepared, before claiming it.
              const waiting = yield* sql<{ id: string }>`SELECT id FROM user_inputs
                  WHERE thread_id = ${thread.threadId} AND state IN ('queued', 'noted') ORDER BY sequence`
              const still = waiting.filter((input) => !running.blockedInputs?.has(input.id))
              if (
                inputBatches.pending(thread.threadId) ||
                (autoCompact && !(yield* idleCanStart)) ||
                still.length !== queued.length ||
                still.some((input, index) => input.id !== queued[index]?.id)
              )
                return yield* new TakenBack()
              // What became of its plans since it last spoke, which only the cards show the person: read with the turn's record, so none falls between two turns.
              if (thread.role === 'coordinator' && named !== null && !compacting) {
                const news = yield* coordinatorNews(thread.threadId, thread.projectId, named).pipe(
                  Effect.catchCause((cause) =>
                    Effect.as(Effect.logWarning('Could not read what changed for the coordinator', cause), null),
                  ),
                )
                prompt = asTold(running.entry.definition, promptFor(inputs, briefed, withRecords(news)))
              }
              if (activeGoal !== null && (yield* runnableGoal(thread.threadId))?.revision !== activeGoal.revision)
                return yield* new TakenBack()
              const at = yield* timestamp
              yield* sql`INSERT INTO turn_deliveries ${sql.insert({
                id: turnId,
                projectId: thread.projectId,
                threadId: thread.threadId,
                providerSessionId: running.sessionId,
                controllerGeneration: 1,
                model: session?.model ?? null,
                effort: session?.effort ?? null,
                // What the agent is told, kept so it can always be read back (docs/architecture/03).
                prompt,
                goalRevision: activeGoal?.revision ?? null,
                goalRound: goalRound ? 1 : 0,
                state: 'pending',
                origin: inputs.some(personsWord) ? 'person' : inputs.some((i) => i.inputOrigin === 'news') ? 'news' : 'system',
                requestedAt: at,
              })}`
              for (const [index, input] of inputs.entries()) {
                yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: thread.projectId, deliveryId: turnId, userInputId: input.id, position: index + 1 })}`
              }
              yield* fact({
                projectId: thread.projectId,
                aggregateType: 'turn_delivery',
                aggregateId: turnId,
                revision: 1,
                type: 'turn_delivery.requested',
                payload: { inputs: inputs.map((input) => input.id), briefed: brief !== undefined },
                actorId: instance.systemId,
              })
              return true
            }),
          ),
        )
        .pipe(Effect.catchTag('TakenBack', () => Effect.succeed(false)))
      if (!claimed) {
        if (readsCopies) yield* copiesLeft(thread.projectId)
        return true
      }
      if (readsCopies) copiesState(thread.projectId).told = copiesNote
      running.goalRoundTurn = goalRound ? turnId : undefined
      // System-only plan turns before the person speaks have no chat message to undo.
      // Once chat undo is available, keep later system turns in the same restorable suffix.
      if (
        thread.role === 'task' &&
        (inputs.some((input) => input.author === 'person' && input.shown === 1) ||
          (yield* sql`SELECT 1 FROM turn_deliveries WHERE thread_id = ${thread.threadId} AND checkpoints IS NOT NULL AND undone_at IS NULL LIMIT 1`.pipe(
            // Not known, it is kept: one too many loses nothing.
            Effect.orElseSucceed(() => ['unread']),
          )).length > 0)
      )
        yield* checkpointBeforeTurn(thread.threadId, turnId).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not checkpoint a chat turn', cause)),
        )
      // What the person committed by hand since the lead's last turn is held before the lead reads anything, so it can't commit
      // on top of it first.
      if (thread.role === 'task' && !compacting)
        yield* dependencies
          .leadTurn({ taskId: thread.taskId, threadId: thread.threadId })
          .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not look at commits made by hand', cause)))
      // What the person says to a task's lead after its plan is a turn: where its worktrees stand is kept before the turn is
      // delivered (workflow/runs/runs.ts), so what it commits can wait for Ship, and its card says it works as soon as it is.
      const persons = thread.role === 'task' && inputs.some((input) => input.shown === 1)
      if (persons)
        yield* dependencies
          .personsTurn({ taskId: thread.taskId, threadId: thread.threadId, sessionId: running.sessionId, deliveryId: turnId })
          .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep where the person’s turn began', cause)))
      if (!compacting) {
        running.brief = undefined
        running.waitsForWords = undefined
        running.adoptedLead = undefined
        if (knowsTime && (brief !== undefined || timeNews !== null)) running.timeTold = { at: timeNow, zone }
        if (instructionsNow !== undefined) running.instructionsTold = instructionsNow
      } else if (!autoCompact && contextFull(before, thread.role === 'task')) running.compactAttempted = true
      // Stopped by the person as it was made ready, it never goes out; nor before that, unless it gives what they said since.
      const stop = running.stopNext
      running.stopNext = undefined
      const stopped =
        stop !== undefined && inputs.every((input) => input.sequence <= stop.after) && (stop.readied || inputs.length > 0)
          ? stop
          : undefined
      running.calledOff = stopped
      running.turnRunning = true
      running.stoppedBy = stopped === undefined || autoCompact ? undefined : 'person'
      running.turnStartedAt = yield* Clock.currentTimeMillis
      const ready = running.turnStartedAt - readying
      // The agent's first word, thought or call: how long the model took before it said anything.
      let first: number | undefined
      if (!compacting) {
        running.turnHeads = yield* changeHeads(thread.threadId).pipe(Effect.orElseSucceed(() => undefined))
        // What it did outside a turn before is over with: this turn is what it is at.
        running.callsOpen.clear()
        running.workedAt = null
        running.wakeAt = null
      }
      // What it says as it begins never stops it: claimed, a turn goes to its agent or its end is recorded.
      const begins = <A, E, R>(saying: Effect.Effect<A, E, R>) =>
        Effect.catchCause(Effect.asVoid(saying), (cause) => Effect.logWarning('Could not say that a turn began', cause))
      const begun = running.begun
      running.begun = undefined
      if (begun !== undefined) yield* begun
      // Images the agent doesn't get are said in the thread as well as to the agent, so none goes missing unsaid.
      const withheld = inputs.reduce((sum, input) => sum + (input.withheld ?? 0), asked?.withheld ?? 0)
      if (withheld > 0)
        yield* reserve
          .kept(
            addItem(
              { projectId: thread.projectId, threadId: thread.threadId, sessionId: running.sessionId, deliveryId: turnId },
              'notice',
              {
                source: 'runtime',
                severity: 'warning',
                title: running.connection.info.images
                  ? withheld === 1
                    ? `An image you sent isn't kept any more. ${running.entry.definition.name} didn't get it.`
                    : `${withheld} images you sent aren't kept any more. ${running.entry.definition.name} didn't get them.`
                  : `${running.entry.definition.name} doesn't take images. ${withheld === 1 ? 'The image' : `The ${withheld} images`} you sent ${withheld === 1 ? "wasn't" : "weren't"} passed on.`,
              },
            ),
          )
          .pipe(begins)
      // A task's card says when its lead or reviewer is at work, and so does its thread, open: what was read of it while a round
      // opened for the person's words (ADR-034), before this, says it isn't.
      if (thread.role !== 'coordinator') yield* reserve.kept(touchTask(thread.taskId)).pipe(begins)
      // Said once the agent has the prompt and its turn can be stopped: what hears it may stop it at once, as a spent budget of turns does.
      const promptSent = yield* Deferred.make<void>()
      running.promptSent = promptSent
      let received = false
      // Recorded and given in one step that nothing interrupts: a stop landing between the two would leave what is owed held, for
      // the next launch to give again.
      const started = Effect.suspend(() => {
        if (received) return Effect.void
        received = true
        const turnStart: TurnStart = {
          _tag: 'TurnStarted',
          threadId: thread.threadId,
          turnId,
          // Keep the stall watch's shown-message signal separate from asked-for authorization.
          byPerson: inputs.some((input) => input.shown === 1 || personsWord(input)),
          // The person's word, as their words are (`PersonSaid`): only what they sent from a window or a paired device.
          personsWord: inputs.some(personsWord),
        }
        // Said only while its turn runs: one over, or being stopped, by then starts nothing.
        const saying = () => running.turnRunning && running.promptSent === promptSent && !running.stopping
        // What follows from a turn that carries the person's words is owed with its start (store/records/followUps.ts): a launch that stops
        // before it is done leaves it to the next.
        let owed: Owed | undefined
        let recorded = false
        return Effect.andThen(
          sql
            .withTransaction(
              Effect.gen(function* () {
                const [turn] = yield* sql<{ revision: number }>`SELECT revision FROM turn_deliveries WHERE id = ${turnId}`
                if (turn === undefined) return
                // A receipt is positive evidence even if it arrives late. It never changes the delivery's lifecycle state.
                const revision = yield* bumpRevision('turn_deliveries', turnId, turn.revision)
                yield* fact({
                  projectId: thread.projectId,
                  aggregateType: 'turn_delivery',
                  aggregateId: turnId,
                  revision,
                  type: 'turn_delivery.prompt_sent',
                  actorId: instance.systemId,
                })
                if (turnStart.personsWord === true && saying()) owed = yield* followUps.owe(thread.projectId, turnStart)
              }),
            )
            .pipe(
              Effect.andThen(Effect.sync(() => void (recorded = true))),
              Effect.catchCause((cause) => Effect.logWarning('Could not record prompt receipt', cause)),
            ),
          Effect.andThen(
            Effect.suspend(() => {
              const said = saying()
              const owing = owed
              // Owed, it is given as Live says it, or done with nothing given where Live won't say it; owed nothing, as where its
              // record failed, it is given all the same, as Live alone gave it.
              const given =
                owing !== undefined && recorded
                  ? said
                    ? followUps.release(owing)
                    : followUps.forgo(owing)
                  : Effect.andThen(
                      owing === undefined ? Effect.void : followUps.drop(owing),
                      said && turnStart.personsWord === true ? followUps.unowed(turnStart) : Effect.void,
                    )
              return Effect.uninterruptible(Effect.andThen(given, said ? live.publish(turnStart) : Effect.void))
            }),
            Effect.asVoid(Deferred.succeed(promptSent, undefined)),
          ),
        )
      }).pipe(Effect.uninterruptible, Effect.ensuring(Deferred.succeed(promptSent, undefined)))
      // The app's log has each turn's start and end by its ids, never what was said (DEV-61).
      const turnLog = {
        turn: turnId,
        thread: thread.threadId,
        session: running.sessionId,
        agent: running.entry.definition.id,
        ...(session?.model == null ? {} : { model: session.model }),
      }
      yield* Effect.logInfo('Turn started').pipe(Effect.annotateLogs(turnLog))

      const items = recorder({
        projectId: thread.projectId,
        threadId: thread.threadId,
        sessionId: running.sessionId,
        deliveryId: turnId,
        trail: (running.contextTrail ??= {}),
        folders: foldersOf(thread),
        sandboxed: running.requestContext.sandbox !== undefined,
        ...(thread.role === 'task' ? { lead: running.entry.definition.name, leadId: running.entry.definition.id } : {}),
      })
      // What it was saying between turns ends here: what follows belongs after this turn's input.
      yield* running.settleBetween
      running.recording = items
      let ended: Extract<SessionEvent, { _tag: 'TurnEnded' }> | undefined
      let compactFailed = false
      // What the turn spent before it was delivered is its own, and the next one's starts from nothing.
      const spent = running.before
      running.before = { session: 0, starting: null, place: 0 }
      const tools = toolClock()
      // Something of the turn that the store had no room for: its answer isn't whole, so it ends as one that failed.
      let unsaved = false
      const notRecorded = (what: string) => (cause: Cause.Cause<unknown>) => {
        if (!outOfRoom(cause)) return Effect.logWarning(what, cause)
        unsaved = true
        return Effect.andThen(Effect.logWarning(what, cause), reserve.letGo)
      }
      // A failure to record one event doesn't stop the runtime reading the rest of the turn.
      const record = (event: SessionEvent) => items.record(event).pipe(Effect.catchCause(notRecorded('Could not record an agent event')))
      /*
       * The text being written goes to watching clients whole, at most every
       * STREAM_EVERY, and once more after the last piece, so a long message
       * doesn't cost the square of its length on the way. So does each
       * command's output that grew, as its last lines.
       */
      const streaming = { sentAt: 0, trailing: false }
      const sendOpen = Effect.flatMap(Clock.currentTimeMillis, (now) => {
        streaming.sentAt = now
        const open = items.current()
        const message =
          open === undefined
            ? Effect.void
            : live.publish({
                _tag: 'Streaming',
                threadId: thread.threadId,
                itemId: open.id,
                sequence: open.sequence,
                kind: open.kind,
                agentId: running.entry.definition.id,
                text: open.text,
              })
        return Effect.andThen(
          message,
          Effect.forEach(items.outputsSoFar(), (output) => live.publish({ _tag: 'Output', threadId: thread.threadId, ...output }), {
            discard: true,
          }),
        )
      })
      const stream = Effect.flatMap(Clock.currentTimeMillis, (now) => {
        const wait = STREAM_EVERY - (now - streaming.sentAt)
        if (wait <= 0) return sendOpen
        if (streaming.trailing) return Effect.void
        streaming.trailing = true
        return Effect.asVoid(
          Effect.forkChild(
            Effect.andThen(
              Effect.sleep(Duration.millis(wait)),
              Effect.andThen(
                Effect.sync(() => {
                  streaming.trailing = false
                }),
                sendOpen,
              ),
            ),
          ),
        )
      })
      // Each input's images, then its files, in the order the inputs are said.
      // What came with the person's request first, with the brief.
      const parts = [
        ...(asked?.images ?? []),
        ...(asked?.files ?? []),
        ...inputs.flatMap((input) => [...(sent.images.get(input.id) ?? []), ...(linked.files.get(input.id) ?? [])]),
      ]
      if (!autoCompact) yield* notingListening(running)
      // A turn that fails before its prompt reaches the agent never has one to stop: told either way, so an interrupt
      // waiting for it doesn't wait forever.
      let prevented = false
      // When what it was to give is given again by itself, where its agent never had it.
      let again: Duration.Duration | undefined
      // Nor is there anything of it to cancel: its stop leaves the agent alone.
      const prevent = () => {
        prevented = true
        running.promptSent = null
      }
      const streamed = yield* Effect.suspend(() => {
        // Preparation, the place's begun hook and the listening baseline can all yield. Ownership is checked at dispatch,
        // so a stop or takeover during any of them never sends a prompt to the outgoing agent, nor a move that began meanwhile
        // to the folder it is closing: what it would have read goes back to wait.
        if (
          running.stopping ||
          running.handover === 'under_way' ||
          running.moving === true ||
          // Moved while it was readied: its prompt goes where the task is now, never to the connection it moved off.
          running.moved ||
          // Stopped by the person as it was made ready.
          running.calledOff !== undefined ||
          threads.get(thread.threadId) !== running
        ) {
          prevent()
          return Effect.void
        }
        return Effect.gen(function* () {
          // Recorded as delivered before the prompt goes out: after a crash, a delivered turn may have acted.
          const admitted = yield* reserve
            .kept(
              sql.withTransaction(
                Effect.gen(function* () {
                  if (autoCompact && !(yield* idleCanStart)) return false
                  if (goalRound && (inputBatches.pending(thread.threadId) || (yield* inputWaiting(thread.threadId)))) return false
                  if (activeGoal !== null && !(yield* startGoalRound(thread.threadId, activeGoal, goalRound))) return false
                  const revision = yield* change('turn_deliveries', turnId, { state: 'delivered', deliveredAt: yield* timestamp })
                  yield* fact({
                    projectId: thread.projectId,
                    aggregateType: 'turn_delivery',
                    aggregateId: turnId,
                    revision,
                    type: 'turn_delivery.delivered',
                    actorId: instance.systemId,
                  })
                  for (const input of inputs) {
                    const inputRevision = yield* change('user_inputs', input.id, { state: 'delivered' })
                    yield* fact({
                      projectId: thread.projectId,
                      aggregateType: 'user_input',
                      aggregateId: input.id,
                      revision: inputRevision,
                      type: 'user_input.delivered',
                      actorId: instance.systemId,
                    })
                  }
                  // How the thread shows it never stops the turn: each change to it is its own savepoint, undone where it fails.
                  yield* shownWhereRead(running, turnId, inputs).pipe(
                    Effect.catchCause((cause) => Effect.logWarning('Could not show what a turn gives the agent where it reads it', cause)),
                  )
                  return true
                }),
              ),
            )
            .pipe(
              Effect.tap(() => Effect.sync(() => (running.unrecorded = 0))),
              // Its agent never had it: what it would have read goes back to wait, its brief with it, and is tried again in a while.
              Effect.catchCause((cause) =>
                outOfRoom(cause)
                  ? Effect.failCause(cause)
                  : Effect.as(Effect.logWarning('Could not record a turn as delivered', cause), undefined),
              ),
            )
          if (admitted === undefined) {
            const tries = (running.unrecorded ?? 0) + 1
            running.unrecorded = tries
            if (tries > RECORDED_TRIES) yield* Effect.logError('What waits can’t be recorded as delivered')
            else again = restAfter(tries - 1)
          }
          if (admitted !== true) {
            prevent()
            return
          }
          // Recording delivery and dispatch are one boundary: any crash from here may have reached the agent.
          if (
            running.stopping ||
            running.handover === 'under_way' ||
            running.calledOff !== undefined ||
            threads.get(thread.threadId) !== running ||
            (autoCompact && (inputBatches.pending(thread.threadId) || !(yield* idleDue(running))))
          ) {
            prevent()
            return
          }
          if (autoCompact) running.compactAttempted = true
          // What is sent now may be said in it as it goes (`steering.ts`); not in a compaction, which is the agent's command.
          running.steered = compacting ? undefined : { turnId, inputs: [], persons, split: false }
          return yield* Stream.runForEach(running.agent.prompt(prompt, parts, run(started)), (event) =>
            Effect.gen(function* () {
              if (event._tag === 'TurnEnded') ended = event
              const heardAt = yield* Clock.currentTimeMillis
              if (
                first === undefined &&
                (event._tag === 'AgentMessage' || event._tag === 'AgentThought' || event._tag === 'ToolCall') &&
                running.turnStartedAt !== null
              )
                first = Math.max(0, heardAt - running.turnStartedAt)
              tools.heard(event, heardAt)
              // What it says after something said in it as it went starts after that, where the thread shows it read.
              if (running.steered?.split === true) {
                running.steered.split = false
                yield* items.flush.pipe(Effect.catchCause(notRecorded('Could not record an agent message')))
              }
              // An agent may say its compaction failed in a call of its own, and end its turn as usual (Claude Code).
              // One that reports its compaction as such (ACP's `compaction_update`) says so there.
              if (
                compacting &&
                ((event._tag === 'ToolCallUpdate' && event.status === 'failed') ||
                  (event._tag === 'Compaction' && event.status === 'failed'))
              )
                compactFailed = true
              heardContext(running, event)
              yield* heardPlan(running, event)
              yield* record(event)
              yield* heardBackground(running, event)
              yield* live.publish({ _tag: 'Agent', threadId: thread.threadId, event })
              if (event._tag === 'AgentMessage' || event._tag === 'AgentThought' || event._tag === 'ToolCallUpdate') yield* stream
            }),
          )
        })
      }).pipe(Effect.ensuring(Deferred.succeed(promptSent, undefined)), Effect.exit)
      // What the turn left open is kept as far as it came: the message being written, and any command's output.
      yield* items.end.pipe(Effect.catchCause(notRecorded('Could not record the end of a message')))
      if (thread.role === 'task')
        yield* checkpointAfterTurn(turnId).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not finish a chat checkpoint', cause)),
        )
      running.turnRunning = false
      running.promptSent = null
      running.goalRoundTurn = undefined
      // What was said in it as it went goes back with its own; one still being said, as its end is written, too.
      const steered = running.steered?.turnId === turnId ? running.steered : undefined
      running.steered = undefined
      const given = () => [...inputs, ...(steered?.inputs ?? [])]
      const endedAt = yield* Clock.currentTimeMillis
      if (!autoCompact || !prevented) running.turnEndedAt = endedAt
      // Its copies made fresh again for its next turn now, while the person reads and writes, rather than as they wait.
      if (readsCopies) yield* copiesAfter(thread.projectId)
      // A model or effort chosen while the turn ran is set on its agent now, rather than when something is said next.
      if (running.nextLead?.agentId === running.entry.definition.id) yield* Effect.forkIn(run(applyLead(running)), sessionsScope)
      // A session started for a step that waited for a place counts that wait in its first turn (Runs' `startPlaced`).
      const [placed] =
        spent.starting === null
          ? []
          : yield* sql<{ waited: number | null }>`
                  SELECT json_extract(f.payload, '$.waited') AS waited FROM record_events f
                  JOIN node_attempts a ON a.id = f.aggregate_id AND f.aggregate_type = 'node_attempt'
                  WHERE a.provider_session_id = ${running.sessionId} AND f.type = 'node_attempt.admitted'
                    AND json_extract(f.payload, '$.waited') IS NOT NULL
                  ORDER BY f.sequence DESC LIMIT 1`.pipe(Effect.orElseSucceed(() => []))
      // In a task of several changes, how many commits it made in each, from where each stood as it began.
      const went = yield* Effect.forEach(running.turnHeads ?? [], (one) =>
        git(one.path, 'rev-list', '--count', `${one.head}..HEAD`).pipe(
          Effect.map((count) => ({ name: one.name, commits: Number(count) || 0 })),
          Effect.orElseSucceed(() => ({ name: one.name, commits: 0 })),
        ),
      )
      running.turnHeads = undefined
      const committed = went.filter((one) => one.commits > 0)
      const timings = {
        place: spent.place + Math.max(0, placed?.waited ?? 0),
        session: spent.starting === null ? 0 : spent.session,
        starting: spent.starting,
        work: Math.max(0, endedAt - (running.turnStartedAt ?? endedAt)),
        tools: tools.total(endedAt),
        ...(committed.length === 0 ? {} : { changes: committed }),
        ready: Math.max(0, ready),
        ...(copies === undefined ? {} : { copies: Math.max(0, copies) }),
        ...(first === undefined ? {} : { first }),
      }

      const failure = Exit.isFailure(streamed) ? Cause.findErrorOption(streamed.cause) : Option.none()
      if (Exit.isFailure(streamed) && outOfRoom(streamed.cause)) unsaved = true
      const wentWrong = unsaved && !prevented ? DISK_FULL : (errorClassOf(failure, Exit.isFailure(streamed)) ?? ended?.failure?.failure)
      // Refused, its agent never had it: stopped by the person meanwhile, it is called off as one that never went out, rather
      // than tried again.
      const refusedAsStopped = wentWrong === 'turn_in_progress' && running.stoppedBy === 'person'
      if (refusedAsStopped) prevented = true
      const errorClass = refusedAsStopped ? undefined : wentWrong
      const calledOff = prevented && running.stoppedBy === 'person' ? running.calledOff : undefined
      running.calledOff = undefined
      // The agent refused the prompt: nothing was delivered, so the input goes back in the queue.
      const refused = errorClass === 'turn_in_progress'
      // The agent no longer has the session, as Claude Code's adapter drops one whose process died: nothing was delivered,
      // so the input goes back in the queue, for a fresh session briefed from Althar's records (`handOver`). A compaction
      // isn't wanted there.
      const lost = errorClass === 'session_lost'
      // Out of usage, or its service out of reach (ADR-060): nothing more goes to it until what carries the work on says so.
      const held = errorClass === 'usage_limit' || (!compacting && errorClass === 'transient')
      // Its service out of reach, what the person said in it waits for their own word (decisions: foundations, "A socket's
      // message past what the person said and was held"). A usage limit's wait is the account's, which its reset ends. Read
      // as its end is written, with what was said in it as it went.
      let heldTheirs: ReadonlyArray<string> = []
      // What was said by the time the person called it off, which waits aside for their own word.
      let aside: ReadonlyArray<string> = []
      const state = prevented
        ? 'interrupted'
        : errorClass !== undefined
          ? 'failed'
          : ended?.stopReason === 'cancelled'
            ? 'interrupted'
            : 'completed'
      running.deliveryHeld = held ? errorClass : null
      running.heldTurn = held ? turnId : undefined
      // What the agent said went wrong, for what carries the work on to say.
      const said = Option.isSome(failure) && 'message' in failure.value ? failure.value.message : ended?.failure?.message
      // The turn's end, as Live says it and what follows from it is given it.
      const turnEnd: TurnEnd = {
        _tag: 'TurnEnded',
        threadId: thread.threadId,
        turnId,
        state,
        ...(compacting ? { compacting: true } : {}),
        ...(errorClass === undefined ? {} : { errorClass }),
        ...(errorClass === undefined || typeof said !== 'string' || said === '' ? {} : { failure: said }),
        ...(ended === undefined ? {} : { stopReason: ended.stopReason }),
        // Who stopped it, as they named themselves stopping it, or the agent ending its turn itself (on a refusal, say);
        // nobody where nothing said.
        ...(state !== 'interrupted'
          ? {}
          : running.stoppedBy !== undefined
            ? { stoppedBy: running.stoppedBy }
            : !prevented && ended?.stoppedItself !== undefined
              ? {
                  stoppedBy: 'agent' as const,
                  ...(ended.stoppedItself.refused === undefined ? {} : { refused: ended.stoppedItself.refused }),
                }
              : {}),
      }
      // What the turn did to its agent's context is in its thread before the turn reads as over, so one that reads the
      // thread once it is over reads that too: its compaction's line, settled and saying how far it took the context, or one
      // that says so.
      // A compaction the agent left under way ends with its turn: done where the turn was, stopped otherwise.
      if (items.compaction() === 'in_progress') {
        running.nativeCompacting = false
        if (state === 'completed') markCompacted(running)
        yield* Effect.ignore(items.settleCompaction(state === 'completed' ? 'completed' : 'cancelled'))
      }
      // A compaction the agent reported as one has its own line already: how far it took the context goes under it.
      const reported = items.compaction()
      const span = compactedSpan(before, running.context)
      // Some adapters finish the command without a lifecycle update. Others may leave one in progress as the turn ends.
      if (compacting && state === 'completed' && !compactFailed && (reported === undefined || reported === 'completed'))
        markCompacted(running)
      if (compacting && reported === 'completed' && span !== null) yield* Effect.ignore(items.describeCompaction(span))
      // Otherwise a compaction says how far it took the context, as the agent says it; or that it didn't.
      if (compacting && state === 'completed' && reported === undefined)
        yield* addItem(
          { projectId: thread.projectId, threadId: thread.threadId, sessionId: running.sessionId, deliveryId: turnId },
          'notice',
          compactFailed
            ? { source: 'runtime', severity: 'warning', title: `${running.entry.definition.name} couldn't compact its context.` }
            : { source: 'runtime', severity: 'info', title: compactedWords(running.entry.definition.name, before, running.context) },
        ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not say how a compaction went', cause)))
      // Until it is written the turn reads as running, and no other can begin on the thread: written as soon as it can be.
      const recordEnd = reserve.kept(
        sql.withTransaction(
          Effect.gen(function* () {
            const revision = yield* change('turn_deliveries', turnId, {
              state,
              stopReason: ended?.stopReason ?? null,
              usage: ended?.usage === undefined ? null : JSON.stringify(ended.usage),
              errorClass: errorClass ?? null,
              ...(prevented ? { deliveredAt: null } : {}),
              endedAt: yield* timestamp,
              timings: JSON.stringify(timings),
            })
            yield* fact({
              projectId: thread.projectId,
              aggregateType: 'turn_delivery',
              aggregateId: turnId,
              revision,
              type: `turn_delivery.${state}`,
              // Whose stop it was, which Try again reads (`stoppedByPerson`).
              payload: { stopReason: ended?.stopReason, errorClass, stoppedBy: turnEnd.stoppedBy },
              actorId: instance.systemId,
            })
            // What follows from the turn's end is owed with it: a launch that stops before it is done leaves it to the next. Where
            // its agent went, that follows from its session's end, which comes next and says how: asked of both, it is done twice.
            if (errorClass !== 'agent_exited') running.owed = yield* followUps.owe(thread.projectId, turnEnd)
            if (activeGoal !== null && !prevented) {
              const endedEarly =
                state === 'interrupted' && !running.stopping && running.handover === 'none' && !(yield* inputWaiting(thread.threadId))
              const stopped =
                ended?.stopReason === 'refusal' || endedEarly
                  ? 'The agent stopped without working on the goal.'
                  : state === 'failed' && !lost && (!held || (goalRound && errorClass === 'transient'))
                    ? 'The agent could not continue. Resume the goal to try again.'
                    : null
              yield* endGoalRound(thread.threadId, activeGoal.revision, stopped)
            }
            // Refused, nothing was delivered. Out of usage, or its service out of reach, what the person said waits for the
            // agent that carries on; Althar's own prompts are given again by what carries the work on.
            const saidBy =
              calledOff === undefined
                ? []
                : yield* sql<{ id: string; state: string; author: string; senderKind: string }>`
                    SELECT i.id, i.state, i.sender_kind, a.kind AS author FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                    WHERE i.thread_id = ${thread.threadId} AND i.sequence <= ${calledOff.after}`
            const said = new Set(saidBy.map((input) => input.id))
            heldTheirs =
              calledOff !== undefined || (!compacting && errorClass === 'transient')
                ? given()
                    // Called off, whoever's words they are, a turn's wait for the person's.
                    .filter((input) => (calledOff === undefined ? personsWord(input) : input.state !== 'noted' && said.has(input.id)))
                    .map((input) => input.id)
                : []
            const back =
              prevented || refused
                ? given()
                : lost
                  ? given().filter((input) => !('body' in input) || input.body !== COMPACT)
                  : held
                    ? given()
                    : (steered?.inputs ?? []).filter((input) => input.untaken === true)
            for (const input of back) {
              // A note goes back to being one: it still starts no turn of its own. What the person said, out of reach, is held for
              // them, on the input: only their own word lets it go, whatever else starts or resumes the thread meanwhile.
              const inputRevision = yield* change('user_inputs', input.id, {
                state: input.state === 'noted' ? 'noted' : 'queued',
                ...(heldTheirs.includes(input.id) ? { heldForPerson: 1 } : {}),
              })
              yield* fact({
                projectId: thread.projectId,
                aggregateType: 'user_input',
                aggregateId: input.id,
                revision: inputRevision,
                type: 'user_input.requeued',
                actorId: instance.systemId,
              })
            }
            // What else the person had said as they called it off waits for their word with it: it would send what they stopped.
            const ours = new Set(given().map((input) => input.id))
            const others = saidBy.filter((input) => input.state === 'queued' && personsWord(input) && !ours.has(input.id))
            for (const input of others) {
              const inputRevision = yield* change('user_inputs', input.id, { heldForPerson: 1 })
              yield* fact({
                projectId: thread.projectId,
                aggregateType: 'user_input',
                aggregateId: input.id,
                revision: inputRevision,
                type: 'user_input.requeued',
                actorId: instance.systemId,
              })
            }
            aside = [...ours].filter((id) => said.has(id)).concat(others.map((input) => input.id))
          }),
        ),
      )
      // Nor, where it can't be for another reason than room, is it left so: what the agent never had would be lost with it.
      for (let tries = 0; ; tries++) {
        const recorded = yield* Effect.exit(recordEnd)
        if (Exit.isSuccess(recorded)) break
        const owed = running.owed
        running.owed = undefined
        if (owed !== undefined) yield* followUps.drop(owed)
        if (Cause.hasInterrupts(recorded.cause) || outOfRoom(recorded.cause)) return yield* Effect.failCause(recorded.cause)
        yield* Effect.logWarning('Could not record the end of a turn', recorded.cause)
        yield* Effect.sleep(restAfter(tries))
        // Its session may have ended meanwhile, and recorded what it left open.
        const still = yield* sql<{ one: number }>`
          SELECT 1 AS one FROM turn_deliveries WHERE id = ${turnId} AND state IN ('pending', 'delivered')`.pipe(
          Effect.orElseSucceed(() => [{ one: 1 }]),
        )
        if (still.length === 0) return false
      }
      // Recorded, its end is said and what follows from it given, whatever of this its thread can't be told.
      const ends = <A, E, R>(saying: Effect.Effect<A, E, R>) =>
        Effect.catchCause(Effect.asVoid(saying), (cause) => Effect.logWarning('Could not say how a turn ended', cause))
      // What the person said waits aside from here, as it does for any session the thread starts later.
      if (heldTheirs.length + aside.length > 0) running.blockedInputs = new Set([...(running.blockedInputs ?? []), ...heldTheirs, ...aside])
      // A brief the agent never read goes with the next turn: refused, or out of usage before it began.
      // A compaction left the brief where it was.
      // So does the time it was told first, after a gap: its turn has ended since, so it isn't owed it by the gap any more.
      if ((prevented || refused || held) && !compacting) {
        running.brief = brief
        running.timeTold = timeNews === null ? timeBefore : undefined
        running.instructionsTold = instructionsBefore
      }
      // Refused, its prompt never went: what it spent before is the turn's that tries again.
      if (refused) running.before = spent
      running.retryBrief = state === 'failed' && !compacting ? brief : undefined
      if (!held && running.blockedInputs !== undefined) {
        const waiting = yield* sql<{ id: string }>`SELECT id FROM user_inputs
              WHERE thread_id = ${thread.threadId} AND state = 'queued'`.pipe(Effect.orElseSucceed(() => []))
        if (waiting.length > 0 && waiting.every((input) => running.blockedInputs?.has(input.id))) running.deliveryHeld = 'recovery'
      }
      // Tried again shortly, rather than straight away.
      if (refused) again = Duration.seconds(1)
      if (again !== undefined) yield* Effect.forkIn(Effect.delay(Queue.offer(running.wake, undefined), again), running.scope)
      // A prompt the agent failed ends its turn with the agent's error, or the person waits on an answer that isn't coming:
      // thrown, or on the prompt's response, as Claude Code and Codex end a turn on a lost connection (ADR-060).
      // A usage limit is said by what carries the work on, as a step's lost connection is; a refused prompt is tried again.
      const failed = (Option.isSome(failure) && failure.value._tag === 'AgentRequestFailed') || ended?.failure !== undefined
      // A lost session is said where it is started afresh, or where it can't be.
      const workflowOwnsFailure =
        !compacting &&
        errorClass === 'transient' &&
        (yield* sql`SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
              JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
              WHERE a.provider_session_id = ${running.sessionId} AND r.state = 'running'
                AND (a.state IN ('admitted', 'running') OR (a.state = 'held' AND a.hold_reason = 'agent_unavailable')) LIMIT 1`.pipe(
          Effect.orElseSucceed(() => []),
        )).length > 0
      const saidElsewhere = errorClass === 'usage_limit' || workflowOwnsFailure || lost
      if (errorClass === DISK_FULL)
        yield* reserve
          .kept(
            addItem(
              { projectId: thread.projectId, threadId: thread.threadId, sessionId: running.sessionId, deliveryId: turnId },
              'notice',
              {
                source: 'runtime',
                severity: 'error',
                title: FULL_WORDS.title,
                description: FULL_WORDS.turn,
                failure: DISK_FULL,
              },
            ),
          )
          .pipe(ends)
      else if (failed && !saidElsewhere && !refused)
        yield* addItem(
          { projectId: thread.projectId, threadId: thread.threadId, sessionId: running.sessionId, deliveryId: turnId },
          'notice',
          {
            source: 'agent',
            severity: 'error',
            // Signed out, the agent's own words ("Authentication required") stay as its detail, under a headline that says it plainly.
            title:
              errorClass === 'auth_required'
                ? `${running.entry.definition.name} is signed out.`
                : `${running.entry.definition.name} couldn't answer.`,
            ...(typeof said === 'string' && said !== '' ? { description: said } : {}),
            failure: errorClass,
          },
        ).pipe(ends)
      // A step can report mid-turn, so its task is ready only once the turn is over: its card is read again.
      // Its commits go up a moment after (ADR-072), under way meanwhile: once that moment is over, it is read again (DEV-173).
      if (thread.role !== 'coordinator') {
        yield* reserve.kept(touchCard(thread.taskId)).pipe(ends)
        yield* Effect.forkIn(run(Effect.ignore(Effect.delay(touchCard(thread.taskId), betweenAgents))), sessionsScope)
      }
      const resetsAt =
        Option.isSome(failure) && failure.value._tag === 'AgentRequestFailed' ? failure.value.resetsAt : ended?.failure?.resetsAt
      if (errorClass === 'usage_limit') yield* dependencies.accountLimited(running, resetsAt).pipe(ends)
      // The person stopped it: the thread says so where it stopped.
      if (state === 'interrupted' && running.stoppedBy === 'person')
        yield* addItem(
          { projectId: thread.projectId, threadId: thread.threadId, sessionId: running.sessionId, deliveryId: turnId },
          'notice',
          { source: 'runtime', severity: 'info', role: 'interrupted', title: INTERRUPTED },
        ).pipe(ends)
      running.stoppedBy = undefined
      if (
        compacted !== undefined &&
        running.compacted === compacted &&
        (records !== null || brief !== undefined || becameWork !== null) &&
        !prevented &&
        (state === 'completed' || (received && state === 'interrupted'))
      )
        delete running.compacted
      yield* (state === 'failed' ? Effect.logWarning : Effect.logInfo)('Turn ended').pipe(
        Effect.annotateLogs({
          ...turnLog,
          state,
          ...(ended === undefined ? {} : { stopReason: ended.stopReason }),
          ...(errorClass === undefined ? {} : { errorClass }),
          ...(Option.isSome(failure) ? { failure: failure.value._tag } : {}),
        }),
      )
      // What follows from the turn's end is given as Live says it ended, in one step nothing interrupts: a reaction that keeps
      // its place among what its module hears there waits for Live to say it. Another turn's end may come between the two.
      const owed = running.owed
      running.owed = undefined
      yield* Effect.uninterruptible(Effect.andThen(owed === undefined ? Effect.void : followUps.release(owed), live.publish(turnEnd)))
      // Lost, it takes no more turns: a fresh session takes what waits.
      if (lost) {
        running.handover = 'under_way'
        yield* Effect.forkIn(run(dependencies.handOver(running, { lost: typeof said === 'string' ? said : '' })), sessionsScope)
      }
      // Out of usage outside a run, its queue is looked at once more, so its card says it waits for the reset whoever wakes it
      // next. In a run, its step says what it waits for, and carries it on.
      if (
        running.deliveryHeld === 'usage_limit' &&
        !running.stopping &&
        (thread.role === 'coordinator' || !(yield* run(Effect.orElseSucceed(inRun(thread.taskId), () => true))))
      )
        yield* Queue.offer(running.wake, undefined)
      // Out of usage, or out of reach, nothing more goes to it until what carries the work on says so.
      return (!prevented || autoCompact) && (!refused || autoCompact) && !held && !lost && running.deliveryHeld !== 'recovery'
    }).pipe(
      Effect.ensuring(
        Effect.suspend(() => {
          running.leadHeld = false
          // A turn that failed after its end was owed, before it was said: what follows from it is the next launch's.
          const owed = running.owed
          running.owed = undefined
          const dropped = owed === undefined ? Effect.void : followUps.drop(owed)
          // Nothing began, and a pick came meanwhile: it is set now, as no turn will end to do it.
          return Effect.andThen(
            dropped,
            !running.turnRunning && running.nextLead?.agentId === running.entry.definition.id
              ? Effect.forkIn(run(applyLead(running)), sessionsScope).pipe(Effect.asVoid)
              : Effect.void,
          )
        }),
      ),
    )

  /**
   * Whether a new message waits behind work already claimed: a turn
   * running or still preparing its prompt, a handover, a compaction waiting, or no session held while
   * the thread waits for a place. A session merely starting is not work
   * ahead: what the person sends then is the turn that start reads, and
   * shows in the thread. The window reads the same answer as
   * `snapshot.accepting`.
   */
  const placement = (threadId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const running = threads.get(threadId)
      const [claimed] = yield* sql<{ one: number }>`SELECT 1 AS one FROM turn_deliveries
            WHERE thread_id = ${threadId} AND state IN ('pending', 'delivered') LIMIT 1`
      const [waiting] = yield* sql<{ waits: string | null }>`SELECT waits_for_place AS waits FROM threads WHERE id = ${threadId}`
      // No session holds the thread, and its task waits for a place of its own to start one.
      const [busy] = yield* sql<{ one: number }>`
            SELECT 1 AS one FROM node_attempts a
            JOIN nodes n ON n.id = a.node_id
            JOIN workflow_executions e ON e.id = n.execution_id
            JOIN runs r ON r.id = e.run_id
            JOIN threads h ON h.task_id = r.task_id
            WHERE h.id = ${threadId} AND a.state = 'held' AND a.hold_reason = 'machine_busy' LIMIT 1`
      return acceptingOf({
        turnRunning: running?.turnRunning === true,
        handingOver: running?.handover === 'under_way',
        nextLead: running?.nextLead !== undefined,
        moved: running?.moved === true || running?.moving === true,
        claimed: claimed !== undefined,
        compactQueued: yield* compactQueued(threadId),
        waitingForPlace: running === undefined && (waiting?.waits != null || busy !== undefined),
      })
    })

  /** Whether a compaction (`COMPACT`) waits anywhere in the thread's queue: the context ring shows it is waiting. */
  const compactQueued = (threadId: string) =>
    run(
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [one] = yield* sql<{ id: string }>`
              SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND state = 'queued' AND body = ${COMPACT} LIMIT 1`
        return one !== undefined
      }),
    ).pipe(Effect.orElseSucceed(() => false))

  /** Whether what the thread's agent is given next is a compaction (`COMPACT`), in the order turns take their input. */
  const compactsNext = (running: Running) =>
    run(
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const waiting = yield* sql<{ id: string; body: string }>`
            SELECT id, body FROM user_inputs WHERE thread_id = ${running.thread.threadId} AND state = 'queued'
            ORDER BY sequence`
        const next = waiting.find((input) => !running.blockedInputs?.has(input.id))
        return next?.body === COMPACT
      }),
    ).pipe(Effect.orElseSucceed(() => false))

  const hasQueued = (threadId: string) =>
    run(
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [one] = yield* sql<{ id: string }>`SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND state = 'queued' LIMIT 1`
        return one !== undefined
      }),
    ).pipe(Effect.orElseSucceed(() => true))

  /** Whether a run of the task's is under way or held, whose steps then say what they wait for. */
  const inRun = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return (yield* sql`SELECT id FROM runs WHERE task_id = ${taskId} AND state IN ('running', 'suspended') LIMIT 1`).length > 0
    })

  /** Its queued turn waits for its account's reset, until `out.until`: its card says so once it begins to, and then each time the reset moves. */
  const heldForUsage = (running: Running, out: { readonly agentId: string; readonly accountId: string; readonly until: string }) =>
    Effect.suspend(() => {
      const said = running.usageOut
      running.usageOut = { agentId: out.agentId, accountId: out.accountId, until: out.until }
      return running.thread.role === 'coordinator' ||
        (said?.until === out.until && said.accountId === out.accountId && said.agentId === out.agentId)
        ? Effect.void
        : Effect.ignore(run(touchTask(running.thread.taskId)))
    })

  const compactWhileIdle = (running: Running) =>
    Effect.gen(function* () {
      if (!(yield* idleDue(running)) || Option.isSome(yield* limits.outAccount(running.account.id))) return false
      return yield* deliver(running, true)
    })

  /** Delivers queued input, one turn at a time, until the session stops. */
  const deliveries = (running: Running) =>
    Effect.forever(
      Effect.gen(function* () {
        yield* Queue.take(running.wake)
        // A lead's turn waits for its worktrees to be set up (workspace/launches/setups.ts), and so has what was said meanwhile: its first, and one
        // after an aside became work, by the person's word or its lead's, whose copy was never set up as an aside (nothing to wait
        // for, an aside's own, or one set up already). It waits before it holds the turn, so the lead can be stopped meanwhile.
        // Its first turn counts the wait as its start.
        if (running.thread.role === 'task') {
          const from = yield* Clock.currentTimeMillis
          yield* setups.ready(running.thread.taskId)
          if (running.brief !== undefined) running.before.session += Math.max(0, (yield* Clock.currentTimeMillis) - from)
        }
        const { thread } = running
        if (running.deliveryHeld === 'recovery') {
          const waiting = yield* run(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              return yield* sql<{ id: string }>`SELECT id FROM user_inputs WHERE thread_id = ${thread.threadId} AND state = 'queued'`
            }),
          )
          if (!waiting.some((input) => !running.blockedInputs?.has(input.id))) return
          running.deliveryHeld = null
        }
        if (running.deliveryHeld === 'transient') {
          // New words let the hold go. What the person said in the turn held waits aside all the same (`held_for_person`): a
          // socket's message goes on its own, and only the person's own word, which lets theirs go as it comes, sends it.
          const fresh = yield* run(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              return (yield* sql<{ id: string }>`SELECT i.id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                  WHERE i.thread_id = ${thread.threadId} AND i.state = 'queued' AND a.kind = 'person' AND i.held_for_person = 0
                    AND NOT EXISTS (SELECT 1 FROM turn_delivery_inputs di WHERE di.user_input_id = i.id
                      AND di.delivery_id = ${running.heldTurn ?? ''})`).some((input) => !running.blockedInputs?.has(input.id))
            }),
          )
          if (!fresh) return
          running.deliveryHeld = null
        }
        if (running.deliveryHeld === 'usage_limit') {
          // Its agent turned off since, it waits for no reset of its: delivery goes on, to the handover to where its work goes.
          const off = yield* run(isAgentOff(running.entry.definition.id))
          const out = off ? Option.none<Out>() : yield* run(limits.outAccount(running.account.id))
          if (Option.isSome(out)) {
            yield* heldForUsage(running, out.value)
            yield* Effect.sleep(
              Duration.millis(Math.min(1000, Math.max(1, Date.parse(out.value.until) - (yield* Clock.currentTimeMillis)))),
            )
            if (!running.stopping) yield* Queue.offer(running.wake, undefined)
            return
          }
          running.deliveryHeld = null
          // Back in usage: its card no longer says it waits for the reset.
          if (running.usageOut !== undefined) {
            running.usageOut = undefined
            if (thread.role !== 'coordinator') yield* Effect.ignore(run(touchTask(thread.taskId)))
          }
        }
        // A turn that couldn't be delivered is kept to that turn: the next message wakes the loop again.
        if (thread.role === 'coordinator')
          return yield* running.delivering.withPermits(1)(
            Effect.gen(function* () {
              while (!running.stopping && (yield* deliver(running))) {
                // Each turn may leave more input queued, such as what arrived while it ran.
              }
              if (yield* compactWhileIdle(running)) yield* Queue.offer(running.wake, undefined)
            }).pipe(
              // However its turns ended, none reads the copies now: a move of the host makes them fresh at once.
              Effect.ensuring(copiesLeft(thread.projectId)),
              contained('Sessions.deliver', () => undefined, running.entry.definition.id),
            ),
          )
        // A lead's or a reviewer's turns, one at a time, each waiting for a place among the agents at work here: what
        // is still queued after one wakes it again, and asks again. A brief that waits for the person's words asks for none.
        if (
          running.stopping ||
          !(
            (running.brief !== undefined && !waitsToBeAsked(running)) ||
            (yield* hasQueued(thread.threadId)) ||
            (thread.role === 'task' && thread.helper === undefined && (yield* runnableGoal(thread.threadId)) !== null)
          )
        )
          return yield* run(running.delivering.withPermits(1)(compactWhileIdle(running))).pipe(
            Effect.tap((more) => (more ? Queue.offer(running.wake, undefined) : Effect.void)),
            Effect.asVoid,
            Effect.catchCause((cause) => Effect.logWarning('Could not compact an idle session', cause)),
          )
        // A compaction is one call of the agent's own, and loads nothing here: it never waits for a place.
        const delivered = (effect: Effect.Effect<boolean, unknown, Store>) =>
          run(effect).pipe(
            Effect.flatMap((more) => (more ? Queue.offer(running.wake, undefined) : Effect.succeed(false))),
            Effect.asVoid,
            Effect.catchCause((cause) => Effect.logWarning('Could not deliver a turn', cause)),
          )
        if (yield* compactsNext(running)) return yield* delivered(running.delivering.withPermits(1)(deliver(running)))
        // News can start a stopped session outside a workflow step. Keep its input queued until
        // this account has usage again, before asking Busy for a place. That wait is the account's,
        // not a place's: it stays off the thread's `waits_for_place`, which says an agent is
        // waited for (its card would say "Waiting", the agents busy, with places free), and
        // which only Busy keeps and lets go. After a restart its queued input starts its agent
        // again (`recoverQueued`), and the wait is found again here.
        const inWorkflow = yield* run(inRun(thread.taskId))
        const out =
          inWorkflow || (yield* run(isAgentOff(running.entry.definition.id)))
            ? Option.none()
            : yield* run(limits.outAccount(running.account.id))
        if (Option.isSome(out)) {
          running.deliveryHeld = 'usage_limit'
          yield* heldForUsage(running, out.value)
          yield* Effect.sleep(Duration.millis(Math.min(1000, Math.max(1, Date.parse(out.value.until) - (yield* Clock.currentTimeMillis)))))
          if (!running.stopping) yield* Queue.offer(running.wake, undefined)
          return
        }
        // From asking for a place to being given one: what its turn counts as waiting for one.
        const asked = yield* Clock.currentTimeMillis
        yield* dependencies.gate(
          {
            taskId: thread.taskId,
            threadId: thread.threadId,
            sessionId: running.sessionId,
            review: thread.role === 'reviewer',
            ...(thread.role === 'task' && thread.helper !== undefined ? { helper: thread.threadId } : {}),
            byPerson: running.brief?.byPerson === true,
          },
          (begun) =>
            Effect.flatMap(Clock.currentTimeMillis, (given) => {
              if (running.stopping || running.handover === 'under_way' || threads.get(thread.threadId) !== running)
                return Effect.succeed(false)
              running.begun = begun
              running.before.place += Math.max(0, given - asked)
              return run(running.delivering.withPermits(1)(deliver(running)))
            }).pipe(
              Effect.flatMap((delivered) => (delivered ? Queue.offer(running.wake, undefined) : Effect.succeed(false))),
              Effect.asVoid,
              Effect.catchCause((cause) => Effect.logWarning('Could not deliver a turn', cause)),
              Effect.ensuring(Effect.sync(() => (running.begun = undefined))),
            ),
        )
      }),
    )

  return { deliveries, freshCopies, hostMoved, placement, undoing }
}
