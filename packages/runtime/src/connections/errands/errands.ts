import { createHash } from 'node:crypto'

import { ConnectorFailed } from '@althar/connectors'
import type { ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { Cause, Clock, Context, Duration, Effect, Layer, Option } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { touchTask } from '../../store/threads/cards'
import { taskForWait, taskWaitStatus, unreachableTaskWait } from './errandTaskWaits'
import { errandWaitKinds, releaseWaitKinds, taskEventWaitKinds } from './errandWaits'
import { stepReceipt } from './errandReceipts'
import { recordErrandWake } from './errandWake'
import {
  afterStep,
  calledOffNote,
  endedNote,
  failedNote,
  type Happened,
  heldNote,
  keptNote,
  type MergeLeft,
  mergesLeft,
  progressNote,
  resumedNote,
  type SaidStep,
  settledNote,
  stepNote,
  type StepNote,
  stillNote,
  UNWATCHED_REASON,
  unwatched,
} from './errandNotes'
import { Instance } from '../../store/instance/instance'
import type { ItemContent } from '../../store/threads/itemContent'
import { makeKeyedLock } from '../../kit/background/keyedLock'
import { outward } from '../../store/records/outward'
import { OutwardUncertain } from '../../kit/errors/errors'
import { type ErrandRecord, mergeGoes } from './errandWords'
import { change, fact, timestamp } from '../../store/records/records'
import { addItem } from '../../store/threads/threads'
import { ActionNotPerformed, ToolRefused } from '../../kit/errors/toolErrors'
import { personsWords, toolRefusalOf } from '../../store/tools/toolRefusal'
import type { ToolAccess } from '../../agents/tools/toolServer'

/** Inputs the host recorded for the live turn, never claims from a tool's arguments. */
export interface TurnWord {
  readonly turnId: string | null
  readonly origin: 'person' | 'news' | 'system'
  readonly byPerson: boolean
  readonly messages: ReadonlyArray<string>
  /** Its messages from a client on the local socket: none of the person's word, though one may ask for a goal (set_goal). */
  readonly socketMessages: ReadonlyArray<string>
}

export interface ErrandStep {
  readonly key: string
  readonly tool: string
  readonly taskId?: string | undefined
  readonly target: string
  readonly head?: string | undefined
  readonly branch?: string | undefined
  /** The step in a few plain words for the person, as the agent put it ("Merge the 0.9.0 pull request"): what the thread says. */
  readonly says?: string | undefined
  /** The tool's semantic arguments, without the word/errand reference. Bound exactly when kept. */
  readonly request: Readonly<Record<string, unknown>>
  /** What it waits on; each wait's `says` is what the person reads after "once" ("it’s open"). */
  readonly waits: ReadonlyArray<{
    readonly kind: string
    readonly target: string
    readonly since?: string | undefined
    readonly says?: string | undefined
  }>
}

/** A read made now by the implementing tool, never the last poll's news. */
export interface FreshAction {
  /** absent is positive proof that an earlier uncertain write did not happen and is no longer in flight. */
  readonly state: 'ready' | 'absent' | 'waiting' | 'done' | 'unknown' | 'objection' | 'ended'
  readonly head?: string | undefined
  readonly branch?: string | undefined
  readonly pushedBy?: 'lead' | 'althar' | 'other'
  readonly reason?: string
  readonly answer?: string
}

/** No acting tool is shipped here. Future tools supply a fresh read and an action against that read. */
export type AskedResult = string | { readonly pending: true; readonly answer: string }

export interface AskedAction {
  readonly messageId?: string
  readonly errandId?: string
  readonly step?: string
  readonly target: string
  readonly head?: string | undefined
  readonly branch?: string | undefined
  readonly request: Readonly<Record<string, unknown>>
  readonly read: Effect.Effect<FreshAction, ToolRefused>
  /**
   * The read after an earlier call's answer was lost, where it differs:
   * what proves now that it happened. Without it, `read` reads it back.
   */
  readonly readBack?: Effect.Effect<FreshAction, ToolRefused>
  /**
   * The same intent may come again and need doing again, as a tag someone
   * deleted is asked for again, or a rerun waits on its approval anew: a
   * confirmed answer is given again only once a fresh read agrees it's
   * done, and otherwise it is done again, under a receipt of its own.
   */
  readonly recurs?: boolean
  /**
   * How long a call whose answer was lost may still land. Past it, one a
   * fresh read shows not done, and ready to take, is asked for anew: else
   * the lost answer of one word would refuse every word after it. Without
   * it, only `absent` says so.
   */
  readonly landsWithin?: Duration.Duration
  /** Only ActionNotPerformed proves a refusal did not write; other errors require read-back. */
  readonly act: (fresh: FreshAction) => Effect.Effect<AskedResult, ToolRefused | ActionNotPerformed>
}

interface ErrandRow {
  readonly id: string
  readonly projectId: ProjectId
  readonly threadId: string
  readonly messageId: string
  readonly words: string
  readonly state: 'open' | 'paused' | 'done' | 'cancelled'
  readonly reason: string | null
  readonly pausedAfterSequence?: number | null
}

interface StepRow {
  readonly stepKey: string
  readonly tool: string
  readonly target: string
  readonly taskId: string | null
  readonly head: string | null
  readonly targetBranch: string | null
  readonly request: string
  readonly waits: string
  readonly says: string | null
  readonly state: string
  readonly position: number
}

interface TaskWaitNews {
  readonly ready: ReadonlySet<string>
  readonly wakes: ReadonlyArray<{ readonly threadId: string; readonly body: string }>
}

const waitsOf = (step: Pick<StepRow, 'waits'>) => JSON.parse(step.waits) as ErrandStep['waits']

/** A step as kept, for the lines the person reads. */
const said = (step: StepRow): SaidStep => ({
  tool: step.tool,
  target: step.target,
  says: step.says,
  request: JSON.parse(step.request) as Readonly<Record<string, unknown>>,
  waits: JSON.parse(step.waits) as SaidStep['waits'],
})

/** How long an open errand waits with nothing new before it says so, once: what it waits for may never come. */
const QUIET_MS = 3 * 86_400_000
const QUIET_WORDS = 'three days'

/** The reason kept when the person calls an errand off, which the agents read: their line says only that it is. */
export const CALLED_OFF = 'The person called it off.'

/** What a press's errand's message id starts with: kept from a press in the window, not a message (`keepPressed`). */
export const PRESSED = 'press:'
/** Where the merge line notes a pull request's presses, by its address, which its card reads. */
export const pressSubject = (url: string) => `press ${url.toLowerCase()}`
const isPressed = (row: Pick<ErrandRow, 'messageId'>) => row.messageId.startsWith(PRESSED)

type Store = SqlClient.SqlClient | Ledger | Instance | SecureRandom.SecureRandom
const refused = (message: string) => new ToolRefused({ message })
const stable = (value: unknown): string =>
  JSON.stringify(value, (_key, inner: unknown) =>
    inner !== null && typeof inner === 'object' && !Array.isArray(inner)
      ? Object.fromEntries(Object.entries(inner).sort(([a], [b]) => a.localeCompare(b)))
      : inner,
  ) ?? 'null'

const waitsLine = (waits: string): string =>
  (JSON.parse(waits) as Array<{ kind: string; target: string }>).map((w) => `${w.kind.replaceAll('_', ' ')} ${w.target}`).join(', ') ||
  'the next step'

/** Open records are included on first start, recovery, after compaction and on task cards, independent of any session. */
export const errandLines = (projectId: string, taskId?: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{
      id: string
      words: string
      state: string
      reason: string | null
      tool: string
      target: string
      head: string | null
      waits: string
    }>`
    SELECT e.id, e.words, e.state, e.reason, s.tool, s.target, s.head, s.waits FROM errands e
    JOIN errand_steps s ON s.errand_id = e.id WHERE e.project_id = ${projectId} AND e.state IN ('open', 'paused')
      AND s.state = 'waiting' AND (${taskId ?? null} IS NULL OR s.task_id = ${taskId ?? null})
    ORDER BY e.created_at, e.rowid, s.position`
    return rows.map((r) =>
      taskId === undefined
        ? `${r.state === 'paused' ? 'Paused' : 'Waiting'}: ${r.tool.replaceAll('_', ' ')} ${r.target}${r.head === null ? '' : ` at ${r.head}`} — ${r.reason ?? waitsLine(r.waits)}. Asked: ${JSON.stringify(r.words)} (errand ${r.id}).`
        : `${r.state === 'paused' ? 'Paused' : 'Waiting'} for ${r.target}: ${r.reason ?? waitsLine(r.waits)}.`,
    )
  })

/** A kept merge as a pull request's card reads it: its record, the errand it is a step of, and the head it merges, once bound. */
export interface KeptMerge extends ErrandRecord {
  readonly errandId: string
  readonly head: string | null
  readonly messageId: string
}

/** Of a task, one errand, or the merges of one pull request: by its address, or its task's while the step names only the task. */
type ErrandsOf = { readonly taskId: string } | { readonly errandId: string } | { readonly pullRequest: string; readonly ofTask: string }

/**
 * Open and paused errands' waiting steps, as records, for a card to say in its own words (`errandCardLines`, `notMergedWords`):
 * with why one is paused, whether its task's results have come, and where a merge stands as the merge line last noted it
 * (`stands`), with why where it can't go on, and whether a step before it in its errand keeps it from going on (`blocked`).
 */
const keptSteps = (of: ErrandsOf) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const asked = (step: string) =>
      'taskId' in of
        ? sql`${sql(`${step}.task_id`)} = ${of.taskId}`
        : 'errandId' in of
          ? sql`${sql(`${step}.errand_id`)} = ${of.errandId}`
          : sql`${sql(`${step}.tool`)} = 'merge_pull_request' AND (lower(${sql(`${step}.target`)}) = ${of.pullRequest.toLowerCase()}
              OR (${sql(`${step}.task_id`)} = ${of.ofTask} AND ${sql(`${step}.target`)} LIKE 'task:%'))`
    // Each errand with a step asked for, all it still has to do: what comes before a merge decides whether the merge is on its way.
    const rows = yield* sql<{
      id: string
      projectId: string
      messageId: string
      state: string
      reason: string | null
      tool: string
      target: string
      head: string | null
      says: string | null
      request: string
      waits: string
      stands: string | null
      asked: number
    }>`
    SELECT e.id, e.project_id, e.message_id, e.state, e.reason, s.tool, s.target, s.head, s.says, s.request, s.waits,
      (SELECT o.payload FROM observations o WHERE o.subject_type = 'merge_line'
        AND o.subject_id = e.id || '/' || s.step_key AND o.kind = 'stands' ORDER BY o.rowid DESC LIMIT 1) AS stands,
      (${asked('s')}) AS asked
    FROM errands e JOIN errand_steps s ON s.errand_id = e.id
    WHERE e.state IN ('open', 'paused') AND s.state = 'waiting'
      AND e.id IN (SELECT a.errand_id FROM errand_steps a WHERE a.state = 'waiting' AND ${asked('a')})
    ORDER BY e.created_at, e.rowid, s.position`
    const standsIn = (payload: string | null) =>
      payload === null ? undefined : (JSON.parse(payload) as { readonly state?: string; readonly why?: string; readonly url?: string })
    // The errands whose next steps so far don't all go on by themselves as merges: what comes after in them waits for that.
    const held = new Set<string>()
    const kept: Array<KeptMerge> = []
    for (const r of rows) {
      const waits = waitsOf(r)
      const stands = standsIn(r.stands)
      // What the line noted is about one of its task's pull requests, where it names one: not said of the others.
      const about = !('pullRequest' in of) || stands?.url === undefined || stands.url.toLowerCase() === of.pullRequest.toLowerCase()
      const record = {
        errandId: r.id,
        tool: r.tool,
        target: r.target,
        head: r.head,
        messageId: r.messageId,
        paused: r.state === 'paused',
        reason: r.reason,
        stands: stands?.state ?? null,
        ...(about && stands?.why !== undefined ? { why: stands.why } : {}),
        ...(waits.some((wait) => taskEventWaitKinds.includes(wait.kind))
          ? { due: (yield* taskWaitStatus(r.projectId, waits)).state === 'ready' }
          : {}),
        // After a step that isn't a merge on its way (a tag, an approval, a merge held or stuck), it isn't on its way either: what
        // holds its errand is said of that step, never as this one's. Nor is one held for another of its task's pull requests.
        ...(held.has(r.id) || (!about && r.state === 'paused') ? { blocked: true } : {}),
        says: r.says,
        request: JSON.parse(r.request) as Readonly<Record<string, unknown>>,
        waits,
      } satisfies KeptMerge
      if (!mergeGoes(record)) held.add(r.id)
      if (r.asked === 1) kept.push(record)
    }
    return kept
  })

/** What a task or an errand still has to do, for a task's card. */
export const errandRecords = (of: { readonly taskId: string } | { readonly errandId: string }) =>
  Effect.map(keptSteps(of), (kept): ReadonlyArray<ErrandRecord> => kept)

/** The merges still kept of a pull request of a task's, its task's own that names no pull request yet included, oldest first. */
export const mergesKept = (pullRequest: string, ofTask: string) => keptSteps({ pullRequest, ofTask })

export class Errands extends Context.Service<
  Errands,
  {
    list(access: ToolAccess): Effect.Effect<string, ToolRefused>
    turn(access: ToolAccess): Effect.Effect<TurnWord, ToolRefused>
    keep(access: ToolAccess, messageId: string, steps: ReadonlyArray<ErrandStep>): Effect.Effect<string, ToolRefused>
    /**
     * Keeps an errand from a press of the person's in the window (Merge when checks pass), in `threadId`: the press is their
     * word, so its steps are taken by Althar itself as they come due, with no agent's turn. `pressId` is the press's own id,
     * so a press sent again adopts the errand it kept.
     */
    keepPressed(
      projectId: string,
      threadId: string,
      pressId: string,
      words: string,
      steps: ReadonlyArray<ErrandStep>,
    ): Effect.Effect<string, ToolRefused>
    /**
     * Calls an errand off from the runtime, with why, where it can't go on as asked: a press's merge whose checks failed, say.
     * `byPerson` where the person's own press called it off (Don't merge), which its line says plainly.
     */
    callOff(errandId: string, reason: string, byPerson?: boolean): Effect.Effect<void, ToolRefused>
    pause(access: ToolAccess, id: string, reason: string): Effect.Effect<string, ToolRefused>
    resume(access: ToolAccess, id: string, messageId: string): Effect.Effect<string, ToolRefused>
    cancel(access: ToolAccess, id: string, messageId: string): Effect.Effect<string, ToolRefused>
    /**
     * Says again, quietly and in the errand's own thread only, what a merge errand still has to merge: as a step for a task
     * finds its pull request, so the thread's merging line follows it from the task's name to its number.
     */
    retell(errandId: string, note: StepNote): Effect.Effect<void>
    /**
     * Says once what an open errand waits for that only the person can do (an approval their account gives on the host):
     * in its thread and its tasks', as its one reminder, so nothing says it again while it stays open.
     */
    tell(errandId: string, note: StepNote): Effect.Effect<void, ToolRefused>
    /**
     * Settles an open or held errand by what has become of its steps, read now (`errandOutcome.ts`), each with one line:
     * its `done` steps done already by someone else, and the errand done with them, or going on with its next step; or, with
     * the steps `left` from one that can't go on (`can`, what the person can do), closed; or, `left` without `can`, from the
     * one whose wait came while Althar couldn't watch for it, closed, for the person to ask for again. Nothing where it has
     * moved since its read (`revision`): resumed, held anew, or closed.
     */
    settle(
      errandId: string,
      closing: {
        readonly revision: number
        readonly done: ReadonlyArray<string>
        readonly happened: ReadonlyArray<Happened>
        readonly left:
          | { readonly steps: ReadonlyArray<SaidStep>; readonly happened: Happened; readonly can?: string | undefined }
          | undefined
      },
    ): Effect.Effect<void, ToolRefused>
    execute(tool: string, access: ToolAccess, action: AskedAction): Effect.Effect<string, ToolRefused>
    /**
     * The host was read as no longer set to do what was asked of it at `target`, so what it had only taken didn't land: asked
     * for again, it is asked anew rather than waited for.
     */
    letGo(projectId: string, tool: string, target: string): Effect.Effect<void, ToolRefused>
    /**
     * Whether the person's word for an action still stands, as execute checks
     * it before acting and again after its read: the turn is live, the message
     * is theirs in it, and no paused or called-off errand of that word holds
     * the action (by its tool and target and arguments, or, given, its task).
     * Their words, else refused. An action that waits for a lock checks again
     * once it holds it, before it writes anything.
     */
    stands(
      tool: string,
      access: ToolAccess,
      action: {
        readonly messageId: string | undefined
        readonly target: string
        readonly request: Readonly<Record<string, unknown>>
        readonly taskId?: string
      },
    ): Effect.Effect<string, ToolRefused>
    /** The shared news watch calls this even when a poll has no changes. No session or agent place is held. */
    remind(projectId: string): Effect.Effect<void, ToolRefused>
    /** Read the next step's task waits before the merge and release watchers run. */
    taskNews(projectId: string): Effect.Effect<TaskWaitNews, ToolRefused>
    /** Every poll change touching a target refreshes this clock; wake its thread separately for a fresh/terminal read. */
    news(id: string): Effect.Effect<void, ToolRefused>
  }
>()('@althar/runtime/Errands') {
  static readonly layer = Layer.effect(
    Errands,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const locks = makeKeyedLock()
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) =>
        Effect.provideContext(effect, context).pipe(
          Effect.catchCause((cause) => {
            const error = Option.getOrUndefined(Cause.findErrorOption(cause))
            return Effect.fail(
              error instanceof ToolRefused || error instanceof ActionNotPerformed
                ? refused(error.message)
                : error instanceof ConnectorFailed
                  ? refused(`The action’s answer is uncertain: ${error.message} It will be read back before another attempt.`)
                  : error === undefined
                    ? refused('Althar could not keep or read the errand. Try again, or tell the person.')
                    : toolRefusalOf(error, 'Althar could not keep or read the errand'),
            )
          }),
        )
      /** The same for a press of the person's, whose card says what came of it: what broke is the log's. */
      const pressed = <A, E>(effect: Effect.Effect<A, E, Store>) =>
        provide(
          Effect.catchCause(effect, (cause): Effect.Effect<never, E | ToolRefused> => {
            const error = Option.getOrUndefined(Cause.findErrorOption(cause))
            return error instanceof ToolRefused || error instanceof ActionNotPerformed || error instanceof ConnectorFailed
              ? Effect.failCause(cause)
              : Effect.andThen(Effect.logWarning('Could not keep a press’s errand', cause), Effect.fail(refused(personsWords(error))))
          }),
        )
      const turn = (access: ToolAccess) =>
        Effect.gen(function* () {
          const [row] = yield* sql<{ id: string; origin: TurnWord['origin'] }>`
        SELECT id, origin FROM turn_deliveries WHERE provider_session_id = ${access.sessionId}
          AND project_id = ${access.projectId} AND thread_id = ${access.threadId} AND state = 'delivered'
        ORDER BY requested_at DESC, rowid DESC LIMIT 1`
          if (row === undefined)
            return { turnId: null, origin: 'system' as const, byPerson: false, messages: [] as string[], socketMessages: [] as string[] }
          const messages = yield* sql<{ id: string }>`SELECT i.id FROM turn_delivery_inputs di JOIN user_inputs i ON i.id = di.user_input_id
        JOIN actors a ON a.id = i.author_actor_id WHERE di.delivery_id = ${row.id}
          AND i.sender_kind IN ('window', 'paired_device') AND a.kind = 'person'`
          const socketMessages = yield* sql<{ id: string }>`SELECT i.id FROM turn_delivery_inputs di
        JOIN user_inputs i ON i.id = di.user_input_id JOIN actors a ON a.id = i.author_actor_id
        WHERE di.delivery_id = ${row.id} AND i.sender_kind = 'socket' AND a.kind = 'person'`
          return {
            turnId: row.id,
            origin: row.origin,
            byPerson: row.origin === 'person' && messages.length > 0,
            messages: messages.map((i) => i.id),
            socketMessages: socketMessages.map((i) => i.id),
          }
        })
      const word = (access: ToolAccess, messageId: string) =>
        Effect.gen(function* () {
          const current = yield* turn(access)
          if (access.role === 'reviewer' || !current.byPerson || !current.messages.includes(messageId))
            return yield* refused(
              "This needs the person's message in this turn, from the window or a paired device. News and socket messages cannot give their word.",
            )
          const [input] = yield* sql<{ body: string }>`SELECT body FROM user_inputs WHERE id = ${messageId}`
          return input?.body ?? ''
        })
      const owned = (access: ToolAccess, id: string) =>
        Effect.gen(function* () {
          const [row] =
            yield* sql<ErrandRow>`SELECT * FROM errands WHERE id = ${id} AND project_id = ${access.projectId} AND thread_id = ${access.threadId}`
          if (row === undefined || access.role === 'reviewer') return yield* refused('This errand does not belong to this thread.')
          return row
        })
      const noteContent = (
        note: StepNote,
        errand?: { id: string; quiet: boolean; merges: ReadonlyArray<MergeLeft> },
      ): ItemContent<'notice'> => ({
        source: 'runtime',
        severity: 'info',
        title: note.title,
        description: null,
        ...(note.links.length === 0 ? {} : { links: note.links }),
        ...(note.details === undefined ? {} : { details: note.details }),
        ...(errand === undefined ? {} : { errand }),
      })
      /**
       * An errand's line, in its thread and its tasks'. In its own thread, one of an errand that only merges says what is left
       * to merge, so the thread can fold it into its merging line; `quiet` where it only says the errand moved on, not what
       * needs the person. Called off, nothing is left: the line stays, and the merging line lets go of it. Its tasks' threads,
       * which hold no merge card of their own, get it as a plain line, so what became of the merge stays there to read.
       */
      const say = (row: ErrandRow, line: string | StepNote, quiet = false, tasksToo = true) =>
        Effect.gen(function* () {
          const note: StepNote = typeof line === 'string' ? { title: line, links: [] } : line
          const steps = yield* sql<StepRow & { taskTitle: string | null }>`SELECT s.*, t.title AS task_title FROM errand_steps s
            LEFT JOIN tasks t ON t.id = s.task_id WHERE s.errand_id = ${row.id} ORDER BY s.position`
          const [now] = yield* sql<{ state: ErrandRow['state'] }>`SELECT state FROM errands WHERE id = ${row.id}`
          const merges = mergesLeft(
            steps.map((step) => ({
              step: said(step),
              done: step.state === 'done' || now?.state === 'cancelled',
              task: step.taskId === null ? null : { id: step.taskId, title: step.taskTitle },
            })),
          )
          const content = noteContent(note, merges === null ? undefined : { id: row.id, quiet, merges })
          yield* addItem({ projectId: row.projectId, threadId: row.threadId }, 'notice', content)
          if (!tasksToo) return
          const tasks = yield* sql<{ taskId: string; threadId: string }>`SELECT DISTINCT s.task_id, t.id AS thread_id FROM errand_steps s
        JOIN threads t ON t.task_id = s.task_id AND t.kind = 'task' WHERE s.errand_id = ${row.id}`
          for (const task of tasks) {
            if (task.threadId !== row.threadId)
              yield* addItem({ projectId: row.projectId, threadId: task.threadId }, 'notice', noteContent(note))
            yield* touchTask(task.taskId)
          }
        })
      const set = (
        row: ErrandRow,
        state: ErrandRow['state'],
        reason: string | null,
        // Only where the errand is held for a wait Althar cannot watch: its line says that in words, not the reason's.
        plain?: (left: ReadonlyArray<SaidStep>) => ReturnType<typeof unwatched>,
        // Its own line, said in place of the one its state says.
        line?: StepNote,
      ) =>
        sql.withTransaction(
          Effect.gen(function* () {
            const [last] = yield* sql<{
              sequence: number
            }>`SELECT coalesce(max(sequence), 0) AS sequence FROM user_inputs WHERE thread_id = ${row.threadId}`
            const revision = yield* change('errands', row.id, {
              state,
              reason,
              // Held anew, it reminds the person once more (`remind`).
              ...(state === 'paused' ? { pausedAfterSequence: last?.sequence ?? 0, remindedAt: null } : {}),
            })
            yield* fact({
              projectId: row.projectId,
              aggregateType: 'errand',
              aggregateId: row.id,
              revision,
              type: `errand.${state}`,
              actorId: instance.systemId,
              payload: { reason },
            })
            // The last step's note says the errand is done.
            // The person's line says what is left, and why in words they know; the reason itself stays on the errand, for the agents.
            const left = (yield* stepsOf(row.id)).filter((step) => step.state !== 'done').map(said)
            if (line !== undefined) yield* say(row, line)
            else if (state === 'paused') yield* say(row, heldNote(left, reason, plain?.(left)))
            else if (state === 'cancelled') yield* say(row, calledOffNote(left, reason, reason === CALLED_OFF))
          }),
        )
      const stepsOf = (id: string) => sql<StepRow>`SELECT * FROM errand_steps WHERE errand_id = ${id} ORDER BY position`
      const keep = (
        access: ToolAccess,
        messageId: string,
        askedSteps: ReadonlyArray<ErrandStep>,
        // A press's words, which are its own: the window's press is the person's word, with no message to read it from.
        pressed?: string,
      ) =>
        sql.withTransaction(
          Effect.gen(function* () {
            const words = pressed ?? (yield* word(access, messageId))
            const steps: ErrandStep[] = []
            for (const step of askedSteps) {
              if (step.taskId === undefined) {
                steps.push(step)
                continue
              }
              const task = yield* taskForWait(access.projectId, step.taskId)
              if (task === undefined) return yield* refused(`This project has no task ${step.taskId}. list_tasks shows them.`)
              steps.push({ ...step, taskId: task.id })
            }
            if (steps.length === 0 || new Set(steps.map((s) => s.key)).size !== steps.length)
              return yield* refused('An errand needs steps with distinct keys.')
            for (const step of steps) {
              if (step.target === '' || step.tool === '' || step.key === '' || step.waits.length === 0)
                return yield* refused('Each step needs a tool, target and what it waits on.')
              if (step.target.startsWith('task:')) {
                if (step.tool !== 'merge_pull_request' || step.taskId === undefined || step.head !== undefined || step.branch !== undefined)
                  return yield* refused(
                    'A task PR merge uses tool merge_pull_request, taskId, target task:<slug>, request {method?, now?}, and no head or branch.',
                  )
                const target = yield* taskForWait(access.projectId, step.target.slice(5))
                if (target?.id !== step.taskId) return yield* refused('The task target must name the same task as taskId.')
                if (
                  Object.keys(step.request).some((key) => key !== 'method' && key !== 'now') ||
                  (step.request.method !== undefined &&
                    (typeof step.request.method !== 'string' || !['merge', 'squash', 'rebase'].includes(step.request.method))) ||
                  (step.request.now !== undefined && typeof step.request.now !== 'boolean')
                )
                  return yield* refused('A task PR merge request is {method?: "merge" | "squash" | "rebase", now?: boolean}.')
                if (
                  step.waits.every((wait) => errandWaitKinds.includes(wait.kind)) &&
                  step.waits.some((wait) => wait.kind !== 'task_pull_request' && !taskEventWaitKinds.includes(wait.kind))
                )
                  return yield* refused('A task PR merge waits on task_pull_request, targeting that task’s slug.')
              }
              for (const wait of step.waits) {
                if (!errandWaitKinds.includes(wait.kind))
                  return yield* refused(`Althar cannot watch wait kind "${wait.kind}". Watched kinds: ${errandWaitKinds.join(', ')}.`)
                if (wait.target.trim() === '') return yield* refused('Each wait needs a nonempty target.')
                if (taskEventWaitKinds.includes(wait.kind)) {
                  const task = yield* taskForWait(access.projectId, wait.target)
                  if (task === undefined) return yield* refused(`This project has no task ${wait.target}. list_tasks shows them.`)
                  continue
                }
                if (wait.kind === 'task_pull_request' || wait.kind === 'task_merged') {
                  const task = yield* taskForWait(access.projectId, wait.target)
                  if (task === undefined || (step.taskId !== undefined && task.id !== step.taskId))
                    return yield* refused('The wait must name this step’s task in this project, by slug or id.')
                  if (wait.kind === 'task_pull_request' && (step.tool !== 'merge_pull_request' || !step.target.startsWith('task:')))
                    return yield* refused('task_pull_request watches a merge_pull_request step with target task:<slug>.')
                  if (wait.kind === 'task_merged' && step.tool !== 'push_tag')
                    return yield* refused('task_merged watches a push_tag step after the task’s merge.')
                }
                const kinds = releaseWaitKinds.get(step.tool)
                if (kinds !== undefined && !kinds.includes(wait.kind))
                  return yield* refused(`Althar cannot watch ${wait.kind} for ${step.tool}. Use: ${kinds.join(', ')}.`)
                if (['post-merge', 'run', 'draft'].includes(wait.kind) && kinds === undefined)
                  return yield* refused(`${wait.kind} watches a release step: push_tag, approve_release_run or publish_release.`)
              }
            }
            // A retry of keeping the same words and steps adopts the existing record.
            const id = `errand_${createHash('sha256')
              .update(stable([messageId, steps]))
              .digest('hex')}`
            const [existing] = yield* sql<{ id: string }>`SELECT id FROM errands WHERE id = ${id}`
            if (existing !== undefined) return id
            const at = yield* timestamp
            const row: ErrandRow = {
              id,
              projectId: access.projectId as ProjectId,
              threadId: access.threadId,
              messageId,
              words,
              state: 'open',
              reason: null,
            }
            yield* sql`INSERT INTO errands ${sql.insert({ ...row, createdAt: at, newsAt: at })}`
            for (const [index, step] of steps.entries())
              yield* sql`INSERT INTO errand_steps ${sql.insert({ errandId: id, projectId: access.projectId, stepKey: step.key, position: index + 1, tool: step.tool, taskId: step.taskId ?? null, target: step.target, says: step.says ?? null, head: step.head ?? null, targetBranch: step.branch ?? null, request: stable(step.request), waits: stable(step.waits), state: 'waiting' })}`
            yield* fact({
              projectId: row.projectId,
              aggregateType: 'errand',
              aggregateId: id,
              revision: 1,
              type: 'errand.kept',
              actorId: instance.systemId,
              payload: { messageId, steps },
            })
            const kept = keptNote(words, steps)
            // A press says what it keeps, not what the person said: they pressed it.
            yield* say(row, pressed === undefined ? kept : { title: kept.title, links: kept.links }, true)
            return id
          }),
        )
      const stands = (
        tool: string,
        access: ToolAccess,
        action: {
          readonly messageId: string | undefined
          readonly target: string
          readonly request: Readonly<Record<string, unknown>>
          readonly taskId?: string
        },
      ) =>
        Effect.gen(function* () {
          const current = yield* turn(access)
          if (current.turnId === null) return yield* refused('An asked-for tool runs only during a live turn.')
          if (action.messageId === undefined) return yield* refused("Name the person's message, or an errand and its step.")
          const words = yield* word(access, action.messageId)
          const taskId = action.taskId ?? null
          const [held] = yield* sql<{ id: string }>`SELECT e.id FROM errands e JOIN errand_steps s ON s.errand_id = e.id
            WHERE e.project_id = ${access.projectId} AND e.thread_id = ${access.threadId} AND e.message_id = ${action.messageId}
              AND e.state IN ('paused', 'cancelled') AND s.tool = ${tool}
              AND ((s.target = ${action.target} AND s.request = ${stable(action.request)}) OR (${taskId} IS NOT NULL AND s.task_id = ${taskId}))
            LIMIT 1`
          if (held !== undefined) return yield* refused('This word’s errand was paused or called off. The person needs to say so again.')
          return words
        })
      const execute = (tool: string, access: ToolAccess, action: AskedAction) => {
        // The same external intent shares a receipt across messages, sessions and errands.
        // Include a task revision or operation generation in request for an action that may legitimately recur.
        const base = `asked:${createHash('sha256')
          .update(stable([access.projectId, tool, action.target, action.head, action.branch, action.request]))
          .digest('hex')}`
        return locks.withLock(
          base,
          Effect.gen(function* () {
            // An intent that recurs keeps a receipt a time, keyed after the one before: `base`, then `base#<receipt>`.
            let key = base
            let errand: ErrandRow | undefined
            let step: StepRow | undefined
            const authorize = Effect.gen(function* () {
              if (action.errandId === undefined)
                return yield* stands(tool, access, { messageId: action.messageId, target: action.target, request: action.request })
              errand = yield* owned(access, action.errandId)
              // A press's errand is the person's word as it stands: Althar takes its steps itself, in no turn.
              if (!isPressed(errand)) {
                const current = yield* turn(access)
                if (current.turnId === null) return yield* refused('An asked-for tool runs only during a live turn.')
              }
              const steps = yield* stepsOf(errand.id)
              step = steps.find((s) => s.stepKey === action.step)
              if (
                step === undefined ||
                step.tool !== tool ||
                step.target !== action.target ||
                step.request !== stable(action.request) ||
                step.head !== (action.head ?? null) ||
                step.targetBranch !== (action.branch ?? null)
              )
                return yield* refused('This call does not match the recorded errand step, target, head and arguments.')
              if (errand.state !== 'open' && !(errand.state === 'done' && step.state === 'done'))
                return yield* refused(`This errand is ${errand.state}: ${errand.reason ?? errand.words}`)
              if (steps.some((s) => s.position < step!.position && s.state !== 'done'))
                return yield* refused('An earlier step still waits.')
              if (step.state !== 'done') {
                const status = yield* taskWaitStatus(access.projectId, waitsOf(step))
                if (status.state === 'unreachable') return yield* refused(status.reason)
                if (status.state === 'waiting') return yield* refused('This step still waits for its task. Nothing was changed.')
              }
              return errand.words
            })
            const words = yield* authorize
            let [receipt] = yield* sql<{
              id: string
              workItemId: string
              idempotencyKey: string
              state: string
              response: string | null
              createdAt: string
            }>`SELECT id, work_item_id, idempotency_key, state, response, created_at FROM mutation_receipts WHERE project_id = ${access.projectId} AND (idempotency_key = ${base} OR idempotency_key LIKE ${`${base}#%`}) ORDER BY created_at DESC, rowid DESC LIMIT 1`
            if (receipt !== undefined) key = receipt.idempotencyKey
            const finish = (answer: string, head: string | undefined) =>
              sql.withTransaction(
                Effect.gen(function* () {
                  const [kept] = yield* sql<{
                    id: string
                    saidAt: string | null
                  }>`SELECT id, said_at FROM mutation_receipts WHERE project_id = ${access.projectId} AND idempotency_key = ${key} AND state = 'confirmed' ORDER BY created_at DESC, rowid DESC LIMIT 1`
                  if (kept === undefined) return
                  const note = stepNote(tool, action.target, action.request, answer)
                  if (errand !== undefined && step !== undefined) {
                    yield* sql`UPDATE errand_steps SET state = 'done' WHERE errand_id = ${errand.id} AND step_key = ${step.stepKey}`
                    const next = (yield* stepsOf(errand.id)).find((s) => s.state !== 'done')
                    if (kept.saidAt === null) yield* say(errand, afterStep(note, next === undefined ? undefined : said(next)), true)
                    // As it stands now: the sweep may have found it done meanwhile, and said so (`settle`).
                    const [now] = yield* sql<{ state: ErrandRow['state'] }>`SELECT state FROM errands WHERE id = ${errand.id}`
                    if (now?.state === 'open' && next === undefined) {
                      yield* set(errand, 'done', null)
                      // Its last step's note said so; where that was said before, the errand ending still gets its line.
                      if (kept.saidAt !== null) yield* say(errand, 'Errand done', true)
                    }
                  } else if (kept.saidAt === null)
                    yield* addItem({ projectId: access.projectId as ProjectId, threadId: access.threadId }, 'notice', noteContent(note))
                  yield* change('mutation_receipts', kept.id, { saidAt: yield* timestamp })
                }),
              )
            const previous: unknown = JSON.parse(receipt?.response ?? 'null')
            const recurring = action.recurs === true && step?.state !== 'done' && errand?.state !== 'done' && receipt?.state === 'confirmed'
            if (receipt?.state === 'confirmed' && typeof previous === 'string' && !recurring) {
              const answer = previous
              const [kept] = yield* sql<{ request: string }>`SELECT request FROM mutation_receipts WHERE id = ${receipt.id}`
              const saved = JSON.parse(kept?.request ?? '{}') as { head?: string }
              yield* finish(answer, saved.head)
              return answer
            }
            if (step?.state === 'done' || errand?.state === 'done') return yield* refused('This step is done already.')
            // This callback must contact the authority, including when a previous call's answer was lost.
            const fresh = yield* receipt !== undefined &&
            receipt.state !== 'failed' &&
            receipt.state !== 'confirmed' &&
            action.readBack !== undefined
              ? action.readBack
              : action.read
            yield* authorize // A message or objection may have arrived during the read.
            if (fresh.state === 'objection') {
              if (errand !== undefined) yield* set(errand, 'paused', fresh.reason ?? 'A new objection needs the person’s word again.')
              return yield* refused(fresh.reason ?? 'A new objection needs the person’s word again.')
            }
            if (
              fresh.state === 'ended' ||
              fresh.pushedBy === 'other' ||
              (action.branch !== undefined && fresh.branch !== undefined && fresh.branch !== action.branch)
            ) {
              if (errand !== undefined) yield* set(errand, 'cancelled', fresh.reason ?? 'The target changed or someone else acted on it.')
              return yield* refused(fresh.reason ?? 'The target changed or someone else acted on it.')
            }
            if (action.branch !== undefined && fresh.branch === undefined)
              return yield* refused('This action binds a target branch. Its fresh read must return that branch; nothing was changed.')
            if (
              action.head !== undefined &&
              fresh.head !== action.head &&
              !(errand !== undefined && (fresh.pushedBy === 'lead' || fresh.pushedBy === 'althar'))
            )
              return yield* refused('The head moved. Read it again before asking for this action.')
            if (fresh.state === 'unknown' || fresh.state === 'waiting')
              return yield* refused(fresh.reason ?? 'This step still waits; nothing was changed.')
            if (recurring && receipt !== undefined) {
              const answer = fresh.answer ?? (typeof previous === 'string' ? previous : 'Already done.')
              if (fresh.state === 'done') {
                yield* finish(answer, fresh.head)
                return answer
              }
              // Done before, and not now: this is another time of it, with a receipt of its own.
              key = `${base}#${receipt.id}`
              receipt = undefined
            }
            const gone =
              receipt !== undefined &&
              action.landsWithin !== undefined &&
              (yield* Clock.currentTimeMillis) - Date.parse(receipt.createdAt) >= Duration.toMillis(action.landsWithin)
            if (receipt !== undefined && receipt.state !== 'failed' && fresh.state !== 'done' && fresh.state !== 'absent' && !gone)
              return yield* refused(
                'The earlier answer was lost. Read back whether it happened or is still in flight; it will not be acted on twice.',
              )
            if (receipt !== undefined)
              yield* sql.withTransaction(
                Effect.gen(function* () {
                  yield* change('mutation_receipts', receipt.id, {
                    state: fresh.state === 'done' ? 'confirmed' : 'failed',
                    saidAt: null,
                    response: fresh.state === 'done' ? JSON.stringify(fresh.answer ?? 'Already done.') : null,
                    confirmedAt: fresh.state === 'done' ? yield* timestamp : null,
                  })
                  yield* change('work_items', receipt.workItemId, {
                    state: fresh.state === 'done' ? 'done' : 'failed',
                    claimedByInstanceId: null,
                    leaseExpiresAt: null,
                    updatedAt: yield* timestamp,
                  })
                }),
              )
            // A step that did not go through says so, plainly, in a line: refused (nothing happened), or not known either way.
            const sayFailure = (error: unknown) =>
              Effect.gen(function* () {
                const message =
                  error instanceof ConnectorFailed || error instanceof ActionNotPerformed || error instanceof OutwardUncertain
                    ? error.message
                    : personsWords(error)
                const note = failedNote(
                  tool,
                  action.target,
                  action.request,
                  message,
                  !(error instanceof ActionNotPerformed),
                  step === undefined ? undefined : said(step),
                )
                if (errand !== undefined) yield* say(errand, note)
                else yield* addItem({ projectId: access.projectId as ProjectId, threadId: access.threadId }, 'notice', noteContent(note))
              }).pipe(Effect.catch(() => Effect.void))
            const answer =
              fresh.state === 'done' && receipt !== undefined
                ? (fresh.answer ?? 'Already done.')
                : yield* outward({
                    projectId: access.projectId as ProjectId,
                    subject: { type: errand === undefined ? 'user_input' : 'errand', id: errand?.id ?? action.messageId! },
                    target: action.target,
                    operation: tool,
                    key,
                    request: {
                      messageId: errand?.messageId ?? action.messageId,
                      words,
                      target: action.target,
                      head: fresh.head ?? null,
                      request: action.request,
                    },
                    retryable: false,
                    // Read again as its intent is recorded: a word called off, or a turn ended, since stops it before it is asked.
                    stands: Effect.asVoid(authorize),
                    perform:
                      fresh.state === 'done'
                        ? Effect.succeed(fresh.answer ?? 'Already done.')
                        : action
                            .act(fresh)
                            .pipe(
                              Effect.mapError((e) =>
                                e instanceof ActionNotPerformed
                                  ? e
                                  : new ConnectorFailed({ product: 'asked-for', reason: 'unreachable', message: e.message }),
                              ),
                            ),
                    confirmed: (value) => typeof value === 'string',
                    encode: (value) => value,
                    decode: (value) =>
                      typeof value === 'string'
                        ? value
                        : typeof value === 'object' &&
                            value !== null &&
                            'pending' in value &&
                            value.pending === true &&
                            'answer' in value &&
                            typeof value.answer === 'string'
                          ? { pending: true as const, answer: value.answer }
                          : undefined,
                  }).pipe(Effect.tapError((error) => (error instanceof ToolRefused ? Effect.void : sayFailure(error))))
            if (typeof answer !== 'string') {
              yield* sql.withTransaction(
                Effect.gen(function* () {
                  const [pending] = yield* sql<{
                    id: string
                    workItemId: string
                  }>`SELECT id, work_item_id FROM mutation_receipts WHERE project_id = ${access.projectId} AND idempotency_key = ${key} ORDER BY created_at DESC, rowid DESC LIMIT 1`
                  if (pending !== undefined) {
                    yield* change('mutation_receipts', pending.id, { state: 'uncertain', confirmedAt: null, saidAt: yield* timestamp })
                    yield* change('work_items', pending.workItemId, { state: 'uncertain', updatedAt: yield* timestamp })
                  }
                  const note = stepNote(tool, action.target, action.request, answer.answer)
                  // The host took it and lands it later: the errand moving on, which its merging line shows.
                  if (errand !== undefined) yield* say(errand, note, true)
                  else yield* addItem({ projectId: access.projectId as ProjectId, threadId: access.threadId }, 'notice', noteContent(note))
                }),
              )
              return answer.answer
            }
            yield* finish(answer, fresh.head)
            return answer
          }),
        )
      }
      return Errands.of({
        list: (access) =>
          provide(
            Effect.gen(function* () {
              const rows =
                yield* sql<ErrandRow>`SELECT * FROM errands WHERE project_id = ${access.projectId} AND thread_id = ${access.threadId} AND state IN ('open', 'paused') ORDER BY created_at, rowid`
              const records = []
              for (const row of rows) records.push({ ...row, steps: yield* stepsOf(row.id) })
              return JSON.stringify(records)
            }),
          ),
        turn: (access) => provide(turn(access)),
        keep: (access, message, steps) => provide(keep(access, message, steps)),
        keepPressed: (projectId, threadId, pressId, words, steps) =>
          pressed(keep({ role: 'coordinator', projectId, threadId, sessionId: '', taskId: null }, `${PRESSED}${pressId}`, steps, words)),
        callOff: (errandId, reason, byPerson = false) =>
          (byPerson ? pressed : provide)(
            Effect.gen(function* () {
              const [row] = yield* sql<ErrandRow>`SELECT * FROM errands WHERE id = ${errandId}`
              if (row === undefined || row.state === 'done' || row.state === 'cancelled') return
              yield* set(row, 'cancelled', byPerson ? CALLED_OFF : reason)
            }),
          ),
        retell: (errandId, note) =>
          provide(
            Effect.gen(function* () {
              const [row] = yield* sql<ErrandRow>`SELECT * FROM errands WHERE id = ${errandId}`
              if (row !== undefined) yield* say(row, note, true, false)
            }),
          ).pipe(Effect.orDie),
        tell: (errandId, note) =>
          provide(
            sql.withTransaction(
              Effect.gen(function* () {
                const [row] = yield* sql<ErrandRow>`SELECT * FROM errands WHERE id = ${errandId}`
                if (row?.state !== 'open') return
                yield* say(row, note)
                yield* change('errands', row.id, { remindedAt: yield* timestamp })
              }),
            ),
          ),
        settle: (errandId, closing) =>
          provide(
            sql.withTransaction(
              Effect.gen(function* () {
                const [row] = yield* sql<ErrandRow & { revision: number }>`SELECT * FROM errands WHERE id = ${errandId}`
                // What was read was read of where it stood: a hold, a resume or a close since is someone's, and stands.
                if ((row?.state !== 'paused' && row?.state !== 'open') || row.revision !== closing.revision) return
                // A step whose own call is under way, or whose answer was lost, since the read: that call finishes it.
                const waiting = (yield* stepsOf(row.id)).filter((step) => step.state !== 'done')
                const touched = closing.left === undefined ? closing.done.length : closing.done.length + 1
                for (const step of waiting.slice(0, touched)) if ((yield* stepReceipt(row.projectId, step)) !== undefined) return
                for (const key of closing.done)
                  yield* sql`UPDATE errand_steps SET state = 'done' WHERE errand_id = ${row.id} AND step_key = ${key}`
                const { left } = closing
                if (left?.can !== undefined) {
                  const note = endedNote(closing.happened, left.steps, left.happened, left.can)
                  return yield* set(row, 'cancelled', `It can’t go on: ${left.happened.said}. ${left.can}`, undefined, note)
                }
                if (left !== undefined) {
                  const note = settledNote(closing.happened, left)
                  return yield* set(
                    row,
                    'cancelled',
                    `What it waited for happened while Althar couldn’t watch for it: ${note.title}`,
                    undefined,
                    note,
                  )
                }
                const next = (yield* stepsOf(row.id)).find((step) => step.state !== 'done')
                if (next === undefined) return yield* set(row, 'done', null, undefined, settledNote(closing.happened))
                // Done already by someone else, its next step goes on as it was: said once, as those steps are done now.
                if (closing.done.length > 0) {
                  yield* say(row, progressNote(closing.happened, said(next)), true)
                  yield* change('errands', row.id, { newsAt: yield* timestamp })
                }
              }),
            ),
          ),
        pause: (access, id, reason) =>
          provide(
            Effect.gen(function* () {
              const row = yield* owned(access, id)
              if (row.state !== 'open') return `This errand is ${row.state}.`
              yield* set(row, 'paused', reason)
              return 'Paused the errand.'
            }),
          ),
        letGo: (projectId, tool, target) =>
          provide(
            sql.withTransaction(
              Effect.gen(function* () {
                const taken = yield* sql<{ id: string; workItemId: string; response: string | null }>`
                  SELECT id, work_item_id, response FROM mutation_receipts WHERE project_id = ${projectId} AND operation = ${tool}
                    AND lower(target) = ${target.toLowerCase()} AND state = 'uncertain'`
                for (const one of taken) {
                  // One whose answer was lost says nothing of having been taken: it is still to be read back.
                  const answered = JSON.parse(one.response ?? 'null') as { readonly pending?: unknown } | null
                  if (answered?.pending !== true) continue
                  yield* change('mutation_receipts', one.id, { state: 'failed', saidAt: null, response: null })
                  yield* change('work_items', one.workItemId, { state: 'failed', updatedAt: yield* timestamp })
                }
              }),
            ),
          ),
        resume: (access, id, messageId) =>
          provide(
            sql.withTransaction(
              Effect.gen(function* () {
                const words = yield* word(access, messageId)
                const row = yield* owned(access, id)
                if (row.state !== 'paused') return yield* refused('Only a paused errand can be resumed.')
                const [message] = yield* sql<{ sequence: number }>`SELECT sequence FROM user_inputs WHERE id = ${messageId}`
                if (message === undefined || message.sequence <= (row.pausedAfterSequence ?? 0))
                  return yield* refused('Resuming needs a fresh message after the objection, not the earlier word again.')
                const revision = yield* change('errands', id, {
                  state: 'open',
                  reason: null,
                  resumeMessageId: messageId,
                  resumeWords: words,
                  newsAt: yield* timestamp,
                })
                yield* fact({
                  projectId: row.projectId,
                  aggregateType: 'errand',
                  aggregateId: id,
                  revision,
                  type: 'errand.resumed',
                  actorId: instance.systemId,
                  payload: { messageId, words },
                })
                yield* say(row, resumedNote((yield* stepsOf(row.id)).filter((step) => step.state !== 'done').map(said)), true)
                return 'Resumed the errand on the person’s word.'
              }),
            ),
          ),
        cancel: (access, id, messageId) =>
          provide(
            Effect.gen(function* () {
              yield* word(access, messageId)
              const row = yield* owned(access, id)
              if (row.state === 'done' || row.state === 'cancelled') return `This errand is ${row.state}.`
              yield* set(row, 'cancelled', CALLED_OFF)
              return 'Called off the errand.'
            }),
          ),
        execute: (tool, access, action) => provide(execute(tool, access, action)),
        stands: (tool, access, action) => provide(stands(tool, access, action)),
        news: (id) =>
          provide(
            sql.withTransaction(
              Effect.gen(function* () {
                yield* change('errands', id, { newsAt: yield* timestamp })
              }),
            ),
          ),
        taskNews: (projectId) =>
          provide(
            sql.withTransaction(
              Effect.gen(function* () {
                const ready = new Set<string>()
                const wakes: Array<TaskWaitNews['wakes'][number]> = []
                const steps = yield* sql<ErrandRow & Pick<StepRow, 'stepKey' | 'tool' | 'request' | 'waits'>>`
                  SELECT e.*, s.step_key, s.tool, s.request, s.waits FROM errands e JOIN errand_steps s ON s.errand_id = e.id
                  WHERE e.project_id = ${projectId} AND e.state = 'open' AND s.state = 'waiting'
                    AND NOT EXISTS (SELECT 1 FROM errand_steps earlier WHERE earlier.errand_id = e.id
                      AND earlier.position < s.position AND earlier.state <> 'done')
                    AND EXISTS (SELECT 1 FROM json_each(s.waits) w
                      WHERE json_extract(w.value, '$.kind') IN ${sql.in(taskEventWaitKinds)})
                  ORDER BY e.created_at, e.rowid`
                for (const step of steps) {
                  const waits = waitsOf(step)
                  const status = yield* taskWaitStatus(projectId, waits)
                  if (status.state === 'unreachable') {
                    yield* set(step, 'paused', `${unreachableTaskWait} ${status.reason}`, () => ({
                      why: status.reason,
                      can: 'Ask again with a different wait.',
                    }))
                  }
                  if (status.state !== 'ready') continue
                  ready.add(`${step.id}/${step.stepKey}`)
                  // Merge and release tools keep their own wake and fresh reads for their other gates.
                  if (step.tool === 'merge_pull_request' || releaseWaitKinds.has(step.tool)) continue
                  if (!waits.every((wait) => taskEventWaitKinds.includes(wait.kind))) continue
                  if (!(yield* recordErrandWake(projectId, step.id, step.stepKey))) continue
                  yield* change('errands', step.id, { newsAt: yield* timestamp })
                  const request = JSON.parse(step.request) as Record<string, unknown>
                  wakes.push({
                    threadId: step.threadId,
                    body: `- Errand ${step.id}, step ${step.stepKey}: its waits are met. Take it now: ${step.tool} with ${JSON.stringify({ ...request, errand: step.id, step: step.stepKey })}.`,
                  })
                }
                return { ready, wakes }
              }),
            ),
          ),
        remind: (projectId) =>
          provide(
            sql.withTransaction(
              Effect.gen(function* () {
                const at = yield* timestamp
                const rows = yield* sql<
                  ErrandRow & { newsAt: string; remindedAt: string | null }
                >`SELECT * FROM errands WHERE project_id = ${projectId} AND state IN ('open', 'paused')`
                for (const row of rows) {
                  // Held, its hold's own line said why and what the person can do: nothing says it again.
                  if (row.state === 'paused') continue
                  const steps = (yield* stepsOf(row.id)).filter((s) => s.state !== 'done')
                  const unsupported = steps.flatMap((s) =>
                    (JSON.parse(s.waits) as Array<{ kind: string }>)
                      .filter((wait) => !errandWaitKinds.includes(wait.kind))
                      .map((wait) => wait.kind),
                  )
                  if (unsupported.length > 0) {
                    yield* set(
                      row,
                      'paused',
                      `${UNWATCHED_REASON} ${[...new Set(unsupported)].join(', ')}. Watched kinds: ${errandWaitKinds.join(', ')}. Keep this errand again with watched waits on the person’s fresh word.`,
                      (left) => unwatched(left, errandWaitKinds),
                    )
                    continue
                  }
                  const missing = steps.some((s) =>
                    (JSON.parse(s.waits) as Array<{ kind: string; since?: string }>).some(
                      (w) =>
                        w.kind === 'required-check-missing' && w.since !== undefined && Date.parse(at) - Date.parse(w.since) >= 3_600_000,
                    ),
                  )
                  // Said once while it stays open, and never again: a check it needs missing an hour, or nothing new for days.
                  // What it then becomes (done, closed, held) says itself, by its own line.
                  if (row.remindedAt !== null || (!missing && Date.parse(at) - Date.parse(row.newsAt) < QUIET_MS)) continue
                  const next = steps[0]
                  if (next !== undefined) {
                    const waits = waitsOf(next)
                    if (waits.some((wait) => taskEventWaitKinds.includes(wait.kind))) {
                      const status = yield* taskWaitStatus(projectId, waits)
                      if (
                        status.state === 'unreachable' ||
                        (status.state === 'ready' && waits.every((wait) => taskEventWaitKinds.includes(wait.kind)))
                      )
                        continue
                    }
                  }
                  yield* say(row, stillNote(false, null, steps.map(said), undefined, missing ? undefined : QUIET_WORDS))
                  yield* change('errands', row.id, { remindedAt: at })
                }
              }),
            ),
          ),
      })
    }),
  )
}
