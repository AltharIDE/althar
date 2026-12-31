import { cpus, totalmem } from 'node:os'

import type { Places, PlacesWhy } from '@althar/contracts'
import { Database, type Ledger } from '@althar/persistence-sqlite'
import { Cause, Clock, Context, Duration, Effect, Layer, Option, Queue, Semaphore } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import { type AtOnceDefault, atOnceFor, clamp } from '../../kit/machine/atOnce'
import { automatedTasks } from '../../workspace/tasks/automated'
import { Background } from '../../kit/background/background'
import { touchTask } from '../../store/threads/cards'
import { RuntimeConfig } from '../../store/instance/config'
import { Connectivity } from '../../connections/connectivity'
import { FollowUps, kindOf, type SessionEnd } from '../../store/records/followUps'
import { Live } from '../../store/instance/live'
import { treeMembers, workedBetween } from '../../kit/machine/processTree'
import { plannedSmall, QUICK_LANE } from './quickLane'
import { timestamp } from '../../store/records/records'
import { Sessions, type WorkerHeld } from '../../sessions/sessions'
import { readPressure } from '../../kit/machine/machine'
import { PressureAdmission } from '../../kit/machine/resourcePressure'
import { updatePending } from '../../store/plans/workerWait'
import type { EnrolledWorkerState } from '../../store/plans/workerExecution'
import { ownOf, workerAtOnceKey, workerAtOnceOf, workerDefault } from '../../kit/machine/workerAtOnce'

/*
 * How many agents are at work at once on this machine, and what waits for a
 * place among them (DEV-58, ADR-032). An agent at work takes a place: a
 * task's lead, reviewer or helper while it starts or is in a turn. A
 * task takes one place for background work using CPU, if no agent of its
 * already holds one. An idle session, a finished step's leftover commands
 * and an agent waiting on the person take no place. What was left running
 * counts only beside an agent at work here: with none at work, the first that
 * waits has a place, whatever was left running and whatever memory or the CPU
 * says, so it never takes the last place, which is an agent's (DEV-323,
 * DEV-326). A place so lent is its task's no more (`lent`): its next work
 * waits as work under way for the next place to free, rather than going on
 * beside what took it, until it has one by its turn. The
 * coordinator, its asides, the permission judge and the runs Althar makes itself take no
 * place. An aside's lead starts and takes every turn at once, including after a restart;
 * once it leaves Scratch it takes a task's place again.
 *
 * Starting an agent on work asks for a place first (`enter`): a plan's first
 * step, the step after it (a review after the lead's, the lead settling
 * after a review), a step carried on after a restart or by the person's
 * resume, a step back from a usage limit, a conflict or the checks on one put
 * to its lead, and an answer told to an agent that waits on it. So does every
 * turn of a lead or a reviewer not already at work (`turn`): what the person
 * says to it, an agent they start or switch to, and what Althar tells it.
 *
 * What waits goes in the order the person would choose (`Order`, ADR-037, ADR-049):
 * first what the person did, which never waits, and starts though every place
 * is taken (their answer, what they say to an agent, a task they resume); then
 * the work of a task already under way (the step after another, a step
 * carried on after a restart or back from a usage limit, a conflict or check
 * round, what Althar tells an agent); then new work, what waits before any
 * agent has worked on its task (a plan's first step, a review's or a quick
 * task's lead's first turn), which is its project's line. Everything that
 * waits for a place with none of its task's agents at work is up next on its
 * board (ADR-065): what is under way first, then the line. Within each, what waited longest goes first; in the line, unless
 * the person put it in an order of their own (`move`), kept on each task
 * (`line_at`), so a restart keeps it and a task that joins later goes to its
 * end. A task never loses its place between its own steps: a step after
 * another on the same task takes the place of the agent before it, ahead of
 * whatever waits, what that agent left running going on in it; so does any
 * work of a task that holds its place only by what its agents left running.
 * Work of a task that has to wait while another of its agents is at work
 * (`owed`) has the task's place first once that agent's frees, though the
 * person's work has taken every other place and more.
 * Without a place, work waits: written in the store where it waits, so a
 * restart doesn't lose it, or, a turn, in what the thread has queued. When a
 * place frees, what stands first starts (`queue`): looked at whenever an
 * agent's turn or session ends, what it left running changes or goes idle or
 * starts working, or the person answers or is asked something, and every few
 * seconds while anything waits. One agent's work follows on in its own place:
 * a lead at work on a step takes no other for its turns.
 *
 * While the computer is offline, nothing but what the person did takes a
 * place it hasn't already (ADR-060): work waiting in Up next, or the next
 * step of a task, would only start into a dead connection and fail, so it
 * waits until the computer is back, when the queue is looked at again.
 *
 * How many may be at once is the person's number, kept in the profile's
 * settings once they change it; otherwise the default this machine's cores
 * and memory give, worked out at each launch (kit/machine/atOnce.ts).
 *
 * A task planned small (quickLane.ts: no review, its lead at a light effort)
 * has the quick lane besides: one place beyond the number, so a one-line fix
 * never waits behind long tasks. Its lead takes a place of the number where
 * one is free, else the one beyond it; past that it waits as any task does,
 * for either. Only tasks planned small stand before it for that place. A
 * card counts it as any work beyond the number: "4 of 4 busy, and 1 more".
 *
 * A task whose accepted plan placed it on one of the workspace's workers runs its
 * lead there, and its lead's helpers with it: they take none of this
 * computer's places, and neither the number nor this computer's memory or CPU
 * holds them back. The worker's own number does instead (kit/machine/workerAtOnce.ts): a
 * worker that runs tasks side by side takes as many tasks as its number, counted
 * by the tasks whose agents are at work there, as this computer's are; a task's
 * lead waits only while that many other tasks are at work there, or the worker
 * updates. A folder a task still has open there takes no place, nor does a
 * finished or stopped task's. A worker of an older release runs one task at a
 * time (its agent stream holds one run): a lead waits there while another task's
 * agent is at work on it, or it still holds another task's folder. Either
 * way it says it waits for that worker (`waitsForWorker`); what waits for the
 * same worker goes in Up next's order. What the person did waits for a worker
 * as anything does, so a follow-up to a task at rest there takes a place as its
 * fresh start would. Its reviewer runs on the workspace and takes a place here as
 * any does.
 */

/** The settings key the person's own number is kept under; none is kept for the default. */
const KEY = 'agents_at_once'

/**
 * One of the workspace's workers as the queue reads it: whether it runs tasks side by side, and updates now; of an older
 * release, the task whose folder it holds (null where busy with none yet, undefined where it holds none); and what its
 * number comes from, its own where the person set one, else its default from what it reported.
 */
interface WorkerSeat {
  readonly sideBySide: boolean
  /** Told to update: it runs nothing until it says how that went. */
  readonly updating: boolean
  /**
   * Asked to update and not yet told, as something there keeps it from being told: it updates before its next task, so
   * a live session or a lead returning to a folder it ran in can go on while new tasks wait.
   */
  readonly updateAsked: boolean
  /** Tasks that ran here before, including those whose shared folders are still open. */
  readonly joining: ReadonlySet<string>
  readonly holds: string | null | undefined
  readonly capacity: EnrolledWorkerState['capacity']
  /** The most memory it has said free since this workspace started, for one that doesn't say all of it (`workerDefault`). */
  readonly seenFreeMib: number
  readonly own: number | null
}

/** How busy one of the workspace's workers is, by its own number: the tasks at work there, and how many it takes. */
export interface WorkerLoad {
  /** The tasks whose agents are at work there now. */
  readonly running: ReadonlyArray<string>
  /** Its number: as many as it runs at once, its own or its default, and why. One for an older release, whatever. */
  readonly atOnce: AtOnce
  /** It runs tasks side by side: an older release runs one at a time. */
  readonly sideBySide: boolean
  /** It takes no more now: as many at work there as its number, or it updates; an older release, one at work or held. */
  readonly full: boolean
  /** It updates, and takes nothing till it is back. */
  readonly updating?: boolean
  /** Of an older release, the task whose folder it holds, which it runs until that run ends; null where busy with none. */
  readonly holds?: string | null
  /** It is being removed (`whileLeaving`): nothing is placed on it, and no task starts there. */
  readonly leaving?: boolean
}

/** How many may be at once, and why. */
export interface AtOnce {
  /** The person's number, else the default. */
  readonly count: number
  /** The person's own number; null where they left the default. */
  readonly own: number | null
  /** The default, worked out at this launch from this machine's cores and memory. */
  readonly machine: AtOnceDefault
}

/**
 * Where work that waits for a place stands (ADR-037): what the person did,
 * which starts at once; the work of a task already under way; new work; and
 * last, an automation's run, every step of it (ADR-061).
 */
export type Order = 'person' | 'underway' | 'new' | 'automation'

/*
 * Work under way and new work stand in one band, Up next's (ADR-065): by default what is under way first (`tier`), then
 * new work, each by since when it waits; once the person puts the band in their order, by where they put each task.
 */
const RANK: Readonly<Record<Order, number>> = { person: 0, underway: 1, new: 1, automation: 3 }

/** How many automations' tasks may be at work at once, unless a test says: one, so nothing of the person's waits behind them. */
const AUTOMATIONS_AT_ONCE = 1

/** Where work stands, as its task makes it: an automation's run's waits last, unless the person did it. */
export const orderIn = (order: Order, taskId: string, automated: ReadonlySet<string>): Order =>
  order === 'person' ? 'person' : automated.has(taskId) ? 'automation' : order

/** Which of a task's agents: its lead, its reviewer, or one of its lead's helpers. */
export interface Agent {
  readonly taskId: string
  /** Its reviewer, not its lead. */
  readonly review?: boolean | undefined
  /** One of its lead's helpers, by its thread: a place of its own (ADR-087), never its lead's or its reviewer's. */
  readonly helper?: string | undefined
}

/** How a step after another on the same task enters: the agent it follows, whose place it takes, with what that agent left running. */
export interface Entering<A> {
  /** Its reviewer's place, not its lead's. */
  readonly review?: boolean | undefined
  /** It follows this agent of the same task, done with its step. */
  readonly after?: 'lead' | 'review' | undefined
  /** Where it stands among what waits: new work, unless said; a step after another, under way. */
  readonly order?: Order | undefined
  /** With a place, what starts it, run holding the place, so nothing takes it meanwhile. */
  readonly next?: ((done: A) => Effect.Effect<void, unknown>) | undefined
}

/** Who holds a place: a task's agent, and whether only what it left running does. */
export interface Holder extends Agent {
  /** The thread its agent is on, where what it left running is stopped. */
  readonly threadId: string | null
  /** Its step and turns are done: what it left running, which is at work, is what keeps its place. */
  readonly kept: boolean
  readonly reason: 'starting' | 'turn' | 'background'
  /** The workspace's worker it runs on, by id, which it holds rather than a place here; none on this computer. */
  readonly workerId?: string
}

/** How many of a task's helpers are at work at once (ADR-087); more wait for a place, up to ten (coordinator/helpers.ts). */
export const HELPERS_AT_ONCE = 4

/** How much of a core, of the time between two samples, what an agent left running must use to count as at work. */
const WORKING_SHARE = 0.05

/** Something waiting for a place: its task's agent, where it stands, since when, and what starts it once it has one. */
export interface Waiter extends Agent {
  /** Where it stands: what the person did first, then work under way, then new work. */
  readonly order: Order
  /** When it began waiting: within its order, what waited longest goes first. */
  readonly since: string
  /**
   * Starts it, outside the queue's lock, its place held for it until this
   * ends, or until it says it is `begun`: by then what it wrote, or its
   * agent's turn, counts toward the work at once, or it stopped waiting
   * another way (it needs the person, or nothing is left to start).
   */
  readonly start: Effect.Effect<void, unknown> | ((begun: Effect.Effect<void>) => Effect.Effect<void, unknown>)
}

/** A task's agent as it is counted: its lead by the task, its reviewer apart, and each of its helpers apart. */
const keyOf = (taskId: string, review?: boolean, helper?: string) =>
  helper !== undefined ? `${taskId} helper ${helper}` : review === true ? `${taskId} review` : taskId
const waiterKey = (waiter: Agent) => keyOf(waiter.taskId, waiter.review, waiter.helper)
/** A key's task, and which of its agents. */
const agentOf = (key: string): Agent => {
  const helper = / helper (\S+)$/.exec(key)
  if (helper !== null) return { taskId: key.slice(0, helper.index), helper: helper[1] }
  return key.endsWith(' review') ? { taskId: key.replace(/ review$/, ''), review: true } : { taskId: key }
}

/** Where something waiting stands: its rank, then within it work under way before new work (`tier`), then a time. */
interface Standing {
  readonly rank: number
  /** Within its rank: work under way before new work that waits as it came. */
  readonly tier: number
  readonly at: string
}

/**
 * Something waiting, where it stands: its rank, its tier, and the time it
 * stands at within them (since when it waits, or, where the person put its
 * project's work in an order of their own, that of the place it took there),
 * and whether it is in its project's line: nothing of its task has had an
 * agent yet.
 */
interface Ranked extends Standing {
  readonly waiter: Waiter
  /** Where it stands by its task: an automation's run's is an automation's, unless the person did it. */
  readonly order: Order
  readonly line: boolean
  /** The person put its task somewhere in Up next: it stands where its project's order puts it, whatever it waits for. */
  readonly placed: boolean
  /** Where it would stand had nobody moved anything. */
  readonly natural: Standing
  /** Its place in its project's order where the person put that in an order of their own: ties go by it. */
  readonly nth: number
}

/** What stands first: by rank, then tier, then the time it stands at. */
const ahead = (a: Standing, b: Standing) => a.rank - b.rank || a.tier - b.tier || a.at.localeCompare(b.at)

/**
 * A project's work that waits for a place, as its board's Up next shows it
 * (ADR-065): first its tasks already under way whose next work waits, none of
 * their agents at work, in the order they get one; then its line, the tasks
 * no agent has worked on yet, in the order they start, and whether that is
 * the person's order rather than the oldest first.
 */
export interface Line {
  readonly continuing: ReadonlyArray<string>
  readonly tasks: ReadonlyArray<string>
  /** Both, in the one order they get a place: what continues and the line, as the person put them. */
  readonly order: ReadonlyArray<string>
  readonly reordered: boolean
}

/** What a time a millisecond later is, as the store keeps times. */
const after = (at: string) => new Date(Date.parse(at) + 1).toISOString()

/**
 * What Busy reads: the store, and its readers for what a window waits on, the sessions, what happens and what follows from
 * it, its settings, and whether the computer is online.
 */
type Reads = SqlClient.SqlClient | Database.ReadLane | Sessions | Live | FollowUps | Ledger | RuntimeConfig | Connectivity

export class Busy extends Context.Service<
  Busy,
  {
    /** How many tasks may be at work at once here, and why. */
    readonly atOnce: Effect.Effect<AtOnce, SqlError.SqlError>
    /** Sets the person's own number, or, null, goes back to the default. It takes effect at once: what waits starts if there is room. */
    set(count: number | null): Effect.Effect<void, SqlError.SqlError>
    /**
     * How many agents are at work now on this computer, and how many may be. `holders` are every agent at work, those on
     * the workspace's workers too, each saying which (`workerId`); `busy` counts only this computer's.
     */
    readonly now: Effect.Effect<
      {
        readonly busy: number
        readonly atOnce: number
        readonly configured: number
        readonly offline: boolean
        readonly holders: ReadonlyArray<Holder>
      },
      SqlError.SqlError
    >
    /**
     * The agents this machine runs at once as they stand, for the window (`GetPlaces`): how many are at work, the
     * person's number, how many may work for now and why fewer, and how many tasks wait for a place.
     */
    readonly places: Effect.Effect<Places, SqlError.SqlError>
    /**
     * The tasks held back for now, each with why: with the person's number they would have a place, but this computer's
     * memory or CPU lets fewer agents work (`PressureAdmission`). As the queue was last looked at; none while all may work.
     */
    readonly held: Effect.Effect<ReadonlyMap<string, PlacesWhy>>
    /**
     * The tasks whose leads wait for the workspace's worker their plans placed them on, each with that worker's id: it runs
     * another task now. As the queue was last looked at.
     */
    readonly waitsForWorker: Effect.Effect<ReadonlyMap<string, string>>
    /**
     * How busy each of the workspace's workers is, by its id, against its own number: the tasks at work there, and how many it
     * takes. Read on the store's readers, from what was committed, as what a window lists them by (Settings › Computers, Runs
     * on, a card): never on the writer, which would hold the thread that answers the person and wait for every write.
     */
    readonly workers: Effect.Effect<ReadonlyMap<string, WorkerLoad>, SqlError.SqlError>
    /** Sets a worker's own number, or, null, goes back to its default. It takes effect at once: what waits for it starts if there is room. */
    setWorker(workerId: string, count: number | null): Effect.Effect<void, SqlError.SqlError>
    /**
     * Runs `effect` with the worker closed to new work, as removing it does: nothing is placed on it (its load says
     * `leaving`, which `withLoads` passes over), and no task's work starts there that isn't at work there already. Open
     * again once `effect` ends, however it ends, and what waits is looked at again.
     */
    whileLeaving<A, E, R>(workerId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R>
    /** Whether a worker is being removed now (`whileLeaving`): a move to it is refused. */
    isLeaving(workerId: string): boolean
    /**
     * Runs `effect`, which puts a task on a worker, through its write: on `workerId`, or, null, on whichever worker it
     * picks. Where that worker is being removed it runs `leavingNow` instead, judged in the same step as it is counted, so a
     * removal that closes the worker then waits for `arrivingAt` to fall to none finds every task put there.
     */
    arriving<A, E, R, A2, E2, R2>(
      workerId: string | null,
      effect: Effect.Effect<A, E, R>,
      leavingNow: Effect.Effect<A2, E2, R2>,
    ): Effect.Effect<A | A2, E | E2, R | R2>
    /** How many tasks are being put on a worker now (`arriving`): those on it, and those on whichever worker they pick. */
    arrivingAt(workerId: string): number
    /**
     * Starts a task's work that waits for a place now, as the person's own start, which never waits (ADR-037): their Start
     * anyway on a task held back. False, and nothing changes, where nothing of the task waits.
     */
    startNow(taskId: string): Effect.Effect<boolean>
    /**
     * Decides, under the queue's lock, whether a task may start work now: one
     * at work already may; another only where a place is free and nothing
     * waits before it. `then` writes what was decided, the work admitted or
     * waiting, still under the lock, so it counts before anything else is
     * decided.
     */
    enter<A, E, R>(taskId: string, then: (room: boolean) => Effect.Effect<A, E, R>, how?: Entering<A>): Effect.Effect<A, unknown, R>
    /**
     * A turn of a task's lead or reviewer: `work` delivers it, now where the
     * agent is at work already or a place is free, else once one frees, the
     * input waiting in its thread meanwhile. True where it ran now.
     */
    turn(
      agent: Agent & { readonly threadId: string; readonly sessionId: string; readonly byPerson?: boolean },
      work: (begun: Effect.Effect<void>) => Effect.Effect<void>,
    ): Effect.Effect<boolean>
    /** Who waits for a place, in the order they start, and whether each is in its project's line. */
    readonly order: Effect.Effect<ReadonlyArray<Agent & { readonly line: boolean }>>
    /**
     * A project's work that waits for a place, in the order it gets one: its tasks under way with none of their agents at
     * work, then its line, its tasks that wait before any agent has worked on them.
     */
    line(projectId: string): Effect.Effect<Line>
    /**
     * Puts a task in its project's Up next at a place, from 0, the rest keeping
     * their order, as the person moved it; a place past the end is its end.
     * What continues and the line are one order here: either goes anywhere in
     * it. False, and nothing moved, where it doesn't wait there; `joining`,
     * one about to wait (a plan the person starts by moving it) is put there
     * for when it does.
     */
    move(taskId: string, to: number, joining?: boolean): Effect.Effect<boolean, SqlError.SqlError>
    /**
     * Lets go of the turns a task's lead and reviewer wait for a place to
     * give: the threads they were for, none where nothing waited.
     */
    letGo(taskId: string): Effect.Effect<ReadonlyArray<string>, SqlError.SqlError>
    /** Puts a project's line back in the order its tasks began waiting. */
    oldestFirst(projectId: string): Effect.Effect<void, SqlError.SqlError>
    /** Adds where waiting work is read from: each time the queue is looked at, every source is read, and what waited longest starts first. */
    queue(waiting: Effect.Effect<ReadonlyArray<Waiter>, unknown>): Effect.Effect<void>
    /** Looks at the queue again: a place may have freed, or something waits. */
    readonly wake: Effect.Effect<void>
    /**
     * The launch is up: every source of waiting work is added (`queue`), and the steps a restart stopped wait for their
     * places again (workflow/runs/recovery.ts). The queue is looked at from now on, never before: a look that knew only some
     * of what waits would give a place out of turn, as to a turn that waited on its thread before the step a restart
     * stopped, which had its place first.
     */
    readonly launched: Effect.Effect<void>
  }
>()('@althar/runtime/Busy') {
  static readonly layer: Layer.Layer<Busy, never, Reads> = Layer.effect(
    Busy,
    Effect.gen(function* () {
      const context = yield* Effect.context<SqlClient.SqlClient | Ledger>()
      const provide = <A, E>(effect: Effect.Effect<A, E, SqlClient.SqlClient | Ledger>) => Effect.provideContext(effect, context)
      const sql = yield* SqlClient.SqlClient
      // What a window lists the workers by is read here, off the writer (`workers`); what the queue decides by, on it.
      const reads = (yield* Database.ReadLane).client
      const sessions = yield* Sessions
      const live = yield* Live
      const followUps = yield* FollowUps
      const connectivity = yield* Connectivity
      const config = yield* RuntimeConfig
      const options = config.busy ?? {}
      const pressure = new PressureAdmission()
      const every = options.every ?? Duration.seconds(5)
      const sampleEvery = options.sample ?? Duration.seconds(2)
      const quiet = Duration.toMillis(options.quiet ?? Duration.seconds(30))
      const automationsAtOnce = options.automations ?? AUTOMATIONS_AT_ONCE
      const quickLane = options.quick ?? QUICK_LANE
      /**
       * Which of these tasks are planned small, by the plan of their run under way (quickLane.ts): their leads have the
       * quick lane. None where it can't be read, so each waits as any task does.
       */
      const smallOf = (taskIds: ReadonlyArray<string>) =>
        quickLane === 0 || taskIds.length === 0
          ? Effect.succeed(new Set<string>() as ReadonlySet<string>)
          : sql<{ taskId: string; parameters: string }>`
              SELECT task_id, parameters FROM runs WHERE plan_id IS NOT NULL AND state IN ('admitted', 'running')
                AND task_id IN (SELECT value FROM json_each(${JSON.stringify([...new Set(taskIds)])}))`.pipe(
              Effect.map(
                (rows) => new Set(rows.flatMap((row) => (plannedSmall(row.parameters) ? [row.taskId] : []))) as ReadonlySet<string>,
              ),
              Effect.catchCause((cause) =>
                Effect.as(
                  Effect.logWarning('Could not read which tasks are planned small', cause),
                  new Set<string>() as ReadonlySet<string>,
                ),
              ),
            )
      /** The most at work that leaves room for an agent: the number, and for a small task's lead the quick lane beyond it. */
      const roomUpTo = (most: number, agent: Agent, small: ReadonlySet<string>) =>
        agent.review !== true && agent.helper === undefined && small.has(agent.taskId) ? most + quickLane : most
      /**
       * The workspace's worker each of these tasks' accepted plans placed it on, by task; a task on this computer isn't in it.
       * None where it can't be read, so each waits for a place here as it would.
       */
      const placedOn = (sql: SqlClient.SqlClient) => (taskIds: Iterable<string>) => {
        const ids = [...new Set(taskIds)]
        return ids.length === 0
          ? Effect.succeed(new Map<string, string>() as ReadonlyMap<string, string>)
          : sql<{ taskId: string; workerId: string | null }>`
              SELECT k.id AS task_id, (
                SELECT json_extract(tp.parameters, '$.workerId') FROM task_plans tp WHERE tp.task_id = k.id
                  AND tp.state = 'accepted' ORDER BY tp.decided_at DESC, tp.rowid DESC LIMIT 1
              ) AS worker_id
              FROM tasks k WHERE k.id IN (SELECT value FROM json_each(${JSON.stringify(ids)}))`.pipe(
              Effect.map(
                (rows) =>
                  new Map(rows.flatMap((row) => (row.workerId === null ? [] : [[row.taskId, row.workerId] as const]))) as ReadonlyMap<
                    string,
                    string
                  >,
              ),
              Effect.catchCause((cause) =>
                Effect.as(
                  Effect.logWarning('Could not read which tasks run on workers', cause),
                  new Map<string, string>() as ReadonlyMap<string, string>,
                ),
              ),
            )
      }
      const placedOf = placedOn(sql)
      /** The worker an agent runs on: a task's lead, and its lead's helpers, where its plan placed it; its reviewer, here. */
      const workerOf = (agent: Agent, placed: ReadonlyMap<string, string>) => (agent.review === true ? undefined : placed.get(agent.taskId))
      /** Where an agent takes its place: on the home's worker it runs on, by id, or here (''). A place passes only within one. */
      const poolOf = (agent: Agent, placed: ReadonlyMap<string, string>) => workerOf(agent, placed) ?? ''
      /** How many of the agents at work are on this computer: those on the home's workers take none of its places. */
      const here = (at: ReadonlySet<string>, placed: ReadonlyMap<string, string>) =>
        [...at].filter((key) => workerOf(agentOf(key), placed) === undefined).length
      /**
       * How many of this computer's places count as taken for what waits for one (DEV-323, DEV-326): each agent starting or
       * in a turn here, and each task kept only by what its agents left running (`left`), beside at least one agent at work.
       * None while no agent is at work here, so the first that waits has a place, whatever was left running and whatever
       * memory or the CPU says: what was left running never takes the last place, which is an agent's.
       */
      const takenHere = (at: ReadonlySet<string>, left: ReadonlySet<string>, placed: ReadonlyMap<string, string>) => {
        const ours = [...at].filter((key) => workerOf(agentOf(key), placed) === undefined)
        return ours.some((key) => !left.has(key)) ? ours.length : 0
      }
      /** The places held only by what a task's agents left running, by their keys (`Holder.kept`). */
      const leftOnly = (holders: ReadonlyArray<Holder>) =>
        new Set(holders.flatMap((holder) => (holder.kept ? [keyOf(holder.taskId, holder.review, holder.helper)] : [])))
      /**
       * Each of the workspace's workers as the queue reads it (`WorkerSeat`), by id: whether it runs tasks side by side, and of an
       * older release the task whose folder it holds, which it runs until that run ends, between turns too; and what its
       * number comes from. None where it can't be read.
       */
      /** The most memory each worker has said free since this workspace started, by id (`WorkerSeat.seenFreeMib`). */
      const seenFree = new Map<string, number>()
      const occupiedOn = (sql: SqlClient.SqlClient, candidates: ReadonlyArray<string> = []) =>
        Effect.gen(function* () {
          const enrolled = config.workers?.enrolled?.() ?? []
          if (enrolled.length === 0) return new Map<string, WorkerSeat>() as ReadonlyMap<string, WorkerSeat>
          // Only look up the folders of tasks asking for a place, and only while an update is pending.
          const folders =
            candidates.length === 0 || !enrolled.some((worker) => worker.sideBySide && updatePending(worker.update))
              ? []
              : yield* sql<{ id: string; taskId: string }>`
                  SELECT id, task_id FROM folders WHERE access = 'write' AND task_id IN (SELECT value FROM json_each(${JSON.stringify(candidates)}))`
          // An older worker holds a single task's folder.
          const held = enrolled.flatMap((worker) =>
            worker.sideBySide !== true && worker.busy && worker.folderId !== undefined ? [worker.folderId] : [],
          )
          const rows =
            held.length === 0
              ? []
              : yield* sql<{ id: string; taskId: string }>`
                SELECT id, task_id FROM folders WHERE id IN (SELECT value FROM json_each(${JSON.stringify(held)}))`
          const taskOf = new Map(rows.map((row) => [row.id, row.taskId]))
          const kept = yield* sql<{ key: string; value: string }>`SELECT key, value FROM settings WHERE key LIKE 'agents_at_once:%'`
          const own = new Map(kept.map((row) => [row.key, ownOf(row.value)]))
          // What each has said free at most, for a default that stays put as tasks start against one report.
          for (const worker of enrolled) {
            const free = worker.capacity?.freeMemoryMib
            if (free !== undefined && free > (seenFree.get(worker.workerId) ?? -1)) seenFree.set(worker.workerId, free)
          }
          return new Map(
            enrolled.map((worker) => {
              const sideBySide = worker.sideBySide === true
              const asked = worker.connected && updatePending(worker.update)
              const seat: WorkerSeat = {
                sideBySide,
                updating: worker.updating === true && !asked,
                updateAsked: asked,
                joining: new Set(
                  asked && sideBySide
                    ? folders.flatMap(({ id, taskId }) => (config.workers?.resumeOf?.(worker.workerId, id) === 'ready' ? [taskId] : []))
                    : [],
                ),
                holds:
                  sideBySide || !worker.busy ? undefined : worker.folderId === undefined ? null : (taskOf.get(worker.folderId) ?? null),
                capacity: worker.capacity,
                seenFreeMib: seenFree.get(worker.workerId) ?? 0,
                own: own.get(workerAtOnceKey(worker.workerId)) ?? null,
              }
              return [worker.workerId, seat] as const
            }),
          ) as ReadonlyMap<string, WorkerSeat>
        }).pipe(
          Effect.catchCause((cause) =>
            Effect.as(
              Effect.logWarning('Could not read what the workspace’s workers run', cause),
              new Map<string, WorkerSeat>() as ReadonlyMap<string, WorkerSeat>,
            ),
          ),
        )
      /** A worker's number: its own, else its default; one for an older release. */
      const seatAtOnce = (seat: WorkerSeat) =>
        workerAtOnceOf(
          seat.sideBySide ? seat.own : 1,
          seat.sideBySide ? workerDefault(seat.capacity, seat.seenFreeMib) : workerDefault(undefined),
        )
      /**
       * The tasks whose leads' sessions are starting on each of the workspace's workers, from the moment each was let start there
       * (`gateStarts`) until its start ends: a worker says it runs a task only once it is asked to ready it, so leads let
       * start at once must not all find room there.
       */
      const claims = new Map<string, Set<string>>()
      /** The workers being removed, each as many times as a removal holds it closed (`whileLeaving`). */
      const leaving = new Map<string, number>()
      /** The tasks being put on each worker now, by its id, or on whichever worker they pick (`ANY`), until each is written. */
      const inbound = new Map<string, number>()
      const ANY = '*'
      const claimsOn = (workerId: string): ReadonlySet<string> => claims.get(workerId) ?? new Set()
      /** The tasks with an agent at work on a worker, or a lead starting there. */
      const tasksOn = (workerId: string, at: ReadonlySet<string>, placed: ReadonlyMap<string, string>) =>
        new Set([
          ...[...at].flatMap((key) => {
            const one = agentOf(key)
            return workerOf(one, placed) === workerId ? [one.taskId] : []
          }),
          ...claimsOn(workerId),
        ])
      const waitsForUpdate = (seat: WorkerSeat, taskId: string, live = false) =>
        seat.updating || (seat.updateAsked && !live && !seat.joining.has(taskId))
      /**
       * Whether a worker has no room for this task now. One that runs tasks side by side: it updates, or as many other tasks
       * are at work or starting there as its number, while nothing of this task is. An older release: another task's agent is
       * at work there, another's lead is starting there, or it holds another's folder, or says it is busy with none, while
       * nothing of this task is at work or starting there.
       */
      const workerTaken = (
        workerId: string,
        taskId: string,
        at: ReadonlySet<string>,
        placed: ReadonlyMap<string, string>,
        held: ReadonlyMap<string, WorkerSeat>,
        /** A turn of an agent whose session there is still open, its task's folder with it: no new task of the worker's. */
        live = false,
      ) => {
        const seat = held.get(workerId)
        const there = tasksOn(workerId, at, placed)
        // Being removed: what is at work there goes on until it is stopped or moved; nothing more starts.
        if (leaving.has(workerId)) return !there.has(taskId)
        if (seat?.sideBySide === true) {
          if (there.has(taskId)) return seat.updating
          return waitsForUpdate(seat, taskId, live) || there.size >= seatAtOnce(seat).count
        }
        if ([...there].some((one) => one !== taskId)) return true
        if (seat === undefined || seat.holds === undefined) return false
        return seat.holds === null ? !there.has(taskId) : seat.holds !== taskId
      }
      /** Another task a worker taken from this one runs (`workerTaken`), as far as it is known: null where it says none. */
      const takenBy = (
        workerId: string,
        taskId: string,
        at: ReadonlySet<string>,
        placed: ReadonlyMap<string, string>,
        held: ReadonlyMap<string, WorkerSeat>,
      ) => {
        const other = [...tasksOn(workerId, at, placed)].find((one) => one !== taskId)
        if (other !== undefined) return other
        const holds = held.get(workerId)?.holds
        return holds === undefined || holds === taskId ? null : holds
      }
      /** The tasks automations' runs started that are under way; none where they can't be read, so nothing waits for that. */
      const automated = provide(automatedTasks).pipe(
        Effect.catchCause((cause) =>
          Effect.as(Effect.logWarning('Could not read which tasks are automations’ runs', cause), new Set<string>() as ReadonlySet<string>),
        ),
      )
      /** How many automations' tasks are at work, of those at work. */
      const automationsAt = (at: ReadonlySet<string>, tasks: ReadonlySet<string>) =>
        new Set([...at].map((key) => agentOf(key).taskId).filter((taskId) => tasks.has(taskId))).size
      /** Whether a task's helpers take as many places as they may (ADR-087): another waits its turn, however many are free. */
      const helpersFull = (agent: Agent, at: ReadonlySet<string>) =>
        agent.helper !== undefined &&
        [...at].filter((key) => {
          const one = agentOf(key)
          return one.taskId === agent.taskId && one.helper !== undefined
        }).length >= HELPERS_AT_ONCE
      /** Whether as many automations' runs are at work as may be (ADR-061): another takes no new place. */
      const automationsFull = (order: Order, at: ReadonlySet<string>, tasks: ReadonlySet<string>) =>
        order === 'automation' && automationsAt(at, tasks) >= automationsAtOnce
      const cpuOf =
        options.cpuOf ??
        ((agents: ReadonlyArray<{ readonly threadId: string; readonly pid: number | null }>) =>
          Effect.map(
            treeMembers(agents.flatMap((agent) => (agent.pid === null ? [] : [agent.pid]))),
            (used) => new Map(agents.map((agent) => [agent.threadId, agent.pid === null ? null : (used.get(agent.pid) ?? null)])),
          ))
      // Worked out once a launch: the machine doesn't change while Althar runs.
      const machine = atOnceFor(options.machine ?? { cores: cpus().length, memory: totalmem() })
      const scope = yield* Effect.scope
      const lock = Semaphore.makeUnsafe(1)
      const wakes = yield* Queue.sliding<void>(1)
      const pressureWakes = yield* Queue.sliding<void>(1)
      /* Offered once the launch is up (`launched`): the queue is looked at only from then. */
      const up = yield* Queue.sliding<void>(1)
      const sources: Array<Effect.Effect<ReadonlyArray<Waiter>, unknown>> = []
      /* The agents whose waiting work has been started and is on its way, each held until its start ends, by how many hold it. */
      const starting = new Map<string, number>()
      /* The finished tasks whose idle lead sessions are being let go, so the workers they held take what waits for them. */
      const releasing = new Set<string>()
      const hold = (key: string) => starting.set(key, (starting.get(key) ?? 0) + 1)
      const release = (key: string) =>
        Effect.suspend(() => {
          const left = (starting.get(key) ?? 1) - 1
          if (left > 0) starting.set(key, left)
          else starting.delete(key)
          return wake
        })
      /** Lets a hold on `key` go, once however often it is told. */
      const releaseOnce = (key: string) => {
        let gone = false
        return Effect.suspend(() => {
          if (gone) return Effect.void
          gone = true
          return release(key)
        })
      }
      /*
       * Turns waiting for a place, by their thread, with the session they are for. Each is kept on its thread too
       * (`waits_for_place`), what it delivers in the thread's queue, so a restart starts its agent again once there is one.
       */
      const turns = new Map<string, Waiter & { readonly sessionId: string }>()
      /*
       * Tasks with work waiting while another of their agents held a place: once it frees, that work has it before
       * anything else that waits, as the task's own (ADR-037), over the number too, as it was the task's.
       */
      const owed = new Map<string, ReadonlySet<string>>()
      /*
       * Tasks whose place here, kept only by what their agents left running, went to work let in while no agent was at work
       * (DEV-323): it is theirs no more to go on in at once, else each such moment would let one more agent work than the
       * number. Their next work waits as work under way, ahead of new work, for the next place to free. Theirs again once
       * their work has a place by its turn, or what they left running keeps none.
       */
      const lent = new Set<string>()
      /* What the cards of waiting tasks last said, so they are read again when it changes. */
      let said = ''
      /* The tasks the person started anyway: what of theirs waits stands as what the person did, until it has a place. */
      const anyway = new Set<string>()
      /* The tasks held back as the queue was last looked at, each with why (`held`). */
      let heldBack: ReadonlyMap<string, PlacesWhy> = new Map()
      /* The tasks whose leads waited for their worker as the queue was last looked at, each with that worker (`waitsForWorker`). */
      let forWorker: ReadonlyMap<string, string> = new Map()
      /*
       * What each thread's left running used of the CPU when last read, by thread: the agent's process (what it
       * started is part of its tree), each process in the tree with its CPU time then, when, when it last showed real
       * use, and whether it counts as at work. Read now and then while any session has something running (`sample`).
       */
      const sampled = new Map<
        string,
        { pid: number | null; at: number; tree: ReadonlyMap<number, number> | null; busyAt: number; working: boolean }
      >()

      const wake = Effect.andThen(Queue.offer(wakes, undefined), Queue.offer(pressureWakes, undefined)).pipe(Effect.asVoid)

      const atOnce = Effect.gen(function* () {
        const [kept] = yield* sql<{ value: string }>`SELECT value FROM settings WHERE key = ${KEY}`
        const own = kept === undefined || !/^\d+$/.test(kept.value) ? null : clamp(Number(kept.value))
        return { count: own ?? machine.count, own, machine } satisfies AtOnce
      })

      const capacity = ({ count }: AtOnce) => pressure.capacity(count)
      /**
       * Reads the CPU of what sessions left running, and keeps whether each is at work. A server that sits idle isn't:
       * it takes no place however long it runs (ADR-032). One just started, or whose CPU can't be read, counts, until
       * it has been quiet for `quiet`; one quiet that uses CPU again counts at once. A flip looks at the queue again.
       */
      const sample = Effect.gen(function* () {
        const left = (yield* sessions.onTasks).flatMap((session) =>
          session.background ? [{ threadId: session.threadId, pid: session.pid }] : [],
        )
        const threads = new Set(left.map((session) => session.threadId))
        for (const threadId of sampled.keys()) if (!threads.has(threadId)) sampled.delete(threadId)
        if (left.length === 0) return
        const read = yield* cpuOf(left)
        const now = yield* Clock.currentTimeMillis
        let flipped = false
        for (const { threadId, pid } of left) {
          const tree = read.get(threadId) ?? null
          const before = sampled.get(threadId)
          // A first reading, or one that can't be compared, says nothing: it counts.
          const busy =
            before === undefined ||
            before.pid !== pid ||
            before.tree === null ||
            tree === null ||
            workedBetween(before.tree, tree, now - before.at, WORKING_SHARE)
          const busyAt = busy || before === undefined ? now : before.busyAt
          const working = busy || now - busyAt < quiet
          if (before !== undefined && before.working !== working) flipped = true
          sampled.set(threadId, { pid, at: now, tree, busyAt, working })
        }
        if (flipped) yield* wake
      })

      const asidesOn = (sql: SqlClient.SqlClient) =>
        Effect.map(sql<{ id: string }>`SELECT id FROM tasks WHERE shelf = 'scratch'`, (rows) => new Set(rows.map((row) => row.id))).pipe(
          Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not read which tasks are asides', cause), new Set<string>())),
        )
      const asides = asidesOn(sql)
      const chatting = (agent: Agent, scratch: ReadonlySet<string>) =>
        agent.review !== true && agent.helper === undefined && scratch.has(agent.taskId)

      /** The agents at work now, each once (`at`), and who holds each place (`holders`): a task kept only by what its agents left running holds one. */
      const atWorkOn = (sql: SqlClient.SqlClient) =>
        Effect.gen(function* () {
          // What is on its way, read before anything else. A hold is let go only once what holds the place next is so: a turn
          // let go of its hold as it begins is running already, a step's start has been admitted in the store. Read first, a
          // hold let go meanwhile is found again in what is read after it. Read after the sessions, a turn that began between
          // the two was in neither, and the next in line started beside it in a place that wasn't free (#1112).
          const onItsWay = [...starting.keys()]
          const scratch = yield* asidesOn(sql)
          // What the store says is under way, on the thread it is on: a step of a running run on an agent, a round its lead was
          // asked about, an agent starting.
          const under = yield* sql<{ taskId: string; threadId: string | null; review: number; helper: string | null }>`
          SELECT r.task_id, CASE WHEN n.node_key = 'review' THEN s.id ELSE t.id END AS thread_id, n.node_key = 'review' AS review,
            NULL AS helper
          FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
          JOIN node_attempts a ON a.node_id = n.id
          JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task'
          LEFT JOIN threads s ON s.task_id = r.task_id AND s.kind = 'step' AND s.node_key = 'review'
          WHERE r.state = 'running' AND a.state IN ('admitted', 'running') AND n.node_key IN ('implement', 'settle', 'review')
            -- Reserve startup until a turn takes over this admission. Resuming can reuse the attempt and the session.
            AND (a.state = 'admitted' OR (EXISTS (
              SELECT 1 FROM provider_sessions p WHERE p.id = a.provider_session_id AND p.state = 'active'
            ) AND NOT EXISTS (
              SELECT 1 FROM record_events requested
              WHERE requested.aggregate_type = 'turn_delivery' AND requested.type = 'turn_delivery.requested'
                AND requested.aggregate_id = (
                  SELECT d.id FROM turn_deliveries d WHERE d.provider_session_id = a.provider_session_id
                    AND d.requested_at >= a.admitted_at ORDER BY d.rowid DESC LIMIT 1
                )
                AND requested.sequence > coalesce((
                  SELECT admitted.sequence FROM record_events admitted
                  WHERE admitted.aggregate_type = 'node_attempt' AND admitted.aggregate_id = a.id
                    AND admitted.type IN ('node_attempt.admitted', 'node_attempt.resumed', 'node_attempt.external_ready')
                  ORDER BY admitted.sequence DESC LIMIT 1
                ), 0)
            )))
          UNION ALL
          SELECT c.task_id, t.id, 0, NULL FROM conflict_resolutions c JOIN threads t ON t.task_id = c.task_id AND t.kind = 'task'
          WHERE c.state = 'resolving' AND c.waiting IS NULL
            -- A round reserves its place until the turn carrying its ask takes over.
            AND NOT EXISTS (SELECT 1 FROM user_inputs i JOIN turn_delivery_inputs di ON di.user_input_id = i.id
              WHERE i.thread_id = t.id AND i.sequence = c.asked_sequence)
          UNION ALL
          -- A helper starting takes a place of its own, by its thread (ADR-087).
          SELECT h.task_id, h.id, h.kind = 'step' AND coalesce(h.node_key, '') NOT LIKE 'helper:%',
            CASE WHEN h.node_key LIKE 'helper:%' THEN h.id END
          FROM provider_sessions p JOIN threads h ON h.id = p.thread_id
          WHERE p.state = 'starting' AND h.kind IN ('task', 'step') AND h.task_id IS NOT NULL`
          // Ended tasks cannot retain places through stale step records or background commands.
          // Their live turns still count, including a helper working after its lead finishes.
          const taskSessions = yield* sessions.onTasks
          const candidateIds = onItsWay
            .map((key) => agentOf(key).taskId)
            .concat(
              under.map((row) => row.taskId),
              taskSessions.map((session) => session.taskId),
            )
          const ended = yield* sql<{ id: string; state: string; runState: string | null; publishing: number }>`
          SELECT k.id, k.state, r.state AS run_state,
            EXISTS (SELECT 1 FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id
              JOIN node_attempts a ON a.node_id = n.id WHERE e.run_id = r.id
                AND n.node_key = 'publish' AND a.state IN ('admitted', 'running', 'held')) AS publishing
          FROM tasks k LEFT JOIN runs r ON r.id = (
            SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1
          ) WHERE k.id IN (SELECT value FROM json_each(${JSON.stringify([...new Set(candidateIds)])}))`
          const stale = new Set(
            ended
              .filter((task) => task.state === 'done' || task.state === 'abandoned' || task.runState === 'suspended')
              .map((task) => task.id),
          )
          const finished = new Set(
            ended
              .filter(
                (task) =>
                  stale.has(task.id) ||
                  task.publishing === 1 ||
                  (task.runState !== null && task.runState !== 'running' && task.runState !== 'admitted'),
              )
              .map((task) => task.id),
          )
          // A turn waiting on the person releases its place. An open call can outlive the session or be set aside.
          const asking = new Set(
            (yield* sql<{ sessionId: string | null }>`
            SELECT provider_session_id AS session_id FROM attention_requests WHERE kind = 'question'
              AND (state = 'open'
                OR (state = 'answered' AND json_extract(payload, '$.waitsForPlace') IS NOT NULL))
            UNION ALL
            SELECT r.provider_session_id FROM attention_requests q JOIN permission_requests r ON r.id = q.permission_request_id
            WHERE q.kind = 'permission' AND q.state = 'open' AND coalesce(json_extract(q.payload, '$.setAside'), 0) != 1`).map(
              (row) => row.sessionId,
            ),
          )
          const holders = new Map<string, Holder>()
          const take = (taskId: string, review: boolean, threadId: string | null, reason: Holder['reason'], helper?: string) => {
            if (chatting({ taskId, review, helper }, scratch)) return
            const key = keyOf(taskId, review, helper)
            const held = holders.get(key)
            if (held === undefined || reason === 'turn' || (held.threadId === null && reason === 'starting'))
              holders.set(key, {
                taskId,
                review,
                threadId,
                kept: reason === 'background',
                reason,
                ...(helper === undefined ? {} : { helper }),
              })
          }
          const liveThreads = new Map(
            taskSessions.map((session) => [
              waiterKey({
                taskId: session.taskId,
                review: session.reviewer,
                ...(session.helper ? { helper: session.threadId } : {}),
              }),
              session.threadId,
            ]),
          )
          for (const key of onItsWay) {
            const agent = agentOf(key)
            take(agent.taskId, agent.review === true, liveThreads.get(key) ?? null, 'starting', agent.helper)
          }
          for (const row of under)
            if (!stale.has(row.taskId)) take(row.taskId, row.review === 1, row.threadId, 'starting', row.helper ?? undefined)
          // What the person said to an agent, still to be delivered, is its next turn on its way.
          const told = new Set(
            (yield* sql<{ threadId: string }>`
            SELECT DISTINCT i.thread_id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
            WHERE i.state = 'queued' AND a.kind = 'person'`).map((row) => row.threadId),
          )
          // Held only by what the person said, not yet let in: on a worker, that is no place there until it is let in (`toldOnly`).
          const toldOnly = new Set<string>()
          for (const session of taskSessions) {
            const helper = session.helper ? session.threadId : undefined
            if (session.turnRunning && !asking.has(session.sessionId))
              take(session.taskId, session.reviewer, session.threadId, 'turn', helper)
            else if (!session.turnRunning && session.acceptingTurns !== false && told.has(session.threadId)) {
              const key = keyOf(session.taskId, session.reviewer, helper)
              if (!holders.has(key)) toldOnly.add(key)
              take(session.taskId, session.reviewer, session.threadId, 'starting', helper)
            } else if (!finished.has(session.taskId) && session.background && (sampled.get(session.threadId)?.working ?? true))
              take(session.taskId, session.reviewer, session.threadId, 'background', helper)
          }
          // One task, one place: what its agents left running counts once, and not at all beside an agent of its at work.
          const placed = new Set([...holders.values()].flatMap((holder) => (holder.kept ? [] : [holder.taskId])))
          const held = [...holders.values()].filter((holder) => {
            if (!holder.kept) return true
            if (placed.has(holder.taskId)) return false
            placed.add(holder.taskId)
            return true
          })
          // Where each runs: on the home's worker its task's plan placed it on, or here.
          const on = yield* placedOn(sql)(held.map((holder) => holder.taskId))
          // What the person said to a lead at rest on a worker waits to be let in there, as its fresh start would: it takes
          // the worker's room only once let in (`turn`), so a follow-up never runs past a full worker. Here it keeps its place.
          const counted = held.filter((holder) => {
            const key = keyOf(holder.taskId, holder.review, holder.helper)
            return !toldOnly.has(key) || starting.has(key) || workerOf(holder, on) === undefined
          })
          return {
            at: new Set(counted.map((holder) => keyOf(holder.taskId, holder.review, holder.helper))),
            holders: counted.map((holder): Holder => {
              const workerId = workerOf(holder, on)
              return workerId === undefined ? holder : { ...holder, workerId }
            }),
            placed: on,
          }
        })
      const atWork = atWorkOn(sql)

      /** Where the agents at work and those that wait run: the workspace's worker each task's plan placed it on, or here. */
      const placedWith = (work: { readonly placed: ReadonlyMap<string, string> }, waiters: ReadonlyArray<Agent>) =>
        Effect.map(
          placedOf(waiters.map((waiter) => waiter.taskId).filter((taskId) => !work.placed.has(taskId))),
          (more) => new Map([...work.placed, ...more]) as ReadonlyMap<string, string>,
        )

      /**
       * The place a task holds only by what its agents left running, which its next work in the same pool takes (this
       * computer, or the worker it held); undefined where it holds none so there.
       */
      const keptPlace = (taskId: string, holders: ReadonlyArray<Holder>, pool: string) => {
        const its = holders.filter((holder) => holder.taskId === taskId)
        const [one] = its
        return its.length === 1 && one?.kept === true && (one.workerId ?? '') === pool ? keyOf(taskId, one.review, one.helper) : undefined
      }
      /** Whether a task's place kept by what it left running is lent (`lent`), no longer its own: let go once it holds none here. */
      const lentOut = (taskId: string, holders: ReadonlyArray<Holder>) => {
        if (lent.has(taskId) && !holders.some((holder) => holder.taskId === taskId && holder.workerId === undefined)) lent.delete(taskId)
        return lent.has(taskId)
      }
      /** Whether an agent has its place already: at work, or in a place its task keeps by what it left running and hasn't lent. */
      const hasPlace = (agent: Agent, at: ReadonlySet<string>, left: ReadonlySet<string>) => {
        const key = keyOf(agent.taskId, agent.review, agent.helper)
        return at.has(key) && !(left.has(key) && lent.has(agent.taskId))
      }
      /**
       * Work let in here with no agent at work, where what was left running would have filled every place it may have: the
       * places kept so, but its own task's, are lent to it (`lent`). Its own task's are its own again.
       */
      const lend = (taskId: string, holders: ReadonlyArray<Holder>, left: ReadonlySet<string>, filled: boolean) => {
        lent.delete(taskId)
        if (filled)
          for (const holder of holders)
            if (holder.taskId !== taskId && holder.workerId === undefined && left.has(keyOf(holder.taskId, holder.review, holder.helper)))
              lent.add(holder.taskId)
      }

      /** Whether nothing of a task has had an agent yet: no turn of any of its agents reached one. */
      const untouched = (taskId: string) =>
        Effect.map(
          sql<{ one: number }>`
            SELECT 1 AS one FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id
            WHERE h.task_id = ${taskId} AND d.delivered_at IS NOT NULL LIMIT 1`,
          (rows) => rows.length === 0,
        )

      /**
       * Lets go of the older release's worker a finished task's lead still holds, for what waits for that worker: it runs one task at a
       * time, and keeps its task's session between turns, after its run too. Only where its run is no longer under way, its
       * lead is idle with nothing left running, and nothing of it asks the person; the next thing said to its lead starts it
       * again (`Sessions.startLast`), on its worker, waiting for it as any.
       */
      const letWorkerGo = (taskId: string) =>
        Effect.gen(function* () {
          const [task] = yield* sql<{ threadId: string; runState: string | null; asking: number }>`
            SELECT t.id AS thread_id, (SELECT state FROM runs WHERE task_id = ${taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run_state,
              EXISTS (SELECT 1 FROM attention_requests q WHERE q.task_id = ${taskId} AND q.state = 'open') AS asking
            FROM threads t WHERE t.task_id = ${taskId} AND t.kind = 'task' LIMIT 1`
          if (task === undefined || task.asking === 1 || task.runState === 'running' || task.runState === 'admitted') return
          const lead = yield* sessions.running(task.threadId)
          if (Option.isNone(lead) || lead.value.turnRunning || (yield* sessions.busy(task.threadId))) return
          // Looked at again under its thread's lock: said to meanwhile, or another session by then, it stays.
          if (yield* sessions.retireIdle(task.threadId, lead.value.sessionId))
            yield* Effect.logInfo('Let a finished task’s worker go for the work that waits for it')
        })

      /** Everything waiting, from every source, and the turns that wait. */
      const readEverything = Effect.map(
        Effect.forEach(sources, (source) =>
          source.pipe(
            Effect.map((waiters) => ({ waiters, failed: false })),
            Effect.catchCause((cause) =>
              Effect.as(Effect.logWarning('Could not read what waits for a place', cause), {
                waiters: [] as ReadonlyArray<Waiter>,
                failed: true,
              }),
            ),
          ),
        ),
        (read) => ({ waiters: [...read.flatMap((one) => one.waiters), ...turns.values()], failed: read.some((one) => one.failed) }),
      )
      const everything = Effect.map(readEverything, (read) => read.waiters)

      /**
       * What waits, in the order it starts: what the person did, then work
       * under way, then the line, each what waited longest first. A project
       * the person put in an order of their own stands in that order, in the
       * places its work stands at by default, so other projects' work keeps
       * where it stood (ADR-065).
       */
      const rank = (all: ReadonlyArray<Waiter>) =>
        Effect.gen(function* () {
          const scratch = yield* asides
          // A task's lead or reviewer waiting stands where the person put its task in Up next; its lead waiting before anything of
          // its task has had an agent is in the line.
          const asked = [
            ...new Set(all.flatMap((waiter) => (waiter.order === 'person' || waiter.helper !== undefined ? [] : [waiter.taskId]))),
          ]
          const read =
            asked.length === 0
              ? []
              : yield* sql<{ id: string; projectId: string; lineAt: string | null; untouched: number }>`
                  SELECT k.id, k.project_id, k.line_at, NOT EXISTS (SELECT 1 FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id
                      WHERE h.task_id = k.id AND d.delivered_at IS NOT NULL) AS untouched
                  FROM tasks k WHERE k.id IN (SELECT value FROM json_each(${JSON.stringify(asked)}))`.pipe(
                  Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not read the line of what waits', cause), [])),
                )
          const line = new Set(read.flatMap((row) => (row.untouched === 1 ? [row.id] : [])))
          const put = new Map(read.flatMap((row) => (row.lineAt === null ? [] : [[row.id, row.lineAt] as const])))
          const projectOf = new Map(read.map((row) => [row.id, row.projectId] as const))
          const tasks = yield* automated
          // Where what waits runs, read only where a task is owed a place: it is owed it only in the pool its agent held it in.
          const pools = owed.size === 0 ? new Map<string, string>() : yield* placedOf(all.map((waiter) => waiter.taskId))
          const each = all.map((waiter) => {
            // A saved aside waiting from an older build starts at once too, outside the task line, as does what of a task the
            // person started anyway.
            const asked = chatting(waiter, scratch) || anyway.has(waiter.taskId) ? 'person' : waiter.order
            const theirs = asked !== 'person' && waiter.helper === undefined
            const inLine = theirs && waiter.review !== true && line.has(waiter.taskId)
            const owes = asked !== 'person' && (owed.get(waiter.taskId)?.has(poolOf(waiter, pools)) ?? false)
            // An automation's run waits after everything else, in the line or not (ADR-061).
            const order = orderIn(asked, waiter.taskId, tasks)
            const natural: Standing = {
              // Owed its task's place, it stands before all but what the person did; an automation's run, else, after all.
              rank: owes ? RANK.person + 0.5 : RANK[order],
              tier: !inLine && asked !== 'new' ? 0 : 1,
              at: waiter.since,
            }
            const lineAt = theirs ? put.get(waiter.taskId) : undefined
            return { waiter, order, line: inLine, natural, lineAt, project: theirs && !owes ? projectOf.get(waiter.taskId) : undefined }
          })
          const projects = new Map<string, Array<(typeof each)[number]>>()
          for (const one of each) if (one.project !== undefined) projects.set(one.project, [...(projects.get(one.project) ?? []), one])
          const slotted = new Map<(typeof each)[number], { readonly standing: Standing; readonly nth: number }>()
          for (const ours of projects.values()) {
            if (ours.every((one) => one.lineAt === undefined)) continue
            const places = ours.map((one) => one.natural).toSorted(ahead)
            // Within the project, what the person put somewhere stands at its time as work under way does, and what they didn't
            // where it would.
            const within = (one: (typeof each)[number]): Standing =>
              one.lineAt === undefined ? one.natural : { rank: RANK.underway, tier: 0, at: one.lineAt }
            ours
              .toSorted((a, b) => ahead(within(a), within(b)) || ahead(a.natural, b.natural))
              .forEach((one, nth) => slotted.set(one, { standing: places[nth] ?? one.natural, nth }))
          }
          return each
            .map((one): Ranked => {
              const slot = slotted.get(one)
              return {
                waiter: one.waiter,
                order: one.order,
                line: one.line,
                placed: one.lineAt !== undefined,
                natural: one.natural,
                ...(slot?.standing ?? one.natural),
                nth: slot?.nth ?? 0,
              }
            })
            .toSorted((a, b) => ahead(a, b) || a.nth - b.nth)
        })

      /** Everything waiting, in the order it starts. */
      const waiting = Effect.flatMap(everything, rank)

      if (options.pressure !== false) {
        const observe = options.pressure?.read ?? readPressure()
        let warned = false
        yield* Effect.forkScoped(
          Effect.forever(
            Effect.gen(function* () {
              const active = (yield* sessions.onTasks).filter((one) => one.turnRunning || one.background)
              if (active.length === 0 && (yield* waiting).length === 0) {
                if (pressure.reset()) yield* wake
                yield* Queue.take(pressureWakes)
                return
              }
              const configured = (yield* atOnce).count
              const reading = yield* observe
              warned = false
              if (pressure.observe(reading, configured, active.length)) yield* wake
            }).pipe(
              Effect.catchCause((cause) =>
                Cause.hasInterruptsOnly(cause)
                  ? Effect.interrupt
                  : Effect.gen(function* () {
                      if (pressure.reset()) yield* wake
                      if (!warned) yield* Effect.logDebug('Host pressure unavailable; keeping normal background scheduling', cause)
                      warned = true
                    }),
              ),
              Effect.andThen(Effect.sleep(options.pressure?.every ?? Duration.seconds(5))),
            ),
          ),
        )
      }

      /** A task at work, or gone from Up next: where the person put it there no longer stands. */
      const unplace = (taskId: string) => sql`UPDATE tasks SET line_at = NULL WHERE id = ${taskId} AND line_at IS NOT NULL`

      /**
       * Whether a task's agent has a place now: what the person did always has; its agent at work already has; so has
       * its task's place kept only by what its agents left running; otherwise one free, with nothing waiting that stands
       * before it.
       */
      const roomFor = (
        agent: Agent,
        work: {
          readonly at: ReadonlySet<string>
          readonly holders: ReadonlyArray<Holder>
          readonly placed: ReadonlyMap<string, string>
        },
        asked: Order,
        /** A turn of an agent whose session is still open (`workerTaken`). */
        live = false,
      ) =>
        Effect.gen(function* () {
          const { at, holders } = work
          if (chatting(agent, yield* asides)) return true
          const key = keyOf(agent.taskId, agent.review, agent.helper)
          const tasks = yield* automated
          const order = orderIn(asked, agent.taskId, tasks)
          const left = leftOnly(holders)
          const lends = lentOut(agent.taskId, holders)
          if (hasPlace(agent, at, left)) return true
          // What the person did never waits for a place here; on a worker it waits as anything placed there does, for the
          // worker to have room: a lead whose session is still open takes a place there as one started afresh would.
          if (order === 'person') {
            const placed = yield* placedWith(work, [agent])
            const worker = workerOf(agent, placed)
            return worker === undefined || !workerTaken(worker, agent.taskId, at, placed, yield* occupiedOn(sql, [agent.taskId]), live)
          }
          // Offline, it waits for the computer to be back rather than start into a dead connection.
          if (!(yield* connectivity.online)) return false
          // A task's helpers, or automations' runs, as many at work as may be: it waits its turn, whatever is free.
          if (helpersFull(agent, at)) return false
          const others = (yield* everything).filter((one) => waiterKey(one) !== key)
          const placed = yield* placedWith(work, [agent, ...others])
          if (agent.helper === undefined && !lends && keptPlace(agent.taskId, holders, poolOf(agent, placed)) !== undefined) return true
          if (automationsFull(order, at, tasks)) return false
          // This stands after all else of its rank, unless the person put it somewhere in Up next: then it stands there.
          const asking: Waiter = { ...agent, order: asked, since: '\uffff', start: Effect.void }
          const standing = (queue: ReadonlyArray<Ranked>) => queue.find((one) => one.waiter === asking)!
          // Waiting for nothing of this computer's, what may stand before it is what waits for its worker.
          const before = (one: Ranked, mine: Ranked) =>
            waiterKey(one.waiter) !== key &&
            !hasPlace(one.waiter, at, left) &&
            ahead(one, mine) <= 0 &&
            !helpersFull(one.waiter, at) &&
            !automationsFull(one.order, at, tasks)
          const worker = workerOf(agent, placed)
          if (worker !== undefined) {
            // On the home's worker its plan placed it on: none of this computer's places, nor its memory or CPU, holds it, only
            // its worker having no room for it, and the work that waits for that worker before it.
            if (workerTaken(worker, agent.taskId, at, placed, yield* occupiedOn(sql, [agent.taskId]), live)) return false
            const queue = yield* rank([...others, asking])
            const mine = standing(queue)
            return !queue.some((one) => one.waiter.taskId !== agent.taskId && workerOf(one.waiter, placed) === worker && before(one, mine))
          }
          const most = capacity(yield* atOnce)
          const busy = takenHere(at, left, placed)
          // Every place of the number taken, only a small task's lead has room, in the quick lane beyond it.
          const beyond = busy >= most
          if (beyond && busy >= roomUpTo(most, agent, yield* smallOf([agent.taskId]))) return false
          // No agent at work, it has a place, though what was left running fills every one it may have: those are lent to it.
          const filled = busy === 0 && here(at, placed) >= most && here(at, placed) >= roomUpTo(most, agent, yield* smallOf([agent.taskId]))
          // Work waiting for a place of its own here, standing where this does or before it, goes first; what waits on an
          // agent at work, or is on its way, takes none, nor what its kind's limit holds back, nor what runs on a worker. In the
          // quick lane, only what could take its place stands before it.
          const queue = yield* rank([...others, asking])
          const small = beyond ? yield* smallOf(queue.map(({ waiter }) => waiter.taskId)) : new Set<string>()
          // Ranked with the rest, it is among them.
          const mine = standing(queue)
          const room = !queue.some(
            (one) =>
              workerOf(one.waiter, placed) === undefined && before(one, mine) && (!beyond || roomUpTo(most, one.waiter, small) > most),
          )
          if (room) lend(agent.taskId, holders, left, filled)
          return room
        })

      /** Whether the person's own words wait in the thread to be delivered: then a turn there is theirs. What Althar writes quietly is its own. */
      const personSaid = (threadId: string) =>
        Effect.map(
          sql<{ one: number }>`
            SELECT 1 AS one FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
            WHERE i.thread_id = ${threadId} AND i.state = 'queued' AND a.kind = 'person' LIMIT 1`,
          (rows) => rows.length > 0,
        )

      /**
       * Starts what stands first while there are places, what the person did
       * whether or not there is one, and what waits on an agent at work
       * already; then, where how many are at work or may be changed, the
       * cards of what still waits are read again.
       */
      const look = lock.withPermits(1)(
        Effect.gen(function* () {
          const read = yield* readEverything
          const queue = yield* rank(read.waiters)
          // A failed source may hide waiting work. Keep polling even if all the readable sources are empty.
          if (queue.length === 0) {
            heldBack = new Map()
            forWorker = new Map()
            anyway.clear()
            return read.failed
          }
          const work = yield* atWork
          const { at: busy, holders } = work
          // What lent its place and holds none here now has nothing lent.
          for (const taskId of lent) lentOut(taskId, holders)
          const on = yield* placedWith(
            work,
            queue.map(({ waiter }) => waiter),
          )
          // What the workspace's workers run, read only where something waits for one.
          const onWorkers = queue.some(({ waiter }) => workerOf(waiter, on) !== undefined)
            ? yield* occupiedOn(
                sql,
                queue.map(({ waiter }) => waiter.taskId),
              )
            : (new Map() as ReadonlyMap<string, WorkerSeat>)
          const settings = yield* atOnce
          const most = capacity(settings)
          const tasks = yield* automated
          const online = yield* connectivity.online
          const scratch = yield* asides
          // Which of what waits is planned small, read only where every place of the number may be taken: those have the quick lane.
          const small = here(busy, on) + queue.length > most ? yield* smallOf(queue.map(({ waiter }) => waiter.taskId)) : new Set<string>()
          const left: Array<string> = []
          // The places held only by what was left running, as this look gives them on: one its task's next work takes is an agent's.
          const leftRunning = leftOnly(holders)
          // The tasks whose place kept by what they left running is taken in this look: by one of their work only.
          const taken = new Set<string>()
          // Fewer may work for now than the person's number: what would have a place with it is held back, and says why.
          const why = pressure.why(settings.count)
          const held = new Map<string, PlacesWhy>()
          const waitsOn = new Map<string, string>()
          // Started anyway, and no longer waiting (stopped meanwhile): nothing of it stands as the person's any more.
          for (const taskId of anyway) if (!queue.some(({ waiter }) => waiter.taskId === taskId)) anyway.delete(taskId)
          for (const { waiter, order, placed } of queue) {
            const key = waiterKey(waiter)
            // On its way already: it is counted, and not started twice.
            if (starting.has(key)) continue
            // Its place already: at work, or kept by what it left running and not lent.
            const lends = lentOut(waiter.taskId, holders)
            const has = hasPlace(waiter, busy, leftRunning)
            // Offline, only what the person did starts, and what follows on for an agent at work.
            if (!online && order !== 'person' && !has) {
              left.push(waiter.taskId)
              continue
            }
            // A task's helpers take four places at most at once (ADR-087), however many are free: the rest wait their turn, after a
            // restart too, where what waited is started from here.
            if (!has && helpersFull(waiter, busy)) {
              left.push(waiter.taskId)
              continue
            }
            const pool = poolOf(waiter, on)
            const own = taken.has(waiter.taskId) ? undefined : keptPlace(waiter.taskId, holders, pool)
            // Lent while nothing was at work, the place it kept isn't its own to go on in at once: it waits its turn for one.
            const kept = lends ? undefined : own
            // Owed its task's place, in its pool, which its agent has freed since: it takes that place, though others hold every one.
            const back = (owed.get(waiter.taskId)?.has(pool) ?? false) && !holders.some((holder) => holder.taskId === waiter.taskId)
            // On the home's worker its plan placed it on, it takes none of the places here: only that worker having no room
            // keeps it waiting, its own number, never this computer's number, memory or CPU.
            const worker = workerOf(waiter, on)
            const taking = worker === undefined ? takenHere(busy, leftRunning, on) : 0
            const full =
              worker === undefined
                ? taking >= roomUpTo(most, waiter, small)
                : workerTaken(worker, waiter.taskId, busy, on, onWorkers, 'sessionId' in waiter)
            // A new place here with no agent at work, where what was left running fills every one it may have: those are lent to it.
            const filled =
              worker === undefined &&
              order !== 'person' &&
              kept === undefined &&
              !back &&
              taking === 0 &&
              here(busy, on) >= roomUpTo(most, waiter, small)
            // Its task's own place, kept or owed, is no new one: an automation's run takes it beyond how many may be at work. A new
            // place it takes only while fewer automations than it may have are at work, wherever the person put it in Up next.
            // What the person did never waits for a place here, but waits for its worker to have room, as anything does.
            const waits =
              !has &&
              (order === 'person'
                ? worker !== undefined && workerTaken(worker, waiter.taskId, busy, on, onWorkers, 'sessionId' in waiter)
                : kept === undefined && !back && (full || automationsFull(order, busy, tasks)))
            if (waits) {
              if (worker !== undefined) {
                if (full) waitsOn.set(waiter.taskId, worker)
              }
              // Kept out only by the number lowered for now: one of the places beyond it, as the person's number has them.
              else if (
                why !== null &&
                !automationsFull(order, busy, tasks) &&
                here(busy, on) + held.size < roomUpTo(settings.count, waiter, small) &&
                !held.has(waiter.taskId)
              )
                held.set(waiter.taskId, why)
              left.push(waiter.taskId)
              continue
            }
            // Its task's own place, or one it lent and has back by its turn: what its agents left running goes on in it, counted
            // no more.
            if (own !== undefined) {
              busy.delete(own)
              leftRunning.delete(own)
              taken.add(waiter.taskId)
            }
            if (!has && order !== 'person') lend(waiter.taskId, holders, leftRunning, filled)
            owed.delete(waiter.taskId)
            if (!chatting(waiter, scratch)) busy.add(key)
            leftRunning.delete(key)
            hold(key)
            // Started anyway, it has its place: what of it waits next stands where it would.
            const started = anyway.delete(waiter.taskId)
            // Out of Up next: where the person put it no longer stands.
            if (placed || started) yield* unplace(waiter.taskId)
            // A turn that waited has its place now: it waits no more, here or on its thread.
            for (const [threadId, turn] of turns)
              if (turn === waiter) {
                turns.delete(threadId)
                yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${threadId}`
                yield* Effect.ignore(provide(touchTask(waiter.taskId)))
              }
            const done = releaseOnce(key)
            const starts = typeof waiter.start === 'function' ? waiter.start(done) : waiter.start
            yield* Effect.forkIn(
              (options.starting === undefined ? starts : Effect.andThen(options.starting(waiter.taskId), starts)).pipe(
                Effect.catchCause((cause) =>
                  Cause.hasInterruptsOnly(cause) ? Effect.void : Effect.logWarning('Work that waited for a place could not start', cause),
                ),
                Effect.ensuring(done),
              ),
              scope,
            )
          }
          // What waits while another agent of its task holds a place has that place first once it frees; nothing else is owed.
          const waits = new Set(left)
          for (const taskId of owed.keys()) if (!waits.has(taskId)) owed.delete(taskId)
          // Owed where its agent held it: here, or on its worker.
          for (const taskId of waits) {
            const its = holders.filter((holder) => holder.taskId === taskId)
            if (its.length > 0) owed.set(taskId, new Set(its.map((holder) => holder.workerId ?? '')))
          }
          heldBack = held
          forWorker = waitsOn
          // An older release held only by a finished task's session, nothing of it at work there: that session lets the worker
          // go. One that runs tasks side by side is never held by a session at rest.
          const done = [...new Set(waitsOn.values())].flatMap((workerId) => {
            const taskId = onWorkers.get(workerId)?.holds
            if (taskId === undefined || taskId === null || releasing.has(taskId) || holders.some((holder) => holder.taskId === taskId))
              return []
            return [...busy].some((key) => workerOf(agentOf(key), on) === workerId) ? [] : [taskId]
          })
          for (const taskId of done) {
            releasing.add(taskId)
            yield* Effect.forkIn(
              letWorkerGo(taskId).pipe(
                Effect.catchCause((cause) => Effect.logWarning('Could not let a finished task’s worker go', cause)),
                Effect.ensuring(Effect.sync(() => releasing.delete(taskId))),
              ),
              scope,
            )
          }
          // Who holds the places, and whether by what they left running, is on the cards too, as is each one's place in Up next
          // and whether it is held back or waits for its worker: read again when any changes.
          const shown = `${[...held].join(',')} ${[...waitsOn].join(',')} ${holders
            .map((holder) => `${keyOf(holder.taskId, holder.review, holder.helper)} ${holder.reason} ${holder.threadId ?? ''}`)
            .toSorted()
            .join(',')} ${most}/${settings.count} ${online} ${queue.map(({ waiter }) => waiterKey(waiter)).join(',')}`
          if (shown !== said) {
            said = shown
            yield* Effect.forEach(new Set(left), (taskId) => Effect.ignore(provide(touchTask(taskId))), { discard: true })
          }
          return left.length > 0 || read.failed
        }),
      )

      // Looked at whenever something may have freed a place, and every few seconds while anything waits.
      const background = yield* Background
      yield* background.run('Busy.look', (loop) =>
        Effect.gen(function* () {
          // Its first look waits for the launch to be up, when every source of what waits is read and what a restart stopped
          // waits again (`launched`): until then, what wakes it is no work of its own yet, so it is settled.
          yield* loop.take(up)
          // It looks first, then waits: what wakes it meanwhile is its work already.
          yield* loop.claim(wakes)
          for (;;) {
            const still = yield* loop.round(
              look.pipe(
                Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not look at what waits for a place', cause), true)),
              ),
            )
            if (still) yield* loop.take(wakes, every)
            else yield* loop.take(wakes)
          }
        }),
      )
      /* The threads whose agents at rest are being let go for their worker's update. */
      const restingForUpdate = new Set<string>()
      /*
       * A worker asked to update updates before its next task, and waits for no agent at rest there: an agent of a task
       * placed on it (its lead, a helper) between turns, with nothing left running and nothing to be said to it, lets its
       * session go (`Sessions.retireIdle`, which looks again under its thread's lock). The idle folder releases its
       * stream, keeping unpushed work on the worker. If something still holds that folder open, the lead can rejoin it.
       */
      const letGoForUpdates = Effect.gen(function* () {
        const asked = new Set(
          (config.workers?.enrolled?.() ?? []).flatMap((worker) =>
            worker.connected && updatePending(worker.update) ? [worker.workerId] : [],
          ),
        )
        if (asked.size === 0) return
        const resting = (yield* sessions.onTasks).filter(
          (session) => !session.reviewer && !session.turnRunning && !session.background && !restingForUpdate.has(session.threadId),
        )
        if (resting.length === 0) return
        const on = yield* placedOf(resting.map((session) => session.taskId))
        for (const session of resting) {
          const workerId = on.get(session.taskId)
          if (workerId === undefined || !asked.has(workerId)) continue
          restingForUpdate.add(session.threadId)
          yield* background.fork(
            'Busy.letGoForUpdate',
            sessions.retireIdle(session.threadId, session.sessionId).pipe(
              Effect.tap((went) => (went ? Effect.logInfo('Let an agent at rest go, so its worker updates') : Effect.void)),
              Effect.ensuring(Effect.sync(() => restingForUpdate.delete(session.threadId))),
            ),
            scope,
          )
        }
      })
      yield* background.every(
        'Busy.updates',
        every,
        letGoForUpdates.pipe(Effect.catchCause((cause) => Effect.logWarning('Could not let what rests on an updating worker go', cause))),
      )
      // What agents left running is read for CPU as long as any is, so a server gone idle frees its place without another event.
      yield* background.every(
        'Busy.sample',
        sampleEvery,
        sample.pipe(Effect.catchCause((cause) => Effect.logWarning('Could not read what agents left running', cause))),
        { first: 'now' },
      )
      /**
       * A session that ended takes the turn it waited to give with it: one
       * stopped, or gone on its own, waits no more, and its task says so; one
       * another agent took over from asks again in the new session. What
       * follows from its end (store/records/followUps.ts), after a restart too: the turn is
       * no longer held here then, only on its thread, and is let go there where
       * it waited since before the session ended and no session came on the
       * thread since, so the restart doesn't start what was stopped again.
       */
      const ended = (end: SessionEnd, afterRestart: boolean) =>
        Effect.gen(function* () {
          if (afterRestart) {
            if (end.state === 'superseded') return
            const [last] = yield* sql<{ sessionId: string; taskId: string; waits: number }>`
              SELECT s.id AS session_id, h.task_id, h.waits_for_place <= s.ended_at AS waits FROM threads h
              JOIN provider_sessions s ON s.thread_id = h.id
              WHERE h.id = ${end.threadId} AND h.waits_for_place IS NOT NULL ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1`
            if (last === undefined || last.sessionId !== end.sessionId || last.waits !== 1) return
            yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${end.threadId}`
            return yield* Effect.ignore(provide(touchTask(last.taskId)))
          }
          const waited = turns.get(end.threadId)
          if (waited === undefined || waited.sessionId !== end.sessionId) return
          turns.delete(end.threadId)
          if (end.state !== 'superseded') yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${end.threadId}`
          yield* Effect.ignore(provide(touchTask(waited.taskId)))
        })
      // Left to fail there, where what failed is kept with what followed; what waits looks again either way.
      yield* followUps.after('Busy.sessionEnded', ['SessionEnded'], (end, { afterRestart }) =>
        ended(end, afterRestart).pipe(Effect.ensuring(wake)),
      )

      const events = yield* live.listen
      yield* background.run('Busy.heard', (loop) =>
        loop.stream(events, (event) =>
          event._tag === 'Background'
            ? Effect.suspend(() => {
                // Nothing left running: whatever it leaves running next starts afresh, counted until it has been quiet.
                if (event.background.every((left) => left.ended !== null)) sampled.delete(event.threadId)
                // What a task keeps a place by is on the cards of those that wait: read them again.
                said = ''
                return wake
              })
            : event._tag === 'SessionStarted' ||
                event._tag === 'TurnStarted' ||
                event._tag === 'TurnEnded' ||
                event._tag === 'AttentionNeeded' ||
                event._tag === 'AttentionClosed' ||
                event._tag === 'Connection'
              ? wake
              : Effect.void,
        ),
      )

      /**
       * Turns that waited for a place when Althar stopped, kept on their
       * threads: once there is one, the agent last on the thread, as the
       * person last started or switched to it, starts again, and its first
       * turn delivers what waited. Not where a session is on the thread (its
       * own turn waits in `turns`), or its task is stopped or abandoned; a
       * merged one's lead goes back to work for it (ADR-034). Nor while the
       * end of the thread's last session is still owed (store/records/followUps.ts), where
       * the thread waited since before it ended: that wait went with it, and
       * what follows from the end lets it go (`ended`), by the same rule, so
       * nothing left here waits on a look that might not come. A wait made
       * after, as for what the person said to a stopped agent, starts. Those
       * threads are read once a look, from what is owed now (the index of what
       * is claimed), not for each thread that waits.
       */
      const restored = Effect.gen(function* () {
        const rows = yield* sql<{ threadId: string; taskId: string; kind: string; nodeKey: string | null; since: string }>`
          SELECT h.id AS thread_id, h.task_id, h.kind, h.node_key, h.waits_for_place AS since FROM threads h
          JOIN tasks k ON k.id = h.task_id JOIN projects p ON p.id = h.project_id
          WHERE h.waits_for_place IS NOT NULL AND k.state IN ('draft', 'open', 'done') AND p.archived_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = h.task_id AND r.state = 'suspended'
              AND r.created_at = (SELECT max(created_at) FROM runs WHERE task_id = h.task_id))
            AND h.id NOT IN (SELECT s.thread_id FROM work_items w JOIN provider_sessions s ON s.id = w.subject_id
              JOIN threads t ON t.id = s.thread_id
              WHERE w.state = 'claimed' AND w.kind = ${kindOf('SessionEnded')} AND s.state <> 'superseded'
                AND t.waits_for_place <= s.ended_at
                AND NOT EXISTS (SELECT 1 FROM provider_sessions n WHERE n.thread_id = s.thread_id AND n.started_at > s.started_at))`
        const live = new Set((yield* sessions.onTasks).map((session) => session.threadId))
        return yield* Effect.forEach(
          rows.filter((row) => !live.has(row.threadId)),
          (row) =>
            Effect.map(Effect.all([personSaid(row.threadId), untouched(row.taskId)]), ([person, fresh]) => ({
              taskId: row.taskId,
              review: row.kind === 'step' && !(row.nodeKey ?? '').startsWith('helper:'),
              ...((row.nodeKey ?? '').startsWith('helper:') ? { helper: row.threadId } : {}),
              // What the person said starts at once; what Althar said to it is the work of a task under way, or new work
              // where nothing of its task has had an agent yet.
              order: person ? ('person' as const) : fresh ? ('new' as const) : ('underway' as const),
              since: row.since,
              // Its place held until its first turn is under way, or waits again in its own session's queue.
              start: Effect.gen(function* () {
                // No agent was ever on it to start again: nothing waits.
                if (!(yield* sessions.startLast(row.threadId)))
                  return yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${row.threadId}`
                for (let waited = 0; waited < 30_000; waited += 100) {
                  const on = (yield* sessions.onTasks).find((session) => session.threadId === row.threadId)
                  if (on === undefined || on.turnRunning || turns.has(row.threadId)) return
                  yield* Effect.sleep(Duration.millis(100))
                }
              }),
            })),
        )
      })
      sources.push(restored)

      // A place held is let go by what it holds it for, attached with nothing between the two: no interruption loses it.
      const enter = <A, E, R>(taskId: string, then: (room: boolean) => Effect.Effect<A, E, R>, how: Entering<A> = {}) =>
        Effect.uninterruptibleMask((restore) =>
          Effect.gen(function* () {
            const key = keyOf(taskId, how.review)
            const decided = yield* restore(
              lock.withPermits(1)(
                Effect.gen(function* () {
                  const work = yield* atWork
                  // The agent it follows, at work and done with its step, hands this one its place, ahead of whatever waits: a
                  // task never loses its place between its own steps. What that agent left running goes on in it, counted once.
                  const before = how.after === undefined ? undefined : keyOf(taskId, how.after === 'review')
                  // Only within one pool: a lead's place on a worker is no place here for its reviewer.
                  // Not a place its task lent while nothing was at work (`lent`): that is the next to free's.
                  const handed =
                    before !== undefined &&
                    before !== key &&
                    hasPlace(agentOf(before), work.at, leftOnly(work.holders)) &&
                    poolOf(agentOf(before), work.placed) === poolOf({ taskId, review: how.review }, work.placed)
                  const room =
                    handed ||
                    (yield* roomFor({ taskId, review: how.review }, work, how.order ?? (how.after === undefined ? 'new' : 'underway')))
                  const done = yield* then(room)
                  // At work now, it no longer stands where the person put it in Up next.
                  if (room) yield* unplace(taskId)
                  // Held from here, so nothing takes the place before what starts it is under way.
                  if (room && how.next !== undefined) hold(key)
                  return { room, done }
                }),
              ),
            )
            // Waiting, it may yet start now: what waits before it may not be able to.
            if (!decided.room) yield* wake
            else if (how.next !== undefined) yield* restore(how.next(decided.done)).pipe(Effect.ensuring(release(key)))
            return decided.done
          }),
        )

      const turn = (
        agent: Agent & { readonly threadId: string; readonly sessionId: string; readonly byPerson?: boolean },
        work: (begun: Effect.Effect<void>) => Effect.Effect<void>,
      ) =>
        Effect.gen(function* () {
          const key = keyOf(agent.taskId, agent.review, agent.helper)
          // What the person says to an agent, or an agent they started or switched to, goes on at once; what Althar tells it is the
          // work of a task under way, or new work where nothing of its task has had an agent yet, as a review's first turn.
          const order: Order =
            agent.byPerson === true || (yield* personSaid(agent.threadId))
              ? 'person'
              : agent.review !== true && (yield* untouched(agent.taskId))
                ? 'new'
                : 'underway'
          return yield* Effect.uninterruptibleMask((restore) =>
            Effect.gen(function* () {
              const room = yield* restore(
                lock.withPermits(1)(
                  Effect.gen(function* () {
                    const room = yield* roomFor(agent, yield* atWork, order, true)
                    if (room) {
                      if (options.letIn !== undefined) yield* options.letIn(agent.taskId)
                      yield* unplace(agent.taskId)
                      turns.delete(agent.threadId)
                      yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${agent.threadId} AND waits_for_place IS NOT NULL`
                      // Held last, so nothing that fails after leaves it held; let go by the turn, attached with nothing between.
                      hold(key)
                      return true
                    }
                    // Since when it waits, kept where it was first said: a turn asked again keeps its place in the queue.
                    yield* sql`UPDATE threads SET waits_for_place = coalesce(waits_for_place, ${yield* timestamp}) WHERE id = ${agent.threadId}`
                    const [kept] = yield* sql<{ since: string }>`SELECT waits_for_place AS since FROM threads WHERE id = ${agent.threadId}`
                    turns.set(agent.threadId, { ...agent, order, since: kept?.since ?? (yield* timestamp), start: work })
                    return false
                  }),
                ),
              )
              if (!room) {
                yield* restore(Effect.andThen(Effect.ignore(provide(touchTask(agent.taskId))), wake))
                return false
              }
              const done = releaseOnce(key)
              yield* restore(work(done)).pipe(Effect.ensuring(done))
              return true
            }),
          )
        }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not ask for a place for a turn', cause), true)))

      // Every turn of a lead or a reviewer asks for a place first.
      yield* sessions.gateTurns((agent, work) => turn(agent, work))

      /*
       * A task's lead whose session starts while the workspace's worker its plan placed it on has no room for it, as one let go
       * when its task finished, started again by what is said to it: it waits for that worker in Up next, kept on its thread
       * (`waits_for_place`), and starts there once the worker has room. Let start, it claims its place there until its start
       * ends, one lead at a time, so leads starting meanwhile find that place taken rather than all being sent there. It is
       * decided under the queue's lock, as a turn is (`turn`): a turn let in holds its place before a start can look, and the
       * other way round, so two can never both take a worker's last place.
       */
      const claiming = yield* Semaphore.make(1)
      yield* sessions.gateStarts(({ taskId, threadId }) =>
        claiming
          .withPermit(
            lock.withPermits(1)(
              Effect.gen(function* () {
                const work = yield* atWork
                const placed = yield* placedWith(work, [{ taskId }])
                const worker = workerOf({ taskId }, placed)
                if (worker === undefined) return Effect.void
                const onWorker = yield* occupiedOn(sql, [taskId])
                if (!workerTaken(worker, taskId, work.at, placed, onWorker)) {
                  const claimed = claims.get(worker) ?? new Set<string>()
                  // Its own start already under way there: this one takes nothing more.
                  const mine = !claimed.has(taskId)
                  claimed.add(taskId)
                  claims.set(worker, claimed)
                  return Effect.suspend(() => {
                    if (mine) {
                      claims.get(worker)?.delete(taskId)
                      if (claims.get(worker)?.size === 0) claims.delete(worker)
                    }
                    return wake
                  })
                }
                yield* sql`UPDATE threads SET waits_for_place = coalesce(waits_for_place, ${yield* timestamp}) WHERE id = ${threadId}`
                yield* Effect.ignore(provide(touchTask(taskId)))
                yield* wake
                const seat = onWorker.get(worker)
                const there = tasksOn(worker, work.at, placed).size
                return {
                  workerId: worker,
                  heldBy: takenBy(worker, taskId, work.at, placed, onWorker),
                  ...(seat?.sideBySide === true
                    ? {
                        full: waitsForUpdate(seat, taskId) ? ('updating' as const) : { running: there, atOnce: seatAtOnce(seat).count },
                      }
                    : {}),
                } satisfies WorkerHeld
              }),
            ),
          )
          .pipe(
            Effect.catchCause((cause) =>
              Effect.as(
                Effect.logWarning('Could not ask whether a lead’s worker is free', cause),
                Effect.void as Effect.Effect<void> | WorkerHeld,
              ),
            ),
            Effect.tap((let_) => (options.gated === undefined ? Effect.void : options.gated(taskId, Effect.isEffect(let_)))),
          ),
      )

      const set = (count: number | null) =>
        Effect.gen(function* () {
          if (count === null) yield* sql`DELETE FROM settings WHERE key = ${KEY}`
          else {
            const at = yield* timestamp
            yield* sql`
              INSERT INTO settings ${sql.insert({ key: KEY, value: String(clamp(count)), updatedAt: at })}
              ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
          }
          yield* wake
        })

      /**
       * A project's work that waits for a place, in the order it gets one, each task once (ADR-065): its tasks under way, none
       * of whose agents is at work (one with an agent at work is running, and what else of it waits goes on beside that), and
       * its line, the tasks no agent has worked on yet, in one band: what is under way first unless the person put them in an
       * order of their own. Each with the time it stands at, since when it waits, whether it is in the line, whether the
       * person put it where it stands, and where it would stand had nobody moved anything.
       */
      const standingOf = (projectId: string) =>
        Effect.gen(function* () {
          const queue = yield* waiting
          if (queue.length === 0) return []
          const ids = [...new Set(queue.map((entry) => entry.waiter.taskId))]
          const ours = new Set(
            (yield* sql<{ id: string }>`
              SELECT id FROM tasks WHERE project_id = ${projectId} AND id IN (SELECT value FROM json_each(${JSON.stringify(ids)}))`).map(
              (row) => row.id,
            ),
          )
          const lined = new Set(queue.flatMap((entry) => (entry.line ? [entry.waiter.taskId] : [])))
          const under = queue.some(({ waiter: { taskId } }) => ours.has(taskId) && !lined.has(taskId))
          // Who is at work is read only where something of the project's under way waits: the line alone needs none of it.
          const working = under
            ? new Set((yield* atWork).holders.flatMap((holder) => (holder.kept ? [] : [holder.taskId])))
            : new Set<string>()
          const seen = new Set<string>()
          return queue.flatMap(({ waiter, at, placed, natural }) => {
            const { taskId } = waiter
            if (!ours.has(taskId) || seen.has(taskId) || (!lined.has(taskId) && working.has(taskId))) return []
            seen.add(taskId)
            return [{ taskId, at, since: waiter.since, line: lined.has(taskId), placed, natural }]
          })
        })

      /** The cards of a line's tasks, read again: each one's place in it changed. */
      const touchLine = (line: ReadonlyArray<{ readonly taskId: string }>) =>
        Effect.forEach(line, (one) => Effect.ignore(provide(touchTask(one.taskId))), { discard: true })

      const move = (taskId: string, to: number, joining = false) =>
        Effect.gen(function* () {
          const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`
          if (task === undefined) return false
          const moved = yield* lock.withPermits(1)(
            Effect.gen(function* () {
              const band = yield* standingOf(task.projectId)
              // One about to join, such as a plan the person starts by moving it: it stands where they put it once it waits.
              const found = band.find((one) => one.taskId === taskId)
              const it = found ?? (joining ? { taskId, at: yield* timestamp } : undefined)
              if (it === undefined) return null
              const others = band.filter((one) => one.taskId !== taskId)
              const at = Math.max(0, Math.min(others.length, Math.floor(to)))
              const order = [...others.slice(0, at), it, ...others.slice(at)]
              // What the person put somewhere is the order up to the last task not where it would stand by default; those after
              // it stand where they would anyway, an automation's run after everything else, and are put nowhere. Back in the
              // default order, nothing of the project's is the person's, as with oldestFirst.
              const natural = band.toSorted((a, b) => ahead(a.natural, b.natural))
              const put = order.findLastIndex((one, i) => one.taskId !== natural[i]?.taskId) + 1
              // Each put takes one of the times the band stands at now, in its new order, rising: the project's own order. Its
              // work keeps the places it stands at among other projects' (`rank`), and a task that joins later goes after them.
              const times = [...band.map((one) => one.at), ...(found === undefined ? [it.at] : [])]
              let last = ''
              yield* sql.withTransaction(
                put === 0
                  ? Effect.asVoid(sql`UPDATE tasks SET line_at = NULL WHERE project_id = ${task.projectId} AND line_at IS NOT NULL`)
                  : Effect.forEach(
                      order,
                      (one, i) => {
                        if (i >= put) return sql`UPDATE tasks SET line_at = NULL WHERE id = ${one.taskId} AND line_at IS NOT NULL`
                        const stands = times[i] ?? one.at
                        last = stands > last ? stands : after(last)
                        return sql`UPDATE tasks SET line_at = ${last} WHERE id = ${one.taskId}`
                      },
                      { discard: true },
                    ),
              )
              return order
            }),
          )
          if (moved === null) return false
          yield* touchLine(moved)
          yield* wake
          return true
        })

      const oldestFirst = (projectId: string) =>
        Effect.gen(function* () {
          const band = yield* lock.withPermits(1)(
            Effect.gen(function* () {
              const band = yield* standingOf(projectId)
              yield* sql`UPDATE tasks SET line_at = NULL WHERE project_id = ${projectId} AND line_at IS NOT NULL`
              return band
            }),
          )
          yield* touchLine(band)
          yield* wake
        })

      /**
       * Lets go of the turns a task's lead and reviewer wait for a place to give: they wait no more, here or on their threads,
       * and the task leaves Up next. The threads they were for; what they would have delivered is the caller's.
       */
      const letGo = (taskId: string) =>
        Effect.gen(function* () {
          const gone = yield* lock.withPermits(1)(
            Effect.gen(function* () {
              const threads = (yield* sql<{ id: string }>`
                SELECT id FROM threads WHERE task_id = ${taskId} AND waits_for_place IS NOT NULL
                  AND coalesce(node_key, '') NOT LIKE 'helper:%'`).map((row) => row.id)
              for (const [threadId, turn] of turns) if (turn.taskId === taskId && turn.helper === undefined) threads.push(threadId)
              const all = [...new Set(threads)]
              for (const threadId of all) {
                turns.delete(threadId)
                yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${threadId}`
              }
              if (all.length > 0) yield* unplace(taskId)
              return all
            }),
          )
          if (gone.length > 0) {
            yield* Effect.ignore(provide(touchTask(taskId)))
            yield* wake
          }
          return gone
        })

      return Busy.of({
        atOnce,
        set,
        now: Effect.gen(function* () {
          const { at, holders, placed } = yield* atWork
          const settings = yield* atOnce
          return {
            busy: here(at, placed),
            atOnce: capacity(settings),
            configured: settings.count,
            offline: !(yield* connectivity.online),
            holders,
          }
        }),
        places: Effect.gen(function* () {
          const { at, holders, placed } = yield* atWork
          const settings = yield* atOnce
          const waiters = yield* waiting
          // A task with an agent at work is running, not waiting, whatever else of it waits: as Up next and its card say.
          const working = new Set(holders.flatMap((holder) => (holder.kept ? [] : [holder.taskId])))
          // Agents at once counts the agents at work on this computer: a lead placed on a worker by its task's accepted plan,
          // and its helpers there with it, run on that worker and take none of its places, so they are counted apart; its
          // reviews run here.
          return {
            busy: here(at, placed),
            configured: settings.count,
            atOnce: capacity(settings),
            why: pressure.why(settings.count),
            waiting: new Set(waiters.flatMap(({ waiter, line }) => (line || !working.has(waiter.taskId) ? [waiter.taskId] : []))).size,
            onWorkers: holders.filter((holder) => holder.workerId !== undefined).length,
          }
        }),
        order: Effect.map(waiting, (all) => all.map(({ waiter, line }) => ({ taskId: waiter.taskId, review: waiter.review, line }))),
        line: (projectId) =>
          Effect.map(standingOf(projectId), (band): Line => {
            // The order the person hasn't changed: what continues first, then the line, each by since when it waits, an
            // automation's run after them all.
            const natural = band.toSorted((a, b) => ahead(a.natural, b.natural))
            return {
              continuing: band.flatMap((one) => (one.line ? [] : [one.taskId])),
              tasks: band.flatMap((one) => (one.line ? [one.taskId] : [])),
              order: band.map((one) => one.taskId),
              reordered: band.some((one, i) => one.taskId !== natural[i]?.taskId),
            }
          }).pipe(
            Effect.catchCause((cause) =>
              Effect.as(Effect.logWarning('Could not read a project’s line', cause), {
                continuing: [],
                tasks: [],
                order: [],
                reordered: false,
              }),
            ),
          ),
        held: Effect.sync(() => heldBack),
        waitsForWorker: Effect.sync(() => forWorker),
        workers: Effect.gen(function* () {
          const seats = yield* occupiedOn(reads)
          if (seats.size === 0) return new Map<string, WorkerLoad>() as ReadonlyMap<string, WorkerLoad>
          const { at, placed } = yield* atWorkOn(reads)
          return new Map(
            [...seats].map(([workerId, seat]) => {
              const running = [...tasksOn(workerId, at, placed)]
              const atOnce = seatAtOnce(seat)
              const gone = leaving.has(workerId)
              const full =
                gone ||
                (seat.sideBySide
                  ? seat.updating || seat.updateAsked || running.length >= atOnce.count
                  : running.length > 0 || seat.holds !== undefined)
              const why = {
                ...(seat.updating ? { updating: true } : {}),
                ...(seat.holds === undefined ? {} : { holds: seat.holds }),
                ...(gone ? { leaving: true } : {}),
              }
              return [workerId, { running, atOnce, sideBySide: seat.sideBySide, full, ...why } satisfies WorkerLoad] as const
            }),
          ) as ReadonlyMap<string, WorkerLoad>
        }),
        setWorker: (workerId, count) =>
          Effect.gen(function* () {
            const key = workerAtOnceKey(workerId)
            if (count === null) yield* sql`DELETE FROM settings WHERE key = ${key}`
            else {
              const at = yield* timestamp
              yield* sql`
                INSERT INTO settings ${sql.insert({ key, value: String(clamp(count)), updatedAt: at })}
                ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
            }
            // What waits for it is read again: its card may say otherwise now.
            said = ''
            yield* wake
          }),
        isLeaving: (workerId) => leaving.has(workerId),
        arriving: <A, E, R, A2, E2, R2>(
          workerId: string | null,
          effect: Effect.Effect<A, E, R>,
          leavingNow: Effect.Effect<A2, E2, R2>,
        ): Effect.Effect<A | A2, E | E2, R | R2> =>
          Effect.suspend((): Effect.Effect<A | A2, E | E2, R | R2> => {
            // Judged and counted in one step: no removal closes the worker in between.
            if (workerId !== null && leaving.has(workerId)) return leavingNow
            const key = workerId ?? ANY
            inbound.set(key, (inbound.get(key) ?? 0) + 1)
            return effect.pipe(
              Effect.ensuring(
                Effect.sync(() => {
                  const left = (inbound.get(key) ?? 1) - 1
                  if (left > 0) inbound.set(key, left)
                  else inbound.delete(key)
                }),
              ),
            )
          }),
        arrivingAt: (workerId) => (inbound.get(workerId) ?? 0) + (inbound.get(ANY) ?? 0),
        whileLeaving: (workerId, effect) =>
          Effect.acquireUseRelease(
            Effect.sync(() => leaving.set(workerId, (leaving.get(workerId) ?? 0) + 1)),
            () => effect,
            () =>
              Effect.andThen(
                Effect.sync(() => {
                  const left = (leaving.get(workerId) ?? 1) - 1
                  if (left > 0) leaving.set(workerId, left)
                  else leaving.delete(workerId)
                }),
                wake,
              ),
          ),
        startNow: (taskId) =>
          Effect.gen(function* () {
            if (!(yield* everything).some((waiter) => waiter.taskId === taskId)) return false
            anyway.add(taskId)
            yield* wake
            return true
          }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not start a task anyway', cause), false))),
        move,
        oldestFirst,
        letGo,
        enter,
        turn,

        queue: (source) =>
          Effect.suspend(() => {
            sources.push(source)
            return wake
          }),
        wake,
        launched: Queue.offer(up, undefined).pipe(Effect.asVoid),
      })
    }),
  )
}
