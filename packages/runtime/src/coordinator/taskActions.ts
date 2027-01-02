import { codedError, shipsToOpen, workerName } from '@althar/contracts'
import type { ActorId, ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { Context, Duration, Effect, Layer, Option, Schema, SchemaTransformation } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { Busy } from '../workflow/busy/busy'
import { Changes } from '../workflow/changes/changes'
import type { Installs } from '../agents/installs/installs'
import type { Accounts } from '../agents/accounts/accounts'
import { Limits } from '../agents/accounts/limits'
import type { ModelFacts } from '../agents/models/modelFacts'
import type { Models } from '../agents/models/models'
import type { SignIns } from '../agents/accounts/signIns'
import { StepPick, stepOf } from '../workflow/plans/stepPick'
import { modelNamer, withEffort } from '../sessions/briefs/coordinatorNews'
import { type Preset, presetsIn } from '../agents/models/presets'
import { TITLES_FOLLOW_WORK } from '../agents/models/presetBrief'
import { isAgentOff } from '../agents/models/preferences'
import { type Agents, RuntimeConfig } from '../store/instance/config'
import { envelope } from '../store/records/envelope'
import { Errands } from '../connections/errands/errands'
import { CantMerge, ChangedSinceSeen, NoChangeToOpen, PushRefused, ShipRefused } from '../kit/errors/errors'
import { commitsOf } from '../kit/git/git'
import { Instance } from '../store/instance/instance'
import { answeredIn, keepWaitsIn, quickIn } from '../workspace/tasks/kinds'
import { MergeReviews } from '../workflow/reviews/mergeReviews'
import { Reviews } from '../workflow/reviews/reviews'
import { Shelves } from '../workflow/tasks/shelves'
import { taskShipRoute } from '../workflow/runs/shipRoute'
import { branchOnFirstWrite } from '../workspace/worktrees/firstWrite'
import { localRefusal, placementRefused } from '../workspace/workers/taskPlaces'
import { Projects } from '../workspace/projects/projects'
import { Plans } from '../workflow/plans/plans'
import type { PlanUsage } from '../agents/accounts/planUsage'
import { fact, timestamp } from '../store/records/records'
import { Runs } from '../workflow/runs/runs'
import { beforeFirstStep, type StuckAnswer, type StuckInfo } from '../workflow/runs/runRecords'
import { PlanParameters, type PlanStep, reviewOffTakesWord, type TaskEnd, type TaskEnding } from '../store/plans/parameters'
import { Sessions } from '../sessions/sessions'
import { teamLeadOf } from '../sessions/teamLead'
import { actionsOf, standingOf, Tasks } from '../workflow/tasks/tasks'
import { addItem, updateItem } from '../store/threads/threads'
import { touchTask } from '../store/threads/cards'
import { findBasesAgain } from '../workspace/worktrees/baseAgain'
import { defineTool, POOL } from '../store/tools/toolDefinition'
import { ToolServer, type ToolAccess } from '../agents/tools/toolServer'
import { ToolRefused } from '../kit/errors/toolErrors'
import { cancelWaitingTurn, upNextMove } from '../workflow/busy/upNextMoves'
import { blockersOf, stopWaiting, waitFor } from '../workspace/tasks/waits'
import { toolRefusalWords, words } from '../store/words/words'
import { refusalWords } from '../store/tools/toolRefusal'
import { whereaboutsOf } from '../store/plans/workerLookup'

/*
 * The coordinator and the leads steering a task as the person's buttons do
 * (DEV-184, ADR-086, ADR-097): stopping it or only its lead's turn, holding
 * its plan, restarting it, settling it as done, kept for later or discarded,
 * and the rest of what the window offers on a task (the Change card's push
 * and pull request, a stuck step's answers, skipping the review). Each does
 * what the person's own button does, through the same services, so what
 * applies where the task stands is decided once (`actionsOf`).
 *
 * Leads and the coordinator share these tools (ADR-097). A move acts at
 * once, in any turn, with a line in the caller's thread and in the task's
 * saying who made it, and why where the call says. What can't be
 * undone, accepting (merging here) and pushing a default branch, still acts
 * only on the person's own message in the turn (ADR-081, "The person's
 * word"); in another turn it is refused, and the person presses it
 * themselves. Discarding deletes nothing: the task's worktree and branch
 * stay, and its folder goes only as ADR-056's cleanup lets it.
 */

/**
 * Whether the caller's own thread says what it did to another task: the coordinator's does, as its record of the board; a
 * task lead's doesn't, as its chat shows only what is about its own task (its call is there already), and the other task's does.
 */
export const hearsOf = (access: { readonly role: string; readonly threadId: string }, task: { readonly threadId: string }) =>
  access.threadId !== task.threadId && access.role !== 'lead'

/** Which threads carry the line a task action leaves, for the words a tool answers with. */
export const threadsSaying = (access: { readonly role: string; readonly threadId: string }, task: { readonly threadId: string }) =>
  hearsOf(access, task) ? 'Both threads have a line saying so' : 'Its thread has a line saying so'

/**
 * What the coordinator can do to a task: the person's own buttons, by what
 * they do. Accepting a task without a pull request merges it here
 * (`merge_here`), and pushing what merged is its own step (`push_here`); a
 * stuck step's card is answered as its buttons do: accepted as it is or its
 * review skipped (`as_is`, `skip_review`), tried again on the agent it had
 * (`again`), or handed to another agent and model (`hand_on`).
 */
export const TaskMove = Schema.Literals([
  'stop',
  'stop_turn',
  'hold',
  'restart',
  'done',
  'keep',
  'discard',
  'merge_here',
  'push_here',
  'as_is',
  'skip_review',
  'again',
  'hand_on',
])
export type TaskMove = typeof TaskMove.Type

/** A repository's head as the coordinator read it: what merging it here goes up to. */
export interface HeadSeen {
  readonly repository: string
  readonly head: string
}

/**
 * A card asking the person to do one, as the coordinator's thread keeps it: open, done, declined, or no longer applying.
 * No longer made (ADR-097: moves act at once); kept so the cards threads already have still read and answer.
 */
export interface TaskAskContent {
  readonly taskId: string
  /** The task's own thread, where the card opens it. */
  readonly threadId: string
  readonly slug: string
  readonly title: string
  readonly move: TaskMove
  /** Why the coordinator asks, in a line: what it read that made it ask. */
  readonly why: string | null
  readonly state: 'open' | 'done' | 'declined' | 'moot'
  /** What became of it, once answered: what was done, or why there was nothing to do. */
  readonly said: string | null
  /** For merging here, and pushing what merged: the heads it merges up to, or where the branches it pushes stood, as the coordinator read them. */
  readonly heads?: ReadonlyArray<HeadSeen>
  /** For a stuck step: the call it answers, and the answer. */
  readonly attentionId?: string
  readonly answer?: StuckAnswer
  /** Where it goes, in a few words the card names: the branch it merges into, or the model a stuck step is handed to. */
  readonly to?: string
}

/** What a move needs beyond the task, from the coordinator's call or the card it left. */
interface MoveArgs {
  readonly heads?: ReadonlyArray<HeadSeen> | undefined
  /** When the card answered was made: a plan changed since isn't the one it asked to start. */
  readonly shownAt?: string | undefined
  readonly attentionId?: string | undefined
  readonly answer?: StuckAnswer | undefined
  /**
   * The person's word, checked again just before the move writes anything,
   * and once a merge or push holds its locks: a turn that ended, or an errand
   * of that word paused or called off meanwhile, stops it (Errands.stands).
   */
  readonly stands?: Effect.Effect<unknown, ToolRefused> | undefined
}

/** The tool each move done on the person's word is asked through, as errands name it. */
const TOOL_OF: Partial<Record<TaskMove, string>> = {
  done: 'accept_task',
  merge_here: 'accept_task',
  push_here: 'push_accepted_task',
  as_is: 'answer_stuck_step',
  skip_review: 'answer_stuck_step',
  again: 'answer_stuck_step',
  hand_on: 'answer_stuck_step',
}

/** Done, or nothing to do and why: the task already stands so, or the move doesn't apply where it stands. */
type Outcome = { readonly done: true; readonly said: string } | { readonly done: false; readonly said: string }

type Store =
  | SqlClient.SqlClient
  | Ledger
  | Instance
  | SecureRandom.SecureRandom
  | Tasks
  | Plans
  | Changes
  | Sessions
  | Runs
  | MergeReviews
  | Reviews
  | Projects
  | Errands
  | Busy
  | Agents
  | Models
  | Installs
  | ModelFacts
  | Limits
  | Accounts
  | PlanUsage
  | SignIns

/** What each move did, as a line says it of the task. */
const DID: Readonly<Record<TaskMove, (task: string) => string>> = {
  stop: (task) => `Stopped ${task}`,
  stop_turn: (task) => `Stopped the lead’s turn on ${task}`,
  hold: (task) => `Held ${task}`,
  restart: (task) => `Restarted ${task}`,
  done: (task) => `Marked ${task} done`,
  keep: (task) => `Kept ${task} for later`,
  discard: (task) => `Discarded ${task}`,
  merge_here: (task) => `Accepted ${task}, merging it here`,
  push_here: (task) => `Pushed what ${task} merged here`,
  as_is: (task) => `Accepted ${task} as it is`,
  skip_review: (task) => `Skipped the review of ${task}`,
  again: (task) => `Tried the stuck step of ${task} again`,
  hand_on: (task) => `Handed on the stuck step of ${task}`,
}

/** The same, in the task's own thread. */
const DID_HERE: Readonly<Record<TaskMove, string>> = {
  stop: 'stopped this task',
  stop_turn: 'stopped its lead’s turn',
  hold: 'held this task’s plan',
  restart: 'restarted this task',
  done: 'marked this task done',
  keep: 'kept this task for later',
  discard: 'discarded this task',
  merge_here: 'accepted this task, merging it here',
  push_here: 'pushed what this task merged here',
  as_is: 'accepted this task as it is',
  skip_review: 'skipped this task’s review',
  again: 'tried the stuck step again',
  hand_on: 'handed the stuck step on',
}

/** Why a task's branch can't be merged here, as the card's Accept says it (CantMerge). */
export const cantMerge = (slug: string, error: CantMerge) => {
  const into = error.into ?? 'its default branch'
  const files = error.files === undefined || error.files.length === 0 ? '' : ` (${error.files.join(', ')})`
  switch (error.why) {
    case 'pull_request':
      return `${slug} has a pull request for each repository: merge_pull_request merges it, and the task settles once it has.`
    case 'settled':
      return `${slug} is settled already.`
    case 'changed':
      return `${slug}’s branch isn’t at the head you read any more: read_task again, and tell the person what changed before merging what nobody saw.`
    case 'conflicts':
      return `${slug} conflicts with ${into}${files}. Its lead can resolve it: tell the person.`
    case 'resolving':
      return `${slug} conflicts with ${into}${files}, and its lead is resolving it: accept it again once it has.`
    case 'busy':
    case 'untracked':
      return `${into} is checked out in ${error.detail} with changes in the way${files}. The person commits or puts them aside first.`
    case 'submodule':
      return `A submodule the merge moves has changes in the way in ${error.detail}${files}.`
    case 'unreadable':
      return `Althar couldn’t read a checkout: ${error.detail}`
    case 'moved':
      return `${error.detail} moved while it merged: nothing was merged. Accept it again.`
    case 'missing':
      return `${slug} has no ${error.detail} here to merge into.`
    case 'nothing':
      return `${slug} has nothing to merge: its work is already in ${into}.`
    case 'astray':
      return `${error.change ?? 'Its pull request'} goes into ${error.detail} on its host, not ${into}, so its work would go nowhere. It is pointed at ${into} there first, then merged.`
  }
}

/** Why a push didn't go, as the card's Push says it (PushRefused). */
export const pushRefused = (error: PushRefused) =>
  error.why === 'behind'
    ? `${error.remote} has commits this Mac doesn’t: nothing was pushed, and nothing is forced. The person pulls first.`
    : `${error.remote} didn’t take the push (${error.why})${error.said === undefined ? '' : `: ${error.said}`}. Nothing is forced.`

/** Why a card's push isn't made: what merged here has commits the card didn't show, or it names none. */
export const pushMoved = (slug: string) =>
  `The branch ${slug} merged into here isn’t at a commit this card shows: nothing was pushed. Push it from the task’s card, which shows it as it is now.`

/** Why a card's restart isn't made: its task's plan is another than the one the card asked to start. */
export const planMoved = (slug: string) =>
  `${slug}’s plan changed since this card was made: nothing was started. Start it from the task’s card, which shows its plan as it is now.`

/** The person's words as a line quotes them: one line, and not too long. */
export const quoted = (words: string) => {
  const line = words.replace(/\s+/g, ' ').trim()
  return `“${line.length > 140 ? `${line.slice(0, 139)}…` : line}”`
}

/**
 * The person's latest message in the live turn, from the window or a paired
 * device, as the tool server read the turn (`Errands.turn`): their word for
 * what the coordinator or a lead works out from it. Undefined where the turn
 * has none: news, a lead or Althar started it, or a socket's message.
 */
export const personsWords = (access: ToolAccess) =>
  Effect.gen(function* () {
    if (access.role === 'reviewer' || access.byPerson !== true || access.turnId == null) return undefined
    const ids = access.messages ?? []
    if (ids.length === 0) return undefined
    const sql = yield* SqlClient.SqlClient
    const [message] = yield* sql<{ body: string }>`
      SELECT body FROM user_inputs WHERE id IN ${sql.in(ids)} ORDER BY sequence DESC LIMIT 1`
    return message?.body
  })

export class TaskActions extends Context.Service<
  TaskActions,
  {
    /** The person answers a card asking them to do a move: yes does it, as their press; no leaves the task as it is. */
    answer(itemId: string, yes: boolean, actorId: ActorId): Effect.Effect<void, unknown>
    /**
     * The person gives a task another preset's parts from its menu, as change_part's preset does (Make it a change): its
     * review, ending, worktree and shelf at once, said in its thread as theirs.
     */
    shape(taskId: string, preset: string, actorId: ActorId, word: boolean): Effect.Effect<void, unknown>
  }
>()('@althar/runtime/TaskActions') {
  static readonly layer: Layer.Layer<TaskActions, never, Store | Shelves | ToolServer | Agents | RuntimeConfig> = Layer.effect(
    TaskActions,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const tasks = yield* Tasks
      const plans = yield* Plans
      const changes = yield* Changes
      const sessions = yield* Sessions
      const runs = yield* Runs
      const shelves = yield* Shelves
      const mergeReviews = yield* MergeReviews
      const reviews = yield* Reviews
      const projects = yield* Projects
      const errands = yield* Errands
      const busy = yield* Busy
      // Its workers, for moving a task between the workspace and them.
      const runtimeConfig = yield* RuntimeConfig
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)

      /** A task of the project, by its slug or its id, with its thread and whether it is a change. */
      const taskOf = (projectId: string, reference: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [task] = yield* sql<{
            id: string
            slug: string
            title: string
            projectId: ProjectId
            threadId: string
            change: number
            pullOpen: number
            reviews: number
            answered: number
            /** A review draft it had, whatever became of it: one that never had one has nothing ever to post. */
            drafted: number
          }>`
            SELECT k.id, k.slug, k.title, k.project_id, t.id AS thread_id,
              CASE WHEN ${sql.unsafe(quickIn('k'))} OR EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review')
                THEN 0 ELSE 1 END AS change,
              ${sql.unsafe(keepWaitsIn('k'))} AS pull_open,
              EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review') AS reviews,
              ${sql.unsafe(answeredIn('k'))} AS answered,
              EXISTS (SELECT 1 FROM review_drafts r WHERE r.task_id = k.id) AS drafted
            FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.project_id = ${projectId} AND (k.id = ${reference} OR k.slug = ${reference})`
          return task === undefined
            ? yield* new ToolRefused({ message: `This project has no task ${reference}. list_tasks shows them.` })
            : task
        })

      type Task = Effect.Success<ReturnType<typeof taskOf>>

      /**
       * The task's repositories here that have no pull request, as its card's
       * Accept merges them: each with its branch's head now and the default
       * branch it goes into.
       */
      const hereOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql<{ slug: string; name: string; base: string; worktree: string }>`
            SELECT b.slug, b.display_name AS name, coalesce(w.toward, b.default_base_ref, w.base_ref) AS base, w.path AS worktree
            FROM folders w
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write' AND w.branched_at IS NOT NULL
              AND NOT EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL)
            ORDER BY b.created_at, b.rowid`
          return yield* Effect.forEach(rows, (row) =>
            Effect.map(commitsOf(row.worktree, ['HEAD']), ([head]) => ({ ...row, head: head ?? null })),
          )
        })

      /** The task's pull requests still open, with the head each was last seen at. */
      const openChangesOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const links = yield* sql<{ snapshot: string }>`
            SELECT snapshot FROM external_links WHERE task_id = ${taskId} AND kind = 'change' ORDER BY created_at`
          return links.flatMap((link) => {
            const seen = JSON.parse(link.snapshot) as { state?: string; url?: string; headSha?: string | null }
            return seen.state === 'open' && seen.url !== undefined ? [{ url: seen.url, head: seen.headSha ?? null }] : []
          })
        })

      /** Whether what the task's plan would do changed after `at`: proposed again, or changed; not held, placed in line or started. */
      const planChangedSince = (taskId: string, at: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [changed] = yield* sql<{ id: string }>`
            SELECT p.id FROM task_plans p JOIN record_events e ON e.aggregate_type = 'task_plan' AND e.aggregate_id = p.id
            WHERE p.task_id = ${taskId} AND e.occurred_at > ${at}
              AND e.type NOT IN ('task_plan.held', 'task_plan.starts_at_once', 'task_plan.accepted', 'task_plan.declined')
            LIMIT 1`
          return changed !== undefined
        })

      /** The task's open stuck call, as its card shows it, where it has one. */
      const stuckOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [call] = yield* sql<{ id: string; payload: string }>`
            SELECT id, payload FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' AND state = 'open'
            ORDER BY created_at DESC LIMIT 1`
          return call === undefined ? undefined : { id: call.id, info: JSON.parse(call.payload) as StuckInfo }
        })

      /**
       * Does a move, as the person's button does: what it did, or why there was
       * nothing to do. Read where it stands first, so a move that no longer
       * applies does nothing, as a second press does.
       */
      const perform = (task: Task, move: TaskMove, actorId: ActorId, args: MoveArgs = {}) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const standing = yield* standingOf(task.id)
          const can = actionsOf(standing)
          const said = (type: string) => envelope(type, { taskId: task.id }, undefined, actorId)
          const stands = args.stands ?? Effect.void
          const nothing = (why: string): Outcome => ({ done: false, said: why })
          const did = (what = `${DID[move](task.slug)}.`): Outcome => ({ done: true, said: what })
          switch (move) {
            case 'merge_here': {
              if (standing.state !== 'open') return nothing(`${task.slug} is settled already.`)
              // As the card's Accept: up to the heads read, all of its repositories or none, nothing pushed; merged, it settles.
              const merged = yield* changes.mergeHere(task.id, args.heads ?? [], stands).pipe(
                Effect.map((done) => ({ done })),
                Effect.catchIf(
                  (error): error is CantMerge => error instanceof CantMerge,
                  (error) => Effect.succeed({ cant: cantMerge(task.slug, error) }),
                ),
              )
              if ('cant' in merged) return nothing(merged.cant)
              const into = [...new Set(merged.done.map((one) => one.branch))].join(' and ')
              const settled = (yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.id}`)[0]?.state === 'done'
              return did(
                `Merged ${task.slug} into ${into || 'its default branch'} here${settled ? ', and it is done' : ''}. Nothing was pushed: push_accepted_task pushes it, when the person says so.`,
              )
            }
            case 'push_here': {
              const pushed = yield* changes.pushHere(task.id, stands, args.heads).pipe(
                Effect.map((done) => ({ done })),
                Effect.catchIf(
                  (error): error is ChangedSinceSeen => error instanceof ChangedSinceSeen,
                  () => Effect.succeed({ refused: pushMoved(task.slug) }),
                ),
                Effect.catchIf(
                  (error): error is PushRefused => error instanceof PushRefused,
                  (error) => Effect.succeed({ refused: pushRefused(error) }),
                ),
              )
              if ('refused' in pushed) return nothing(pushed.refused)
              if (pushed.done.length === 0)
                return nothing(`${task.slug} has nothing merged here to push, or its default branch follows no remote.`)
              return did(`Pushed ${pushed.done.map((one) => `${one.branch} to ${one.remote}`).join(' and ')}, for ${task.slug}.`)
            }
            case 'as_is':
            case 'skip_review':
            case 'again':
            case 'hand_on': {
              const call = yield* stuckOf(task.id)
              if (call === undefined || (args.attentionId !== undefined && call.id !== args.attentionId))
                return nothing(`${task.slug} has no stuck step waiting on the person any more.`)
              if (args.answer === undefined) return nothing(`Althar couldn’t tell what to answer ${task.slug}’s stuck step.`)
              yield* stands
              yield* runs.answerStuck({
                envelope: yield* envelope('attention.answer_stuck', { attentionId: call.id, answer: args.answer }, undefined, actorId),
                attentionId: call.id,
                answer: args.answer,
              })
              return did(
                move === 'as_is'
                  ? `Accepted ${task.slug} as it is: the task goes on without another review, and is ready.`
                  : move === 'skip_review'
                    ? `Skipped ${task.slug}’s review: the task goes on without it, and is ready.`
                    : move === 'again'
                      ? `${task.slug}’s ${call.info.step} step starts again on the agent it had.`
                      : `${task.slug}’s ${call.info.step} step goes to ${args.answer.kind === 'retry' ? [args.answer.agentId, args.answer.model].filter(Boolean).join(' on ') : 'another agent'}.`,
              )
            }
            case 'stop':
              if (!can.includes('stop')) return nothing(`${task.slug} isn’t running: there is nothing to stop.`)
              yield* tasks.stop({ envelope: yield* said('task.stop'), taskId: task.id })
              yield* changes.leadStopped({ taskId: task.id })
              return did(`Stopped ${task.slug}: its step is cut short and its agents stopped. Restarting carries it on.`)
            case 'stop_turn': {
              const lead = yield* sessions.running(task.threadId)
              if (Option.isNone(lead) || !lead.value.turnRunning) {
                // A turn Althar asked of it waits for a place, up next: let go, its words read with the lead's next turn.
                if ((yield* cancelWaitingTurn(busy, sessions, sql)(task.id)) > 0)
                  return did(
                    `Cancelled the turn ${task.slug}’s lead waited to take: it is out of Up next, and reads what it would have been told with its next turn.`,
                  )
                return nothing(`${task.slug}’s lead isn’t in a turn, nor waiting to take one: there is nothing to stop.`)
              }
              yield* changes.leadStopped({ threadId: task.threadId }, 'interrupted')
              yield* sessions.interrupt(task.threadId, 'task_stop')
              return did(`Stopped the lead’s turn on ${task.slug}: it waits for the next message.`)
            }
            case 'hold': {
              const [plan] = yield* sql<{ id: string; startsAt: string | null }>`
                SELECT id, starts_at FROM task_plans WHERE task_id = ${task.id} AND state = 'proposed' ORDER BY proposed_at DESC LIMIT 1`
              if (plan !== undefined) {
                if (plan.startsAt === null) return nothing(`${task.slug} is held already: it waits until it is started.`)
                yield* plans.hold(plan.id, actorId)
                return did(`Held ${task.slug}: its plan waits until it is started.`)
              }
              // Started, but its first step still waits for a free agent or its checkout: it leaves the line.
              const [started] = yield* sql<{ id: string }>`
                SELECT id FROM task_plans WHERE task_id = ${task.id} AND state = 'accepted' ORDER BY proposed_at DESC LIMIT 1`
              if (started !== undefined && (yield* plans.hold(started.id, actorId)))
                return did(`Held ${task.slug}: it is out of the line, and its plan waits until it is started.`)
              return nothing(
                can.includes('stop')
                  ? `${task.slug} has started: there is no plan to hold. Stop it instead.`
                  : `${task.slug} has no plan waiting to start.`,
              )
            }
            case 'restart': {
              // The plan is read before what changed it is: one changed in between isn't at the revision it starts at.
              const [plan] = yield* sql<{ id: string; revision: number }>`
                SELECT id, revision FROM task_plans WHERE task_id = ${task.id} AND state = 'proposed' ORDER BY proposed_at DESC LIMIT 1`
              if (args.shownAt !== undefined && (yield* planChangedSince(task.id, args.shownAt))) return nothing(planMoved(task.slug))
              if (standing.state === 'abandoned') {
                yield* tasks.reopen({ envelope: yield* said('task.reopen'), taskId: task.id })
                // Cut short when it was discarded, it carries on as a stopped one does.
                const again = yield* standingOf(task.id)
                if (actionsOf(again).includes('resume')) yield* tasks.resume({ envelope: yield* said('task.resume'), taskId: task.id })
                return did(`Restarted ${task.slug}: it is open again, on its worktree and branch.`)
              }
              if (can.includes('start')) {
                if (plan === undefined) return nothing(`${task.slug} has no plan waiting to start.`)
                const started = yield* args.shownAt === undefined
                  ? plans.start(plan.id, actorId)
                  : plans.startAsShown(plan.id, actorId, plan.revision)
                return started === null
                  ? nothing(`${task.slug}’s plan no longer stood to start.`)
                  : did(
                      started === 'waiting'
                        ? `Started ${task.slug}: it waits for a place among the agents at work.`
                        : `Started ${task.slug}.`,
                    )
              }
              if (!can.includes('resume'))
                return nothing(
                  standing.state === 'done'
                    ? `${task.slug} is settled. Writing to its lead opens it again.`
                    : `${task.slug} isn’t stopped, held or discarded: there is nothing to restart. Message its lead to change what it does.`,
                )
              yield* tasks.resume({ envelope: yield* said('task.resume'), taskId: task.id })
              return did(`Restarted ${task.slug}: it carries on from the step it was on, with its last lead.`)
            }
            case 'done': {
              if (standing.state === 'done') return nothing(`${task.slug} is done already: it is in Settled.`)
              if (standing.state === 'abandoned') return nothing(`${task.slug} is discarded: restart it first.`)
              // A review posted and answered since is finished as a quick task is; one with a draft settles as it is posted. One with
              // nothing drafted to post, as where its draft couldn't be saved (DEV-315), settles once its lead has finished.
              if (task.reviews === 1 && task.drafted === 1 && (task.answered !== 1 || standing.state !== 'open'))
                return nothing(
                  `${task.slug} reviews a pull request: it settles once its draft is posted, which the person does, or discards, on its draft. To set it aside, keep it for later instead.`,
                )
              // A change that built nothing, no commits and no pull request, has nothing to merge: Done settles it as its card's
              // does (Tasks.markDone), once its lead has finished. One that built something is done once it merges (DEV-328).
              if (task.change === 1 && !(yield* changes.nothingBuilt(task.id).pipe(Effect.orElseSucceed(() => false))))
                return nothing(
                  `${task.slug} is a change: it is done once its pull request merges. Merge it, or discard it to settle it without.`,
                )
              yield* stands
              return (yield* tasks.markDone({ envelope: yield* said('task.mark_done'), taskId: task.id }))
                ? did(`Marked ${task.slug} done: it is in Settled, and what it left running stops.`)
                : nothing(`${task.slug} can’t be marked done yet: it is still at work, or something on it waits on the person.`)
            }
            case 'keep': {
              // Any kind keeps, a prototype or a chat ending on its branch included, commits held for Ship too; one with its pull
              // request open waits on that.
              if (task.pullOpen === 1)
                return nothing(`${task.slug} has its pull request open: it waits on that, so there is nothing to keep.`)
              if (standing.state !== 'open') return nothing(`${task.slug} is settled already.`)
              return (yield* tasks.keep({ envelope: yield* said('task.keep'), taskId: task.id }))
                ? did(`Kept ${task.slug} for later: out of Needs you as it is, under Kept for later. Writing to it brings it back.`)
                : nothing(`${task.slug} is kept for later already.`)
            }
            case 'discard': {
              if (standing.state === 'abandoned') return nothing(`${task.slug} is discarded already.`)
              if (standing.state === 'done') {
                // Merged, with commits after its pull requests in none yet: discarding leaves those out, as its menu's Abandon does.
                const before = (yield* sql<{ revision: number }>`SELECT revision FROM tasks WHERE id = ${task.id}`)[0]?.revision
                yield* tasks.leaveOut({ envelope: yield* said('task.leave_out'), taskId: task.id })
                const after = (yield* sql<{ revision: number }>`SELECT revision FROM tasks WHERE id = ${task.id}`)[0]?.revision
                return before === after
                  ? nothing(`${task.slug} merged: it is done, and there is nothing to discard.`)
                  : did(`Left out the commits ${task.slug} made after its pull request: it stays merged, and they stay on its branch.`)
              }
              yield* tasks.abandon({ envelope: yield* said('task.abandon'), taskId: task.id })
              return did(
                `Discarded ${task.slug}: it is in Settled, its agents stopped, and its worktree and branch stay. Restarting opens it again.`,
              )
            }
          }
        })

      /** Why a move was made, where it didn't act on the person's word: after the line, as the agent said it. */
      const nonEmpty = (why: string | undefined): why is string => why !== undefined && why.trim() !== ''
      const becauseOf = (why: string | undefined) => (nonEmpty(why) ? `: ${why.trim().replace(/\.$/, '')}` : '')
      const whyOf = (input: unknown) =>
        typeof input === 'object' && input !== null && 'why' in input && typeof input.why === 'string' ? input.why : undefined

      /** A line in a thread, as Althar says what happened. */
      const line = (projectId: ProjectId, threadId: string, title: string) =>
        addItem({ projectId, threadId }, 'notice', { source: 'runtime', severity: 'info', title })

      /** What a card says, with what became of it. */
      const settle = (projectId: ProjectId, itemId: string, card: TaskAskContent, state: TaskAskContent['state'], said: string | null) =>
        updateItem(projectId, itemId, 'task_ask', { ...card, state, said } satisfies TaskAskContent)

      const Asked = Schema.Struct({ task: Schema.String, why: Schema.optional(Schema.String) })
      const Waiting = Schema.Struct({
        task: Schema.String,
        on: Schema.optional(Schema.Array(Schema.String)),
        stop: Schema.optional(Schema.Array(Schema.String)),
        why: Schema.optional(Schema.String),
      })
      const Settling = Schema.Struct({
        task: Schema.optional(Schema.String),
        how: Schema.Literals(['done', 'keep', 'discard']),
        why: Schema.optional(Schema.String),
      })
      const Stopping = Schema.Struct({
        task: Schema.String,
        turn: Schema.optional(Schema.Boolean),
        why: Schema.optional(Schema.String),
        into: Schema.optional(Schema.String),
      })

      /**
       * The person's words for a move that can't be undone, as merging takes
       * them (Errands): in a turn their own message started, the message the
       * coordinator names must be one of that turn's, from the window or a
       * paired device. Undefined in any other turn: news, a lead, Althar or a
       * socket started it, and a card asks the person instead.
       */
      const wordOf = (access: ToolAccess, message: string | undefined, task: Task, move: TaskMove) =>
        Effect.gen(function* () {
          const turn = yield* errands.turn(access)
          if (access.role === 'reviewer' || !turn.byPerson) return undefined
          if (message === undefined || !turn.messages.includes(message))
            return yield* new ToolRefused({
              message: "Name the person's message in this turn that asks it (message, from read_turn): this acts only on their own word.",
            })
          // As merge_pull_request's word: the turn live, and no errand of it paused or called off, now and again before it acts.
          const stands = errands.stands(TOOL_OF[move] ?? move, access, {
            messageId: message,
            target: task.slug,
            request: { move },
            taskId: task.id,
          })
          return { words: yield* stands, stands }
        })

      /** Who did a move, as the task's thread says it: the coordinator, or the lead of the task it came from. */
      const whoOf = (access: ToolAccess) =>
        Effect.gen(function* () {
          if (access.role !== 'lead' || access.taskId === null) return 'The coordinator'
          const sql = yield* SqlClient.SqlClient
          const [own] = yield* sql<{ title: string }>`SELECT title FROM tasks WHERE id = ${access.taskId}`
          return own === undefined ? 'Another task’s lead' : `The lead of “${own.title}”`
        })

      /** Who a move is recorded as done by: the coordinator, or Althar for a lead. */
      const actorOf = (access: ToolAccess) => (access.role === 'lead' ? instance.systemId : instance.coordinatorId)

      /** The task a call names, or, from a lead that names none, its own; the coordinator names one. */
      const named = (access: ToolAccess, reference: string | undefined) =>
        reference !== undefined && reference.trim() !== ''
          ? taskOf(access.projectId, reference)
          : access.role === 'lead' && access.taskId !== null
            ? taskOf(access.projectId, access.taskId)
            : Effect.fail(new ToolRefused({ message: 'Name the task, by its slug as list_tasks shows it.' }))

      /** Whether a task stands stopped: open, its latest run suspended, no agent on it. */
      const stoppedNow = (task: Task) =>
        Effect.map(
          standingOf(task.id),
          (standing) => (standing.state === 'open' || standing.state === 'draft') && standing.runState === 'suspended' && !standing.working,
        )

      /** What a lead may not do to its own task while it works on it: stopping or holding itself. Settling it is fine. */
      const OWN_REFUSED: ReadonlyArray<TaskMove> = ['stop', 'stop_turn', 'hold', 'restart']

      /**
       * A move asked of the coordinator or a lead: done at once, in any turn, with a line in the caller's thread and in the
       * task's (ADR-097), saying who made it and why. What can't be undone (`word`) acts only on the person's own message in
       * this turn, which the call names, and its lines quote it; in another turn nothing happens, and it says so.
       */
      const act = (
        access: ToolAccess,
        reference: string | Task,
        move: TaskMove,
        asked: {
          readonly message?: string | undefined
          readonly args?: MoveArgs
          readonly word?: true
          /** Why the coordinator or lead did it, said in both threads where it didn't act on the person's word. */
          readonly why?: string | undefined
          /** Stopping it, the task its work goes on in: its card then reads as folded into that one. */
          readonly into?: Task | undefined
        } = {},
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const task = typeof reference === 'string' ? yield* taskOf(access.projectId, reference) : reference
          const own = access.role === 'lead' && task.id === access.taskId
          if (own && OWN_REFUSED.includes(move))
            return yield* new ToolRefused({
              message: `${task.slug} is your own task: you can't stop, hold or restart it from inside. End your turn instead, and say why.`,
            })
          const args = asked.args ?? {}
          // What can't be undone names the person's message, as merging does: checked against the live turn, never taken on trust.
          const word = asked.word === true ? yield* wordOf(access, asked.message, task, move) : undefined
          if (asked.word === true && word === undefined)
            return yield* new ToolRefused({
              message: `This can't be undone, so it acts only on the person's own message in this turn, from the window or a paired device: nothing changed. Tell the person; they can do it from ${task.slug}'s card themselves, or ask you in a message.`,
            })
          // Only what acts on the person's word quotes them; any other move says who did it, and why (ADR-086).
          const words = word?.words
          // A lead discarding its own task: as its turn ends, as its agents stop then, so its word on it reaches the person.
          if (own && move === 'discard') {
            const standing = yield* standingOf(task.id)
            if (standing.state === 'abandoned') return 'It is discarded already.'
            if (standing.state === 'done') return 'It is done already: it is in Settled, so there is nothing to discard.'
            const actorId = actorOf(access)
            yield* Effect.forkDetach(
              Effect.gen(function* () {
                yield* sessions.untilIdle(task.threadId, Duration.minutes(2))
                yield* perform(task, move, actorId)
              }).pipe(
                provide,
                Effect.catchCause((cause) => Effect.logWarning('Could not discard a task its lead was told to', cause)),
              ),
            )
            return 'It is discarded as your turn ends: it moves to Settled, its agents stop, and its work stays on this computer. End your turn with a sentence saying so.'
          }
          const outcome = yield* perform(task, move, actorOf(access), { ...args, stands: word?.stands })
          const into = asked.into
          // Stopped already, a stop that says why, or where its work went, says so on its card: nothing else changes.
          const noted = !outcome.done && move === 'stop' && (nonEmpty(asked.why) || into !== undefined) && (yield* stoppedNow(task))
          if (!outcome.done && !noted) return `Nothing changed: ${outcome.said}`
          const as =
            words === undefined
              ? `${into === undefined ? '' : `, its work going on in “${into.title}”`}${becauseOf(asked.why)}`
              : `, as you asked: ${quoted(words)}`
          // Its lines and its record in one write: a line alone would say a move the board never reads.
          yield* sql.withTransaction(
            Effect.gen(function* () {
              if (!noted) {
                if (hearsOf(access, task)) yield* line(task.projectId, access.threadId, `${DID[move](`“${task.title}”`)}${as}`)
                yield* line(task.projectId, task.threadId, `${own ? 'Its lead' : yield* whoOf(access)} ${DID_HERE[move]}${as}`)
              }
              yield* fact({
                projectId: task.projectId,
                aggregateType: 'task',
                aggregateId: task.id,
                revision: (yield* sql<{ revision: number }>`SELECT revision FROM tasks WHERE id = ${task.id}`)[0]?.revision ?? 1,
                type: words === undefined ? 'task.moved' : 'task.moved_on_word',
                payload: {
                  move,
                  ...(words === undefined ? {} : { words }),
                  ...(nonEmpty(asked.why) ? { why: asked.why.trim() } : {}),
                  ...(into === undefined ? {} : { into: into.id }),
                  // Said of a task stopped already: a reason or a fold, never who stopped it.
                  ...(noted ? { noted: true } : {}),
                  by: access.role,
                  // The task whose lead did it, so its card can name that task.
                  ...(access.role === 'lead' && access.taskId !== null ? { from: access.taskId } : {}),
                },
                actorId: actorOf(access),
              })
            }),
          )
          if (noted)
            return `${task.slug} was stopped already: its card now says ${into === undefined ? 'why' : `its work went on in ${into.slug}`}.`
          return `${outcome.said} ${threadsSaying(access, task)}; say it in a sentence.`
        })

      const answer = (itemId: string, yes: boolean, actorId: ActorId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [item] = yield* sql<{ projectId: ProjectId; threadId: string; content: string; createdAt: string }>`
            SELECT project_id, thread_id, content, created_at FROM thread_items WHERE id = ${itemId} AND kind = 'task_ask'`
          if (item === undefined) return
          const card = JSON.parse(item.content) as TaskAskContent
          // Answered already, a second press is the first.
          if (card.state !== 'open') return
          const task = yield* taskOf(item.projectId, card.taskId).pipe(Effect.option)
          if (!yes || Option.isNone(task)) {
            // Settled and heard as one: settled alone, a second press would be the first, and the coordinator would never hear.
            yield* sql.withTransaction(
              Effect.gen(function* () {
                yield* settle(item.projectId, itemId, card, 'declined', null)
                yield* heard(item.projectId, card, 'declined', null, actorId)
              }),
            )
            return
          }
          const outcome = yield* perform(task.value, card.move, actorId, {
            // One that names no commit says none it may merge or push.
            heads: card.heads ?? [],
            shownAt: item.createdAt,
            attentionId: card.attentionId,
            answer: card.answer,
          })
          yield* sql.withTransaction(
            Effect.gen(function* () {
              yield* settle(item.projectId, itemId, card, outcome.done ? 'done' : 'moot', outcome.said)
              if (outcome.done)
                yield* line(task.value.projectId, task.value.threadId, `You ${DID_HERE[card.move]}, from the coordinator’s card.`)
              yield* heard(item.projectId, card, outcome.done ? 'done' : 'moot', outcome.said, actorId)
            }),
          )
        })

      /** What the person answered, kept for the coordinator to hear at its next turn. */
      const heard = (projectId: ProjectId, card: TaskAskContent, state: TaskAskContent['state'], said: string | null, actorId: ActorId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [task] = yield* sql<{ revision: number }>`SELECT revision FROM tasks WHERE id = ${card.taskId}`
          yield* fact({
            projectId,
            aggregateType: 'task',
            aggregateId: card.taskId,
            revision: task?.revision ?? 1,
            type: 'task.ask_answered',
            payload: { move: card.move, state, said },
            actorId,
          })
        })

      /** What a task action says where it fails other than by refusing: the window's words, else its own; nothing was done where it says why. */
      const failed = (error: unknown) => {
        const said = refusalWords(error)
        return said.startsWith('Althar could not do that') ? said : `Nothing was done: ${said}`
      }
      const task = { type: 'string', description: "The task's slug, as list_tasks shows it." }
      const message = { type: 'string', description: "The person's message in this turn that asks it, by its id from read_turn." }
      const why = {
        type: 'string',
        description: 'Why, in a few plain words, said after the line in both threads: "the person asked", or what is going wrong.',
      }

      const Accepting = Schema.Struct({
        task: Schema.String,
        head: Schema.optional(Schema.String),
        heads: Schema.optional(Schema.Array(Schema.Struct({ repository: Schema.String, head: Schema.String }))),
        message: Schema.optional(Schema.String),
        why: Schema.optional(Schema.String),
      })
      const Pushing = Schema.Struct({ task: Schema.String, message: Schema.optional(Schema.String), why: Schema.optional(Schema.String) })
      const Answering = Schema.Struct({
        task: Schema.String,
        answer: Schema.Literals(['as_is', 'skip_review', 'again', 'hand_on']),
        agent: Schema.optional(Schema.String),
        model: Schema.optional(Schema.String),
        effort: Schema.optional(Schema.String),
        message: Schema.optional(Schema.String),
        why: Schema.optional(Schema.String),
      })
      const commit = /^[0-9a-f]{7,64}$/

      /**
       * Accepting a task, as its card's Accept does: one that isn't a change is
       * marked done; one with no pull request merges here, up to the heads the
       * coordinator read, and settles. One whose work is all in pull requests
       * is merged with merge_pull_request, which settles it once it merges.
       */
      const accept = (access: ToolAccess, asked: typeof Accepting.Type) =>
        Effect.gen(function* () {
          const task = yield* taskOf(access.projectId, asked.task)
          if (task.change === 0) return yield* act(access, task, 'done', { message: asked.message, word: true })
          const open = yield* openChangesOf(task.id)
          const here = yield* hereOf(task.id)
          const viaPullRequest = open
            .map(
              (change) =>
                `${change.url}${change.head === null ? '' : ` (at ${change.head})`} merges with merge_pull_request, its link and that head, on the person’s message; the task settles as done once it has merged, with no settle_task after.`,
            )
            .join(' ')
          if (here.length === 0)
            return open.length > 0
              ? `Nothing changed: ${task.slug}’s work is in its pull request. ${viaPullRequest}`
              : `Nothing changed: ${task.slug} has no branch here with work to merge.`
          const unread = here.filter((repository) => repository.head === null)
          if (unread.length > 0)
            return yield* new ToolRefused({
              message: `Althar couldn’t read ${unread.map((one) => one.name).join(' and ')}’s branch for ${task.slug}: nothing can be merged.`,
            })
          const heads: ReadonlyArray<HeadSeen> =
            asked.heads ??
            (asked.head !== undefined && here.length === 1 && here[0] !== undefined ? [{ repository: here[0].slug, head: asked.head }] : [])
          const now = here.map((repository) => `${repository.slug} at ${repository.head}`).join(', ')
          if (heads.length === 0 || here.some((repository) => !heads.some((seen) => seen.repository === repository.slug)))
            return yield* new ToolRefused({
              message: `Name the head you read for each repository (head, or heads for several), so what is merged is what the person saw: ${task.slug} is at ${now} now. read_task shows it.`,
            })
          if (heads.some((seen) => !commit.test(seen.head)))
            return yield* new ToolRefused({ message: `A head is a commit’s hash: ${task.slug} is at ${now} now.` })
          const into = [...new Set(here.map((repository) => repository.base))].join(' and ')
          const answer = yield* act(access, task, 'merge_here', { message: asked.message, word: true, args: { heads } })
          return open.length > 0 ? `${answer} Its pull request is apart: ${viaPullRequest}` : `${answer} It merges into ${into}.`
        })

      /** The ways a stuck step's card offers to try again on the agent it had: none where the lead's own work went wrong, which it is told about instead. */
      const tellFirst: ReadonlyArray<StuckInfo['why']> = ['no_report', 'round_limit', 'stalled', 'looping', 'refused']

      /** Answering a task's stuck step, as its card's buttons do. */
      const answerStuck = (access: ToolAccess, asked: typeof Answering.Type) =>
        Effect.gen(function* () {
          const task = yield* taskOf(access.projectId, asked.task)
          const call = yield* stuckOf(task.id)
          if (call === undefined) return `Nothing changed: ${task.slug} has no stuck step waiting on the person.`
          const { info } = call
          const cant = (why: string) => new ToolRefused({ message: `${task.slug}’s stuck step is its ${info.step}: ${why}` })
          // As the card's buttons, at once: none of them can't be undone (ADR-097).
          const on = (move: TaskMove, answer: StuckAnswer) =>
            act(access, task, move, { args: { attentionId: call.id, answer }, why: asked.why })
          // A lead waiting on the person is answered by them, with the answer they give it; none of the card's other ways apply.
          if (info.why === 'waiting_on_person')
            return yield* cant('it waits for the person’s answer: they answer it in the task, and their answer starts it again.')
          switch (asked.answer) {
            case 'as_is':
            case 'skip_review':
              if (info.step !== 'review')
                return yield* cant(
                  'only a review’s card accepts it as it is or skips it. stop_task or settle_task settle the task instead.',
                )
              // The card's one button: Accept it as it is where the review ran out of rounds, else Skip the review.
              return yield* on(info.why === 'round_limit' ? 'as_is' : 'skip_review', { kind: 'abandon' })
            case 'again':
              if (info.step === 'publish') return yield* on('again', { kind: 'retry', agentId: 'althar' })
              if (info.agentId === null) return yield* cant('it had no agent to try again: hand it on to one (hand_on).')
              if (info.step !== 'review' && tellFirst.includes(info.why))
                return yield* cant(
                  'its card doesn’t offer trying the lead again, since its work went wrong: the person tells the lead what to do, or it is handed on.',
                )
              return yield* on('again', { kind: 'retry', agentId: info.agentId })
            case 'hand_on': {
              if (info.step === 'publish') return yield* cant('Althar opens the pull request itself: try it again instead.')
              if (asked.agent === undefined) return yield* cant('name the agent to hand it to (agent), and its model where it has several.')
              // The agent by its name or its id, and its model as list_models writes it or by the agent's id: refused here, not on a card.
              const handed = yield* stepOf(
                access.projectId,
                {
                  agent: asked.agent,
                  ...(asked.model === undefined ? {} : { model: asked.model }),
                  ...(asked.effort === undefined ? {} : { effort: asked.effort }),
                },
                undefined,
                true,
              )
              return yield* on('hand_on', {
                kind: 'retry',
                agentId: handed.agentId,
                ...(handed.model === null ? {} : { model: handed.model }),
                ...('effort' in handed ? { effort: handed.effort } : {}),
              })
            }
          }
        })

      /* ---- The rest of the window's buttons on a task, each as its button does (ADR-097, "Matching the window") ---- */

      // Where a button takes a why only to say it in the threads, one that isn't text is passed over (whyOf), never refused.
      const Pushed = Schema.Struct({
        task: Schema.optional(Schema.String),
        head: Schema.String,
        pull_request: Schema.optional(Schema.String),
        why: Schema.optional(Schema.Unknown),
      })
      const Named = Schema.Struct({ task: Schema.optional(Schema.String), why: Schema.optional(Schema.Unknown) })
      // Its route, where the person said one: as far as a push, or ready for review; merging stays the person's own Ship.
      const ShipAsked = Schema.Struct({
        task: Schema.optional(Schema.String),
        change: Schema.optional(Schema.String),
        review: Schema.optional(Schema.Boolean),
        far: Schema.optional(Schema.Literals(['push', 'ready'])),
        why: Schema.optional(Schema.Unknown),
      })
      const AfterMerge = Schema.Struct({
        task: Schema.optional(Schema.String),
        answer: Schema.Literals(['fix', 'leave']),
        why: Schema.optional(Schema.Unknown),
      })
      const NewChange = Schema.Struct({
        task: Schema.optional(Schema.String),
        name: Schema.String,
        branch: Schema.optional(Schema.String),
        on: Schema.optional(Schema.String),
        toward: Schema.optional(Schema.String),
        repository: Schema.optional(Schema.String),
        waits_for: Schema.optional(Schema.String),
        why: Schema.optional(Schema.String),
      })
      const ReviewAsked = Schema.Struct({
        task: Schema.optional(Schema.String),
        pull_request: Schema.Union([Schema.String, Schema.Number]),
        why: Schema.optional(Schema.String),
      })
      const PartAsked = Schema.Struct({
        task: Schema.optional(Schema.String),
        part: Schema.Union([
          Schema.Literals(['folder', 'checked_by', 'reviewing', 'output', 'access', 'shelf', 'ending', 'preset']),
          // The folder part as a session started before 0.13 still names it: read as the folder, never offered.
          Schema.Literal('workspace').pipe(
            Schema.decodeTo(
              Schema.Literal('folder'),
              SchemaTransformation.transform({ decode: () => 'folder' as const, encode: () => 'workspace' as const }),
            ),
          ),
        ]),
        name: Schema.optional(Schema.String),
        pull_request: Schema.optional(Schema.Union([Schema.String, Schema.Number])),
        to: Schema.optional(Schema.Literals(['worktree', 'checkout'])),
        /* Where it runs: the workspace, or one of its workers by name or id; and the model its lead starts on there. */
        runs_on: Schema.optional(Schema.String),
        model: Schema.optional(Schema.String),
        from_last_turn: Schema.optional(Schema.Boolean),
        toward: Schema.optional(Schema.NullOr(Schema.String)),
        shelf: Schema.optional(Schema.Literals(['scratch', 'board'])),
        /* Checked by, or the preset's reviewer override: null for none; otherwise the model and effort requested. */
        review: Schema.optional(Schema.NullOr(StepPick)),
        /* How it ends. */
        end: Schema.optional(Schema.Literals(['here', 'branch', 'draft', 'ready'])),
        /* Another preset's parts, all at once, by its name. */
        preset: Schema.optional(Schema.String),
        /* Ship it now, as the person asked: its review first where it has one, then up as it ends. */
        ship: Schema.optional(Schema.Boolean),
        why: Schema.optional(Schema.String),
      })
      const TowardAsked = Schema.Struct({
        task: Schema.optional(Schema.String),
        toward: Schema.NullOr(Schema.String),
        change: Schema.optional(Schema.String),
        why: Schema.optional(Schema.String),
      })
      const Branches = Schema.Struct({
        task: Schema.optional(Schema.String),
        heads: Schema.optional(Schema.Array(Schema.Struct({ repository: Schema.String, head: Schema.String }))),
        why: Schema.optional(Schema.Unknown),
      })
      const Conflicts = Schema.Struct({
        task: Schema.optional(Schema.String),
        now: Schema.optional(Schema.Boolean),
        automatically: Schema.optional(Schema.NullOr(Schema.Boolean)),
        why: Schema.optional(Schema.Unknown),
      })
      const Following = Schema.Struct({
        task: Schema.optional(Schema.String),
        pull_request: Schema.String,
        why: Schema.optional(Schema.Unknown),
      })

      /** A button's work on a task, said in both threads as a move is: what it did, from the call's own words. */
      const did = (access: ToolAccess, asked: unknown, task: Task, what: string, here: string) =>
        Effect.gen(function* () {
          const own = access.role === 'lead' && task.id === access.taskId
          const as = becauseOf(whyOf(asked))
          const sql = yield* SqlClient.SqlClient
          // Both threads say it, or neither.
          yield* sql.withTransaction(
            Effect.gen(function* () {
              if (hearsOf(access, task)) yield* line(task.projectId, access.threadId, `${what}${as}`)
              yield* line(task.projectId, task.threadId, `${own ? 'Its lead' : yield* whoOf(access)} ${here}${as}`)
            }),
          )
        })

      /**
       * A failure Changes or Runs said, in the words the window says it in (store/words/words.ts), passed on: a tagged error's own
       * message is empty. Anything else is Althar's. `begun`: something of the same call was done already.
       */
      const plainly = <A, R>(effect: Effect.Effect<A, unknown, R>, slug: string, begun = false) =>
        effect.pipe(
          Effect.catch((error) => {
            if (error instanceof ToolRefused) return Effect.fail(error)
            if (error instanceof PushRefused) return Effect.fail(new ToolRefused({ message: pushRefused(error) }))
            if (error instanceof CantMerge) return Effect.fail(new ToolRefused({ message: cantMerge(slug, error) }))
            const message = toolRefusalWords(error, slug, begun)
            return Effect.fail(message === undefined ? error : new ToolRefused({ message }))
          }),
        )

      /**
       * The changes of one call to a task, said as `plainly` does: refused after the first, never as if nothing had changed.
       * `did` says whether one changed anything, where it may not have.
       */
      const inTurn = (slug: string) => {
        let begun = false
        return <A, R>(effect: Effect.Effect<A, unknown, R>, did: (done: A) => boolean = () => true) =>
          Effect.suspend(() => plainly(effect, slug, begun)).pipe(
            Effect.tap((done) =>
              Effect.sync(() => {
                begun ||= did(done)
              }),
            ),
          )
      }
      type InTurn = ReturnType<typeof inTurn>

      const pushTask = (access: ToolAccess, asked: typeof Pushed.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          if (!commit.test(asked.head))
            return yield* new ToolRefused({ message: `head is a commit's hash, as read_task shows ${task.slug}'s branch at.` })
          const { change } = yield* plainly(changes.push(task.id, asked.head, asked.pull_request), task.slug)
          yield* did(access, asked, task, `Pushed “${task.title}” to its pull request`, 'pushed its commits to its pull request')
          return `Pushed ${task.slug}'s branch up to ${asked.head.slice(0, 7)} to ${change.url ?? 'its pull request'}: a plain push, nothing forced. ${threadsSaying(access, task)}.`
        })

      const skipReview = (access: ToolAccess, asked: typeof Named.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const said = yield* envelope('task.skip_review', { taskId: task.id }, undefined, actorOf(access))
          yield* plainly(runs.skipReview({ envelope: said, taskId: task.id }), task.slug)
          yield* did(access, asked, task, `Skipped the review of “${task.title}”`, 'skipped this task’s review')
          return `Skipped ${task.slug}'s review: it is ready once its lead is done, with no review. ${threadsSaying(access, task)}.`
        })

      const ReviewAfterMerge = Schema.Struct({
        task: Schema.optional(Schema.String),
        review: Schema.Literals(['review', 'none', 'project']),
        why: Schema.optional(Schema.String),
      })
      /** The person's explicit choice of review after a merge; task size never requests one. */
      const reviewAfterMerge = (access: ToolAccess, asked: typeof ReviewAfterMerge.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const review = asked.review === 'project' ? null : asked.review
          const now = yield* plainly(runs.setReviewAfterMerge({ taskId: task.id, review, actorId: actorOf(access) }), task.slug)
          const rule = { major: 'only blocking and major findings come back', all: 'any finding comes back', none: '' }
          const holds =
            review === null
              ? now.holds === 'none'
                ? 'the project’s rule requests no review after the merge'
                : `requested after-merge reviews follow the project’s rule: ${rule[now.holds]}`
              : now.holds === 'none'
                ? 'it isn’t reviewed after it merges'
                : `it is reviewed after it merges, and ${rule[now.holds]}`
          yield* did(
            access,
            asked,
            task,
            review === 'none'
              ? `No review after “${task.title}” merges`
              : review === 'review'
                ? `A review after “${task.title}” merges`
                : `“${task.title}”’s review after its merge goes by the project’s rule`,
            review === 'none'
              ? 'dropped its review after the merge'
              : review === 'review'
                ? 'kept a review after the merge'
                : 'left its review after the merge to the project’s rule',
          )
          return `${task.slug}: ${holds}. ${threadsSaying(access, task)}.`
        })

      /**
       * The route of a Ship an agent asks for, on the person's word: what they said of its review and how far, the rest the
       * task's own, as its card offers it. Never as far as a merge, which is the person's own Ship, or the coordinator's
       * merge on their word: one their default would merge goes as far as ready for review.
       */
      const agentRoute = (taskId: string, asked: { readonly review?: boolean | undefined; readonly far?: 'push' | 'ready' | undefined }) =>
        Effect.map(taskShipRoute(changes, taskId), (own) => ({
          // With no reviewer yet, its review is on: a reviewer the turn adds before it ships still reads it.
          review: asked.review ?? (own.route.review || !own.reviewable),
          far: asked.far ?? (own.route.far === 'merge' ? ('ready' as const) : own.route.far),
        }))

      /** How far a Ship goes, as an agent is told. */
      const FAR_SAID = {
        push: 'a push (a draft pull request stays a draft, a new one opens as one)',
        ready: 'ready for review (an open draft is marked ready, a new pull request opens ready)',
        merge: 'a merge, once the checks its target requires pass',
      } as const satisfies Record<'push' | 'ready' | 'merge', string>

      const shipTask = (access: ToolAccess, asked: typeof ShipAsked.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          // A Ship under way, with a route said: that Ship takes it, as the person's RouteShip does, from where it stands.
          if (asked.review !== undefined || asked.far !== undefined) {
            const said = yield* envelope(
              'task.route_ship',
              { taskId: task.id, review: asked.review ?? null, far: asked.far ?? null },
              undefined,
              actorOf(access),
            )
            const rerouted = yield* runs
              .routeShip({
                envelope: said,
                taskId: task.id,
                route: {
                  ...(asked.review === undefined ? {} : { review: asked.review }),
                  ...(asked.far === undefined ? {} : { far: asked.far }),
                },
              })
              .pipe(
                Effect.catchIf(
                  (error) => error instanceof ShipRefused && error.why === 'not_shipping',
                  () => Effect.succeed(undefined),
                ),
                (rerouting) => plainly(rerouting, task.slug),
              )
            if (rerouted !== undefined) {
              yield* did(access, asked, task, `Changed “${task.title}”’s Ship`, 'changed the route of its Ship')
              const review = asked.review === false && !rerouted.review ? ', without its review (one under way stops)' : ''
              return `Changed ${task.slug}’s Ship: it now goes as far as ${FAR_SAID[rerouted.far]}${review}. read_task shows where it stands. ${threadsSaying(access, task)}.`
            }
          }
          // Its own lead asks in its turn: it ships once that turn ends, with all the turn committed.
          const own = access.role === 'lead' && task.id === access.taskId
          const route = yield* agentRoute(task.id, asked)
          const said = yield* envelope('task.ship', { taskId: task.id, change: asked.change ?? null, route }, undefined, actorOf(access))
          yield* plainly(
            runs.ship({
              envelope: said,
              taskId: task.id,
              ...(own ? { afterTurn: true } : {}),
              ...(asked.change === undefined ? {} : { change: asked.change }),
              route,
            }),
            task.slug,
          )
          yield* did(access, asked, task, `Asked to ship “${task.title}”`, 'asked to ship this task')
          return `${own ? 'Althar ships this task once your turn ends' : `Shipping ${task.slug}`}: where its plan has a reviewer before the work ships, the review runs first, over everything since the last one, and the lead settles what it finds; then its commits go up, to the open pull request, or a new one after the last merged or closed. read_task shows where it stands. ${threadsSaying(access, task)}.`
        })

      /**
       * Starts another change in a task (a task is a conversation plus parts): its own branch and worktree, beside the others,
       * shipped and reviewed on its own. The task's thread marks it as a step in the work.
       */
      /*
       * A task's parts, changed by its lead or the coordinator when the task needs it (a task is a conversation plus parts,
       * "Changing parts"), each with a reason, as the person changes them from the parts row: add_part, change_part and
       * remove_part. Each does what that part's own move does; running an outside author's code is the person's word alone.
       */
      /*
       * A task's shape, changed either way on the person's word, at once (a task is a conversation plus parts; the person's
       * note of 12 November): its review put on, changed or taken off, how it ends, and another preset's parts all at once, on
       * any task, its lead's own included. Each goes through that part's own change, and is said in a line: a prototype made a
       * change gets its reviewer and its pull request ending in one move, and a change made a prototype again drops both,
       * back to its branch. Its lead stays, as change_lead changes it.
       */

      /** The task's latest plan, proposed or started, as its parameters say it. */
      const planOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [plan] = yield* sql<{ id: string; state: string; parameters: string }>`
            SELECT id, state, parameters FROM task_plans WHERE task_id = ${taskId} AND state IN ('proposed', 'accepted')
            ORDER BY proposed_at DESC LIMIT 1`
          if (plan === undefined) return undefined
          return { ...plan, parameters: yield* Schema.decodeUnknownEffect(Schema.fromJsonString(PlanParameters))(plan.parameters) }
        })

      /** Its plan, its lead and its reviewer; refused only where it has no plan, or no lead, to change. */
      const teamOf = (task: Task) =>
        Effect.gen(function* () {
          const plan = yield* planOf(task.id)
          if (plan === undefined)
            return yield* new ToolRefused({
              message: `${task.slug} has no plan yet: propose_plan plans it, with its review and its ending.`,
            })
          const plannedLead = plan.parameters.steps.find((step) => step.key === 'implement')
          if (plannedLead === undefined) return yield* new ToolRefused({ message: `${task.slug} has no lead in its plan.` })
          const lead =
            plan.state !== 'accepted'
              ? plannedLead
              : yield* teamLeadOf(
                  task.threadId,
                  plannedLead,
                  plan.parameters.leadChanged,
                  Option.getOrUndefined(yield* sessions.running(task.threadId)),
                )
          return { plan, lead, review: plan.parameters.steps.find((step) => step.key === 'review') }
        })

      /** A step as the plan keeps it: its agent, model and effort, where it has one. */
      const pickedStep = (picked: {
        readonly agentId: string
        readonly model: string | null
        readonly effort?: string | null | undefined
      }) => ({
        agentId: picked.agentId,
        model: picked.model,
        ...(picked.effort == null ? {} : { effort: picked.effort }),
      })

      /**
       * The reviewer a task takes where none is named: the one its plan had where that is another model than its lead's, else
       * the one the project's rules pick, another maker's than the lead's, with room. Undefined where none can review now.
       */
      const reviewerFor = (task: Task, lead: PlanStep, had: PlanStep | undefined) =>
        Effect.gen(function* () {
          // Not one the person has turned off since: the next free reviewer instead.
          if (had !== undefined && (had.agentId !== lead.agentId || had.model !== lead.model) && !(yield* isAgentOff(had.agentId)))
            return pickedStep(had)
          const free = yield* (yield* Limits)
            .free({ besides: [], projectId: task.projectId, other: { agentId: lead.agentId, model: lead.model } })
            .pipe(Effect.orElseSucceed(() => undefined))
          return free === undefined ? undefined : pickedStep({ agentId: free.agentId, model: free.model })
        })

      /** Who reviews it: the one picked, or as `reviewerFor` picks it; refused where none can. */
      const reviewerOf = (task: Task, team: Effect.Success<ReturnType<typeof teamOf>>, pick: typeof StepPick.Type | undefined) =>
        Effect.gen(function* () {
          const reviewer =
            pick === undefined ? yield* reviewerFor(task, team.lead, team.review) : yield* stepOf(task.projectId, pick, 'the review')
          if (reviewer === undefined)
            return yield* new ToolRefused({
              message: 'No agent can review it now: each is out of usage or signed out. Name one with review, or try once one is back.',
            })
          return pickedStep(reviewer)
        })
      type Reviewer = Effect.Success<ReturnType<typeof reviewerOf>>

      /** A preset's `agent/model`, as a step names them; `default` is the agent's own. */
      const presetPick = (named: string) => {
        const at = named.indexOf('/')
        const model = at < 0 ? null : named.slice(at + 1)
        return {
          agent: at < 0 ? named : named.slice(0, at),
          ...(model === null || model === '' || model === 'default' ? {} : { model }),
        }
      }

      /** What a part became, in a few words: its reviewer configured, and how it ends. */
      const endingWords = (end: TaskEnding | null) =>
        end === null
          ? 'ending on its branch, its repository on no code host Althar knows'
          : end === 'here'
            ? 'nothing going up until it ships'
            : end === 'none'
              ? 'ending with its branch'
              : end === 'ready'
                ? 'ending in a pull request ready for review'
                : 'ending in a draft pull request'

      /** The review of someone else's pull request reads that alone: it has no work of its own for a review of its own. */
      const readsTheirs = (task: Task) =>
        new ToolRefused({ message: `${task.slug} reviews someone else’s pull request: it has no work of its own to review.` })

      /**
       * Its review before it ships, as asked: put on, by who is `picked`, or taken off (null), one under way stopping and
       * nothing reading it after the merge either. What changed, in a few words each.
       */
      const reviewTo = (
        actorId: ActorId,
        task: Task,
        team: Effect.Success<ReturnType<typeof teamOf>>,
        picked: Reviewer | null,
        does: InTurn,
        atShip = false,
      ) =>
        Effect.gen(function* () {
          const { plan, review } = team
          if (picked === null) {
            const after = plan.parameters.reviewAfterMerge === true
            if (plan.state === 'accepted')
              yield* does(
                runs.skipReview({
                  envelope: yield* envelope('task.skip_review', { taskId: task.id }, undefined, actorId),
                  taskId: task.id,
                }),
              )
            if (after) yield* does(runs.reshape({ taskId: task.id, afterMerge: null, actorId }))
            const changed = yield* does(
              runs.changeTeam({
                taskId: task.id,
                steps: review === undefined ? [] : [{ ...review, skipped: true }],
                actorId,
              }),
            )
            return changed.review === undefined && !after ? [] : ['no review']
          }
          const step: PlanStep = { key: 'review', ...picked, skipped: false }
          const changed = yield* does(runs.changeTeam({ taskId: task.id, steps: [step], actorId, atShip }))
          if (changed.review === undefined) return []
          const when =
            changed.review.when === 'next_round'
              ? ', from its next round'
              : changed.review.when === 'next_ship'
                ? ', reading what ships next'
                : ''
          return [`reviewer set to ${withEffort(yield* modelNamer)(step)}${when}`]
        })

      /** Its review only once it merged (the fast lane's), by who is `picked`. */
      const reviewAfterMergeTo = (
        actorId: ActorId,
        task: Task,
        team: Effect.Success<ReturnType<typeof teamOf>>,
        picked: Reviewer,
        does: InTurn,
      ) =>
        Effect.gen(function* () {
          const { plan, review } = team
          const named = withEffort(yield* modelNamer)
          const step: PlanStep = { key: 'review', ...picked, skipped: true }
          if (plan.parameters.reviewAfterMerge === true && review !== undefined && named(review) === named(step)) return []
          // Save the requested timing before stopping a pass: its completion may publish immediately.
          yield* does(runs.reshape({ taskId: task.id, afterMerge: step, actorId }))
          // Nothing waits on it before the merge: one under way stops.
          if (plan.state === 'accepted')
            yield* does(
              runs.skipReview({ envelope: yield* envelope('task.skip_review', { taskId: task.id }, undefined, actorId), taskId: task.id }),
            )
          return [`review after merge set to ${named(step)}`]
        })

      /** Its pull requests that are open, and still drafts, marked ready on their host where it ends ready: their addresses. */
      const readied = (task: Task, end: TaskEnding | null, does: InTurn) =>
        Effect.gen(function* () {
          const marked = new Set<string>()
          if (end !== 'ready') return marked
          for (const one of yield* changes.readableOf(task.id)) {
            if (one.state !== 'open' || !one.draft) continue
            yield* does(changes.markReady(task.id, one.url))
            marked.add(one.url)
          }
          return marked
        })

      /**
       * How it ends, as asked, and what that does to a pull request it has open: marked ready where it ends ready (`marked`,
       * asked of its host before anything here changes). Where it ends with its branch or here (a change stepped back to
       * prototyping, say), it stays open as it is and nothing more goes to it until the task ends in a pull request again, when
       * the same one carries on: every part changes either way, on the same task, branch and pull request. Only `close`, its
       * pull request removed as a part, closes it (its branch stays, and reopen_pull_request opens it again). One ready already
       * stays so where it ends as a draft: no host Althar knows turns one back. Null: on its branch, as a project on no host
       * Althar knows ends. `chosen`: the person's own ending rather than the project's, which a preset saved from the task
       * keeps. What changed, in a few words each.
       */
      const endTo = (
        actorId: ActorId,
        task: Task,
        end: TaskEnding | null,
        marked: ReadonlySet<string>,
        does: InTurn,
        chosen: boolean,
        close = false,
      ) =>
        Effect.gen(function* () {
          const { was } = yield* does(runs.reshape({ taskId: task.id, end, chosen, actorId: actorId }))
          const said: Array<string> = was === end ? [] : [endingWords(end)]
          const open = (yield* changes.readableOf(task.id)).filter((one) => one.state === 'open')
          for (const one of open) {
            const name = `${one.words.short} ${one.words.prefix}${one.number}`
            if (marked.has(one.url)) {
              said.push(`${name} marked ready for review`)
            } else if ((end === 'none' || end === 'here') && close) {
              yield* does(changes.close(task.id, one.url, { deleteBranch: false }))
              said.push(`${name} closed, its branch staying`)
            } else if (end === 'none' || end === 'here') {
              if (was !== 'none' && was !== 'here')
                said.push(`${name} stays open as it is, and nothing more goes to it until it ends in a pull request again`)
            } else if (was === 'none' || was === 'here') said.push(`its work goes on in ${name} again`)
            else if (end === 'draft' && !one.draft) said.push(`${name} stays ready for review, and the next opens as a draft`)
          }
          return said
        })

      /**
       * How a task ends with a preset's parts: a copy's work stays here; a built-in preset's pull request is as the project
       * says, as a plan made from it ends: on its branch, with nothing going up, where no host Althar knows has it. The preset's
       * own ending is chosen (`follows` false), so a preset saved from the task keeps it; the project's is followed.
       */
      const presetEnd = (task: Task, preset: Preset) =>
        Effect.gen(function* () {
          const own = preset.parts.end as TaskEnd | undefined
          const follows = own === undefined || (preset.builtin && own !== 'none')
          const end: TaskEnding | null =
            preset.parts.folder === 'copy' && (own ?? 'none') === 'none'
              ? 'here'
              : follows
                ? yield* changes.endFor(task.projectId, task.id)
                : own
          return { end, follows }
        })

      /**
       * Whether a preset's parts would do to a task what only the person's word does, as their own window gives it and a socket
       * never does (MarkReady and SetReviewAfterMerge are theirs alone): mark an open draft pull request of its ready, stop the
       * review its run has before it ships, or drop the review it has after the merge.
       */
      const takesPersonsWord = (task: Task, preset: Preset, end: TaskEnding | null) =>
        Effect.gen(function* () {
          const open = (yield* changes.readableOf(task.id)).filter((one) => one.state === 'open')
          if (end === 'ready' && open.some((one) => one.draft)) return true
          const { plan } = yield* teamOf(task)
          return preset.parts.checked !== 'before' && reviewOffTakesWord(plan, preset.parts.checked === 'none')
        })

      /**
       * Another preset's parts, at once: where it works (a worktree with its branch where it works in a copy; Local or a
       * worktree as the preset says; one that works in a copy keeps the worktree it has, with its work), Checked by and when,
       * its ending (a built-in preset's pull request as the project's "How a task ends" says), and where it sits. Its lead
       * stays, and its brief: it is under way. What changed, in a few words each. Without the person's `word` (a socket's
       * ShapeTask), refused, before anything changes, where it would do what only their word does (`takesPersonsWord`).
       */
      const presetTo = (actorId: ActorId, task: Task, asked: string, reviewOverride?: typeof StepPick.Type | null, word = true) =>
        Effect.gen(function* () {
          const preset = (yield* presetsIn(task.projectId)).find(
            (one) => one.id === asked || one.name.toLowerCase() === asked.trim().toLowerCase(),
          )
          if (preset === undefined) return yield* new ToolRefused({ message: `There’s no preset “${asked}”. list_presets names them.` })
          const team = yield* teamOf(task)
          const { plan } = team
          // A review of someone's pull request is its own; work never becomes one.
          if ((preset.parts.reviews === true) !== (plan.parameters.reads === true))
            return yield* new ToolRefused({
              message:
                plan.parameters.reads === true
                  ? `${task.slug} reviews someone else’s pull request: to fix what it found here, add_part takes a worktree for it.`
                  : `Review a PR reads someone else’s pull request: add_review gives ${task.slug} one to review.`,
            })
          if (plan.parameters.reads === true) return yield* readsTheirs(task)
          const checked =
            reviewOverride === undefined
              ? preset.parts.checked
              : reviewOverride === null
                ? 'none'
                : preset.parts.checked === 'after'
                  ? 'after'
                  : 'before'
          // Who reviews it is settled before the task changes: one that can't is refused with no half of the preset on it.
          const reviewer =
            checked === 'none'
              ? null
              : yield* reviewerOf(
                  task,
                  team,
                  reviewOverride ?? (preset.parts.reviewer === null ? undefined : presetPick(preset.parts.reviewer)),
                )
          // Nor a preset that works Local, for a task on a worker: it moves to the workspace first.
          if (preset.parts.folder === 'local' && plan.state === 'accepted' && plan.parameters.worksIn !== 'checkout') {
            const onWorker = yield* localRefusal(task.id).pipe(Effect.provideService(RuntimeConfig, runtimeConfig))
            if (onWorker !== undefined) return yield* plainly(placementRefused(onWorker), task.slug)
          }
          // Asked by a socket, nothing changes where any of its parts would take the person's word.
          const { end, follows } = yield* presetEnd(task, preset)
          if (!word && (yield* takesPersonsWord(task, preset, end))) return yield* codedError({ _tag: 'PersonRequired', why: 'socket' })
          const said: Array<string> = []
          const does = inTurn(task.slug)
          // What its host must do comes first: where it can't, nothing here has changed.
          const marked = yield* readied(task, end, does)
          if (preset.parts.folder !== 'copy') {
            const made = yield* does(changes.exclusive(task.id, branchOnFirstWrite(task.id, [], true)), (branches) => branches.length > 0)
            if (made.length > 0) {
              yield* touchTask(task.id)
              said.push(`a worktree, on ${made.join(' and ')}`)
            }
            const local = plan.parameters.worksIn === 'checkout'
            if (plan.state === 'accepted' && local !== (preset.parts.folder === 'local')) {
              const to = preset.parts.folder === 'local' ? 'checkout' : 'worktree'
              const moved = yield* does(
                runs.move({
                  envelope: yield* envelope('task.move', { taskId: task.id, to }, undefined, actorId),
                  taskId: task.id,
                  to,
                }),
              )
              said.push(
                moved.kind === 'moved'
                  ? to === 'checkout'
                    ? 'Local'
                    : 'a worktree of its own'
                  : moved.kind === 'waits'
                    ? `${to === 'checkout' ? 'Local' : 'a worktree of its own'} once it can`
                    : 'Local once the person says whether to switch their checkout',
              )
            }
          }
          yield* does(runs.reshape({ taskId: task.id, smallChange: preset.id === 'builtin:small-change', actorId }))
          // Its ending set before its review changes: a review stopped ends its run, which sends the work up as the task ends then,
          // and never as it did.
          const ends = yield* endTo(actorId, task, end, marked, does, !follows)
          // A review the preset puts on reads the work at its next Ship, even where a pull request of it is open already: its lead
          // builds it now (a change stepped back from prototyping), and its review reads what it built.
          said.push(
            ...(reviewer !== null && checked === 'after'
              ? yield* reviewAfterMergeTo(actorId, task, team, reviewer, does)
              : yield* reviewTo(actorId, task, team, reviewer, does, true)),
            ...ends,
          )
          const shelf = preset.parts.shelf === 'scratch' ? 'scratch' : null
          const [sits] = yield* (yield* SqlClient.SqlClient)<{ shelf: string | null }>`SELECT shelf FROM tasks WHERE id = ${task.id}`
          if ((sits?.shelf ?? null) !== shelf) {
            yield* does(
              shelves.shelve({
                taskId: task.id,
                shelf,
                envelope: yield* envelope('task.shelve', { taskId: task.id, shelf }, undefined, actorId),
              }),
            )
            said.push(shelf === 'scratch' ? 'on Scratch' : 'on the board')
          }
          return { name: preset.name, said }
        })

      /** Ships a task as part of a change of its parts, where the person asked for it to go up now: as ship_task does. */
      const shipped = (access: ToolAccess, task: Task, why: string | undefined) =>
        shipTask(access, { task: task.slug, ...(why === undefined ? {} : { why }) })

      /** What comes next for a task whose parts changed: Ship, where what it built isn't up yet as it now ends. */
      const nextOf = (task: Task, own: boolean) =>
        Effect.gen(function* () {
          const plan = yield* planOf(task.id)
          const end = plan?.parameters.end
          const reviewed = plan?.parameters.steps.some((step) => step.key === 'review' && !step.skipped) === true
          // These candidates have no open pull request of their own; an open sibling does not hide their Ship.
          const commits = (yield* changes.unshipped(task.id).pipe(Effect.orElseSucceed(() => []))).reduce(
            (count, folder) => count + folder.commits.length,
            0,
          )
          const open = commits === 0 && (yield* changes.readableOf(task.id)).some((one) => one.state === 'open')
          if (!shipsToOpen({ end, open, commits }))
            return shipsToOpen({ end, open, commits: 1 }) ? ' Commit its work before Ship can open a pull request.' : ''
          const host = yield* changes.hostFor(task.projectId)
          if (host?.connected !== true)
            return host === null
              ? ' Set up the repository’s code host before opening its pull request.'
              : ` Connect ${host.name} before Ship can open its pull request.`
          return ` Ship ${reviewed ? 'runs its review, then opens' : 'opens'} its pull request: call ship_task (or pass ship) where the person asked for it to go up now${own ? ', and it ships once your turn ends' : ''}; else it waits for their Ship.`
        })

      /** A change of a task's shape said in its thread and the caller's, then what comes next, and Ship where asked. */
      const shapeSaid = (access: ToolAccess, task: Task, asked: typeof PartAsked.Type, did_: string, said: ReadonlyArray<string>) =>
        Effect.gen(function* () {
          const own = access.role === 'lead' && task.id === access.taskId
          const next = asked.ship === true ? '' : yield* nextOf(task, own)
          // Its parts changed already: a Ship refused says why, beside what changed, rather than as if nothing had.
          const shipping =
            asked.ship === true
              ? ` ${yield* shipped(access, task, asked.why).pipe(
                  Effect.catch((error) =>
                    Effect.succeed(
                      `It didn’t ship: ${error instanceof ToolRefused ? error.message : words(error, (agentId) => agentId).message}`,
                    ),
                  ),
                )}`
              : ''
          const titleReview = ` Review ${task.slug}'s current title, “${task.title}”, against what it does now. If it no longer fits, call rename_task; its open pull request follows by the project's naming. Keep it if it still fits.`
          if (said.length === 0) return `Nothing changed: ${task.slug} has those parts already.${titleReview}${next}${shipping}`
          const changed = `${did_}: ${said.join(', ')}`
          yield* did(access, asked, task, `${changed.charAt(0).toUpperCase()}${changed.slice(1)} on “${task.title}”`, changed)
          return `${task.slug}: ${changed}. ${threadsSaying(access, task)}.${titleReview}${next}${shipping}`
        })

      /** The ending a part's change asks for, as a plan keeps it. */
      const endingAsked = (asked: typeof PartAsked.Type, slug: string) =>
        asked.end === undefined
          ? Effect.fail(new ToolRefused({ message: `Say how ${slug} ends (end): here, branch, draft or ready.` }))
          : Effect.succeed<TaskEnding>(asked.end === 'branch' ? 'none' : asked.end)

      /** Checked by, how it ends, or another preset's parts, changed as asked (`shapeSaid`). */
      const shapeTo = (access: ToolAccess, asked: typeof PartAsked.Type, task: Task, removing: boolean) =>
        Effect.gen(function* () {
          switch (asked.part) {
            case 'checked_by': {
              const team = yield* teamOf(task)
              if (team.plan.parameters.reads === true) return yield* readsTheirs(task)
              const reviewer = removing || asked.review === null ? null : yield* reviewerOf(task, team, asked.review)
              return yield* shapeSaid(
                access,
                task,
                asked,
                'changed its parts',
                yield* reviewTo(actorOf(access), task, team, reviewer, inTurn(task.slug)),
              )
            }
            case 'ending': {
              const end = removing ? 'none' : yield* endingAsked(asked, task.slug)
              // The person asked for it: their choice, as an ending changed on the plan card is, which a preset saved keeps. Its
              // pull request removed as a part is closed; an ending changed keeps it open, for the task to carry on in.
              const does = inTurn(task.slug)
              const marked = yield* readied(task, end, does)
              const said = yield* endTo(actorOf(access), task, end, marked, does, true, removing)
              return yield* shapeSaid(access, task, asked, 'changed its parts', said)
            }
            default: {
              if (asked.preset === undefined || asked.preset.trim() === '')
                return yield* new ToolRefused({ message: 'Name the preset (preset), as list_presets names it.' })
              const { name, said } = yield* presetTo(actorOf(access), task, asked.preset, asked.review)
              return yield* shapeSaid(access, task, asked, `made it ${/^[aeiou]/i.test(name) ? 'an' : 'a'} ${name}`, said)
            }
          }
        })

      const prOf = (asked: typeof PartAsked.Type) =>
        asked.pull_request === undefined
          ? undefined
          : typeof asked.pull_request === 'number'
            ? `#${asked.pull_request}`
            : asked.pull_request.trim()

      const addPart = (access: ToolAccess, asked: typeof PartAsked.Type): Effect.Effect<string, unknown, Store> =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const pullRequest = prOf(asked)
          switch (asked.part) {
            case 'folder': {
              // A copy takes its branch where it stands, so nothing is lost on a detached head; one with its branch takes another
              // change, by name.
              const made = yield* changes.exclusive(task.id, branchOnFirstWrite(task.id, [], true))
              if (made.length > 0) {
                yield* touchTask(task.id)
                return `Took a worktree: ${task.slug}'s work is on ${made.join(' and ')} now.`
              }
              if (asked.name === undefined)
                return `${task.slug} has a worktree with its branch already: to start another change beside it, give it a name.`
              return yield* startChange(access, {
                task: asked.task,
                name: asked.name,
                ...(asked.why === undefined ? {} : { why: asked.why }),
              })
            }
            case 'reviewing':
              if (pullRequest === undefined) return yield* new ToolRefused({ message: 'Name the pull request it reviews: pull_request.' })
              return yield* addReview(access, { task: asked.task, pull_request: pullRequest })
            case 'output': {
              if (pullRequest === undefined) return yield* new ToolRefused({ message: 'Name the pull request it follows: pull_request.' })
              const done = yield* plainly(changes.attach({ taskId: task.id, pullRequest, actorId: actorOf(access) }), task.slug)
              // Its branch not based on that pull request's head, nothing is followed yet: starting from there is the person's word.
              if (done.kind === 'start')
                return `Nothing changed yet: ${task.slug}'s branch isn't based on ${done.name}'s head. Starting it from there ${done.own === 0 ? 'loses nothing: it has no commits of its own' : `keeps its ${done.own === 1 ? 'one commit' : `${done.own} commits`} of its own, on top of the head`}. Ask the person; once they agree, call attach_pull_request with start_from_head: true.`
              yield* touchTask(task.id)
              return `${task.slug} follows ${pullRequest} now, as a change of its own.`
            }
            case 'checked_by':
            case 'ending':
            case 'preset':
              return yield* shapeTo(access, asked, task, asked.part === 'checked_by' && asked.review === null)
            case 'access':
              return yield* new ToolRefused({
                message:
                  'Every task has its Access: running an outside author’s code is the person’s word alone (Run it). Suggest it to them.',
              })
            case 'shelf':
              return yield* changePart(access, asked)
          }
        })

      /**
       * Where a task runs, at any stage, by the worker's name as the person says it, or its id (store/plans/workerLookup.ts): a plan not
       * begun yet, counting down or held, is placed as its card's Runs on places it (Plans.place), a held one staying held;
       * a task under way moves between the workspace and its workers (workspace/workers/taskPlaces.ts).
       */
      const runsOn = (access: ToolAccess, asked: unknown, task: Task, where: string, model: string | undefined, fromLastTurn: boolean) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [project] = yield* sql<{ name: string }>`SELECT name FROM projects WHERE id = ${task.projectId}`
          const place = whereaboutsOf(runtimeConfig.workers, task.projectId, where, project?.name ?? 'this project')
          if (place.kind === 'refused') return yield* new ToolRefused({ message: place.message })
          const placeName =
            place.kind === 'workspace' ? 'the workspace' : place.kind === 'any' ? 'any free worker' : workerName(place.worker)
          const [plan] = yield* sql<{ id: string; state: string; startsAt: string | null }>`
            SELECT id, state, starts_at FROM task_plans WHERE task_id = ${task.id} AND state IN ('proposed', 'accepted')
            ORDER BY proposed_at DESC, rowid DESC LIMIT 1`
          if (plan === undefined)
            return yield* new ToolRefused({
              message: `${task.slug} has no plan yet: propose_plan with runs_on plans it to run there.`,
            })
          if (plan.state === 'proposed') {
            const runsOnId = place.kind === 'workspace' ? null : place.kind === 'any' ? 'auto' : place.worker.workerId
            const heldNow = yield* plainly(plans.place(plan.id, runsOnId, actorOf(access)), task.slug)
            const problem = yield* plainly(plans.problem(plan.id), task.slug)
            yield* did(access, asked, task, `Placed “${task.title}” on ${placeName}`, `placed this task on ${placeName}`)
            const lead = model === undefined ? '' : ' Its lead stays as planned: change_lead changes its model before it starts.'
            if (plan.startsAt === null)
              return `${task.slug} runs on ${placeName} once it starts; it stays held until the person starts it.${problem === undefined ? '' : ` It can’t start there as it stands: ${problem}`}${lead}`
            return heldNow
              ? `${task.slug} is placed on ${placeName}, which can’t take it now, so it is held for the person rather than starting: ${problem ?? 'its card says why.'}${lead}`
              : `${task.slug} runs on ${placeName} when its countdown ends.${lead}`
          }
          // Started here, its first step still waiting for room or its checkout: it starts on the worker now, as its card's
          // Runs on starts it (Plans.place), checked as a start is.
          const [accepted] = yield* sql<{ parameters: string }>`SELECT parameters FROM task_plans WHERE id = ${plan.id}`
          const waitsHere = (JSON.parse(accepted?.parameters ?? '{}') as { workerId?: string }).workerId === undefined
          if (place.kind !== 'workspace' && waitsHere && (yield* beforeFirstStep(task.id))) {
            const to = place.kind === 'any' ? 'auto' : place.worker.workerId
            yield* plainly(plans.place(plan.id, to, actorOf(access), undefined, model === undefined ? undefined : { model }), task.slug)
            yield* did(access, asked, task, `Placed “${task.title}” on ${placeName}`, `placed this task on ${placeName}`)
            return `${task.slug} hadn’t begun here: it goes to ${placeName} now, and starts there once it has room.`
          }
          if (place.kind === 'any')
            return yield* new ToolRefused({
              message: `${task.slug} has started: it moves to a worker by its name, or to the workspace, not to any free one.`,
            })
          const to = place.kind === 'workspace' ? 'workspace' : place.worker.workerId
          const placed = yield* plainly(
            runs.place({
              envelope: yield* envelope('task.place', { taskId: task.id, to }, undefined, actorOf(access)),
              taskId: task.id,
              to,
              ...(model === undefined ? {} : { lead: { model } }),
              ...(fromLastTurn ? { fromLastTurn: true } : {}),
            }),
            task.slug,
          )
          return placed.kind === 'placed'
            ? `${task.slug}: ${placed.said}`
            : placed.kind === 'waits'
              ? `${task.slug} ${placed.why.charAt(0).toLowerCase()}${placed.why.slice(1)}`
              : `${task.slug} runs there already.`
        })

      const changePart = (access: ToolAccess, asked: typeof PartAsked.Type): Effect.Effect<string, unknown, Store> =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          switch (asked.part) {
            case 'folder': {
              if (asked.toward !== undefined) return yield* workToward(access, { task: asked.task, toward: asked.toward })
              if (asked.runs_on !== undefined)
                return yield* runsOn(access, asked, task, asked.runs_on, asked.model, asked.from_last_turn === true)
              if (asked.to === undefined)
                return yield* new ToolRefused({
                  message:
                    'Say where it moves (to: worktree or checkout; runs_on: the workspace or a worker), or what it works toward (toward).',
                })
              const moved = yield* plainly(
                runs.move({
                  envelope: yield* envelope('task.move', { taskId: task.id, to: asked.to }, undefined, actorOf(access)),
                  taskId: task.id,
                  to: asked.to,
                }),
                task.slug,
              )
              return moved.kind === 'moved'
                ? `${task.slug} works ${asked.to === 'checkout' ? 'Local, in the person’s checkout' : 'in a worktree of its own'} now; its lead starts afresh there.`
                : moved.kind === 'waits'
                  ? `${task.slug} moves once it can: ${moved.why}`
                  : `The person’s checkout is on ${moved.ask.branch === null ? 'a commit of theirs, on no branch' : `${moved.ask.branch}, a branch of theirs`}: they answer from the task's header whether to switch it.`
            }
            case 'shelf': {
              const shelf = asked.shelf === 'scratch' ? 'scratch' : null
              yield* plainly(
                shelves.shelve({
                  taskId: task.id,
                  shelf,
                  envelope: yield* envelope('task.shelve', { taskId: task.id, shelf }, undefined, actorOf(access)),
                }),
                task.slug,
              )
              return shelf === 'scratch' ? `${task.slug} is on Scratch now.` : `${task.slug} is on the board now.`
            }
            case 'checked_by':
            case 'ending':
            case 'preset':
              return yield* shapeTo(access, asked, task, asked.part === 'checked_by' && asked.review === null)
            case 'access':
              return yield* new ToolRefused({
                message: 'Running an outside author’s code is the person’s word alone (Run it). Suggest it to them.',
              })
            default:
              return yield* addPart(access, asked)
          }
        })

      const removePart = (access: ToolAccess, asked: typeof PartAsked.Type): Effect.Effect<string, unknown, Store> =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const pullRequest = prOf(asked)
          switch (asked.part) {
            case 'output':
              if (pullRequest === undefined) return yield* new ToolRefused({ message: 'Name the pull request: pull_request.' })
              return yield* stopFollowing(access, { task: asked.task, pull_request: pullRequest })
            case 'checked_by':
            case 'ending':
              // Its review off, one under way stopping; or its pull request dropped, back to its branch.
              return yield* shapeTo(access, asked, task, true)
            case 'preset':
              return yield* changePart(access, asked)
            case 'reviewing': {
              const sql = yield* SqlClient.SqlClient
              const [waiting] = yield* sql<{ id: string }>`
                SELECT id FROM review_drafts WHERE task_id = ${task.id} AND state IN ('pending', 'failed') LIMIT 1`
              // A draft never posted would be lost: the person says.
              if (waiting !== undefined)
                return yield* new ToolRefused({
                  message: `${task.slug}'s draft review was never posted: removing it would lose it. Ask the person to post or discard it first.`,
                })
              yield* sql`UPDATE folders SET state = 'cleaned', cleaned_at = ${yield* timestamp}, revision = revision + 1
                WHERE task_id = ${task.id} AND reviewing IS NOT NULL AND access = 'read'
                  AND (${pullRequest ?? null} IS NULL OR reviewing LIKE ${`%${pullRequest?.replace(/^#/, '/') ?? ''}`})`
              yield* touchTask(task.id)
              return `${task.slug} reviews that pull request no more: its thread, and any posted review, stay.`
            }
            case 'folder': {
              // A change named: its folder goes, its branch stays (Drop it). The task's only worktree: it moves down to a copy.
              if (asked.name !== undefined) {
                yield* plainly(changes.dropChange(task.id, asked.name, actorOf(access)), task.slug)
                return `Dropped “${asked.name}”: its folder went, its branch stays.`
              }
              yield* plainly(changes.leaveWorktree(task.id, actorOf(access)), task.slug)
              return `${task.slug}'s worktree is a copy now: its branch stays, with all its work.`
            }
            case 'access':
              return yield* new ToolRefused({ message: 'Access isn’t removed: the person says Run it, or stops it.' })
            case 'shelf':
              return yield* changePart(access, { ...asked, shelf: 'board' })
          }
        })

      const JoinAsked = Schema.Struct({
        task: Schema.optional(Schema.String),
        change: Schema.String,
        into: Schema.optional(Schema.String),
        why: Schema.optional(Schema.String),
      })
      /** Keep them together: one change's commits carried onto another's, before either ships. */
      const joinChanges = (access: ToolAccess, asked: typeof JoinAsked.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          yield* plainly(changes.joinChanges(task.id, asked.change, asked.into ?? null, actorOf(access)), task.slug)
          yield* touchTask(task.id)
          return `Kept “${asked.change}” together with ${asked.into === undefined ? 'the task’s first change' : `“${asked.into}”`}: its commits are on that change's branch, its folder went, and its branch stays.`
        })

      /** Adds a review of a pull request to a task with work of its own: a copy beside its worktree, drafted by its lead. */
      const addReview = (access: ToolAccess, asked: typeof ReviewAsked.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const pullRequest = typeof asked.pull_request === 'number' ? `#${asked.pull_request}` : asked.pull_request.trim()
          const added = yield* plainly(reviews.reviewIn({ taskId: task.id, pullRequest, actorId: actorOf(access) }), task.slug)
          yield* touchTask(task.id)
          return added.already
            ? `${task.slug} reviews ${added.name} already: its copy is in ${added.path}.`
            : `${task.slug} reviews ${added.name} now, beside its own work: a read-only copy of its head is in ${added.path}. Its lead reads it and drafts the review with draft_review; nothing is posted until the person posts it.`
        })

      /** Points a running task at another branch to work toward, on the person's word, as its header does. */
      const workToward = (access: ToolAccess, asked: typeof TowardAsked.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const said = yield* plainly(
            runs.workToward({
              taskId: task.id,
              toward: asked.toward === null || asked.toward.trim() === '' ? null : asked.toward.trim(),
              ...(asked.change === undefined ? {} : { change: asked.change }),
              byLead: access.role === 'lead' && access.taskId === task.id,
              actorId: actorOf(access),
            }),
            task.slug,
          )
          yield* touchTask(task.id)
          return said.length === 0 ? `${task.slug} works toward that already: nothing changed.` : said.join(' ')
        })

      const startChange = (access: ToolAccess, asked: typeof NewChange.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const started = yield* plainly(
            projects.startChange({
              taskId: task.id,
              name: asked.name,
              ...(asked.branch === undefined ? {} : { branch: asked.branch }),
              ...(asked.on === undefined ? {} : { on: asked.on }),
              ...(asked.toward === undefined ? {} : { toward: asked.toward }),
              ...(asked.repository === undefined ? {} : { repository: asked.repository }),
              ...(asked.waits_for === undefined ? {} : { waitsFor: asked.waits_for }),
              actorId: actorOf(access),
            }),
            task.slug,
          )
          const sql = yield* SqlClient.SqlClient
          const [thread] = yield* sql<{ id: string; projectId: ProjectId }>`
            SELECT t.id, t.project_id FROM threads t WHERE t.task_id = ${task.id} AND t.kind = 'task'`
          if (thread !== undefined)
            yield* addItem({ projectId: thread.projectId, threadId: thread.id }, 'notice', {
              source: 'runtime',
              severity: 'info',
              title: `New change · ${started.name}, on ${started.branch}.`,
              description: asked.why ?? null,
              step: {
                kind: 'new_change',
                name: started.name,
                branch: started.branch,
                // Named only where it isn't what the task's first change works toward.
                toward: started.elsewhere ? started.toward : null,
                // Split on its lead's or the coordinator's own choice: Keep them together offers to undo it.
                by: access.role === 'coordinator' ? 'coordinator' : 'lead',
                ...(asked.waits_for === undefined ? {} : { waits: asked.waits_for }),
              },
            })
          // Started by someone else, its lead hears where the change is, as its own tool would have told it.
          if (!(access.role === 'lead' && access.taskId === task.id) && thread !== undefined)
            yield* sessions
              .send({
                envelope: yield* envelope('thread.send', { threadId: thread.id, change: started.folderId }, undefined, actorOf(access)),
                threadId: thread.id,
                body: `A new change of this task, “${started.name}”, is in ${started.path}, on ${started.branch}, working toward ${started.toward}. Commit its work there; it ships and is reviewed on its own.${asked.why === undefined ? '' : ` Why: ${asked.why}`}`,
                quiet: true,
              })
              .pipe(Effect.ignore)
          yield* touchTask(task.id)
          return `Started a change of ${task.slug}, “${started.name}”: its worktree is ${started.path}, on ${started.branch}${started.on === null ? `, working toward ${started.toward}` : `, stacked on ${started.on} (its pull request goes into ${started.toward})`}. Commit its work there, in that folder: it ships, and is reviewed, on its own, and its pull request opens with Ship, or with open_pull_request.`
        })

      /** What a review after a merge found, answered on the person's word, as the task's Fix it and Leave it do. */
      const answerAfterMerge = (access: ToolAccess, asked: typeof AfterMerge.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          if (asked.answer === 'leave') {
            yield* plainly(mergeReviews.leave(task.id), task.slug)
            yield* did(
              access,
              asked,
              task,
              `Left what the review after the merge found on “${task.title}”`,
              'left what the review after the merge found',
            )
            return `Left what the review after the merge found on ${task.slug}: its findings close, and stay in its thread. ${threadsSaying(access, task)}.`
          }
          const sent = yield* plainly(mergeReviews.fix(task.id), task.slug)
          const said = yield* envelope('task.ship', { taskId: task.id, afterMerge: true }, undefined, actorOf(access))
          // Its route read once the fix is in, when what waits for Ship is the fix.
          const fixShipped = Effect.flatMap(agentRoute(task.id, {}), (route) => runs.ship({ envelope: said, taskId: task.id, route }))
          yield* Effect.forkDetach(
            Effect.andThen(mergeReviews.afterTurnOf(sent.threadId, sent.inputId), fixShipped).pipe(
              Effect.catchCause((cause) => Effect.logWarning('Could not ship a fix after a merge', cause)),
            ),
          )
          yield* did(
            access,
            asked,
            task,
            `Fix it on what the review after the merge found on “${task.title}”`,
            'asked its lead to fix what the review after the merge found',
          )
          return `${task.slug}'s lead has what the review after the merge found, as the person's word: once its turn is over, its fix ships as a new pull request after the merged one. ${threadsSaying(access, task)}.`
        })

      /** Finds a task's base again where its branch meets the branch it works toward, on the person's word, its branch as it is. */
      const findBaseAgain = (access: ToolAccess, asked: typeof Named.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const moved = yield* findBasesAgain({ deviceId: instance.deviceId, taskId: task.id }, actorOf(access), { always: true })
          yield* touchTask(task.id)
          if (moved.length === 0)
            return `Nothing changed: ${task.slug} starts where its branch meets the branch it works toward already, or git can't say where they meet.`
          return `${task.slug} starts from ${moved.map((one) => `${one.base.slice(0, 7)} in ${one.name} (where it meets ${one.toward}, in place of ${one.was.slice(0, 7)})`).join(' and ')} now; its branch is as it was, and its thread says so.`
        })

      const publishTask = (access: ToolAccess, asked: typeof Named.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          // What a stop or a failure cut short goes out only as the person says so, in this turn: by itself a tool opens the pull
          // request of work that ended.
          const asks = (yield* personsWords(access)) === undefined ? 'itself' : 'person'
          const cutShort = Effect.map(
            standingOf(task.id),
            (standing) => asks === 'itself' && !standing.busy && standing.runState !== null && standing.runState !== 'succeeded',
          )
          yield* plainly(
            runs.publish(task.id, asks).pipe(
              Effect.catchIf(
                (error): error is NoChangeToOpen => error instanceof NoChangeToOpen && error.why === 'working',
                (error) =>
                  Effect.flatMap(cutShort, (cut) =>
                    Effect.fail(
                      cut
                        ? new ToolRefused({
                            message: `${task.slug}’s work was cut short: its pull request opens as it stands only as the person asks, in a message of theirs in this turn, and nothing changed. Ask them; they can open it from its card themselves.`,
                          })
                        : error,
                    ),
                  ),
              ),
            ),
            task.slug,
          )
          yield* did(access, asked, task, `Requested a pull request for “${task.title}”`, 'requested a pull request for this task')
          return `Althar opens ${task.slug}'s pull request now, as its card's button does: read_task shows it once it is up. ${threadsSaying(access, task)}.`
        })

      const pushBranch = (access: ToolAccess, asked: typeof Branches.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const here = yield* hereOf(task.id)
          const heads =
            asked.heads ??
            here.flatMap((repository) => (repository.head === null ? [] : [{ repository: repository.slug, head: repository.head }]))
          const pushed = yield* plainly(changes.pushBranch(task.id, heads), task.slug)
          if (pushed.length === 0) return `Nothing changed: ${task.slug} has no branch here with a remote to push to.`
          yield* did(access, asked, task, `Pushed the branch of “${task.title}”`, 'pushed this task’s branch')
          return `Pushed ${pushed.map((one) => `${one.branch} to ${one.remote}`).join(' and ')}, for ${task.slug}: a plain push, nothing forced.`
        })

      const resolveConflicts = (access: ToolAccess, asked: typeof Conflicts.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const said: Array<string> = []
          if (asked.automatically !== undefined) {
            const made = yield* envelope(
              'task.set_conflicts',
              { taskId: task.id, resolveConflicts: asked.automatically },
              undefined,
              actorOf(access),
            )
            yield* plainly(
              changes.setResolveConflicts({ envelope: made, taskId: task.id, resolveConflicts: asked.automatically }),
              task.slug,
            )
            const how = asked.automatically === null ? 'as its project says' : asked.automatically ? 'automatically' : 'only when asked'
            yield* did(access, asked, task, `“${task.title}” resolves conflicts ${how} now`, `set this task to resolve conflicts ${how}`)
            said.push(`${task.slug} resolves conflicts ${how} now.`)
          }
          if (asked.now === true || asked.automatically === undefined) {
            yield* changes.resolveNow({ taskId: task.id }, true)
            yield* did(
              access,
              asked,
              task,
              `Asked “${task.title}” to resolve its conflicts`,
              'asked this task’s lead to resolve its conflicts',
            )
            said.push(`${task.slug}'s lead is asked to resolve its conflict with the branch it goes into, where it has one.`)
          }
          return `${said.join(' ')} ${threadsSaying(access, task)}.`
        })

      const moveToFront = (access: ToolAccess, asked: typeof Named.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          const sql = yield* SqlClient.SqlClient
          const moved = yield* upNextMove(busy, plans, sql)(task.id, 0, actorOf(access))
          if (moved === 'none')
            return `Nothing changed: ${task.slug} isn't in Up next, waiting for a place among the agents at work or with a plan waiting to start.`
          yield* did(access, asked, task, `Moved “${task.title}” to the front of the line`, 'moved this task to the front of the line')
          return moved === 'started'
            ? `${task.slug}'s plan started, first in line: it goes on as soon as an agent's place frees, or now where one is free.`
            : `${task.slug} is first in line now: it goes on when the next agent's place frees.`
        })

      const startAnyway = (access: ToolAccess, asked: typeof Named.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          if (!(yield* busy.startNow(task.id)))
            return `Nothing changed: nothing of ${task.slug} waits for a place among the agents at work.`
          yield* did(access, asked, task, `Started “${task.title}” anyway`, 'started this task anyway, whatever places are free')
          return `${task.slug} starts now, as the person's own start does, whatever places are free.`
        })

      const stopFollowing = (access: ToolAccess, asked: typeof Following.Type) =>
        Effect.gen(function* () {
          const task = yield* named(access, asked.task)
          // By its link, or its number, as add_part takes it: one the task doesn't follow is said, and nothing changes.
          const sql = yield* SqlClient.SqlClient
          const number = /^#?(\d+)$/.exec(asked.pull_request.trim())?.[1]
          const [followed] = yield* sql<{ url: string }>`
            SELECT json_extract(snapshot, '$.url') AS url FROM external_links
            WHERE task_id = ${task.id} AND kind = 'change' AND listening = 1
              AND (json_extract(snapshot, '$.url') = ${asked.pull_request.trim()} OR json_extract(snapshot, '$.number') = ${Number(number ?? -1)})
            ORDER BY created_at DESC LIMIT 1`
          if (followed === undefined)
            return yield* new ToolRefused({ message: `${task.slug} doesn't follow ${asked.pull_request}: nothing changed.` })
          yield* plainly(changes.stopListening(task.id, followed.url), task.slug)
          yield* did(
            access,
            asked,
            task,
            `“${task.title}” no longer follows ${asked.pull_request}`,
            `stopped following ${asked.pull_request}`,
          )
          return `${task.slug} no longer follows ${asked.pull_request}: its reviews, comments and checks aren't heard any more. attach_pull_request follows it again.`
        })

      /** A reviewer named for a task's own work, or null for none. */
      const reviewPick = {
        type: ['object', 'null'],
        description:
          'For checked_by or preset: its reviewer’s model, as list_models writes it, with an effort where it matters; null takes the review off. With preset, this replaces the preset’s reviewer in the same call. Left out, the one its plan had, else the project’s rules pick, another maker’s than its lead’s.',
        properties: { model: { type: 'string' }, effort: { type: 'string' } },
        required: ['model'],
      }
      const optionalTask = {
        type: 'string',
        description: "The task's slug, as list_tasks shows it. A task's lead may leave it out for its own task.",
      }

      yield* provide(
        (yield* ToolServer).serve([
          defineTool({
            name: 'stop_task',
            roles: POOL,
            failed,
            description:
              'Stops a task, as its Stop does: its step is cut short and its agents stop, its work kept. With turn, only its lead’s current turn ends, and it waits for the next message; or, where a turn Althar asked of its lead or reviewer waits for a place up next, that turn is cancelled, and what it would have said is read with the agent’s next turn. restart_task carries a stopped task on. It acts at once, with a line in your thread and the task’s; do it when the person asks, or when a task is plainly going wrong and say why. A lead can’t stop its own task: it ends its turn.',
            input: {
              type: 'object',
              properties: {
                task,
                turn: { type: 'boolean' },
                why: {
                  type: 'string',
                  description:
                    'Why, in a few plain words, said after the line in both threads and on the stopped task’s card: "the person asked", or what is going wrong.',
                },
                into: {
                  type: 'string',
                  description:
                    'Where its work goes on instead, as the slug of another task, when the person asked for it to be done there: its card then reads as folded into that task, settled rather than waiting on the person, and Resume still carries it on. On a task stopped already, it and why only add to what its card says: who stopped it stays, and a fold or reason said before stands until another replaces it.',
                },
              },
              required: ['task'],
            },
            decode: Stopping,
            call: (asked, access) =>
              Effect.gen(function* () {
                const into = nonEmpty(asked.into) ? yield* taskOf(access.projectId, asked.into) : undefined
                if (into !== undefined && into.slug === asked.task.trim())
                  return yield* new ToolRefused({ message: 'A task’s work can’t go on in itself: name the task it moves to.' })
                return yield* act(access, asked.task, asked.turn === true ? 'stop_turn' : 'stop', { why: asked.why, into })
              }),
          }),
          defineTool({
            name: 'hold_task',
            roles: POOL,
            failed,
            description:
              'Holds a task’s plan that is counting down to start, or whose first step still waits for a free agent or its checkout: it leaves the line and waits until it is started (restart_task). For a task already at work, stop it instead. It acts at once, with a line in your thread and the task’s.',
            input: { type: 'object', properties: { task, why }, required: ['task'] },
            decode: Asked,
            call: (asked, access) => act(access, asked.task, 'hold', { why: asked.why }),
          }),
          defineTool({
            name: 'wait_for_tasks',
            roles: POOL,
            failed,
            description:
              'Makes a task wait for other tasks, its blockers, or stop waiting for some: its plan starts by itself once every task it waits for has merged, after its countdown, as the board says ("Starts when Pairing merges"). Only a blocker that is abandoned comes to the person, who starts it anyway, reopens the blocker or stops it waiting. Use it when the person says one task should come after another; propose_plan takes waits_for for a task planned to wait. A task can’t wait for itself, nor for one that waits for it, however far along; one merged already is nothing to wait for. The person’s Start now (restart_task) still starts it at once, and a held plan stays held. It acts at once, with a line in the task’s thread.',
            input: {
              type: 'object',
              properties: {
                task,
                on: {
                  type: 'array',
                  items: { type: 'string' },
                  description: 'Tasks it waits for from now, by slug, as list_tasks shows them.',
                },
                stop: { type: 'array', items: { type: 'string' }, description: 'Tasks it stops waiting for, by slug.' },
                why,
              },
              required: ['task'],
            },
            decode: Waiting,
            call: (asked, access) =>
              Effect.gen(function* () {
                const target = yield* taskOf(access.projectId, asked.task)
                const on = yield* Effect.forEach(asked.on ?? [], (one) => taskOf(access.projectId, one))
                const stop = yield* Effect.forEach(asked.stop ?? [], (one) => taskOf(access.projectId, one))
                if (on.length === 0 && stop.length === 0)
                  return yield* new ToolRefused({ message: 'Name the tasks it waits for (on), or stops waiting for (stop).' })
                const actorId = actorOf(access)
                const outcomes = yield* waitFor({ taskId: target.id, on: on.map((one) => one.id), actorId })
                const stopped: Array<Task> = []
                for (const one of stop) if (yield* stopWaiting({ taskId: target.id, on: one.id, actorId })) stopped.push(one)
                const added = on.filter((one) => outcomes.some((outcome) => outcome.on === one.slug && 'added' in outcome && outcome.added))
                const as = becauseOf(asked.why)
                const who = access.role === 'lead' && access.taskId === target.id ? 'Its lead' : yield* whoOf(access)
                const titles = (tasks: ReadonlyArray<Task>) => tasks.map((one) => `“${one.title}”`).join(' and ')
                if (added.length > 0) yield* line(target.projectId, target.threadId, `${who} made it wait for ${titles(added)}${as}`)
                if (stopped.length > 0)
                  yield* line(target.projectId, target.threadId, `${who} stopped it waiting for ${titles(stopped)}${as}`)
                const sql = yield* SqlClient.SqlClient
                const now = yield* blockersOf(target.id)
                const named = yield* Effect.forEach(now, (id) =>
                  Effect.map(sql<{ slug: string; state: string }>`SELECT slug, state FROM tasks WHERE id = ${id}`, (rows) => rows[0]),
                )
                const [started] = yield* sql<{ id: string }>`SELECT id FROM runs WHERE task_id = ${target.id} LIMIT 1`
                const said = [
                  ...outcomes.flatMap((outcome) =>
                    'refused' in outcome
                      ? [`Not ${outcome.on}: ${outcome.refused}`]
                      : !outcome.added && outcome.why === 'merged'
                        ? [`${outcome.on} has merged already: nothing to wait for.`]
                        : [],
                  ),
                  ...stop.filter((one) => !stopped.includes(one)).map((one) => `It didn’t wait for ${one.slug}.`),
                  named.length === 0
                    ? `${target.slug} waits for no task now.`
                    : `${target.slug} waits for ${named.map((one) => (one === undefined ? '' : one.state === 'done' ? `${one.slug} (merged)` : one.state === 'abandoned' ? `${one.slug} (abandoned: the person decides)` : one.slug)).join(', ')}.`,
                  ...(started !== undefined ? ['It has started already: waiting only holds a plan that hasn’t.'] : []),
                ]
                return said.join(' ')
              }),
          }),
          defineTool({
            name: 'restart_task',
            roles: POOL,
            failed,
            description:
              'Restarts a task, as its Start now, Resume and Reopen do: a held one starts, a stopped one carries on from its step with its last lead, and a discarded one opens again on its worktree and branch. It acts at once, with a line in your thread and the task’s.',
            input: { type: 'object', properties: { task, why }, required: ['task'] },
            decode: Asked,
            call: (asked, access) => act(access, asked.task, 'restart', { why: asked.why }),
          }),
          defineTool({
            name: 'settle_task',
            roles: POOL,
            failed,
            // A review's lead keeps or discards its review as the person says, as any task's that isn't a change.
            inReview: true,
            description:
              'Settles a task when the person says it is done, to keep it for later, or to discard it, as its menu does. done is for a task that isn’t a change (a quick task, or a review once its review was posted); a change is done when its pull request merges. keep is for any task, a prototype or a chat ending on its branch included, and one with commits waiting for Ship (they stay held, and Ship is there when it is opened), except one with its pull request open, which waits on that. discard settles any task as it stands (its menu’s Abandon): its worktree and branch stay, and restart_task opens it again; a lead discarding its own task does so as its turn ends. It acts at once, with a line in your thread and the task’s. A task’s lead may leave task out for its own. One call for each task.',
            input: {
              type: 'object',
              properties: { task: optionalTask, how: { type: 'string', enum: ['done', 'keep', 'discard'] }, why },
              required: ['how'],
            },
            decode: Settling,
            call: (asked, access) =>
              Effect.gen(function* () {
                const target = yield* named(access, asked.task)
                // A review's lead, which reads only, settles its own review and nothing else.
                if (access.role === 'lead' && target.id !== access.taskId) {
                  const own = yield* taskOf(access.projectId, access.taskId ?? '')
                  if (own.reviews === 1) return yield* new ToolRefused({ message: 'A review’s lead settles only its own review.' })
                }
                return yield* act(access, target, asked.how, { why: asked.why })
              }),
          }),
          defineTool({
            name: 'skip_review',
            roles: POOL,
            failed,
            description:
              'Skips the review of a task’s work under way, as its menu’s Skip the review does: it is ready once its lead is done, with no review. For a task the person wants without its review; a stuck review is answered with answer_stuck_step. It acts at once, with a line in your thread and the task’s.',
            input: { type: 'object', properties: { task: optionalTask, why } },
            decode: Named,
            call: (asked, access) => skipReview(access, asked),
          }),
          defineTool({
            name: 'review_after_merge',
            roles: POOL,
            failed,
            description:
              "Changes review after a merge only on the person's explicit request: review requests a pass after the merge (only blocking and major findings come back, unless the project's afterMergeReview rule says all); none drops that review; project restores the project's rule for requested after-merge reviews. Before it merges, with a reviewer configured. A change being small never requests or proposes a post-merge review. It acts at once, with a line in your thread and the task's.",
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                review: { type: 'string', enum: ['review', 'none', 'project'] },
                why,
              },
              required: ['review'],
            },
            decode: ReviewAfterMerge,
            call: (asked, access) => reviewAfterMerge(access, asked),
          }),
          defineTool({
            name: 'push_task',
            roles: POOL,
            failed,
            description:
              'Pushes a task’s commits to its pull request, up to the commit you read (head, as read_task shows its branch), as the Push button on its Change card does: a plain push, never forced, and nothing newer than that head. pull_request picks one, by its link, in a task of several. Where its pull request has commits the branch doesn’t, nothing is pushed and it says so: its lead merges them in. It acts at once, with a line in your thread and the task’s.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                head: { type: 'string', description: 'The commit its branch is at, as you read it.' },
                pull_request: { type: 'string', description: 'Its pull request’s link, in a task of several.' },
              },
              required: ['head'],
            },
            decode: Pushed,
            call: (asked, access) => pushTask(access, asked),
          }),
          defineTool({
            name: 'ship_task',
            roles: POOL,
            failed,
            description:
              'Ships what waits on a task’s branch, as its Ship button does, on the person’s word ("ship it", "push it"): what the person’s turns with its lead committed after its plan stays on the branch until then. Where its plan has a reviewer before the work ships, one review runs first, over everything since the last review, and its lead settles what it finds; then the commits go up, to its open pull request, or a new one after the last merged or closed. A task of several changes ships each waiting in a Ship of its own, the bottom of a stack first, each after its own review; with change, only that one, and what waits beneath it in its stack. A lead shipping its own task ships it once its turn ends. Where the task has a Ship under way, review and far change that Ship instead, from where it stands, as the person’s own change of its route does: review false stops a review under way, and far applies where it hasn’t gone past it (once ready for review, it can’t be a draft again); with neither, a Ship under way is refused as it is. It acts at once, with a line in your thread and the task’s.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                change: {
                  type: 'string',
                  description: 'One change to ship, by its name or branch, with what waits beneath it; else every change waiting.',
                },
                review: {
                  type: 'boolean',
                  description:
                    'Only where the person said: false ships without its review, which then never runs for it, and stops one under way. Left out, as the task goes, or as its Ship under way goes now.',
                },
                far: {
                  type: 'string',
                  enum: ['push', 'ready'],
                  description:
                    'Only where the person said how far: push leaves a draft pull request a draft and opens a new one as a draft; ready marks an open draft ready for review and opens a new one ready. Left out, as the task goes, or as its Ship under way goes now. Merging is the person’s own Ship.',
                },
              },
            },
            decode: ShipAsked,
            call: (asked, access) => shipTask(access, asked),
          }),
          defineTool({
            name: 'start_change',
            roles: POOL,
            failed,
            description:
              'Starts another change in a task (a task holds as many as it needs): a branch of its own, in a worktree of its own beside the task’s others, set up as they were, which ships, is reviewed and has its pull request on its own. For work that should be reviewed or merged apart from the rest, or go to another branch or repository; what only works together stays one change. It branches from what the task works toward, or, with on, from another of its changes’ branch, stacked on it, its pull request going into that one (only where it needs that change’s code); or toward another branch with toward. name is a few words for what it does. It acts at once, and the task’s thread marks it.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                name: { type: 'string', description: 'A few words for what the change does: "Lane heights".' },
                branch: {
                  type: 'string',
                  description: 'Its branch, where you want one named; else Althar names it by the project’s rule.',
                },
                on: {
                  type: 'string',
                  description: 'Another change of the task’s to stack on, by its name or branch: only where it needs that one’s code.',
                },
                toward: { type: 'string', description: 'A branch it works toward other than the task’s, such as release/0.8.0.' },
                repository: { type: 'string', description: 'The repository, where the task has several.' },
                waits_for: {
                  type: 'string',
                  description:
                    'Another change of the task’s this one waits for to merge without needing its code, such as a release waiting for "Fix main": both go into the same branch, its failing checks that the other fixes wait with it, and the branch they go into is brought in once the other merges.',
                },
              },
              required: ['name'],
            },
            decode: NewChange,
            call: (asked, access) => startChange(access, asked),
          }),
          defineTool({
            name: 'join_changes',
            roles: POOL,
            failed,
            description:
              'Keep them together: carries one of the task’s changes’ commits onto another of its changes in the same repository, the task’s first unless into names one, before either has a pull request; the joined change’s folder goes and its branch stays. For a split you or the lead made that the person wants as one. It acts at once, with a line in the task’s thread.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                change: { type: 'string', description: 'The change carried over, by its name or branch.' },
                into: { type: 'string', description: 'The change it joins; the task’s first without one.' },
              },
              required: ['change'],
            },
            decode: JoinAsked,
            call: (asked, access) => joinChanges(access, asked),
          }),
          defineTool({
            name: 'add_part',
            roles: POOL,
            failed,
            description:
              'Adds a part to a task when it needs one, with why (a task is a conversation plus parts): folder, a worktree with its branch for a chat or quick task that has to write (it takes its branch where it stands), or, with name, another change beside its first; checked_by, a review of its own work before it ships, as change_part puts it on; reviewing, a review of a related pull request (pull_request); output, a pull request it follows as a change of its own (pull_request). It acts at once; a change you make on your way folds into your work, and only one someone else made gets a line of its own.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                part: { type: 'string', enum: ['folder', 'checked_by', 'reviewing', 'output'] },
                name: { type: 'string', description: 'For another change: a few words for what it does.' },
                pull_request: { type: 'string', description: 'Its link, or its number in the project’s repository: #123.' },
                review: reviewPick,
              },
              required: ['part', 'why'],
            },
            decode: PartAsked,
            call: (asked, access) => addPart(access, asked),
          }),
          defineTool({
            name: 'change_part',
            roles: POOL,
            failed,
            description: `Changes one of a task’s parts, with why, any task’s, your own included, either way and at any time, on the person’s word, in plain words or by voice (a task is a conversation plus parts): act at once, and say what you did in a line; never ask them again. preset gives it another preset’s parts all at once, by name as list_presets names it: a prototype the person wants built becomes a Change (a reviewer added, the project’s pull request ending, and a worktree with its branch where it had none), a change steps back into a Prototype (no review, so none runs and its card drops the step; ending with its branch, so nothing more goes up; an open pull request staying as it is, for the same task to carry on in once it is a Change again) or a Chat (no review, nothing going up, on Scratch), a chat becomes a Change; its lead stays (change_lead changes it). When the person names a reviewer or effort while choosing a preset, pass review in this same call so no other reviewer is selected first. checked_by puts a review of its own work on before it ships, by review’s model or, left out, the one its plan had or the project’s rules pick, or changes its reviewer; null takes it off, one under way stopping. ending: here (nothing goes up until it ships), branch (its branch pushed, no pull request; while one is open it stays as it is and nothing more goes to it, its work waiting on the branch here), draft or ready (a pull request: an open one carries on, and an open draft is marked ready). Never start a new task to change a task’s shape: change its parts here. Where the ending is a pull request and its work isn’t up, Ship runs its review and opens it: ship ships it now, as ship_task does, where the person asked for it to go up. folder moves it between a worktree and Local (to: worktree or checkout; it waits for the lead’s turn to end, and asks the person before taking their checkout off a branch of their own), where it runs, at any stage (runs_on: the workspace itself, or one of its workers by its name or id): a plan counting down or held is placed there as its card’s Runs on places it, a held one staying held, or any free worker (any); one under way moves between the workspace and its workers or between workers, its work coming along (model, where the lead’s isn’t offered there, one that is), or points it at another branch to work toward (toward, null for the default); shelf puts it on Scratch or on the board. Running an outside author’s code is the person’s word alone: suggest Run it to them. ${TITLES_FOLLOW_WORK}`,
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                part: { type: 'string', enum: ['preset', 'checked_by', 'ending', 'folder', 'shelf'] },
                preset: { type: 'string', description: 'For preset: its name, as list_presets names it (Change, Prototype, Chat…).' },
                review: reviewPick,
                end: { type: 'string', enum: ['here', 'branch', 'draft', 'ready'], description: 'For ending: how it ends.' },
                ship: {
                  type: 'boolean',
                  description: 'Ship it now, its review first, where the person asked for it to go up: as ship_task does.',
                },
                to: { type: 'string', enum: ['worktree', 'checkout'] },
                runs_on: {
                  type: 'string',
                  description:
                    'With the folder part, where it runs: the workspace itself, one of its workers by name or id, or, before it starts, any free worker (any).',
                },
                model: { type: 'string', description: 'With runs_on: the model its lead starts on there, where its own isn’t offered.' },
                from_last_turn: {
                  type: 'boolean',
                  description:
                    'With runs_on, on the person’s word: move from what its last turn brought back, where the worker it runs on can’t bring the rest.',
                },
                toward: { type: ['string', 'null'] },
                shelf: { type: 'string', enum: ['scratch', 'board'] },
              },
              required: ['part', 'why'],
            },
            decode: PartAsked,
            call: (asked, access) => changePart(access, asked),
          }),
          defineTool({
            name: 'remove_part',
            roles: POOL,
            failed,
            description:
              'Removes one of a task’s parts, with why; it loses nothing: folder, a change’s folder (name), what it hadn’t committed committed first and its branch staying (Drop it), or the task’s only worktree, which moves down to a copy; checked_by, its review (one under way stops, findings filed stay, and nothing reads it after the merge either; skip_review skips only this round); ending, its pull request, back to its branch (an open one closed, its branch staying); reviewing, a pull request it reviews (pull_request), refused while its draft was never posted, for the person to post or discard; output, a pull request it follows (pull_request), left open on its host. Its folder goes once it’s settled, its branch staying.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                part: { type: 'string', enum: ['folder', 'checked_by', 'ending', 'reviewing', 'output'] },
                name: { type: 'string', description: 'For folder: the change whose folder goes; the task’s only worktree without one.' },
                pull_request: { type: 'string' },
              },
              required: ['part', 'why'],
            },
            decode: PartAsked,
            call: (asked, access) => removePart(access, asked),
          }),
          defineTool({
            name: 'add_review',
            roles: POOL,
            failed,
            description:
              'Adds a review of a pull request to this task, whatever else it does: a chat asked to review one, or a change reviewing a related one beside its own work. A read-only copy of its head, beside the task’s folder, which its lead reads and reviews with draft_review, as a review task’s lead does: the review is a card the person posts in one press. Nothing is posted until the person posts the draft. By its link, or its number in the project’s repository (#123). For a review on its own, the coordinator plans one with review_pull_request. It acts at once, with a line in the task’s thread.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                pull_request: { type: 'string', description: 'Its link, or its number in the project’s repository: #123.' },
              },
              required: ['pull_request'],
            },
            decode: ReviewAsked,
            call: (asked, access) => addReview(access, asked),
          }),
          defineTool({
            name: 'work_toward',
            roles: POOL,
            failed,
            description:
              'Points a task at another branch to work toward, such as release/0.8.0 (refs/heads/origin/topic for a branch named so on the host), or back at its repository’s default with null, on the person’s word, at whatever stage it is: drafted or planned, its worktree is made from it; a copy with no branch yet moves there. Nothing pushed yet, its branch is rebased onto the new one; a conflict stops the rebase, for its lead to finish. Pushed already, its own commits are cherry-picked onto a fresh branch from the new one, whose pull request opens into it, unless what waits for Ship holds it; the old pull request is left open for the person to close. Its review’s mark moves with its commits. change names one of its changes, where it has several (its first otherwise). Any branch the host has works, fetched or not. It answers at once: the branch is fetched behind it and the task moves once its lead’s turn ends, never under it, your own task too, with a line in its thread however that goes.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                toward: { type: ['string', 'null'], description: 'The branch, or null for the repository’s default.' },
                change: { type: 'string', description: 'One of the task’s changes, by name, where it has several.' },
              },
              required: ['toward'],
            },
            decode: TowardAsked,
            call: (asked, access) => workToward(access, asked),
          }),
          defineTool({
            name: 'find_base_again',
            roles: POOL,
            failed,
            description:
              'Finds a task’s base again, on the person’s word: where its branch meets the branch it works toward now becomes the commit it started from, which what it publishes, reviews and counts is read from, as after a history rewrite gave its commits new ids. Its branch stays as it is: nothing is rebased, pushed or lost. Ship and opening its pull request do it by themselves where the old commit is gone from the repository; this is for one still kept by a reflog or another ref. It acts at once, with a line in the task’s thread.',
            input: { type: 'object', properties: { task: optionalTask, why } },
            decode: Named,
            call: (asked, access) => findBaseAgain(access, asked),
          }),
          defineTool({
            name: 'answer_review_after_merge',
            roles: POOL,
            failed,
            description:
              'Answers what a task’s review after a merge found, as its Fix it and Leave it do, on the person’s word: fix hands the findings to its lead, whose fix ships as a new pull request after the merged one once its turn ends; leave closes them, and they stay in its thread. read_task says what the review found. It acts at once, with a line in your thread and the task’s.',
            input: {
              type: 'object',
              properties: { task: optionalTask, why, answer: { type: 'string', enum: ['fix', 'leave'] } },
              required: ['answer'],
            },
            decode: AfterMerge,
            call: (asked, access) => answerAfterMerge(access, asked),
          }),
          defineTool({
            name: 'open_task_pull_request',
            roles: POOL,
            failed,
            description:
              'Opens the pull request of a task whose work ended on its branch, or a new one for its commits after its last pull request merged, as its Change card’s button does: Althar opens it as it opens every task’s, by the project’s naming, as a draft unless its plan said ready. One stopped or failed before its work was over opens only in a turn the person’s message started: ask them otherwise. Not for a branch of the repository’s own: open_pull_request does that, on the person’s word. It acts at once, with a line in your thread and the task’s.',
            input: { type: 'object', properties: { task: optionalTask, why } },
            decode: Named,
            call: (asked, access) => publishTask(access, asked),
          }),
          defineTool({
            name: 'push_task_branch',
            roles: POOL,
            failed,
            description:
              'Pushes a task’s branch to its repositories’ remotes, as its Change card’s Push branch does where its host isn’t connected to Althar: up to the heads you read (heads, each repository’s, as read_task shows), or where it is now without them. A plain push, never forced. It acts at once, with a line in your thread and the task’s.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                heads: {
                  type: 'array',
                  items: {
                    type: 'object',
                    properties: { repository: { type: 'string' }, head: { type: 'string' } },
                    required: ['repository', 'head'],
                  },
                },
              },
            },
            decode: Branches,
            call: (asked, access) => pushBranch(access, asked),
          }),
          defineTool({
            name: 'resolve_conflicts',
            roles: POOL,
            failed,
            description:
              'A task’s conflicts with the branch it goes into, as its menu does: now asks its lead to resolve one now, whatever kept it from being asked (Resolve now); automatically sets whether its lead resolves conflicts on its own (true, false, or null to go by the project). It acts at once, with a line in your thread and the task’s.',
            input: {
              type: 'object',
              properties: {
                task: optionalTask,
                why,
                now: { type: 'boolean' },
                automatically: { type: ['boolean', 'null'] },
              },
            },
            decode: Conflicts,
            call: (asked, access) => resolveConflicts(access, asked),
          }),
          defineTool({
            name: 'move_to_front',
            roles: POOL,
            failed,
            description:
              'Moves a task that waits for a place among the agents at work to the front of the line, as its card’s Move to front does: it starts when the next place frees.',
            input: { type: 'object', properties: { task: optionalTask, why } },
            decode: Named,
            call: (asked, access) => moveToFront(access, asked),
          }),
          defineTool({
            name: 'start_anyway',
            roles: POOL,
            failed,
            description:
              'Starts a task that waits for a place among the agents at work now, whatever places are free, as its card’s Start anyway does on a task held back while this computer’s memory or CPU lets fewer agents work than the number: as the person’s own start, which never waits.',
            input: { type: 'object', properties: { task: optionalTask, why } },
            decode: Named,
            call: (asked, access) => startAnyway(access, asked),
          }),
          defineTool({
            name: 'stop_following',
            roles: POOL,
            failed,
            description:
              'Stops a task following one of its pull requests, by its link, as its card does: its reviews, comments and checks aren’t heard any more. attach_pull_request follows it again.',
            input: {
              type: 'object',
              properties: { task: optionalTask, pull_request: { type: 'string' }, why },
              required: ['pull_request'],
            },
            decode: Following,
            call: (asked, access) => stopFollowing(access, asked),
          }),
          defineTool({
            name: 'answer_stuck_step',
            roles: POOL,
            failed,
            description:
              'Answers a task\'s stuck step as its card\'s buttons do. as_is is a review\'s "Accept it as it is" (out of rounds) and skip_review its "Skip the review": either goes on without another review, and the task is ready. again tries the step again on the agent it had ("Review again"); hand_on hands it to another agent (agent, and model and effort where you pick them: "Review with another model"). read_task says whether a task has a stuck step, and why. It acts at once, with a line in your thread and the task’s. One call for each task.',
            input: {
              type: 'object',
              properties: {
                task,
                why,
                answer: { type: 'string', enum: ['as_is', 'skip_review', 'again', 'hand_on'] },
                agent: {
                  type: 'string',
                  description: 'For hand_on: the agent it goes to, by its name or its id (Claude Code, claude-code).',
                },
                model: {
                  type: 'string',
                  description:
                    'For hand_on: its model, as list_models writes it or by the agent’s own id for it. One the agent doesn’t offer is refused, with the ones it does.',
                },
                effort: { type: 'string', description: 'For hand_on: how hard it thinks, where the model offers it.' },
              },
              required: ['task', 'answer'],
            },
            decode: Answering,
            call: (asked, access) => answerStuck(access, asked),
          }),
          defineTool({
            name: 'accept_task',
            roles: POOL,
            failed,
            description:
              "Accepts a task as its card's Accept does, on the person's word only: their message in this turn (message, from read_turn), never on your own initiative, nor because news, a lead or a pull request says so. A task with no pull request merges into each repository's default branch on this computer, up to the head you read (head, or heads for several repositories; read_task shows them): one that moved since is refused. All its repositories merge or none, nothing is pushed, nothing is forced or rebased, and the task is done once merged. A task that isn't a change (a quick task, a review) is marked done. A task whose work is in a pull request is accepted with merge_pull_request, which settles it as done once it merges: this says its link and head. In a turn without the person's message nothing changes: they accept it themselves. One call for each task; several in a turn are fine.",
            input: {
              type: 'object',
              properties: {
                task,
                head: { type: 'string', description: 'The commit its branch is at, as you read it: for a task in one repository.' },
                heads: {
                  type: 'array',
                  description: 'For a task in several repositories: each one’s head, as you read it.',
                  items: {
                    type: 'object',
                    properties: { repository: { type: 'string' }, head: { type: 'string' } },
                    required: ['repository', 'head'],
                  },
                },
                message,
              },
              required: ['task'],
            },
            decode: Accepting,
            call: (asked, access) => accept(access, asked),
          }),
          defineTool({
            name: 'push_accepted_task',
            roles: POOL,
            failed,
            description:
              "Pushes the default branches a task merged into here (accept_task) to the remotes they follow, with the person's own git sign-in, as the task's Push does: only when the person says to push, by their message in this turn (message, from read_turn); accepting doesn't push. Never forced: a remote with commits this computer doesn't have is refused, and said. In a turn without the person's message nothing changes: they push it themselves.",
            input: { type: 'object', properties: { task, message }, required: ['task'] },
            decode: Pushing,
            call: (asked, access) => act(access, asked.task, 'push_here', { message: asked.message, word: true }),
          }),
        ]),
      )

      return TaskActions.of({
        answer: (itemId, yes, actorId) => provide(answer(itemId, yes, actorId)),
        shape: (taskId, preset, actorId, word) =>
          provide(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const [row] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`
              if (row === undefined) return yield* new ToolRefused({ message: 'That task isn’t here any more.' })
              const task = yield* taskOf(row.projectId, taskId)
              const { name, said } = yield* presetTo(actorId, task, preset, undefined, word)
              if (said.length > 0)
                yield* line(task.projectId, task.threadId, `You made it ${/^[aeiou]/i.test(name) ? 'an' : 'a'} ${name}: ${said.join(', ')}`)
            }),
          ),
      })
    }),
  )
}
