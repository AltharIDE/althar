import {
  type ChangeSummary,
  checkFailuresOf,
  type IssueSummary,
  type HeldForConnection,
  type HeldForLimit,
  LimitChoice,
  type TaskPhase,
  type TaskCard,
  type BlockerStanding,
  type ThreadItem,
  type Queued,
} from '@althar/contracts'
import { Deferred, Duration, Effect, Option, Schema } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import { errandRecords } from '../../connections/errands/errands'
import { carriesMerge, errandCardLines } from '../../connections/errands/errandWords'
import { externalWaitOf } from '../../workflow/runs/externalWaits'
import { workspaceOnlyOf, workerRequirementFields } from '../../agents/installs/workerRequirements'
import { shortSteps } from '../../agents/accounts/shortUsage'
import { noteUnsure, nowFor } from '../../kit/git/standsOn'
import { Busy } from '../../workflow/busy/busy'
import { enrolledName } from '../../workspace/workers/workspaceWorkers'
import { unstartedIn } from '../../workspace/tasks/waits'
import type { PlanStep } from '../../store/plans/parameters'
import { placedOn } from '../../store/plans/placedOn'
import { refusalWords } from '../../store/tools/toolRefusal'
import { awaySinceOf, awayWords, pushFailedOf } from '../../workspace/workers/workerPush'
import { beforeFirstStep, checkoutWaitOf, planWaits, reviewerChange } from '../../workflow/runs/runRecords'
import { localTakenFor } from '../../workspace/worktrees/local'
import { planTowardChoices } from '../../workspace/projects/towards'
import { Changes } from '../../workflow/changes/changes'
import { lastRerunAt, STUCK_AFTER } from '../../workflow/changes/changeRecords'
import { checksAppearing } from '../../workflow/changes/checksAppear'
import { handedOf, issueCardsWaiting, issueChangesWaiting, issueDraftsWaiting, kindOf } from '../../workspace/tasks/kinds'
import { reviewOfferOf } from '../../workflow/reviews/offer'
import { repliedAt } from '../../workflow/tasks/replied'
import {
  ASKED_MS,
  BETWEEN_AGENTS_MS,
  betweenAgents,
  byItself,
  DRAFTING_MS,
  isMergeable,
  stillAsked,
  stillDrafting,
} from '../../workspace/tasks/needsYou'
import { field, parse, text } from '../../connections/codeHosts/changeSnapshot'
import { reviewBriefOf } from '../../workflow/reviews/reviews'
import { partsOfPlan, presetOfferOn, presetOfPlan, presetsIn } from '../../agents/models/presets'
import { Sessions } from '../../sessions/sessions'
import { teamLeadsOf } from '../../sessions/teamLead'
import { stopSaid, suspendedOf } from '../../workflow/tasks/stopSaid'
import { contentOf, type ItemContent } from '../../store/threads/itemContent'
import { shownOfMessage } from '../../store/threads/threads'
import { placeOf, type PlacesRead, ReadAt, SHOWN_BRANCH, type QueriesKit, type Store, WorktreeDetails } from './kit'

/*
 * Where a task stands, as its card says it on every screen: worked out from the task, its plan, its run, its sessions,
 * its pull requests and its worktrees (cards.ts keeps what it works out).
 */

/** A card's offer of a preset, as its content takes it: none where there is none. */
/**
 * The step a task shows while Althar carries the merge the person asked for (`carriesMerge`): in its merge queue, its checks
 * running, else merging, as the window's own merging task says it (data/merges).
 */
const carriedStep = (shown: { readonly queued?: boolean | undefined; readonly checks: { readonly outcome: string } | null } | null) =>
  shown?.queued === true ? 'merge_queue' : shown?.checks?.outcome === 'running' ? 'checks_running' : 'merging'

const offering = <A>(presetOffer: A | undefined) => (presetOffer === undefined ? {} : { presetOffer })

/** A plan's steps short of usage before it starts. A reading moves with no change of the task: a card that says one isn't kept. */
const shortOf = (projectId: string, steps: ReadonlyArray<PlanStep>) =>
  Effect.gen(function* () {
    yield* noteUnsure('what its agents have left')
    const short = yield* shortSteps(projectId, steps).pipe(Effect.orElseSucceed(() => []))
    return short.length === 0 ? {} : { short }
  })

/** Why a plan's reviewer isn't the one it had (`PlanParameters.reviewerNote`), while the reviewer put on then still reviews it. */
const reviewerNoteOf = (
  parameters: unknown,
  steps: ReadonlyArray<{ readonly key: string; readonly agentId: string; readonly model: string | null }>,
) => {
  const instead = field(parameters, 'reviewerNote')
  const why = text(instead, 'why')
  const model = field(instead, 'model')
  const review = steps.find((step) => step.key === 'review')
  return why !== '' && review?.agentId === text(instead, 'agentId') && review.model === (typeof model === 'string' ? model : null)
    ? { reviewerNote: why }
    : {}
}

/**
 * How a task another waits for stands, from its card (workspace/tasks/waits.ts): before its lead starts, under way (in review once its pull
 * request is open), stuck where it waits on the person or stopped, and in review once it is the person's to merge.
 */
export const blockerStands = (card: Pick<TaskCard, 'phase' | 'change'>): BlockerStanding => {
  switch (card.phase) {
    case 'drafting':
    case 'planned':
    case 'held':
      return 'planned'
    case 'running':
      return card.change?.state === 'open' ? 'review' : 'working'
    case 'waiting':
    case 'stopped':
      return 'stuck'
    case 'ready':
    case 'kept':
      return 'review'
    case 'settled':
      return 'merged'
  }
}

const decodeChoice = Schema.decodeUnknownOption(LimitChoice)
/** One who could take a held step over, as its hold kept it; one that doesn't read is left out. */
const choiceOf = (value: unknown) => Option.toArray(decodeChoice(value))

/**
 * A task's card in the coordinator's thread: where it stands, worked out
 * from its plan, its run, the calls waiting and the agents working.
 */
export const standingReads = ({ instance, config, linksOf, gitOf }: QueriesKit) => {
  // How long a draft waits for its plan before it is the person's (DRAFTING_MS unless a test says otherwise).
  const draftingMs = Duration.toMillis(config.drafting ?? Duration.millis(DRAFTING_MS))

  /**
   * What waits on a task's branch for Ship (a task is a conversation plus parts, "A tweak waits for Ship"): since its first
   * hold, and how many commits, those ahead of its open pull requests and those in none yet. The latter are already known
   * when it has a pull request history. Read them for a branch with no pull request only if it has a hold.
   */
  // What waits for Ship (`held`, commits counted from git), and whether it is held at all (`waits`, its phase): a read
  // without worktree details counts no commits, but a hold still has it wait, kept or ready, never read stopped.
  const heldOf = (taskId: string, after: number | undefined) =>
    Effect.gen(function* () {
      const changes = yield* Changes
      const [first] = yield* changes.holds(taskId).pipe(Effect.orElseSucceed(() => []))
      if (first === undefined) return { held: undefined, waits: false }
      if (!(yield* WorktreeDetails)) return { held: undefined, waits: true }
      const open = yield* changes.aheadOfOpen(taskId).pipe(Effect.orElseSucceed(() => []))
      const unpublished =
        after ??
        (yield* changes.unshipped(taskId, { kept: true }).pipe(Effect.orElseSucceed(() => []))).reduce(
          (sum, one) => sum + one.commits.length,
          0,
        )
      const commits = open.reduce((sum, one) => sum + one.count, unpublished)
      // Held with nothing left to send, as where the person pushed it by hand, it waits on nothing: Ship lets go of it.
      return commits === 0 ? { held: undefined, waits: false } : { held: { since: first.heldAt, commits }, waits: true }
    })

  /** The machine-wide places from the same count that admits work. */
  const readWorkPlaces = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    const now = yield* (yield* Busy).now
    const ids = new Set(now.holders.map((holder) => holder.taskId))
    const tasks =
      ids.size === 0 ? [] : yield* sql<{ id: string; title: string }>`SELECT id, title FROM tasks WHERE id IN ${sql.in([...ids])}`
    const titles = new Map(tasks.map((task) => [task.id, task.title]))
    return {
      ...now,
      away: now.holders.map((holder) => holder.workerId),
      holders: yield* Effect.forEach(now.holders, (holder) =>
        Effect.gen(function* () {
          const live = holder.threadId !== null ? yield* sessions.running(holder.threadId) : Option.none()
          return {
            taskId: holder.taskId,
            title: titles.get(holder.taskId) ?? '',
            threadId: holder.threadId,
            kept: holder.kept,
            role: holder.helper !== undefined ? ('helper' as const) : holder.review === true ? ('reviewer' as const) : ('lead' as const),
            reason: holder.reason,
            ...(Option.isSome(live) ? { agentId: live.value.agentId } : {}),
            running: holder.kept && Option.isSome(live) ? live.value.background.filter((left) => left.ended === null) : [],
          }
        }),
      ),
    }
  })

  // Cards on the same read see the same holders even if an agent starts while the board is being assembled.
  const workPlaces = Effect.gen(function* () {
    const read = yield* ReadAt
    if (read === null) return yield* readWorkPlaces
    if (read.places !== undefined) return yield* Deferred.await(read.places)
    const places = Deferred.makeUnsafe<PlacesRead, SqlError.SqlError>()
    read.places = places
    return yield* readWorkPlaces.pipe(Effect.onExit((exit) => Deferred.done(places, exit)))
  })

  /**
   * What a task with work waiting says it waits for. None while one of its own agents is starting or in a turn: the task is at
   * work, and what else of it waits (a helper, say) goes on beside that. Else the count and holders are every agent at
   * work here, those on workers left out, as the load peek counts them. Held back for now, it says why. Waiting for the
   * workspace's worker its plan placed it on, what holds it is the tasks at work there, against that worker's own number, by
   * the worker's name.
   */
  const queuedNow = (taskId: string) =>
    Effect.gen(function* () {
      const busy = yield* Busy
      const { away, ...now } = yield* workPlaces
      if (now.holders.some((holder) => holder.taskId === taskId && holder.reason !== 'background')) return null
      const held = (yield* busy.held).get(taskId)
      const worker = (yield* busy.waitsForWorker).get(taskId)
      const holders = now.holders.filter((_, i) => away[i] === worker)
      // Waiting for its worker, it waits for as many tasks at work there as the worker's own number.
      if (worker !== undefined) {
        const load = (yield* busy.workers).get(worker)
        return {
          ...now,
          busy: load?.running.length ?? new Set(holders.map((holder) => holder.taskId)).size,
          atOnce: load?.atOnce.count ?? 1,
          holders,
          worker: enrolledName(config.workers, worker),
        } satisfies Queued
      }
      return { ...now, busy: holders.length, holders, ...(held === undefined ? {} : { held }) } satisfies Queued
    })

  /*
   * A settled task's kind, by the task, with when it settled: it is read
   * from git once, not each time its card is. One entry a task, for the
   * tasks whose cards were read last: settling again replaces it, and
   * one long unread is read from git again.
   */
  const settledKinds = new Map<string, { readonly as: string; readonly kind: TaskCard['kind'] }>()

  /** How long a task is between agents, or its lead's commits on their way up, before it is the person's (`betweenAgents`). */
  const betweenMs = config.betweenAgents === undefined ? BETWEEN_AGENTS_MS : Duration.toMillis(config.betweenAgents)

  /**
   * Whether Althar no longer sees the checks on a task's pull request's head through: they have run longer than it waits for
   * them, or it gave up on them so, or its host won't show them (ADR-041), when what it last read of them never changes.
   */
  const ranTooLong = (taskId: string, head: string | null) =>
    Effect.gen(function* () {
      if (head === null) return false
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ since: string | null }>`
        SELECT
          (SELECT min(o.observed_at) FROM observations o JOIN external_links l ON l.id = o.subject_id
            WHERE o.subject_type = 'external_link' AND l.task_id = ${taskId} AND l.kind = 'change' AND o.kind = 'checks_running'
            AND json_extract(o.payload, '$.id') = ${`running:${head}`}) AS since`
      // What gave up on them, and when checks were run again: payloads read here, as no column keeps their ids.
      const said = yield* sql<{ kind: string; at: string; payload: string }>`
        SELECT o.kind, o.observed_at AS at, o.payload FROM observations o JOIN external_links l ON l.id = o.subject_id
          WHERE o.subject_type = 'external_link' AND l.task_id = ${taskId} AND l.kind = 'change'
            AND o.kind IN ('checks_stuck', 'checks_unreadable', 'checks_rerun')`
      const idOf = (payload: string) => (JSON.parse(payload) as { readonly id?: unknown }).id
      // Run again since, its clock starts with that attempt, and an earlier attempt given up on as stuck is behind it, as the
      // runtime's (`stuckOn`).
      const rerunAt = lastRerunAt(
        said.filter((one) => one.kind === 'checks_rerun'),
        head,
      )
      const gaveUp = said.some((one) => {
        const id = idOf(one.payload)
        return one.kind === 'checks_unreadable'
          ? id === `unreadable:${head}`
          : one.kind === 'checks_stuck' &&
              typeof id === 'string' &&
              id.startsWith(`stuck:${head}`) &&
              (rerunAt === null || one.at > rerunAt)
      })
      if (gaveUp) return true
      if (row === undefined || row.since === null) return false
      const since = rerunAt !== null && rerunAt > row.since ? rerunAt : row.since
      const limit = Duration.toMillis(config.checksStuck ?? STUCK_AFTER)
      return (yield* nowFor(since, limit)) - Date.parse(since) >= limit
    })
  const SETTLED_KEPT = 1_000

  /** Whether a task has made something on its branch: commits, or changes not committed yet, its evidence aside. */
  const madeOf = (taskId: string) =>
    Effect.map(gitOf(taskId, { changed: true, here: false }), (said) => said.commits > 0 || said.files.length > 0).pipe(
      Effect.orElseSucceed(() => false),
    )

  /**
   * What a plain task's lead handed back: the pictures in its latest
   * report's evidence, and the files it named in what it said since its
   * latest run began (since it began, without one).
   */
  const handedFor = (threadId: string, report: ItemContent<'step_result'> | undefined, since: string | null) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const said = yield* sql<{ content: string }>`
        SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'agent_message'
          AND created_at >= ${since ?? ''} AND json_array_length(json_extract(content, '$.files')) > 0
        ORDER BY sequence`
      return handedOf(
        report,
        said.flatMap((message) => contentOf('agent_message', message.content) ?? []),
      )
    })

  /** A task's card as one waiting for it reads it, or none where it can't be read: how it stands, nothing of what it waits for. */
  const shallowCard = (taskId: string): Effect.Effect<TaskCard | undefined, never, Store> =>
    standingFor(taskId, undefined, true).pipe(
      Effect.map((standing) => standing?.card),
      Effect.orElseSucceed(() => undefined),
    )
  /** The tasks it waits for, in the order named, each with how it stands: its card's `waitsFor`, absent where none. */
  const blockersFor = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql<{ taskId: string; slug: string; title: string; threadId: string; state: string }>`
        SELECT b.id AS task_id, b.slug, b.title, t.id AS thread_id,
          CASE WHEN w.cleared_at IS NULL THEN b.state ELSE 'done' END AS state FROM task_waits w
        JOIN tasks b ON b.id = w.on_task_id JOIN threads t ON t.task_id = b.id AND t.kind = 'task'
        WHERE w.task_id = ${taskId} ORDER BY w.created_at, w.rowid`
      if (rows.length === 0) return {}
      const waitsFor = yield* Effect.forEach(rows, ({ state, ...blocker }) =>
        Effect.gen(function* () {
          if (state === 'done') return { ...blocker, stands: 'merged' as const }
          if (state === 'abandoned') return { ...blocker, stands: 'abandoned' as const }
          const card = yield* shallowCard(blocker.taskId)
          return { ...blocker, stands: card === undefined ? ('planned' as const) : blockerStands(card) }
        }),
      )
      return { waitsFor }
    })
  /** The open tasks that wait for it, before they start: its card's `waitedBy`, absent where none. */
  const waitersOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const waitedBy = yield* sql<{ taskId: string; slug: string; title: string; threadId: string }>`
        SELECT k.id AS task_id, k.slug, k.title, t.id AS thread_id FROM task_waits w
        JOIN tasks k ON k.id = w.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE w.on_task_id = ${taskId} AND w.cleared_at IS NULL AND k.state IN ('draft', 'open') AND ${sql.unsafe(unstartedIn('k'))}
        ORDER BY w.created_at, w.rowid`
      return waitedBy.length === 0 ? {} : { waitedBy }
    })
  /**
   * Where a task stands, read from it, its plan, its run and its sessions: what its card and its header show, with its
   * project. Its links, where they are read already.
   */
  const standingFor = (
    taskId: string,
    links?: {
      readonly issue: IssueSummary | null
      readonly issueConnection: string | null
      readonly fromIssues: ReadonlyArray<IssueSummary & { readonly link: string; readonly connectionId: string | null }>
      readonly changes: ReadonlyArray<ChangeSummary>
    },
    /** Read only for how it stands, as a task waiting for it says: without what it waits for in turn. */
    shallow = false,
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const worktreeDetails = yield* WorktreeDetails
      // Commits after its last pull request merged or closed, in none yet: something for the person to ship (ADR-034). Read
      // from git before the store, so a round of work that opens meanwhile shows as it is, not a settled task with its commit.
      // By repository: one whose pull request is still open takes pushes instead.
      const [shipping] = yield* sql<{ state: string; changes: number }>`
        SELECT k.state, (SELECT count(*) FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change') AS changes
        FROM tasks k WHERE k.id = ${taskId}`
      const after =
        worktreeDetails && shipping !== undefined && shipping.changes > 0 && shipping.state !== 'abandoned'
          ? yield* (yield* Changes).unshipped(taskId, { kept: true }).pipe(Effect.orElseSucceed(() => []))
          : []
      const [task] = yield* sql<{
        projectId: string
        threadId: string
        title: string
        slug: string
        state: string
        settledAt: string | null
        keptAt: string | null
        createdAt: string
        branch: string | null
        planId: string | null
        planState: string | null
        parameters: string | null
        startsAt: string | null
        proposedAt: string | null
        runState: string | null
        runAt: string | null
        attemptAt: string | null
        step: string | null
        shipAt: string | null
        waiting: number
        issueDrafts: number
        issueChanges: number
        review: string | null
        lead: string | null
        leadModel: string | null
        leadEffort: string | null
        firstSession: string | null
        lastEnded: string | null
        turns: number
        settingUp: number | null
        starting: number
        held: string | null
        heldFor: string | null
        roundWaits: number
        answersWait: number
        turnWaits: number
        runPlan: string | null
        local: number
        shelf: string | null
        artifactChat: number
        artifactCanvasId: string | null
        toward: string | null
        parentId: string | null
        parentSlug: string | null
        parentTitle: string | null
        parentThread: string | null
      }>`
        SELECT k.project_id, t.id AS thread_id, k.title, k.slug, k.state, k.settled_at, k.kept_at, k.created_at,
          ${sql.unsafe(SHOWN_BRANCH)},
          p.id AS plan_id, p.state AS plan_state, p.parameters, p.starts_at, p.proposed_at,
          r.state AS run_state, r.created_at AS run_at, r.plan_id AS run_plan,
          -- Its latest attempt: carried on after a stop, the run is timed from there, not across the time it stood still.
          -- Settled, it is timed to when it settled: from the last attempt before that, not one of a later run that came to nothing.
          CASE WHEN k.settled_at IS NOT NULL AND r.state <> 'running' AND r.created_at > k.settled_at
            THEN (SELECT max(ra.started_at) FROM run_attempts ra JOIN runs rr ON rr.id = ra.run_id
              WHERE rr.task_id = k.id AND ra.started_at <= k.settled_at)
            ELSE (SELECT max(started_at) FROM run_attempts WHERE run_id = r.id) END AS attempt_at,
          (SELECT n.node_key FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            WHERE e.run_id = r.id AND a.state IN ('admitted', 'running', 'held') ORDER BY a.admitted_at DESC LIMIT 1) AS step,
          -- Its Ship's stop past its push, kept on its run as it gets there.
          CASE WHEN r.state = 'running' THEN json_extract(r.parameters, '$.ships.at') END AS ship_at,
          -- A step held until an agent's usage limit resets, or until a place among the agents at work here frees.
          (SELECT a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            WHERE e.run_id = r.id AND a.state = 'held' ORDER BY a.admitted_at DESC LIMIT 1) AS held,
          (SELECT a.hold_reason FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            WHERE e.run_id = r.id AND a.state = 'held' ORDER BY a.admitted_at DESC LIMIT 1) AS held_for,
          -- A conflict, or the checks on one, its lead is to be asked about once it has a place.
          (SELECT count(*) FROM conflict_resolutions c WHERE c.task_id = k.id AND c.state = 'resolving' AND c.waiting IS NOT NULL)
            AS round_waits,
          -- An answer kept until its agent has a place to carry on.
          (SELECT count(*) FROM attention_requests x WHERE x.task_id = k.id AND x.kind = 'question' AND x.state = 'answered'
            AND json_extract(x.payload, '$.waitsForPlace') IS NOT NULL) AS answers_wait,
          -- A turn of its lead or reviewer that waits for a place.
          (SELECT count(*) FROM threads h WHERE h.task_id = k.id AND h.waits_for_place IS NOT NULL) AS turn_waits,
          -- Whether it works Local, in its repositories' own checkouts here (ADR-091).
          (SELECT count(*) FROM folders lw WHERE lw.task_id = k.id AND lw.device_id = ${instance.deviceId} AND lw.kind = 'checkout')
            AS local,
          k.shelf, k.artifact_chat, k.artifact_canvas_id,
          -- The branch its work goes into, where it isn't the default (ADR-093): its first repository's that says one.
          (SELECT tw.toward FROM folders tw JOIN repository_bindings tb ON tb.id = tw.binding_id
            WHERE tw.task_id = k.id AND tw.device_id = ${instance.deviceId} AND tw.toward IS NOT NULL
            ORDER BY tb.created_at, tb.rowid LIMIT 1) AS toward,
          -- The task a lead started it from, where one did (ADR-097): its card says "started by" it.
          k.parent_task_id AS parent_id,
          (SELECT pk.slug FROM tasks pk WHERE pk.id = k.parent_task_id) AS parent_slug,
          (SELECT pk.title FROM tasks pk WHERE pk.id = k.parent_task_id) AS parent_title,
          (SELECT pt.id FROM threads pt WHERE pt.task_id = k.parent_task_id AND pt.kind = 'task') AS parent_thread,
          (SELECT count(*) FROM attention_requests x WHERE x.task_id = k.id AND x.state = 'open') + ${sql.unsafe(issueCardsWaiting('k'))} AS waiting,
          ${sql.unsafe(issueDraftsWaiting('k'))} AS issue_drafts,
          ${sql.unsafe(issueChangesWaiting('k'))} AS issue_changes,
          (SELECT s.id FROM threads s WHERE s.task_id = k.id AND s.kind = 'step' AND s.node_key = 'review' LIMIT 1) AS review,
          (SELECT agent_id FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead,
          (SELECT model FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead_model,
          (SELECT effort FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead_effort,
          (SELECT min(started_at) FROM provider_sessions WHERE thread_id = t.id) AS first_session,
          -- When its last agent went: for a moment after, with nothing that says why, the next is on its way (DEV-173).
          (SELECT max(s.ended_at) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id WHERE h.task_id = k.id)
            AS last_ended,
          -- Whether its lead has had a turn yet: before its first, no agent has worked on it.
          (SELECT count(*) FROM turn_deliveries d WHERE d.thread_id = t.id) AS turns,
          -- Its folder being set up (Setups.ts): whether by the setup kept for its repository (1), else the install its
          -- lockfile names (0); null for none under way. Begun since its lead's last turn was asked for, as its folder opens
          -- again on its worker when it is resumed: what its next turn waits for, never one left open from before.
          (SELECT json_extract(i.content, '$.kept') FROM thread_items i WHERE i.thread_id = t.id AND i.kind = 'setup'
            AND json_extract(i.content, '$.ended') IS NULL
            AND i.created_at >= coalesce((SELECT max(d.requested_at) FROM turn_deliveries d WHERE d.thread_id = t.id), '')
            ORDER BY i.sequence DESC LIMIT 1) AS setting_up,
          -- A step admitted and not yet running, or a session still starting: its agent is on its way.
          (SELECT count(*) FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            WHERE e.run_id = r.id AND a.state = 'admitted')
          + (SELECT count(*) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
            WHERE h.task_id = k.id AND s.state = 'starting') AS starting
        FROM tasks k
        JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        LEFT JOIN folders w ON w.id = (SELECT f.id FROM folders f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ${instance.deviceId} ORDER BY fb.created_at, fb.rowid LIMIT 1)
        -- Its plan; discarded before it began, the one it was discarded with, which discarding declined: its card keeps it.
        LEFT JOIN task_plans p ON p.id = (
          SELECT id FROM task_plans
          WHERE task_id = k.id AND (state IN ('proposed', 'accepted') OR (k.state = 'abandoned' AND state = 'declined'))
          ORDER BY state IN ('proposed', 'accepted') DESC, proposed_at DESC LIMIT 1)
        LEFT JOIN runs r ON r.id = (SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC LIMIT 1)
        WHERE k.id = ${taskId}`
      if (task === undefined) return undefined
      // The coordinator's turn that made it, where one covers its making: still open, or over. A draft's plan comes in
      // that turn, and once it is over without one the draft is the person's. Only the coordinator drafts: a lead's turn
      // on another task, open or over, says nothing of this draft's plan. Read by thread and time, so each uses an index.
      const [madeIn] = yield* sql<{ madeInTurn: number; madeInOpenTurn: number }>`
        SELECT
          EXISTS (SELECT 1 FROM turn_deliveries d
            WHERE d.thread_id = h.id AND d.requested_at <= ${task.createdAt}
              AND coalesce(d.ended_at, '9999') >= ${task.createdAt}) AS madeInTurn,
          EXISTS (SELECT 1 FROM turn_deliveries d
            WHERE d.thread_id = h.id AND d.requested_at <= ${task.createdAt} AND d.ended_at IS NULL) AS madeInOpenTurn
        FROM threads h WHERE h.project_id = ${task.projectId} AND h.kind = 'coordinator' LIMIT 1`
      const madeInTurn = madeIn?.madeInTurn ?? 0
      const madeInOpenTurn = madeIn?.madeInOpenTurn ?? 0
      const [latest] = yield* sql<{ content: string; sequence: number }>`
        SELECT content, sequence FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'step_result'
          AND step IN ('implement', 'settle') ORDER BY sequence DESC LIMIT 1`
      const report = latest === undefined ? undefined : contentOf('step_result', latest.content)
      // A conflict round: its lead is at work on it, though between turns, or it is the person's now.
      const round = yield* (yield* Changes).conflictStanding(taskId)
      // A change in Althar's hands is under way while its checks run, and while its lead fixes them (ADR-040).
      const hands = task.runState === 'succeeded' ? yield* (yield* Changes).inHands(taskId).pipe(Effect.orElseSucceed(() => null)) : null
      const seeing = hands !== null && !hands.given
      // Checks that failed, whoever has looked, are its lead's to see through: under way while the checks on its fix run, and
      // why they are the person's where they are (ADR-070).
      const fixing = task.state === 'open' ? yield* (yield* Changes).fixing(taskId).pipe(Effect.orElseSucceed(() => null)) : null
      const checksRun = (seeing && hands.running) || fixing?.running === true
      const resolving = round?.state === 'resolving' ? round : undefined
      // Waiting on the checks of the merge a round pushed: under way, the lead asked again should they fail.
      const roundChecks = round?.state === 'checking'
      // Conflicting, and about to go to its lead as Althar next looks at it: on its way back to work, not the person's.
      const due = round?.state === 'due'
      const lead = yield* sessions.running(task.threadId)
      const reviewer = task.review === null ? Option.none() : yield* sessions.running(task.review)
      const working = task.starting > 0 || Option.isSome(lead) || Option.isSome(reviewer)
      // An agent mid-turn: work under way, whatever the run that came before it said.
      const busy =
        task.starting > 0 ||
        Option.exists(lead, (session) => session.turnRunning) ||
        Option.exists(reviewer, (session) => session.turnRunning)
      // What the person asked of its lead, its turn not begun yet: Fix it on a review after a merge, which says so from the
      // moment it is answered until the turn that takes it is over (its folder coming back, its lead starting, are on the
      // way meanwhile); or a message waiting for a lead that holds a session. Under way, as the turn is, so a merged task
      // is never settled, nor stopped, in the moment between the asking and the turn. Words whose latest turn failed, as on a
      // lost connection outside any step, wait for Try again or the person's next message, not for a turn: the turn is over,
      // failed, and says so with its Try again. Unless that failure goes again by itself.
      const [askedOf] = yield* sql<{ fixSince: string | null; told: number; takenSince: string | null }>`
        SELECT
          (SELECT r.updated_at FROM merge_reviews r WHERE r.task_id = ${taskId} AND r.state = 'fixing'
            AND NOT EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = ${task.threadId}
              AND d.ended_at IS NOT NULL AND d.ended_at >= r.updated_at)
            ORDER BY r.updated_at DESC LIMIT 1) AS fix_since,
          EXISTS (SELECT 1 FROM user_inputs i WHERE i.thread_id = ${task.threadId} AND i.state = 'queued'
            AND i.sender_kind IN ('window', 'paired_device')
            AND NOT EXISTS (SELECT 1 FROM turn_deliveries d
              WHERE d.id = (SELECT di.delivery_id FROM turn_delivery_inputs di JOIN turn_deliveries l ON l.id = di.delivery_id
                WHERE di.user_input_id = i.id ORDER BY l.requested_at DESC, l.rowid DESC LIMIT 1)
                AND d.state = 'failed'
                -- What goes again by itself: a usage limit's reset, a fresh session for a lost one, a refused prompt shortly,
                -- and a step held for its connection, which carries on once it is back (ADR-060).
                AND coalesce(d.error_class, '') NOT IN ('usage_limit', 'session_lost', 'turn_in_progress')
                AND NOT (d.error_class = 'transient' AND EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                  JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
                  WHERE a.provider_session_id = d.provider_session_id AND r.state = 'running'
                    AND (a.state IN ('admitted', 'running') OR (a.state = 'held' AND a.hold_reason = 'agent_unavailable')))))) AS told,
          (SELECT d.requested_at FROM turn_deliveries d WHERE d.thread_id = ${task.threadId} AND d.origin = 'person'
            AND d.state IN ('pending', 'delivered') AND d.ended_at IS NULL
            ORDER BY d.requested_at DESC LIMIT 1) AS taken_since
        FROM tasks t WHERE t.id = ${taskId}`
      const asked =
        !busy &&
        task.state !== 'abandoned' &&
        ((askedOf?.fixSince != null && stillAsked(askedOf.fixSince, yield* nowFor(askedOf.fixSince, ASKED_MS), ASKED_MS)) ||
          // The turn taking it is claimed, then its input delivered, and only after that is the session busy: none of those
          // moments leaves the task settled.
          ((askedOf?.told === 1 ||
            (askedOf?.takenSince != null && stillAsked(askedOf.takenSince, yield* nowFor(askedOf.takenSince, ASKED_MS), ASKED_MS))) &&
            Option.isSome(lead)))
      // A turn of its lead or reviewer, outside any step, waits for its account's usage limit to reset (sessions/sessions.ts): held for
      // the limit, as a step would be, never waiting for a place, however many agents are at work.
      const usageOut = busy
        ? undefined
        : [lead, reviewer].flatMap((session) =>
            Option.isSome(session) && session.value.usageOut !== undefined ? [session.value.usageOut] : [],
          )[0]
      const usageWaits: HeldForLimit | null =
        usageOut === undefined ? null : { agentId: usageOut.agentId, accountId: usageOut.accountId, until: usageOut.until }
      // Waiting for a place among the agents at work on this machine: under way, and it starts on its own.
      const queued = task.heldFor === 'machine_busy' || task.roundWaits > 0 || task.answersWait > 0 || task.turnWaits > 0
      // Waiting so with none of its agents at work, it is up next (ADR-065): under way, it continues first; before any agent
      // has worked on it, whatever its kind, it is in its project's line. Where it stands there, and who holds the places,
      // move with the other tasks and the agents at work, which no change of its says: a card that waits so isn't kept.
      if (queued && task.state !== 'abandoned') yield* noteUnsure('its turn')
      // What it waits for, read before where it stands in the line: one of its agents at work (Busy has it at once) means it
      // waits for none, and the line read from the store may not have caught up yet, so it isn't in the line either.
      const waiting = queued && task.state !== 'abandoned' ? yield* queuedNow(taskId) : null
      const line = waiting === null ? null : yield* placeOf(taskId)
      // Local, its first step held for its checkout: what it waits for, where it isn't the person's answer (ADR-091).
      const waitsForCheckout = task.heldFor === 'checkout' ? checkoutWaitOf(task.held) : null
      const externalWait = task.heldFor === 'external' ? externalWaitOf(task.held) : undefined
      // Held for a usage limit or the connection, or for its checkout, none of its agents in a turn, it goes on by itself:
      // up next too.
      const paused =
        !queued &&
        !busy &&
        (task.heldFor === 'usage_limit' || task.heldFor === 'agent_unavailable' || waitsForCheckout !== null || usageWaits !== null)
      const unshipped =
        after.length === 0
          ? null
          : {
              commits: after.reduce((sum, one) => sum + one.commits.length, 0),
              add: after.reduce((sum, one) => sum + one.add, 0),
              del: after.reduce((sum, one) => sum + one.del, 0),
            }
      // Held for Ship (a task is a conversation plus parts, "A tweak waits for Ship"): what the person's turns with its lead
      // committed after its plan waits on its branch, on its open pull requests or after the last, and only Ship sends it up.
      const { held, waits: heldWaits } = yield* heldOf(taskId, shipping?.changes === 0 ? undefined : (unshipped?.commits ?? 0))
      // A reply the person hasn't seen (a task is a conversation plus parts): its lead answered a turn their words began after
      // its plan, since they last had the task open. It waits in Needs you until they open it, settled or not.
      const replied = yield* repliedAt(taskId)
      // Its review after a merge (a task is a conversation plus parts): under way beside its other work, or what it found,
      // which brings it back to Needs you, settled or not, until the person says Fix it or Leave it.
      const afterMerge = yield* afterMergeOf(taskId)
      // How many changes it holds: its own worktrees, each a change's, those whose folder went included.
      const [counted] = yield* sql<{ n: number }>`
        SELECT count(*) AS n FROM folders WHERE task_id = ${taskId} AND access = 'write' AND reviewing IS NULL
          AND state NOT IN ('failed', 'preparing')`
      const changeCount = counted?.n ?? 0
      // Someone else's pull request it reviews (DEV-96); and whether a draft of its review waits for the person.
      const reviewing = yield* reviewBriefOf(taskId)
      const [draftWaits] =
        reviewing === null
          ? []
          : yield* sql<{ id: string }>`
              SELECT id FROM review_drafts WHERE task_id = ${taskId} AND state IN ('pending', 'failed', 'uncertain') LIMIT 1`
      // Its lead's last turn was cut short (the person interrupted it, or declined a call) and nothing took it up again: the
      // session stays attached, but no agent is on it, so it is stopped, not under way.
      const [lastTurn] =
        busy || queued || Option.isNone(lead)
          ? []
          : yield* sql<{ state: string }>`
              SELECT state FROM turn_deliveries WHERE thread_id = ${task.threadId} ORDER BY requested_at DESC, rowid DESC LIMIT 1`
      const cutShort = lastTurn?.state === 'interrupted' && task.held === null
      // Its folder being set up, before its lead's first turn or as it is resumed, its lead's next turn waiting for it: under
      // way, its lead on its way, never stopped. Not while its lead is in a turn, which a setup begun meanwhile doesn't stop.
      const settingUp = task.settingUp !== null && !Option.exists(lead, (session) => session.turnRunning)
      // Before its lead's first turn no agent has worked on it: its plan started, it is under way, never stopped.
      const unstarted = task.turns === 0 && (task.planState === 'accepted' || task.runState === 'running')
      const read = links ?? (yield* linksOf(taskId))
      const { issue, issueConnection, fromIssues: issues, changes } = read
      // The first still open, for the person to act on: one merged while another isn't leaves the other. Else its latest.
      const shown = changes.find((candidate) => candidate.state === 'open') ?? changes.at(-1) ?? null
      // A chat's latest exchange, as Scratch lists it: who said it, when, and its first line.
      const [lastSaid] =
        task.shelf === 'scratch'
          ? yield* sql<{ kind: string; text: string | null; createdAt: string }>`
              SELECT kind, json_extract(content, '$.text') AS text, created_at FROM thread_items
              WHERE thread_id = ${task.threadId} AND kind IN ('agent_message', 'user_message') ORDER BY sequence DESC LIMIT 1`
          : []
      const exchange =
        lastSaid === undefined
          ? undefined
          : {
              at: lastSaid.createdAt,
              by: lastSaid.kind === 'user_message' ? ('person' as const) : ('lead' as const),
              said: shownOfMessage(lastSaid.text ?? '').slice(0, 200),
            }
      // An aside's answer: its lead's latest report, unless the person asked it more since, when it is what its lead said
      // after they last did. Words its lead adds after reporting, with nothing asked between, only acknowledge the report.
      const [since] =
        task.shelf === 'scratch'
          ? yield* sql<{ askedAt: number | null; text: string | null }>`
              SELECT u.sequence AS askedAt, (SELECT json_extract(a.content, '$.text') FROM thread_items a
                WHERE a.thread_id = ${task.threadId} AND a.kind = 'agent_message' AND a.sequence > u.sequence
                  AND trim(coalesce(json_extract(a.content, '$.text'), '')) != ''
                ORDER BY a.sequence DESC LIMIT 1) AS text
              FROM (SELECT max(sequence) AS sequence FROM thread_items
                WHERE thread_id = ${task.threadId} AND kind = 'user_message') u`
          : []
      const reported = (report?.summary ?? '').trim()
      const askedSince = since?.askedAt != null && (latest === undefined || since.askedAt > latest.sequence)
      const answer =
        task.shelf !== 'scratch'
          ? undefined
          : askedSince || reported === ''
            ? shownOfMessage(since?.text ?? '') || (reported === '' ? undefined : reported)
            : reported
      // An aside opened with + whose person hasn't said anything in it yet: its lead waits for their first words.
      const [unsaid] =
        task.shelf === 'scratch' && exchange === undefined
          ? yield* sql<{ unsaid: number }>`
              SELECT (k.request IS NULL OR trim(k.request) = '')
                AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.thread_id = ${task.threadId})
                AND EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state != 'replaced'
                  AND json_extract(p.parameters, '$.aside') = 1) AS unsaid
              FROM tasks k WHERE k.id = ${taskId}`
          : []
      // Where each stands, by its latest pull request, for the card's one sentence and its marks: none yet, not shipped.
      const named = yield* sql<{ id: string; name: string | null; branch: string }>`
        SELECT id, name, branch FROM folders WHERE task_id = ${taskId} AND access = 'write' AND reviewing IS NULL
          AND state NOT IN ('failed', 'preparing') ORDER BY created_at, rowid`
      const marks =
        new Set(named.map((one) => one.name ?? '')).size < 2
          ? []
          : named.map((one) => {
              const pull = changes.findLast((candidate) => candidate.change?.id === one.id)
              const stands =
                pull === undefined
                  ? ('unshipped' as const)
                  : pull.state === 'merged'
                    ? ('merged' as const)
                    : pull.state === 'closed'
                      ? ('closed' as const)
                      : checkFailuresOf(pull).outcome === 'failed'
                        ? ('failing' as const)
                        : pull.draft
                          ? ('draft' as const)
                          : pull.checks?.outcome === 'running'
                            ? ('checking' as const)
                            : ('ready' as const)
              return { name: one.name ?? one.branch, stands }
            })
      // Its commits going up on their own, or its checks running with nothing of the person's before them: under way (DEV-173).
      // Some failed while the rest still run, they go to its lead once they end, unless its tries are spent, the lead brought
      // them to the person, or the person stopped it since (ADR-070).
      const appearing =
        shown !== null &&
        shown.head !== null &&
        (shown.checks === null || shown.checks.outcome === 'none') &&
        (yield* checksAppearing(taskId, shown.url, shown.head))
      const going =
        task.runState === 'succeeded' ? byItself(shown, { failuresGo: fixing?.failuresGo === true, checksAppearing: appearing }) : null
      // Not checks that ran too long, that Althar gave up on as so, or that it can't read (ADR-041): those are the person's. Commits made outside
      // a turn, which nothing pushes, aren't going up (`Changes.pushing`): those are the person's too.
      const goes = going === 'checks_running' && (yield* ranTooLong(taskId, shown?.head ?? null)) ? null : going
      // Its open errands, and whether one is a merge the person asked for that Althar carries on its own: waiting on checks,
      // however long they run, the queue or its turn. Nothing of it is the person's then, so it is under way, not ready.
      const errands = yield* errandRecords({ taskId })
      const carried = carriesMerge(errands, shown)
      // Its last agent gone a moment ago, no turn of its cut short and nothing that says why: the next is on its way, as a step
      // is started again or the call that says why comes, not stopped. Sessions reads its card again once the moment is over.
      const between =
        !busy &&
        !queued &&
        Option.isNone(lead) &&
        (task.runState === null || task.runState === 'running') &&
        betweenAgents(task.lastEnded, yield* nowFor(task.lastEnded, betweenMs), betweenMs) &&
        (yield* sql<{ state: string }>`
          SELECT state FROM turn_deliveries WHERE thread_id = ${task.threadId} ORDER BY requested_at DESC, rowid DESC LIMIT 1`)[0]
          ?.state !== 'interrupted'
      // Its round over, Althar opening its next pull request by itself: under way until it opens or can't (ADR-034).
      const opening = yield* (yield* Changes).openingNext(taskId)
      // A task only drafted, before its plan: no plan proposed or accepted, no run, no turn, never an agent. It is off the
      // board until its plan is proposed, as its card in the coordinator's thread is. While the turn that made it runs its
      // plan is on its way; once that turn is over without one, or after a time, it is the person's, as stopped.
      const drafting =
        task.state === 'draft' &&
        task.planState === null &&
        task.runState === null &&
        task.turns === 0 &&
        task.firstSession === null &&
        stillDrafting(task.createdAt, yield* nowFor(task.createdAt, draftingMs), draftingMs) &&
        (madeInOpenTurn === 1 || madeInTurn === 0)
      const ready = ((): TaskPhase => {
        if (task.state === 'abandoned') return 'settled'
        if (task.planState === 'proposed') return task.startsAt === null ? 'held' : 'planned'
        // A call waiting on the person, and work under way, come before anything else (ADR-034): work sent back isn't ready
        // again until its lead is done with the note, and a merged task whose lead works on it again is running.
        if (task.waiting > 0) return 'waiting'
        if (busy || queued || resolving !== undefined || opening || asked) return 'running'
        // Drafted, its plan not yet proposed: nowhere on the board yet.
        if (drafting) return 'drafting'
        // A review has no run: drafted, it is the person's to post, as a change is to accept. Posted, and written to again, it
        // is open once more: its lead answered, it is finished as a quick task is, the person's to settle (ADR-051).
        if (task.state === 'open' && (draftWaits !== undefined || reviewing?.posted != null)) return 'ready'
        // Its lead finished with nothing drafted to post, as where its draft couldn't be saved (DEV-315): nothing will post, so it
        // is the person's, to settle with Done or to tell its lead more, not stopped.
        if (task.state === 'open' && reviewing !== null && reviewing.drafted === false && task.turns > 0) return 'ready'
        // A review after one of its merges found something: the person's, Fix it or Leave it, whatever else of it stands.
        if (afterMerge?.state === 'found') return 'ready'
        // Held for Ship, it waits on the person's word, whatever its pushed head's checks say: Ship replaces that head. Not while
        // a run is under way, as Ship's own is as it reviews and sends what waited.
        if (heldWaits && task.runState !== 'running') return 'ready'
        // Merged, it is settled, unless commits after its pull requests are in none yet, or its lead answered the person since
        // they last had it open.
        if (task.state === 'done') return unshipped === null && replied === undefined ? 'settled' : 'ready'
        // Failing checks its lead is told or at are its lead's, not the person's, while they are (ADR-070, DEV-173): not once a
        // conflict round whose merge they fail on handed them back, its lead not told again.
        const withLead = fixing?.withLead === true && round?.state !== 'handed_back'
        if (task.runState === 'succeeded')
          return checksRun || withLead || roundChecks || due || goes !== null || carried ? 'running' : 'ready'
        if (task.runState !== null && task.runState !== 'running') return 'stopped'
        // Held for a reset, it carries on on its own: under way, not stopped.
        return (working && !cutShort) || task.held !== null || settingUp || unstarted || between ? 'running' : 'stopped'
      })()
      // Finished and kept for later by the person: out of Needs you as it is, until they write to it or settle it, commits
      // held for Ship included (Ship is there when it is opened). Not while a pull request of its own is open, however that
      // came after it was kept: that waits on the person on its host, which a kept row doesn't show.
      const keptStands = !changes.some((one) => one.state === 'open')
      const phase: TaskPhase = ready === 'ready' && task.keptAt !== null && keptStands ? 'kept' : ready
      // Stopped with no agent on it: what stopped its lead (the person declining a call, or interrupting; else Althar, or
      // nothing says), and when, so the board puts it among what waits on the person and says so.
      const stopped =
        phase !== 'stopped'
          ? undefined
          : yield* Effect.gen(function* () {
              // Suspended, its run stopped when its latest attempt ended: what stopped it is the turn that attempt ended in, not
              // one its lead was sent after without the run carried on, so a later turn doesn't make it stopped "just now".
              // Who suspended it is on record: Althar, as an automation's run out of time, or the coordinator, is no one's call.
              const suspended = task.runState === 'suspended' ? yield* suspendedOf(taskId) : undefined
              const until = suspended?.endedAt ?? null
              // Who stopped it, as stop_task recorded it: the coordinator or a lead, with why and where its work went on.
              const said = yield* stopSaid(taskId, suspended?.sequence ?? null, task.parentId)
              if (suspended?.actorId === instance.systemId || suspended?.actorId === instance.coordinatorId)
                return { by: 'althar' as const, at: until ?? task.runAt, ...said }
              const [turn] = yield* sql<{ state: string; startedAt: string; endedAt: string | null }>`
                SELECT state, requested_at AS startedAt, ended_at AS endedAt FROM turn_deliveries
                WHERE thread_id = ${task.threadId} AND (${until} IS NULL OR requested_at <= ${until})
                ORDER BY requested_at DESC, rowid DESC LIMIT 1`
              const [run] = yield* sql<{ endedAt: string | null }>`
                SELECT ended_at AS endedAt FROM runs WHERE task_id = ${taskId} ORDER BY created_at DESC LIMIT 1`
              // Null where nothing says when: the card then shows no time.
              const at = until ?? turn?.endedAt ?? run?.endedAt ?? task.runAt ?? task.firstSession ?? task.createdAt
              // The person's own Stop, on its card or in its menu; a reason or a fold said after it, by whoever said it.
              const theirs = { ...(suspended?.kind === 'person' ? { who: 'person' as const } : {}), ...said }
              if (turn === undefined || turn.state !== 'interrupted')
                return { by: run?.endedAt == null ? null : ('althar' as const), at, ...theirs }
              // Interrupted in a turn in which the person refused a call: they declined it; else they interrupted.
              const [refused] = yield* sql<{ id: string }>`
                SELECT d.id FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
                  JOIN provider_sessions s ON s.id = r.provider_session_id
                WHERE s.thread_id = ${task.threadId} AND d.outcome = 'reject'
                  AND d.decided_by_actor_id NOT IN (${instance.systemId}, ${instance.coordinatorId})
                  AND d.decided_at >= ${turn.startedAt} AND d.decided_at <= ${turn.endedAt ?? at}
                LIMIT 1`
              return { by: refused === undefined ? ('interrupted' as const) : ('declined' as const), at, ...theirs }
            })
      const parameters = parse(task.parameters)
      // Its lead's work on its worker that couldn't go up from there when it last tried, and why: until a push from there goes.
      const worker = field(parameters, 'workerId')
      const unpushed =
        task.planState === 'accepted' && task.state === 'open' && typeof worker === 'string' && worker !== ''
          ? pushFailedOf(taskId)
          : undefined
      const steps = field(parameters, 'steps')
      const planned = (Array.isArray(steps) ? steps : []).map((step) => {
        const model = field(step, 'model')
        // Its effort, whoever chose it, so the card shows it and a change made there keeps it.
        const effort = field(step, 'effort')
        return {
          key: text(step, 'key') === 'review' ? ('review' as const) : ('implement' as const),
          agentId: text(step, 'agentId'),
          model: typeof model === 'string' ? model : null,
          ...(typeof effort === 'string' ? { effort } : {}),
          skipped: field(step, 'skipped') === true,
        }
      })
      const end = text(parameters, 'end')
      // How hard its lead thinks: what its session is on, which it says once started; until then the plan's, while its lead is the plan's.
      const implement = planned.find((step) => step.key === 'implement')
      // A begun task's team is who leads from here, which may have changed through the composer without rewriting its plan.
      const team =
        task.planState === 'accepted' && implement !== undefined
          ? yield* teamLeadsOf(
              task.threadId,
              implement,
              text(parameters, 'leadChanged') || task.proposedAt,
              Option.getOrUndefined(yield* (yield* Sessions).running(task.threadId)),
            )
          : null
      const teamSteps = planned.map((step) => (step.key === 'implement' && team !== null ? team.next : step))
      const onPlan = task.lead === null || (task.lead === implement?.agentId && task.leadModel === implement.model)
      const leadEffort = task.leadEffort ?? (onPlan ? (implement?.effort ?? null) : null)
      // What it makes: its plan and its pull requests say so, whatever it wrote (a quick task stays plain until it is made a
      // change); for a review, git does too, by what is on its branch; for a task that settled, once, as nothing changes it
      // until it opens again.
      const quick = field(parameters, 'here') === true
      const reads = reviewing !== null && changes.length === 0
      // By its plan too: a quick task made a change in a round that was given up settles again at the same time, a change now.
      const settledAs = task.state === 'done' || task.state === 'abandoned' ? `${taskId}:${task.settledAt}:${quick}` : null
      const known = settledKinds.get(taskId)
      const kept = settledAs !== null && known?.as === settledAs ? known.kind : undefined
      const kind =
        kept ?? kindOf({ reviewing, end, changes: changes.length, quick, made: reads && worktreeDetails ? yield* madeOf(taskId) : false })
      settledKinds.delete(taskId)
      if (settledAs !== null && worktreeDetails) settledKinds.set(taskId, { as: settledAs, kind })
      for (const oldest of settledKinds.keys()) if (settledKinds.size > SETTLED_KEPT) settledKinds.delete(oldest)
      const card = {
        taskId,
        // One plain line at most, for its card in the coordinator's thread, the board's having none: nothing the card's word, chip
        // or checks say already, as a ready task's queued pull request is "In the merge queue" by its word.
        errands: errandCardLines(errands, shown, { queueShown: phase === 'ready' }),
        threadId: task.threadId,
        title: task.title,
        slug: task.slug,
        phase,
        ...(stopped === undefined ? {} : { stopped }),
        // Stopped, with its pull request ready to merge as it is: still the person's to accept, next to Carry on.
        ...(phase === 'stopped' && isMergeable(shown) ? { mergeable: true } : {}),
        // Its folder being set up before its lead's first turn: the install its lockfile names, or the setup kept for it.
        ...(settingUp ? { settingUp: task.settingUp === 1 ? ('kept' as const) : ('install' as const) } : {}),
        kind,
        // Started by another task's lead: that task, which the card names.
        ...(task.parentId === null || task.parentSlug === null || task.parentTitle === null || task.parentThread === null
          ? {}
          : { startedBy: { taskId: task.parentId, slug: task.parentSlug, title: task.parentTitle, threadId: task.parentThread } }),
        // The worker it runs on now, as its plan places it once started: the board names it on the card.
        ...((one) => (task.planState === 'accepted' && typeof one === 'string' && one !== '' ? { workerId: one } : {}))(
          field(parameters, 'workerId'),
        ),
        // What a plain task handed back, small on its card while it waits for the person.
        handed: kind === 'plain' ? yield* handedFor(task.threadId, report, task.runAt) : null,
        reviewing,
        // Once its plan has begun, when a change of its reviewer would take effect: the person's dialog reads it.
        ...(task.planState === 'accepted' && task.state === 'open' ? { reviewerChange: yield* reviewerChange(taskId) } : {}),
        // The review its lead or the coordinator offered it, while the offer stands: its line in the thread reads it.
        ...(yield* Effect.map(
          reviewOfferOf({
            taskId,
            open: task.planState === 'accepted' && task.state === 'open',
            steps: planned,
            reviewsAfterMerge: field(parameters, 'reviewAfterMerge') === true,
            reads: field(parameters, 'reads') === true,
            pulls: changes,
          }),
          (offer) => (offer === undefined ? {} : { reviewOffer: offer }),
        )),
        plan:
          task.planId === null
            ? null
            : {
                id: task.planId,
                steps: teamSteps,
                ...(task.planState === 'proposed' && config.workers !== undefined
                  ? yield* workerRequirementFields(
                      taskId,
                      workspaceOnlyOf({
                        here: field(parameters, 'here') === true,
                        workspaceOnly: ((one) => (typeof one === 'boolean' ? one : undefined))(field(parameters, 'workspaceOnly')),
                      }),
                      field(parameters, 'reads') === true,
                    )
                  : {}),
                ...(task.planState === 'proposed' ? placedOn(parameters) : {}),
                ...(task.planState === 'proposed' ? yield* shortOf(task.projectId, teamSteps) : {}),
                startsAt: task.planState === 'proposed' ? task.startsAt : null,
                ...(task.planState === 'proposed' && task.startsAt !== null && task.proposedAt !== null
                  ? { startsAfter: Math.max(0, Math.round((Date.parse(task.startsAt) - Date.parse(task.proposedAt)) / 1000)) }
                  : {}),
                reason: text(parameters, 'reason') || null,
                end: end === 'draft' || end === 'ready' || end === 'none' ? end : field(parameters, 'here') === true ? 'here' : null,
                ...(field(parameters, 'reviewAfterMerge') === true ? { reviewAfterMerge: true } : {}),
                // The preset its parts are, which the card's kicker names first (a task is a conversation plus parts).
                // The one it was planned from, while its parts keep that preset's shape; else the one they are.
                preset: yield* Effect.gen(function* () {
                  const shape = {
                    steps: planned,
                    end: end ?? null,
                    here: field(parameters, 'here') === true,
                    reads: field(parameters, 'reads') === true,
                    reviewAfterMerge: field(parameters, 'reviewAfterMerge') === true,
                    worksIn: text(parameters, 'worksIn'),
                  }
                  const recorded = text(parameters, 'preset')
                  return presetOfPlan(yield* presetsIn(task.projectId), {
                    small: field(parameters, 'smallChange') === true,
                    ...(recorded === '' ? {} : { recorded }),
                    // Its ending counts where it was chosen: a prototype pointed at a pull request is no prototype.
                    parts: partsOfPlan({ ...shape, endChosen: field(parameters, 'endChosen') === true }, task.shelf, ''),
                  })
                }),
                // Any agent may lead a review: the card offers them all.
                ...(field(parameters, 'reads') === true
                  ? {}
                  : {
                      // Where it works (ADR-091), why where the coordinator said, and who works Local now, while it can change.
                      worksIn: text(parameters, 'worksIn') === 'checkout' ? ('checkout' as const) : ('worktree' as const),
                      worksInWhy: text(parameters, 'worksInWhy') || null,
                      // Why its reviewer isn't the one planned, while the one put on instead still reviews it.
                      ...reviewerNoteOf(parameters, planned),
                      // Who works Local now, in any project, moves with no change of this task: a card that says it isn't kept.
                      ...(task.planState === 'proposed' || (yield* planWaits(taskId))
                        ? {
                            localTaken: yield* Effect.andThen(noteUnsure('who works Local'), localTakenFor(taskId)),
                            ...(yield* planTowardChoices(taskId, task.planState === 'proposed')),
                          }
                        : { toward: task.toward }),
                    }),
              },
        issue:
          issue === null
            ? null
            : {
                product: issue.product,
                key: issue.key,
                title: issue.title,
                url: issue.url,
                ...(issueConnection === null ? {} : { connectionId: issueConnection }),
              },
        // Several, each shown: one alone is `issue`'s.
        ...(issues.length > 1
          ? {
              fromIssues: issues.map((one) => ({
                product: one.product,
                key: one.key,
                title: one.title,
                url: one.url,
                ...(one.connectionId === null ? {} : { connectionId: one.connectionId }),
              })),
            }
          : {}),
        // The first still open, for the person to act on: one merged while another isn't leaves the other. Else its latest.
        change: shown,
        earlier: changes.filter((candidate) => candidate !== shown).toReversed(),
        unshipped,
        ...(held === undefined ? {} : { held }),
        ...(replied === undefined ? {} : { replied }),
        ...(afterMerge === undefined ? {} : { afterMerge }),
        ...(changeCount > 1 ? { changeCount, changeMarks: marks } : {}),
        ...(task.shelf === 'scratch' ? { scratch: true } : {}),
        // An artifact's own chat, on the board while it draws or asks (ADR-104): the canvas it is about, none while it draws the first.
        ...(task.artifactChat === 1 ? { artifact: { canvasId: task.artifactCanvasId } } : {}),
        ...(task.issueDrafts + task.issueChanges > 0 ? { issues: { drafts: task.issueDrafts, changes: task.issueChanges } } : {}),
        ...(exchange === undefined ? {} : { latest: exchange }),
        ...(unsaid?.unsaid === 1 ? { unsaid: true } : {}),
        ...(answer === undefined ? {} : { answer }),
        // Resolving a conflict, or fixing the checks on the merge, is a step of its own while it lasts.
        step:
          task.step ??
          (phase !== 'running'
            ? null
            : resolving !== undefined
              ? resolving.checks
                ? 'checks'
                : 'conflict'
              : due
                ? 'conflict'
                : roundChecks && !busy
                  ? 'checks_running'
                  : // Only while its lead is on them: failing checks it was never told are nobody's yet (`untold`).
                    (seeing && fixing?.untold !== true) || fixing?.onIt === true
                    ? busy || !checksRun
                      ? 'checks'
                      : 'checks_running'
                    : asked
                      ? 'implement'
                      : (goes ?? (carried ? carriedStep(shown) : null))),
        ...(task.step === 'publish' && (task.shipAt === 'ready' || task.shipAt === 'merge') ? { shipAt: task.shipAt } : {}),
        followUp: (task.runState === 'running' && task.runPlan === null) || asked,
        summary: report?.summary || null,
        lead: team?.current?.agentId ?? task.lead ?? (implement?.agentId || null),
        // Its session's model once one started; the plan's until then.
        leadModel:
          team?.current === undefined || team.current === null
            ? task.lead === null
              ? (implement?.model ?? null)
              : task.leadModel
            : team.current.model,
        leadEffort: team?.current == null ? leadEffort : (team.current.effort ?? null),
        branch: task.branch,
        startedAt: task.attemptAt ?? task.runAt ?? task.firstSession,
        ...(task.local > 0 ? { local: true } : {}),
        ...(waitsForCheckout === null ? {} : { waitsForCheckout }),
        ...(task.toward === null ? {} : { toward: task.toward }),
        waits: task.heldFor === 'usage_limit' ? waitsOf(task.held) : usageWaits,
        ...(task.heldFor === 'agent_unavailable' ? { reconnects: reconnectsOf(task.held) } : {}),
        ...(externalWait === undefined
          ? {}
          : {
              externalWait: {
                reason: externalWait.reason,
                deadline: externalWait.deadline,
                lastCheck: externalWait.lastCheck,
                nextCheck: externalWait.nextCheck,
                error: externalWait.error,
              },
            }),
        // What it waits for, before it starts (workspace/tasks/waits.ts), and what waits for it.
        ...(shallow || task.runState !== null || task.state === 'done' || task.state === 'abandoned' ? {} : yield* blockersFor(taskId)),
        ...(shallow ? {} : yield* waitersOf(taskId)),
        // A merged task whose lead goes back to work waits its turn too (ADR-034).
        queued: waiting,
        // Its plan's first step waits for a place, or Local for its checkout, nothing of it begun: its plan can still change.
        ...((queued || waitsForCheckout !== null) && (yield* planWaits(taskId)) ? { planWaits: true } : {}),
        // And it can be held, out of the line, until the person starts it: nothing of it begun.
        ...((queued || waitsForCheckout !== null) && (yield* beforeFirstStep(taskId)) ? { holdable: true } : {}),
        // A turn Althar asked of its lead or reviewer waits for a place, none of its agents at work: it can be let go.
        ...(task.turnWaits > 0 && !busy && task.state !== 'abandoned' ? { turnWaits: true } : {}),
        ...(line === null
          ? paused
            ? { continues: true }
            : {}
          : line.continues
            ? { continues: true, place: line.place }
            : { inLine: true, place: line.place, ...(line.reordered ? { reordered: true } : {}) }),
        ...(round?.state === 'handed_back' && phase === 'ready' ? { handedBack: round.why } : {}),
        // Its checks fail, and its lead brought them to the person, or spent its tries: why, on its card.
        ...(fixing?.why != null && phase === 'ready' ? { checksBack: fixing.why } : {}),
        // Conflicting, and not asked of its lead: why, beside Resolve now (ADR-030).
        ...(round?.state === 'unsent' ? { conflictUnsent: round.why } : {}),
        // Not looked at for a conflict, whatever its host says: why, beside Look again.
        ...(round?.state === 'unchecked' ? { conflictUnchecked: round.why } : {}),
        // Its lead's work on its worker that couldn't go up, and why, beside Try again: nothing of it ships or merges until it does.
        // Its worker away, nothing to try: it comes back by itself once it's back, and its card says so.
        ...(unpushed === undefined
          ? {}
          : unpushed.why === 'kept'
            ? { notInWorkspace: awayWords(unpushed.name), notInWorkspaceAwaySince: awaySinceOf(taskId) ?? '' }
            : { notInWorkspace: refusalWords(unpushed) }),
        // When the person kept it, whatever it reads as: its kept row says when, and a saved card is checked by it.
        ...(task.keptAt === null ? {} : { keptAt: task.keptAt }),
        ...(task.state === 'abandoned' ? { discarded: true as const } : {}),
        // Drafted, and its plan didn't come: the person's, to plan or discard, not to resume. Its card is in the thread from
        // its drafting on: while the coordinator's turn that made it is open, its plan is still on its way, and its card says
        // it is being drafted (a window opened then has no live draft yet); a draft no turn made says so once its moment is.
        ...((phase === 'stopped' || (phase === 'drafting' && madeInOpenTurn === 0)) &&
        task.state === 'draft' &&
        task.planState === null &&
        task.runState === null
          ? { unplanned: true as const }
          : {}),
        automation: yield* fromAutomation(taskId),
        // Its parts, offered to keep as a preset, while they are.
        ...offering(yield* presetOfferOn(task.projectId, taskId)),
      } satisfies Extract<ThreadItem, { kind: 'task' }>['content']
      // Its row as the board reads it beside the card: one the board reads otherwise moved since. And its links, as one
      // its thread reads beside it: read otherwise, they moved since.
      return {
        projectId: task.projectId,
        card,
        row: `${task.state} ${task.createdAt} ${task.settledAt} ${task.keptAt}`,
        links: JSON.stringify(read),
      }
    })

  /** The automation whose run a task is, by its name now; null where none started it. */
  const fromAutomation = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ id: string; name: string }>`
        SELECT a.id, d.name FROM automation_occurrences o JOIN automations a ON a.id = o.automation_id
        JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
        WHERE o.task_id = ${taskId} LIMIT 1`
      return row === undefined ? null : { id: row.id, name: row.name }
    })

  /** What a held step waits for: the agent and account out of usage, when it is back, why it waits, and who could take it over now. */
  const waitsOf = (held: string | null): HeldForLimit | null => {
    const output = held === null ? undefined : parse(held)
    const agentId = text(output, 'heldFor')
    const until = text(output, 'until')
    if (agentId === '' || until === '') return null
    const account = field(output, 'account')
    const why = field(output, 'why')
    const choices = field(output, 'choices')
    const left = field(output, 'left')
    return {
      agentId,
      until,
      ...(typeof account === 'string' ? { accountId: account } : {}),
      ...(why === 'waits' || why === 'nothing_free' || why === 'asked' ? { why } : {}),
      ...(Array.isArray(choices) ? { choices: choices.flatMap(choiceOf) } : {}),
      ...(typeof left === 'number' ? { left } : {}),
    }
  }

  /** What a step held for the connection waits for: its agent and service, and whether it waits for the connection or a try again. */
  const reconnectsOf = (held: string | null): HeldForConnection | null => {
    const output = held === null ? undefined : parse(held)
    const agentId = text(output, 'heldFor')
    if (agentId === '') return null
    const offline = field(output, 'offline') === true
    const [failure, local] = [field(output, 'failure'), field(field(output, 'local'), 'words')]
    return {
      agentId,
      service: text(output, 'service') || agentId,
      offline,
      next: offline ? null : text(output, 'until') || null,
      failure: typeof failure === 'string' ? failure : null,
      ...(typeof local === 'string' ? { local } : {}),
    }
  }

  /**
   * A task's review after a merge that the card says: one whose findings wait on the person first, else one under way or
   * owed; undefined where none is.
   */
  const afterMergeOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ url: string; number: number | null; state: string; findings: number; prefix: string | null }>`
        SELECT r.url, r.number, r.state, json_array_length(r.findings) AS findings,
          (SELECT json_extract(l.snapshot, '$.words.prefix') FROM external_links l WHERE l.url = r.url AND l.task_id = r.task_id LIMIT 1) AS prefix
        FROM merge_reviews r WHERE r.task_id = ${taskId} AND r.state IN ('owed', 'running', 'found')
        ORDER BY r.state = 'found' DESC, r.updated_at DESC LIMIT 1`
      if (row === undefined) return undefined
      return {
        url: row.url,
        words: row.number === null ? 'the pull request' : `${row.prefix ?? '#'}${row.number}`,
        state: row.state === 'found' ? ('found' as const) : ('running' as const),
        findings: row.state === 'found' ? row.findings : 0,
      }
    })

  return { standingFor }
}
