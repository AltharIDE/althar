import { homedir } from 'node:os'

import {
  type AfterMergeRule,
  type AgentCommands,
  type ChangeSummary,
  checkFailuresOf,
  type CoordinatorSnapshot,
  PAGE,
  type TaskCard,
  type ThreadItem,
  type ThreadSnapshot,
  type TurnTime,
  shipsToOpen,
  START_STEPS,
  type StartStepName,
} from '@althar/contracts'
import { type AgentCommand, skillsFoundIn } from '@althar/provider-adapters'
import { heldSkillsFor } from '../../agents/tools/agentTools'
import { Clock, Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { readGoal } from '../../sessions/threadGoals'
import { standInOf } from '../../sessions/standIn'
import { Limits } from '../../agents/accounts/limits'
import { placingOf } from '../../workspace/workers/taskPlaces'
import { taskWorker } from '../../store/plans/workerExecution'
import { markOf, viewOf } from '../../store/threads/chatView'
import { PlanParameters } from '../../store/plans/parameters'
import { Agents } from '../../store/instance/config'
import { Changes } from '../../workflow/changes/changes'
import { Coordinator } from '../../coordinator/coordinator'
import { changedFiles } from '../../workspace/worktrees/diffs'
import { beforeShipReviewStep, changedWords, smallChangeOf, smallChangeSkips } from '../../workflow/reviews/smallChange'
import { afterMergeNow } from '../../workflow/reviews/afterMergeReview'
import { reportsAndGallery } from '../../workflow/runs/evidenceGallery'
import { graphOf, type RunRows, type StepRow } from './graph'
import { checksWentOf, heardOf, reviewAsked } from './checksWent'
import { picturesOf } from '../../store/artifacts/handed'
import { shipUnderWayOf, taskShipRoute } from '../../workflow/runs/shipRoute'
import { changeOf, field, parse, text } from '../../connections/codeHosts/changeSnapshot'
import { NotFound } from '../../kit/errors/errors'
import { folderOf } from '../../workspace/worktrees/bringBack'
import { reviewBriefOf } from '../../workflow/reviews/reviews'
import { Sessions } from '../../sessions/sessions'
import { spendingOf } from '../usage/spending'
import { timingsFrom } from '../../sessions/turns/times'
import { actionsOf, standingOf } from '../../workflow/tasks/tasks'
import type { Queries } from './queries'
import { callOf } from './calls'
import type { Cards } from './cards'
import { decodeAttached, type ItemRow, itemOf } from './items'
import { AT_ONCE, placeOf, type QueriesKit, SHOWN_BRANCH } from './kit'

/** Who a thread leads as from its next turn, as its summary says it: null where nothing waits. */
const nextLeadOf = (lead: { readonly agentId: string; readonly model?: string; readonly effort?: string } | undefined) =>
  lead === undefined ? null : { agentId: lead.agentId, model: lead.model ?? null, effort: lead.effort ?? null }

/** Whether a project's rules allow everything now (ADR-043): by the switch, or as an earlier revision said it, as a mode. 1 or 0. */
const PROJECT_ALLOWS = (projectId: string) =>
  `(SELECT json_extract(r.rules, '$.allowEverything') IS 1 OR json_extract(r.rules, '$.permissions') IS 'allow'
    FROM policies r WHERE r.project_id = ${projectId} ORDER BY r.revision DESC LIMIT 1)`

/** How many of its steps' reports a thread reads beside its page, newest first: far more than a task's rounds have. */
const REPORTS = 200

/** How many of a task's rounds of work its graph reads, newest: far more than a task has. */
const GRAPH_ROUNDS = 100

/** What a revision of a run's graph keeps of its steps, by key. */
const GraphSteps = Schema.fromJsonString(
  Schema.Struct({ steps: Schema.optional(Schema.Array(Schema.Struct({ key: Schema.String, skipped: Schema.optional(Schema.Boolean) }))) }),
)

/** A step of a run, as `nodes` names it. */
const NodeKey = Schema.Literals(['implement', 'review', 'settle', 'publish'])

/** What a follow-up's message or relayed notice says, from its stored content. */
const SaidContent = Schema.fromJsonString(
  Schema.Struct({
    text: Schema.optional(Schema.String),
    title: Schema.optional(Schema.String),
    description: Schema.optional(Schema.NullOr(Schema.String)),
  }),
)

/** What started a follow-up, in the words its thread shows: the person's message, or what the coordinator passed on. */
const saidOf = (item: { readonly id: string; readonly kind: string; readonly content: string }) =>
  Option.match(Schema.decodeUnknownOption(SaidContent)(item.content), {
    onNone: () => null,
    onSome: (content) => {
      const relayed = item.kind === 'notice'
      const text = relayed ? (content.description ?? content.title) : content.text
      return text === undefined ? null : { itemId: item.id, text, relayed }
    },
  })

/** How many open items, at most, a cleared view carries in from before its mark. */
const CARRIED = 200

/** How many items further back, at most, a page of a task's thread reaches for the start of its first round: one enormous round loads in pages. */
const ROUND_REACH = 2_000

/**
 * What starts a round of a task's thread, as SQL over its item `i` and that
 * item's input `u`: an ask the lead's work answers. What the person said,
 * once the lead has it; what Althar says that isn't its own housekeeping
 * (`aside`, or its folder going or coming back), such as what the coordinator passed on, a conflict or failed
 * checks; a review's verdict or what publishing found; and what arrived on
 * a pull request.
 */
const ROUND_ASK = `(i.kind = 'user_message' AND coalesce(u.state, 'delivered') = 'delivered')
  OR (i.kind = 'notice' AND json_extract(i.content, '$.source') = 'runtime' AND coalesce(json_extract(i.content, '$.role'), '') NOT IN ('aside', 'folder', 'skills')
    AND json_extract(i.content, '$.situation') IS NULL)
  OR (i.kind = 'step_result' AND i.step IN ('review', 'publish'))
  OR i.kind = 'arrival'`

/** A place someone looks at (`Presence`): its project, the thread and its task, and whose the thread is, a coordinator's. */
export interface LookedAt {
  readonly projectId: string
  readonly threadId: string | null
  readonly taskId: string | null
  /** Whose coordinator's thread it is; null for a task's, which is everyone's who sees the project. */
  readonly owner: string | null
}

/** A thread as its screen shows it: a task's, with its head, or a project's coordinator's; each a page of its items at a time. */
export const threadReads = (
  { run, onReaders, instance, readAt, live, launches, itemRows, linksOf, gitOf, worktreesOf }: QueriesKit,
  { keptCard, cardOfAtOnce }: Cards,
) => {
  /** The session working on a thread now, as a screen shows it. */
  const sessionOf = (threadId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const agents = yield* Agents
      const rows = yield* sql<{
        id: string
        agentId: string
        state: string
        model: string | null
        effort: string | null
        config: string
        account: string | null
        startedAt: string
      }>`
        SELECT s.id, s.agent_id, s.state, s.model, s.effort, s.config, s.started_at, a.name AS account FROM provider_sessions s
        LEFT JOIN agent_accounts a ON a.id = s.account_id
        WHERE s.thread_id = ${threadId} AND s.state IN (${sql.unsafe(live)}) ORDER BY s.started_at DESC`
      const running = yield* sessions.running(threadId)
      const handing = Option.getOrUndefined(yield* sessions.handingOver(threadId))
      // The runtime's own session when it holds one, which a switch's newer, still-starting row is not; else the newest recorded one.
      const session = Option.isSome(running) ? (rows.find((row) => row.id === running.value.sessionId) ?? rows[0]) : rows[0]
      if (session === undefined) return null
      const definition = Option.getOrUndefined(yield* Effect.option(agents.get(session.agentId)))
      const options = field(parse(session.config), 'options')
      const modelOption = Array.isArray(options)
        ? options.find((option) => field(option, 'id') === definition?.definition.options.model)
        : undefined
      const values = field(modelOption, 'values')
      // Handed the thread by a usage limit, it stands in for the lead the task was given, which takes over again at its reset.
      const standsIn = Option.getOrUndefined(yield* standInOf(session.id, (yield* Limits).sameModel))
      // Its start going on: the step it is on, as the start recorded it (`provider_session.start_step`). In a switch or a
      // handover the one starting is the replacement, not the session that holds the thread until it has connected: its own
      // row is read, and whose it is said where it isn't the summary's.
      const starter = session.state === 'starting' ? session : rows.find((row) => row.state === 'starting')
      const starterName =
        starter === undefined || starter.id === session.id
          ? undefined
          : (Option.getOrUndefined(yield* Effect.option(agents.get(starter.agentId)))?.definition.name ?? starter.agentId)
      const [stepped] =
        starter === undefined
          ? []
          : yield* sql<{ payload: string }>`
              SELECT payload FROM record_events WHERE aggregate_type = 'provider_session' AND aggregate_id = ${starter.id}
                AND type = 'provider_session.start_step' ORDER BY sequence DESC LIMIT 1`
      const step = stepped === undefined ? undefined : parse(stepped.payload)
      const stepName = field(step, 'step')
      const stepServers = field(step, 'servers')
      const waiting = field(stepServers, 'waiting')
      const starting =
        typeof stepName === 'string' && START_STEPS.some((known) => known === stepName)
          ? {
              step: stepName as StartStepName,
              began: (starter ?? session).startedAt,
              ...(starterName === undefined ? {} : { agentName: starterName }),
              ...(typeof field(stepServers, 'total') === 'number'
                ? {
                    servers: {
                      total: field(stepServers, 'total') as number,
                      ...(Array.isArray(waiting) ? { waiting: waiting.filter((name): name is string => typeof name === 'string') } : {}),
                    },
                  }
                : {}),
            }
          : undefined
      return {
        id: session.id,
        agentId: session.agentId,
        agentName: definition?.definition.name ?? session.agentId,
        state: session.state,
        ...(starting === undefined ? {} : { starting }),
        model: session.model,
        account: session.account,
        effort: session.effort,
        models: Array.isArray(values) ? values.filter((value): value is string => typeof value === 'string') : [],
        turnRunning: Option.isSome(running) && running.value.sessionId === session.id && running.value.turnRunning,
        turnStartedAt:
          Option.isSome(running) && running.value.sessionId === session.id && running.value.turnStartedAt !== null
            ? new Date(running.value.turnStartedAt).toISOString()
            : null,
        turnEndedAt:
          Option.isSome(running) && running.value.sessionId === session.id && running.value.turnEndedAt !== null
            ? new Date(running.value.turnEndedAt).toISOString()
            : null,
        // Whether the runtime holds a session on this thread, which takes a note and makes a start refuse. The summary describes that held
        // session, not a newer row a switch is still starting, so a model or effort pick is compared with what the runtime runs.
        held: Option.isSome(running),
        ...(handing === undefined ? {} : { handover: true }),
        // Let go by the one going out, the thread leads as the session taking it over will.
        nextLead: nextLeadOf(Option.isSome(running) ? running.value.nextLead : handing),
        standsIn:
          standsIn === undefined
            ? null
            : {
                agentId: standsIn.agentId,
                model: standsIn.model,
                effort: standsIn.effort,
                until: standsIn.until,
                ...(standsIn.why === undefined ? {} : { why: standsIn.why }),
              },
        context: Option.isSome(running) && running.value.sessionId === session.id ? running.value.context : null,
        background: Option.isSome(running) && running.value.sessionId === session.id ? running.value.background : [],
      }
    })

  /**
   * A page of a task's thread reaches back to the start of the round its
   * first item is in, so it never opens partway through the lead's work
   * on one ask: to the latest ask at or before that item, or to the
   * thread's start where there is none, at most ROUND_REACH items further.
   * `earlier` then says whether anything comes before its new first item.
   */
  const fromRound = (threadId: string, page: { readonly items: ReadonlyArray<ItemRow>; readonly earlier: boolean }) =>
    Effect.gen(function* () {
      const [first] = page.items
      if (first === undefined || !page.earlier) return page
      const sql = yield* SqlClient.SqlClient
      const [ask] = yield* sql<{ sequence: number }>`
        SELECT i.sequence FROM thread_items i LEFT JOIN user_inputs u ON u.id = i.user_input_id
        WHERE i.thread_id = ${threadId} AND i.sequence <= ${first.sequence} AND (${sql.unsafe(ROUND_ASK)})
        ORDER BY i.sequence DESC LIMIT 1`
      if (ask?.sequence === first.sequence) return page
      const back = yield* itemRows(threadId, {
        before: first.sequence,
        ...(ask === undefined ? {} : { from: ask.sequence }),
        limit: ROUND_REACH,
      })
      const items = [...back.items, ...page.items]
      const { earlier } = yield* itemRows(threadId, { before: items[0]?.sequence ?? first.sequence, limit: 0 })
      return { items, earlier }
    })

  /**
   * A small change's card, read from the task as it stands (the fast lane,
   * README section 6): its plan's start, the lead's report, the pull
   * request's checks and merge, and the review its merge started. Nothing
   * is stored for it, so it never goes stale; null where the thread isn't
   * a task's, or the task is no small change.
   */
  const smallChangeOfThread = (threadId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [task] = yield* sql<{
        id: string
        title: string
        slug: string
        projectId: string
        createdAt: string
        startedAt: string | null
      }>`
        SELECT k.id, k.title, k.slug, k.project_id AS projectId, k.created_at AS createdAt,
          (SELECT min(r.created_at) FROM runs r WHERE r.task_id = k.id) AS startedAt
        FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ${threadId} AND t.kind = 'task'`
      if (task === undefined) return undefined
      const [plan] = yield* sql<{ parameters: string; proposedAt: string }>`
        SELECT parameters, proposed_at AS proposedAt FROM task_plans WHERE task_id = ${task.id}
        ORDER BY proposed_at DESC, rowid DESC LIMIT 1`
      const small = smallChangeOf(plan?.parameters ?? null)
      if (small === undefined) return undefined
      const [changeRow] = yield* sql<{ product: string; snapshot: string; listening: number }>`
        SELECT product, snapshot, listening FROM external_links WHERE task_id = ${task.id} AND kind = 'change'
        ORDER BY created_at DESC, rowid DESC LIMIT 1`
      const change = changeRow === undefined ? null : changeOf(parse(changeRow.snapshot), changeRow.product, changeRow.listening === 1)
      const [reviewed] = yield* sql<{ taskId: string; slug: string; title: string; threadId: string }>`
        SELECT k.id AS taskId, k.slug, k.title, t.id AS threadId
        FROM external_links x JOIN tasks k ON k.id = x.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE x.kind = 'review' AND x.url = ${change?.url ?? ''}
        ORDER BY k.created_at DESC, k.rowid DESC LIMIT 1`
      const [review] = yield* sql<{
        state: string
        findings: number
        verdict: string | null
        bringsBack: string | null
        updatedAt: string
      }>`
        SELECT state, json_array_length(findings) AS findings, verdict, json_extract(reviewer, '$.bringsBack') AS bringsBack,
          updated_at AS updatedAt FROM merge_reviews
        WHERE url = ${change?.url ?? ''}`
      const [beforeReview] =
        small.afterMerge || small.review == null || small.review.skipped
          ? []
          : yield* sql<{
              state: string
              endedAt: string | null
              verdict: string | null
              skipped: number | null
              findings: number | null
            }>`
        SELECT a.state, a.ended_at, json_extract(a.output, '$.verdict') AS verdict, json_extract(a.output, '$.skipped') AS skipped,
          json_array_length(a.output, '$.findings') AS findings FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ${task.id} AND n.node_key = 'review' ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1`
      // Where the full task's review stands: its draft, where it drafted one, else whether its run is still going.
      const [draft] =
        reviewed === undefined
          ? []
          : yield* sql<{ suggested: string; comments: number; at: string }>`
        SELECT json_extract(content, '$.suggested') AS suggested, json_array_length(content, '$.comments') AS comments,
          created_at AS at
        FROM thread_items WHERE thread_id = ${reviewed.threadId} AND kind = 'review_draft' ORDER BY sequence DESC LIMIT 1`
      const [reviewRun] =
        reviewed === undefined || draft !== undefined
          ? []
          : yield* sql<{ state: string }>`
        SELECT state FROM runs WHERE task_id = ${reviewed.taskId} ORDER BY created_at DESC LIMIT 1`
      const externalReviewBefore =
        reviewed === undefined
          ? undefined
          : draft !== undefined
            ? draft.suggested !== 'approved' && draft.comments > 0
              ? { state: 'found' as const, findings: draft.comments, at: draft.at }
              : { state: 'clear' as const, findings: 0, at: draft.at }
            : reviewRun === undefined || reviewRun.state === 'running'
              ? { state: 'running' as const, findings: 0, at: null }
              : { state: 'stopped' as const, findings: 0, at: null }

      // Ordinary Small changes use their own before-Ship pass, without creating a separate full-task review. Held/asked
      // attempts keep the truthful step text; the card's adapter renders them waiting rather than claiming it is reading.
      const ownReviewBefore =
        beforeReview === undefined || beforeReview.state === 'held' || beforeReview.state === 'waiting_attention'
          ? undefined
          : {
              state:
                beforeReview.state === 'admitted' || beforeReview.state === 'running'
                  ? ('running' as const)
                  : beforeReview.state === 'succeeded' && beforeReview.verdict === 'pass'
                    ? ('clear' as const)
                    : beforeReview.state === 'succeeded' && beforeReview.verdict === 'changes_requested'
                      ? ('found' as const)
                      : ('stopped' as const),
              findings: beforeReview.findings ?? 0,
              at: beforeReview.endedAt,
            }
      // What its review after the merge brings back: as the rule and its own word say now, and once owed, as it was kept then.
      const rule = yield* afterMergeNow(task.id)
      const holds: AfterMergeRule = review === undefined ? rule.holds : review.bringsBack === 'all' ? 'all' : 'major'
      const [reported] = yield* sql<{ at: string }>`
        SELECT created_at AS at FROM thread_items WHERE thread_id = ${threadId} AND kind = 'step_result'
          AND step = 'implement' ORDER BY sequence LIMIT 1`
      const [checks] = yield* sql<{ at: string }>`
        SELECT created_at AS at FROM thread_items WHERE thread_id = ${threadId} AND kind = 'arrival'
          AND json_extract(content, '$.kind') = 'checks' AND coalesce(json_extract(content, '$.failed'), 0) = 0
        ORDER BY sequence DESC LIMIT 1`
      const [merged] = yield* sql<{ at: string }>`
        SELECT created_at AS at FROM thread_items WHERE thread_id = ${threadId} AND kind = 'arrival'
          AND json_extract(content, '$.kind') = 'merged' ORDER BY sequence DESC LIMIT 1`
      // Its review's report, where its findings are: the latest review report in this thread on the change that merged.
      const [verdict] =
        review === undefined
          ? []
          : yield* sql<{ id: string }>`
        SELECT id FROM thread_items WHERE thread_id = ${threadId} AND kind = 'step_result'
          AND step = 'review' AND json_extract(content, '$.afterMerge.url') = ${change?.url ?? ''}
        ORDER BY sequence DESC LIMIT 1`
      // One file's line count where the lead left one: read from its worktree, or the pull request's numbers.
      const files =
        change !== null && change.changedFiles === 1
          ? yield* Effect.gen(function* () {
              const [worktree] = yield* worktreesOf(task.id)
              if (worktree?.baseCommit === null || worktree?.baseCommit === undefined) return []
              return yield* changedFiles(worktree.path, worktree.baseCommit).pipe(Effect.orElseSucceed(() => []))
            })
          : []
      const words = changedWords({
        files,
        additions: change?.additions ?? null,
        deletions: change?.deletions ?? null,
        changedFiles: change?.changedFiles ?? null,
      })
      // Only checks its host doesn't require failed: they pass, as far as merging goes (#1117).
      const outcome = change === null ? 'none' : checkFailuresOf(change).outcome
      const passed = outcome === 'passed'
      const failed = outcome === 'failed'
      const afterMerge = change !== null && change.state === 'merged'
      const at = task.startedAt ?? plan?.proposedAt ?? task.createdAt
      // Only Make it a full task gives a small change a review task of its own (FastLane.makeFullTask).
      const reviewsBefore = reviewed !== undefined && !afterMerge
      const card: ThreadItem = {
        id: `small-change:${task.id}`,
        sequence: 0,
        agentId: null,
        createdAt: at,
        kind: 'small_change',
        content: {
          taskId: task.id,
          threadId,
          slug: task.slug,
          title: task.title,
          lead: {
            agentId: small.implement.agentId,
            model: small.implement.model,
            ...(small.implement.effort === undefined ? {} : { effort: small.implement.effort }),
          },
          skips: smallChangeSkips(reviewsBefore ? null : small.review, holds, small.afterMerge),
          reviewAfterMerge: small.afterMerge,

          steps: [
            { key: 'started', what: 'Started', at, done: true },
            {
              key: 'changed',
              what: reported === undefined ? 'Changing the code' : `Changed ${words}`,
              at: reported?.at ?? null,
              done: reported !== undefined,
            },
            ...(small.afterMerge || small.review == null || small.review.skipped ? [] : [beforeShipReviewStep(beforeReview)]),
            {
              key: 'checks',
              what: failed ? 'Checks failed' : passed ? 'Checks pass' : 'Checks',
              at: checks?.at ?? null,
              done: passed,
            },
            { key: 'merged', what: 'Merged', at: merged?.at ?? null, done: afterMerge },
            // Its review after the merge, in the task itself (workflow/reviews/mergeReviews.ts).
            ...(review === undefined
              ? []
              : [
                  {
                    key: 'review' as const,
                    what:
                      review.state === 'found'
                        ? `Review found ${review.findings}`
                        : review.state === 'owed' || review.state === 'running'
                          ? 'Reviewing'
                          : review.state === 'stopped'
                            ? 'Review stopped'
                            : review.state === 'clear' && review.verdict === 'changes_requested' && review.findings > 0
                              ? 'Reviewed, nothing major'
                              : 'Reviewed',
                    at: review.state === 'owed' || review.state === 'running' ? null : review.updatedAt,
                    done: review.state !== 'owed' && review.state !== 'running',
                  },
                ]),
          ],
          change,
          ...(reviewed === undefined || !afterMerge
            ? {}
            : { review: { taskId: reviewed.taskId, slug: reviewed.slug, threadId: reviewed.threadId, title: reviewed.title } }),
          ...(reviewed === undefined || externalReviewBefore === undefined
            ? {}
            : {
                fullTask: { taskId: reviewed.taskId, slug: reviewed.slug, threadId: reviewed.threadId, title: reviewed.title },
                reviewBefore: externalReviewBefore,
              }),
          ...(ownReviewBefore === undefined || reviewed !== undefined ? {} : { reviewBefore: ownReviewBefore }),
          ...(small.afterMerge || review !== undefined ? { afterMerge: { project: rule.project, task: rule.task, holds } } : {}),
          reviewer:
            small.review === null || (!small.afterMerge && small.review.skipped)
              ? null
              : { agentId: small.review.agentId, model: small.review.model ?? null },
          ...(review === undefined
            ? {}
            : {
                reviewAfter: {
                  state:
                    review.state === 'found'
                      ? ('found' as const)
                      : review.state === 'owed' || review.state === 'running'
                        ? ('running' as const)
                        : review.state === 'stopped' || review.state === 'fixing' || review.state === 'left'
                          ? review.state
                          : review.verdict === 'changes_requested' && review.findings > 0
                            ? ('quiet' as const)
                            : ('clear' as const),
                  findings: review.findings ?? 0,
                  at: review.state === 'owed' || review.state === 'running' ? null : review.updatedAt,
                  item: verdict?.id ?? null,
                },
              }),
        },
      }
      return card
    })

  /** A page of a thread's items, as screens show them; a task's starts at a round (`fromRound`). */
  const pageOf = (
    threadId: string,
    page: {
      readonly before?: number
      readonly limit?: number
      readonly from?: number
      readonly until?: number
      readonly open?: boolean
    },
    rounds = false,
  ) =>
    Effect.gen(function* () {
      // A page ends before `until`, and before the one asked for, whichever is first.
      const before = page.until === undefined ? page.before : Math.min(page.before ?? page.until, page.until)
      const read = yield* itemRows(threadId, {
        ...(before === undefined ? {} : { before }),
        ...(page.from === undefined ? {} : { from: page.from }),
        ...(page.open === true ? { open: true } : {}),
        limit: page.limit ?? PAGE,
      })
      const { items, earlier } = rounds ? yield* fromRound(threadId, read) : read
      const shown = yield* Effect.forEach(items, (row) => (row.kind === 'task' ? cardOfAtOnce(row) : Effect.succeed(itemOf(row))), {
        concurrency: AT_ONCE,
      })
      // A small change's card opens its thread, where the person meets it first: read from the task, so it is current.
      const card = page.before === undefined ? yield* smallChangeOfThread(threadId) : undefined
      const all = [...(card === undefined ? [] : [card]), ...shown.flatMap((item) => (item === undefined ? [] : [item]))]
      return { items: all, earlier, turns: yield* turnsOf(all) }
    })

  /** Where the time went of each turn the items came in, that kept it (sessions/turns/times.ts). */
  const turnsOf = (items: ReadonlyArray<ThreadItem>) =>
    Effect.gen(function* () {
      const ids = [...new Set(items.flatMap((item) => (item.turn === undefined ? [] : [item.turn])))]
      if (ids.length === 0) return []
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql<{ id: string; timings: string | null }>`
        SELECT id, timings FROM turn_deliveries WHERE id IN ${sql.in(ids)} AND timings IS NOT NULL`
      return rows.flatMap((row): Array<TurnTime> => {
        const timings = timingsFrom(row.timings)
        return timings === null ? [] : [{ id: row.id, ...timings }]
      })
    })

  /**
   * A task's rounds of work as its graph had them (`read/queries/graph.ts`): its newest runs, their steps and each step's tries with the
   * agent each ran on, what each began with and when a change added to it, what started each follow-up, and whether the
   * run under way ends in publishing, as `conclude` would decide it now.
   */
  const graphFor = (projectId: string, taskId: string, threadId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* sql<{
        id: string
        planId: string | null
        createdAt: string
        endedAt: string | null
        parameters: string
        executionId: string
      }>`
        SELECT * FROM (
          SELECT r.id, r.plan_id, r.created_at, r.ended_at, r.parameters, e.id AS execution_id, r.rowid AS n
          FROM runs r JOIN workflow_executions e ON e.run_id = r.id WHERE r.task_id = ${taskId}
          ORDER BY r.created_at DESC, r.rowid DESC LIMIT ${GRAPH_ROUNDS}
        ) ORDER BY created_at, n`
      if (runs.length === 0) return []
      const executions = runs.map((one) => one.executionId)
      const [tries, revisions] = yield* Effect.all(
        [
          sql<{
            id: string
            executionId: string
            nodeKey: string
            iteration: number
            state: string
            tryState: string | null
            holdReason: string | null
            agentId: string | null
            model: string | null
            startedAt: string | null
            endedAt: string | null
          }>`
            SELECT n.id, n.execution_id, n.node_key, n.iteration, n.state, a.state AS try_state, a.hold_reason, s.agent_id,
              -- The model it ran on, as its session's last turn in it was given: a session's own is what it is on now, and
              -- a switch would move what it did before to the new one; else that, as for a try not given a turn yet. The
              -- person's turn that opens a follow-up comes just before its first step does, and is marked as that step's.
              COALESCE((
                SELECT t.model FROM turn_deliveries t
                WHERE t.provider_session_id = a.provider_session_id AND t.model IS NOT NULL
                  AND (t.node_attempt_id = a.id
                    OR (t.requested_at >= a.admitted_at AND (a.ended_at IS NULL OR t.requested_at <= a.ended_at)))
                ORDER BY t.requested_at DESC, t.rowid DESC LIMIT 1
              ), s.model) AS model,
              a.started_at, a.ended_at
            FROM nodes n LEFT JOIN node_attempts a ON a.node_id = n.id LEFT JOIN provider_sessions s ON s.id = a.provider_session_id
            WHERE ${sql.in('n.execution_id', executions)}
            ORDER BY n.created_at, n.iteration, n.rowid, a.attempt_number`,
          sql<{ executionId: string; cause: string; graph: string; createdAt: string }>`
            SELECT execution_id, cause, graph, created_at FROM execution_graph_revisions
            WHERE ${sql.in('execution_id', executions)} ORDER BY revision`,
        ],
        { concurrency: 'unbounded' },
      )
      const decodeSteps = Schema.decodeUnknownOption(GraphSteps)
      const isKey = Schema.is(NodeKey)
      const shaped = yield* Effect.forEach(runs, (run, index) =>
        Effect.gen(function* () {
          const parameters = Option.getOrNull(Schema.decodeUnknownOption(Schema.fromJsonString(PlanParameters))(run.parameters))
          const mine = revisions.filter((one) => one.executionId === run.executionId)
          const began = Option.match(decodeSteps(mine[0]?.graph), {
            onNone: () => [],
            onSome: (graph) => (graph.steps ?? []).filter((one) => one.skipped !== true).map((one) => one.key),
          })
          // A run under way publishes as `conclude` would decide now: a follow-up only where it was made a change in.
          const here = parameters?.here === true
          const publishes =
            run.endedAt === null &&
            parameters !== null &&
            (run.planId !== null || parameters.publishes === true || parameters.ships !== undefined) &&
            (parameters.end ??
              (here ? null : yield* (yield* Changes).endFor(projectId, taskId).pipe(Effect.orElseSucceed(() => null))) ??
              'here') !== 'here'
          // What started a follow-up: the person's message, or what the coordinator passed on, after the round before began.
          const before = runs[index - 1]?.createdAt ?? ''
          const ships = parameters?.ships !== undefined
          // A Ship is started by the person's press, not by what they said last.
          const [said] =
            run.planId === null && !ships
              ? yield* sql<{ id: string; kind: string; content: string }>`
                  SELECT id, kind, content FROM thread_items
                  WHERE thread_id = ${threadId} AND created_at <= ${run.createdAt} AND created_at > ${before}
                    AND (kind = 'user_message' OR (kind = 'notice' AND json_extract(content, '$.role') = 'relayed'))
                  ORDER BY sequence DESC LIMIT 1`
              : []
          const steps: StepRow[] = []
          for (const row of tries) {
            if (row.executionId !== run.executionId || !isKey(row.nodeKey)) continue
            const one =
              row.tryState === null
                ? []
                : [
                    {
                      state: row.tryState,
                      hold: row.holdReason,
                      agentId: row.agentId,
                      model: row.model,
                      startedAt: row.startedAt,
                      endedAt: row.endedAt,
                    },
                  ]
            const had = steps.at(-1)
            if (had?.id === row.id) steps[steps.length - 1] = { ...had, tries: [...had.tries, ...one] }
            else steps.push({ id: row.id, key: row.nodeKey, iteration: row.iteration, state: row.state, tries: one })
          }
          return {
            id: run.id,
            planId: run.planId,
            createdAt: run.createdAt,
            endedAt: run.endedAt,
            planned: parameters?.steps ?? [],
            publishes,
            ...(ships ? { ships: true } : {}),
            began,
            changedAt: mine.find((one) => one.cause === 'patch')?.createdAt ?? null,
            said: said === undefined ? null : saidOf(said),
            steps,
          } satisfies RunRows
        }),
      )
      // Each helper on the round it started in, a lane of its model's on the Graph face (ADR-087).
      const rounds = graphOf(shaped)
      const helpers = yield* sql<{
        id: string
        name: string
        agentId: string
        model: string | null
        state: 'working' | 'done' | 'stopped' | 'failed'
        startedAt: string
        endedAt: string | null
      }>`SELECT id, name, agent_id, model, state, started_at, ended_at FROM helpers WHERE task_id = ${taskId} ORDER BY started_at`
      if (helpers.length === 0) return rounds
      return rounds.map((round, index) => {
        const next = rounds[index + 1]
        const its = helpers.filter(
          (helper) => (index === 0 || helper.startedAt >= round.createdAt) && (next === undefined || helper.startedAt < next.createdAt),
        )
        return its.length === 0 ? round : { ...round, helpers: its }
      })
    })

  /**
   * A task's pull requests, each with how it went (`read/queries/checksWent.ts`, DEV-200), for each one Althar opened: what
   * was heard of it at each head, in order, and when its lead was asked for changes once it was open, by the person from
   * their window or a paired device, or by a review step's findings. One attached to the task it says nothing of.
   */
  const withChecksWent = <Change extends ChangeSummary>(taskId: string, threadId: string, changes: ReadonlyArray<Change>) =>
    Effect.gen(function* () {
      if (changes.length === 0) return changes
      const sql = yield* SqlClient.SqlClient
      const opened = (yield* sql<{ id: string; snapshot: string; createdAt: string }>`
        SELECT id, snapshot, created_at FROM external_links WHERE task_id = ${taskId} AND kind = 'change'`).flatMap((link) => {
        const kept = parse(link.snapshot)
        return field(kept, 'attached') === true ? [] : [{ id: link.id, url: text(kept, 'url'), since: link.createdAt }]
      })
      if (opened.length === 0) return changes
      const heard = yield* sql<{ subjectId: string; kind: string; payload: string; observedAt: string }>`
        SELECT subject_id, kind, payload, observed_at FROM observations
        WHERE subject_type = 'external_link' AND kind IN ('checks', 'checks_running', 'pushed', 'review') AND ${sql.in(
          'subject_id',
          opened.map((link) => link.id),
        )}
        ORDER BY observed_at, rowid`
      const since = opened.map((link) => link.since).reduce((a, b) => (a < b ? a : b))
      const said = yield* sql<{ acceptedAt: string }>`
        SELECT i.accepted_at FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
        WHERE i.thread_id = ${threadId} AND a.kind = 'person' AND i.sender_kind IN ('window', 'paired_device')
          AND i.state IN ('queued', 'delivered') AND i.accepted_at >= ${since}`
      const reviewed = yield* sql<{ content: string; createdAt: string }>`
        SELECT content, created_at FROM thread_items
        WHERE thread_id = ${threadId} AND kind = 'step_result' AND step = 'review' AND undone_at IS NULL AND created_at >= ${since}`
      // Asked for changes: by the person, or by a review step of Althar's that found something for the lead to settle.
      const asked = [...said.map((row) => row.acceptedAt), ...reviewed.flatMap((row) => (reviewAsked(row.content) ? [row.createdAt] : []))]
      return changes.map((change) => {
        const link = opened.find((one) => one.url === change.url)
        if (link === undefined) return change
        const its = heard.flatMap((row) => {
          const one = row.subjectId === link.id ? heardOf(row.kind, row.payload, row.observedAt) : undefined
          return one === undefined ? [] : [one]
        })
        const went = checksWentOf(
          its,
          asked.filter((at) => at >= link.since),
          change.head,
        )
        return went === undefined ? change : { ...change, checksWent: went }
      })
    })

  /** A task's thread: its head, and a page of its items; `fresh` reads the files it changed from git, whatever is kept. */
  const thread = (threadId: string, page: { readonly before?: number; readonly limit?: number; readonly fresh?: boolean } = {}) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = yield* readAt
      const [head] = yield* sql<{
        threadId: string
        projectId: string
        projectName: string
        taskId: string
        title: string
        description: string
        request: string | null
        slug: string
        state: string
        branch: string | null
        worktree: string | null
        baseRef: string | null
        baseCommit: string | null
        settledAt: string | null
        resolveConflicts: number | null
        projectResolves: number | null
        allowEverything: number
        projectAllows: number | null
        madeChangeAt: string | null
      }>`
        SELECT t.id AS thread_id, p.id AS project_id, p.name AS project_name, k.id AS task_id, k.title, k.description, k.request, k.slug, k.state,
          k.settled_at, ${sql.unsafe(SHOWN_BRANCH)}, w.path AS worktree, w.base_ref, w.base_commit, k.resolve_conflicts,
          (SELECT e.occurred_at FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.made_change'
            ORDER BY e.sequence DESC LIMIT 1) AS made_change_at,
          (SELECT json_extract(r.rules, '$.resolveConflicts') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1) AS project_resolves,
          k.allow_everything, ${sql.unsafe(PROJECT_ALLOWS('p.id'))} AS project_allows
        FROM threads t JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = t.project_id
        LEFT JOIN folders w ON w.id = (SELECT f.id FROM folders f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ${instance.deviceId} ORDER BY fb.created_at, fb.rowid LIMIT 1)
        WHERE t.id = ${threadId} AND (t.kind = 'task' OR EXISTS (SELECT 1 FROM helpers h WHERE h.thread_id = t.id))`
      if (head === undefined) return yield* new NotFound({ kind: 'task thread', id: threadId })
      const sentWith = yield* sql<{ content: string }>`
        SELECT ti.content FROM task_request_inputs r JOIN thread_items ti ON ti.user_input_id = r.user_input_id AND ti.kind = 'user_message'
        WHERE r.task_id = ${head.taskId} ORDER BY r.position, ti.sequence`
      const requestPictures = sentWith.flatMap((row) => picturesOf(field(parse(row.content), 'pictures')))
      const requestFiles = sentWith.flatMap((row) => Option.getOrElse(decodeAttached(field(parse(row.content), 'files') ?? []), () => []))
      // What the store says comes first, together, so it is as of the cursor; git after.
      const { items, earlier, turns } = yield* pageOf(threadId, page, true)
      // Its steps' reports, whatever page they're on: the task's finished view is read from the lead's, its graph from all.
      const { reports: reportRows, gallery } = yield* reportsAndGallery(
        threadId,
        Effect.map(itemRows(threadId, { reports: true, limit: REPORTS }), (page) => page.items),
      )
      const reports = reportRows.map(itemOf)
      // The tasks its lead started, all of them: its thread's page may not reach the line that says so.
      const started = yield* sql<{ taskId: string; slug: string; title: string; threadId: string }>`
        SELECT k.id AS task_id, k.slug AS slug, k.title AS title, t.id AS thread_id
        FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.parent_task_id = ${head.taskId} ORDER BY k.created_at, k.id`
      const attention = yield* sql<{
        id: string
        kind: string
        payload: string
        createdAt: string
        askerAgentId: string | null
        askerModel: string | null
      }>`
        SELECT a.id, a.kind, a.payload, a.created_at, (SELECT agent_id FROM provider_sessions WHERE id = a.provider_session_id) AS asker_agent_id,
          (SELECT model FROM provider_sessions WHERE id = a.provider_session_id) AS asker_model
        FROM attention_requests a WHERE a.task_id = ${head.taskId} AND a.state = 'open' ORDER BY a.created_at`
      // Since when the step it is on has run, or been held.
      const [onStep] = yield* sql<{ admittedAt: string }>`
        SELECT a.admitted_at FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
        JOIN runs r ON r.id = e.run_id
        WHERE r.id = (SELECT id FROM runs WHERE task_id = ${head.taskId} ORDER BY created_at DESC LIMIT 1)
          AND a.state IN ('admitted', 'running', 'held') ORDER BY a.admitted_at DESC LIMIT 1`
      // Where it stands, from its card, which shows its links too: the header reads those with git, below.
      // Its links are read first and given to it: its kind, and where it opens, depend on its pull requests.
      const links = yield* linksOf(head.taskId)
      const sessions = yield* Sessions
      const [found, session, accepting] = yield* Effect.all(
        [keptCard(head.taskId, links), sessionOf(threadId), sessions.placement(threadId)],
        { concurrency: 'unbounded' },
      )
      const card: TaskCard | undefined = found
      // The last lead that actually started, for its account or a thread that has no plan. A failed replacement isn't its lead.
      const [last] = yield* sql<{ agentId: string; model: string | null; account: string | null }>`
        SELECT s.agent_id, s.model, a.name AS account FROM provider_sessions s LEFT JOIN agent_accounts a ON a.id = s.account_id
        WHERE s.thread_id = ${threadId} AND (s.id = ${session?.held === true ? session.id : ''} OR EXISTS (
          SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
            AND f.type = 'provider_session.active'))
        ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1`
      const planned = card?.plan?.steps.find((step) => step.key === 'implement')
      // What the person can do to it as a whole, from where it stands.
      const standing = yield* standingOf(head.taskId)
      // Its folder, removed once it finished or on its way back (ADR-056).
      const folder = yield* folderOf(head.taskId)
      // Whether its run under way still has a review to come or under way, which the person can skip (ADR-034).
      const [reviewing] = yield* sql<{ left: number }>`
        SELECT count(*) AS left FROM runs r, json_each(r.parameters, '$.steps') s
        WHERE r.id = (SELECT id FROM runs WHERE task_id = ${head.taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1)
          AND r.state = 'running' AND json_extract(s.value, '$.key') = 'review' AND NOT json_extract(s.value, '$.skipped')`
      const graph = yield* Effect.option(graphFor(head.projectId, head.taskId, threadId))
      // Looked at, its branches' remotes are asked where they are, and it is read again once they say.
      if (page.fresh === true) yield* (yield* Changes).askRemotes(head.taskId)
      // What git says of its worktrees, and its host, read at the same time.
      const [said, host] = yield* Effect.all(
        [gitOf(head.taskId, { changed: true, here: true, fresh: page.fresh === true }), hostOf(head.projectId)],
        {
          concurrency: 'unbounded',
        },
      )
      // What it used of each account its agents ran on: a reading that fails leaves it out, never the thread (ADR-084).
      const usage = yield* spendingOf({ taskId: head.taskId }).pipe(Effect.orElseSucceed(() => []))
      // Its lead's helpers at work (ADR-087), each on its change.
      const helpersAtWork = yield* sql<{ id: string; name: string; change: string | null; agentId: string; model: string | null }>`
        SELECT h.id, h.name, w.name AS change, h.agent_id, h.model FROM helpers h LEFT JOIN folders w ON w.id = h.folder_id
        WHERE h.task_id = ${head.taskId} AND h.state = 'working' ORDER BY h.started_at`
      // Its changes, where it holds several: each with its stack, its wait, its pull request, what waits for Ship and its helper.
      const lineRows = yield* sql<{
        id: string
        name: string | null
        branch: string
        stackedOn: string | null
        waitsFor: string | null
        url: string | null
        helper: string | null
      }>`
        SELECT w.id, w.name, w.branch,
          (SELECT coalesce(o.name, o.branch) FROM folders o WHERE o.task_id = w.task_id AND o.binding_id = w.binding_id
            AND o.branch = w.toward AND o.id <> w.id LIMIT 1) AS stacked_on,
          (SELECT coalesce(o.name, o.branch) FROM folders o WHERE o.id = w.waits_for) AS waits_for,
          (SELECT c.pull_request_url FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL
            ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1) AS url,
          (SELECT h.name FROM helpers h WHERE h.task_id = w.task_id AND h.folder_id = w.id AND h.state = 'working'
            ORDER BY h.started_at LIMIT 1) AS helper
        FROM folders w
        WHERE w.task_id = ${head.taskId} AND w.access = 'write' AND w.reviewing IS NULL AND w.state IN ('ready', 'away')
        ORDER BY w.created_at, w.rowid`
      // The route its Ship takes when pressed without one, while something waits for Ship (held, or commits for a pull request
      // still to open, as the card reads it): the same the press takes (workflow/runs/shipRoute.ts).
      const toShip =
        card?.held !== undefined ||
        shipsToOpen({
          end: card?.plan?.end ?? null,
          open: false,
          commits: links.changes.length === 0 ? said.commits : (card?.unshipped?.commits ?? 0),
        })
      const shipRoute = toShip ? yield* taskShipRoute(yield* Changes, head.taskId).pipe(Effect.orElseSucceed(() => undefined)) : undefined
      // Its Ship under way: the route, as changed since, and the stop it is at. One whose step waits for the person (a push
      // that failed, to try again) isn't: it does nothing until they answer, and its card says so, not a stop it is at.
      const [shipRun] = yield* sql<{ parameters: string; step: string | null; stepState: string | null }>`
        SELECT r.parameters,
          (SELECT n.node_key FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.execution_id = e.id
            AND a.state IN ('admitted', 'running', 'held', 'waiting_attention') ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1) AS step,
          (SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.execution_id = e.id
            AND a.state IN ('admitted', 'running', 'held', 'waiting_attention') ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1)
            AS step_state
        FROM runs r JOIN workflow_executions e ON e.run_id = r.id
        WHERE r.id = (SELECT id FROM runs WHERE task_id = ${head.taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1)
          AND r.state = 'running' AND json_type(r.parameters, '$.ships') = 'object'`
      const shipping =
        shipRun === undefined || shipRun.stepState === 'waiting_attention' ? undefined : shipUnderWayOf(shipRun.parameters, shipRun.step)
      // Several changes, by name: one in several repositories is one change, with its row there as it was.
      const severalChanges = new Set(lineRows.map((row) => row.name ?? '')).size > 1
      const waitingLines = !severalChanges
        ? new Set<string>()
        : new Set((yield* (yield* Changes).waitingChanges(head.taskId).pipe(Effect.orElseSucceed(() => []))).map((one) => one.id))
      // A move between a worktree and Local that waits: where to, why, and what it asks of the person, as last said.
      const [moving] = yield* sql<{ to: 'worktree' | 'checkout'; why: string | null; branch: string | null; head: string | null }>`
        SELECT w.moving_to AS "to", json_extract(e.payload, '$.why') AS why, json_extract(e.payload, '$.seen.branch') AS branch,
          json_extract(e.payload, '$.seen.head') AS head
        FROM folders w LEFT JOIN record_events e ON e.rowid = (
          SELECT max(x.rowid) FROM record_events x
          WHERE x.aggregate_type = 'folder' AND x.aggregate_id = w.id AND x.type = 'folder.move_waits')
        WHERE w.task_id = ${head.taskId} AND w.moving_to IS NOT NULL LIMIT 1`
      // An artifact's own chat opens as the artifact (ADR-104, "Talking to an artifact"): the canvas it is about.
      const [artifact] = yield* sql<{ artifactChat: number; artifactCanvasId: string | null }>`
        SELECT artifact_chat, artifact_canvas_id FROM tasks WHERE id = ${head.taskId}`
      return {
        threadId,
        accepting,
        cursor: at,
        usage,
        project: { id: head.projectId, name: head.projectName },
        host,
        task: {
          id: head.taskId,
          goal: yield* readGoal(threadId),
          title: head.title,
          description: head.description,
          request: head.request,
          ...(requestPictures.length === 0 ? {} : { requestPictures }),
          ...(requestFiles.length === 0 ? {} : { requestFiles }),
          slug: head.slug,
          state: head.state,
          branch: head.branch,
          worktree: head.worktree,
          ...(card?.local === true ? { local: true } : {}),
          ...(card?.scratch === true ? { scratch: true } : {}),
          ...(artifact?.artifactChat === 1 ? { artifact: { canvasId: artifact.artifactCanvasId } } : {}),
          ...(!severalChanges
            ? {}
            : {
                lines: lineRows.map((one) => ({
                  id: one.id,
                  name: one.name ?? one.branch,
                  branch: one.branch,
                  stackedOn: one.stackedOn,
                  waitsFor: one.waitsFor,
                  url: one.url,
                  waiting: waitingLines.has(one.id),
                  helper: one.helper,
                })),
              }),
          ...(helpersAtWork.length === 0
            ? {}
            : {
                helpers: helpersAtWork.map((one) => ({
                  id: one.id,
                  name: one.name,
                  change: one.change,
                  model: one.model ?? one.agentId,
                })),
              }),
          ...(moving === undefined
            ? {}
            : {
                moving: {
                  to: moving.to,
                  why: moving.why ?? '',
                  ...(moving.head === null ? {} : { seen: { branch: moving.branch, head: moving.head } }),
                },
              }),
          ...(card?.waitsForCheckout == null ? {} : { waitsForCheckout: card.waitsForCheckout }),
          ...(card?.waitsFor === undefined ? {} : { waitsFor: card.waitsFor }),
          ...(card?.waitedBy === undefined ? {} : { waitedBy: card.waitedBy }),
          ...(card?.toward === undefined ? {} : { toward: card.toward }),
          ...(folder === undefined ? {} : { folder }),
          baseRef: head.baseRef,
          phase: card?.phase ?? null,
          ...(card?.stopped == null ? {} : { stopped: card.stopped }),
          ...(card?.mergeable === true ? { mergeable: true as const } : {}),
          kind: card?.kind,
          handedBack: card?.handedBack ?? null,
          checksBack: card?.checksBack ?? null,
          conflictUnsent: card?.conflictUnsent ?? null,
          conflictUnchecked: card?.conflictUnchecked ?? null,
          notInWorkspace: card?.notInWorkspace ?? null,
          ...(card?.notInWorkspaceAwaySince === undefined ? {} : { notInWorkspaceAwaySince: card.notInWorkspaceAwaySince }),
          madeChangeAt: head.madeChangeAt,
          waits: card?.waits ?? null,
          ...(card?.reconnects == null ? {} : { reconnects: card.reconnects }),
          ...(card?.externalWait == null ? {} : { externalWait: card.externalWait }),
          queued: card?.queued ?? null,
          ...(card?.place === undefined ? {} : { place: card.place }),
          // In Up next behind another of its tasks, continuing or in the line, or a plan waiting to start, the person can put it
          // first from here.
          ...((card?.inLine === true || card?.continues === true) && card.queued !== null
            ? (yield* placeOf(head.taskId))?.behind === true
              ? { front: true }
              : {}
            : card?.phase === 'planned' || card?.phase === 'held'
              ? { front: true }
              : {}),
          steps: card?.plan?.steps ?? [],
          end: card?.plan?.end ?? null,
          // Its graph is a part of its own: one that can't be read leaves the face out, not the thread.
          ...Option.match(graph, { onNone: () => ({}), onSome: (rounds) => ({ graph: rounds }) }),
          lead:
            planned !== undefined
              ? {
                  agentId: planned.agentId,
                  model: planned.model,
                  account: planned.agentId === last?.agentId && planned.model === last.model ? last.account : null,
                }
              : last === undefined
                ? null
                : { agentId: last.agentId, model: last.model, account: last.account },
          step: card?.step ?? null,
          startedAt: card?.startedAt ?? null,
          stepAt: onStep?.admittedAt ?? null,
          settledAt: head.settledAt,
          ...links,
          // Its pull requests, each saying how it went: its Change card says it, nothing else does.
          changes: yield* withChecksWent(head.taskId, head.threadId, links.changes),
          unshipped: card?.unshipped ?? null,
          ...(card?.held === undefined ? {} : { held: card.held }),
          ...(card?.replied === undefined ? {} : { replied: card.replied }),
          ...(card?.afterMerge === undefined ? {} : { afterMerge: card.afterMerge }),
          // As the board reads it: a ready change whose branch holds nothing and whose pull request, if any, closed.
          ...(card?.phase === 'ready' &&
          card.kind === 'change' &&
          card.unshipped == null &&
          (card.change === null || card.change.state === 'closed') &&
          said.commits === 0 &&
          said.files.length === 0 &&
          (yield* Effect.flatMap(Changes, (changes) => changes.nothingBuilt(head.taskId)).pipe(Effect.orElseSucceed(() => false)))
            ? { nothingBuilt: true }
            : {}),
          skipReview: (reviewing?.left ?? 0) > 0 && card?.step !== 'publish',
          ...(shipRoute === undefined ? {} : { shipRoute }),
          ...(shipping === undefined ? {} : { shipping }),
          // Begun, of its own work, not merged, and ending with no pull request: Make it a change gives it both at once.
          ...(card?.plan != null &&
          card.reviewing == null &&
          card.plan.end !== 'draft' &&
          card.plan.end !== 'ready' &&
          card.change?.state !== 'merged' &&
          card.phase !== null &&
          !['drafting', 'planned', 'held', 'settled'].includes(card.phase)
            ? { toChange: true }
            : {}),
          followUp: card?.followUp === true,
          files: said.files,
          commits: said.commits,
          here: said.here,
          merged: said.merged,
          // With commits after its last pull request in none yet, a merged task abandons them, leaving them out, and stays merged:
          // an open one only where every repository of it is merged, as settling it asks, else leaving out wouldn't settle it.
          actions: [
            ...actionsOf({
              ...standing,
              unshipped: card?.unshipped != null,
              merged:
                head.state === 'open' &&
                card?.unshipped != null &&
                (yield* (yield* Changes).merged(head.taskId).pipe(Effect.orElseSucceed(() => false))),
            }),
          ],
          planId: standing.planId,
          workerId: yield* taskWorker(head.taskId),
          placing: yield* placingOf(head.taskId).pipe(Effect.orElseSucceed(() => undefined)),
          runnables: yield* launches.runnables(head.projectId, head.taskId).pipe(Effect.orElseSucceed(() => [])),
          launches: (yield* launches.ofProject(head.projectId)).filter((launch) => launch.taskId === head.taskId),
          resolveConflicts: {
            task: head.resolveConflicts === null ? null : head.resolveConflicts === 1,
            // On unless the person turned it off (Policies.resolvesConflicts).
            project: head.projectResolves !== 0,
          },
          allowEverything: { task: head.allowEverything === 1, project: head.projectAllows === 1 },
          review: yield* reviewBriefOf(head.taskId),
        },
        session: session === null ? null : { ...session, accepting },
        retryable: yield* (yield* Sessions).retryable(threadId),
        conversationVersion:
          (yield* sql<{ version: number }>`SELECT conversation_version AS version FROM threads WHERE id = ${threadId}`)[0]?.version ?? 1,
        undoable: (yield* sql<{ id: string }>`
          SELECT i.id FROM thread_items i
          WHERE i.thread_id = ${threadId} AND i.kind = 'user_message' AND i.undone_at IS NULL
            AND EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
              WHERE di.user_input_id = i.user_input_id AND d.checkpoints IS NOT NULL
                AND d.undone_at IS NULL AND d.state NOT IN ('pending', 'delivered')
                AND i.sequence = (SELECT min(first.sequence) FROM turn_delivery_inputs batch
                  JOIN thread_items first ON first.user_input_id = batch.user_input_id
                  WHERE batch.delivery_id = d.id AND first.undone_at IS NULL)
                AND json_array_length(d.checkpoints) > 0
                AND NOT EXISTS (SELECT 1 FROM json_each(d.checkpoints) c WHERE json_extract(c.value, '$.after') IS NULL))`).map(
          (row) => row.id,
        ),
        attention: attention.map(callOf),
        items,
        earlier,
        reports: reports.flatMap((item) => (item === undefined ? [] : [item])),
        gallery,
        turns,
        started,
      } satisfies ThreadSnapshot
    })

  /**
   * Where a project's repository is hosted, from its remotes: on a
   * connected instance, or on a hosted service Althar knows; null when
   * its remotes name neither, as a local one doesn't.
   */
  const hostOf = (projectId: string) =>
    Effect.gen(function* () {
      const changes = yield* Changes
      return yield* changes.hostFor(projectId)
    })

  /** The project's coordinator thread: the agent on it, the one it would start on, and a page of its items. */
  const coordinator = (projectId: string, page: { readonly before?: number; readonly limit?: number } = {}) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const coordinators = yield* Coordinator
      const at = yield* readAt
      const [project] = yield* sql<{ name: string }>`SELECT name FROM projects WHERE id = ${projectId}`
      if (project === undefined) return yield* new NotFound({ kind: 'project', id: projectId })
      const threadId = yield* coordinators.thread(projectId)
      // A cleared view starts at its mark, or, with the earlier conversation open, ends before it.
      const mark = yield* markOf(threadId)
      const within = mark === null ? {} : mark.earlierShown ? { until: mark.from } : { from: mark.from }
      // Its cards, the agent on it, the one it would start on and the project's host, read at the same time.
      const sessions = yield* Sessions
      const [read, session, suggested, host, view, accepting] = yield* Effect.all(
        [
          pageOf(threadId, { ...page, ...within }),
          sessionOf(threadId),
          coordinators.suggested(projectId),
          hostOf(projectId),
          viewOf(threadId),
          sessions.placement(threadId),
        ],
        { concurrency: 'unbounded' },
      )
      // What is still open stays in a cleared view: carried in at its start, once the page reaches it.
      const carried =
        mark === null || mark.earlierShown || read.earlier
          ? []
          : yield* pageOf(threadId, { until: mark.from, limit: CARRIED, open: true }).pipe(Effect.map((one) => one.items))
      const { earlier } = read
      const items = [...carried, ...read.items]
      const turns = yield* turnsOf(items)
      // What it used today, since this computer's midnight, of each account it ran on (ADR-084).
      const midnight = new Date(yield* Clock.currentTimeMillis)
      midnight.setHours(0, 0, 0, 0)
      const usage = yield* spendingOf({ threadId, since: midnight.toISOString() }).pipe(Effect.orElseSucceed(() => []))
      return {
        threadId,
        accepting,
        cursor: at,
        usage,
        project: { id: projectId, name: project.name },
        session: session === null ? null : { ...session, accepting },
        retryable: yield* (yield* Sessions).retryable(threadId),
        suggested,
        items,
        earlier,
        turns,
        view,
        host,
        runnables: yield* launches.runnables(projectId, null).pipe(Effect.orElseSucceed(() => [])),
        // Every run in the project, the tasks' too: the coordinator's screen is the project's.
        launches: yield* launches.ofProject(projectId),
      } satisfies CoordinatorSnapshot
    })

  const lookedAt = ({ projectId, threadId }: { readonly projectId?: string; readonly threadId?: string }) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      if (threadId !== undefined) {
        const [found] = yield* sql<{ projectId: string; taskId: string | null; owner: string | null }>`
          SELECT t.project_id, t.task_id, t.owner_actor_id AS owner
          FROM threads t JOIN projects p ON p.id = t.project_id AND p.archived_at IS NULL WHERE t.id = ${threadId}`
        return found === undefined ? undefined : ({ ...found, threadId } satisfies LookedAt)
      }
      if (projectId === undefined) return undefined
      const [found] = yield* sql<{ id: string }>`SELECT id FROM projects WHERE id = ${projectId} AND archived_at IS NULL`
      return found === undefined ? undefined : ({ projectId, threadId: null, taskId: null, owner: null } satisfies LookedAt)
    })

  /**
   * What the agent named has in a thread for its composer's `/` (DEV-276), from what Althar holds, never asking the agent:
   * what the thread's session of it last said, else the skills in the folders it reads, where it works or, before it has
   * started, in the task's worktree or the project's folder here. An agent that never says which are skills (OpenCode,
   * `skillFolders`) has its folders read beside what it says. Never a skill turned off for the thread's role (ADR-097),
   * and none of the agent's own commands where Althar passes a message's `/` on as words (`commands: 'althar'`).
   */
  const agentCommands = (threadId: string, agentId: string) =>
    Effect.gen(function* () {
      const held = Option.getOrUndefined(yield* (yield* Sessions).running(threadId))
      const running = held?.agentId === agentId ? held : undefined
      const definition = Option.getOrUndefined(yield* Effect.option((yield* Agents).get(agentId)))?.definition
      const sql = yield* SqlClient.SqlClient
      const [thread] = yield* sql<{ projectId: string; kind: string; worktree: string | null; folder: string | null }>`
        SELECT t.project_id AS projectId, t.kind,
          (SELECT w.path FROM folders w WHERE w.task_id = t.task_id AND w.device_id = ${instance.deviceId} AND w.state = 'ready'
            ORDER BY w.rowid LIMIT 1) AS worktree,
          (SELECT f.path FROM project_folders f WHERE f.project_id = t.project_id AND f.device_id = ${instance.deviceId}
            ORDER BY f.rowid LIMIT 1) AS folder
        FROM threads t WHERE t.id = ${threadId}`
      const said = running?.commands
      const folders = definition?.skillFolders ?? (said === undefined ? definition?.skillsKeptIn : undefined)
      const homeDir = homedir()
      // Where it reads the repository's: where it works; before it starts, a task's worktree, else the project's folder; a
      // coordinator's own folder holds none of them, nor does a review's lead load them.
      const cwd =
        running !== undefined
          ? (running.cwd ?? homeDir)
          : thread === undefined || thread.kind === 'coordinator'
            ? homeDir
            : (thread.worktree ?? thread.folder ?? homeDir)
      const found =
        folders === undefined ? [] : skillsFoundIn(folders({ env: process.env, homeDir, cwd }), definition?.strategy.skillsSaidBy)
      const role = running?.role ?? (thread?.kind === 'coordinator' ? 'coordinator' : 'lead')
      const off = thread === undefined ? undefined : yield* heldSkillsFor(role, thread.projectId)
      // By its folder's name and by what its SKILL.md calls it, which the list and Codex name it by, as the session holds both.
      const turnedOff = new Set([
        ...(off?.names ?? []),
        ...(off?.agent ?? []).flatMap((one) => (one.called === undefined ? [] : [one.called])),
      ])
      return {
        started: running !== undefined,
        said: said !== undefined,
        commands: listedCommands(said, found, {
          readsFolders: definition?.skillFolders !== undefined,
          passesOn: definition?.commands === 'althar',
          turnedOff,
        }),
      } satisfies AgentCommands
    })

  return {
    agentCommands: (threadId, agentId) => run(onReaders(agentCommands(threadId, agentId))),
    thread: (threadId, page) => run(onReaders(thread(threadId, page))),
    lookedAt: (place) => run(onReaders(lookedAt(place))),
    coordinator: (projectId, page) => run(onReaders(coordinator(projectId, page))),
  } satisfies Partial<Queries['Service']>
}

/**
 * What the composer's `/` lists of an agent: what it said, else the skills found in its folders; for one that never says
 * which of its commands are skills (`readsFolders`), what it said beside its folders' skills, one it said that a folder
 * holds a skill, and one only a folder holds listed too. Never a skill turned off for its role, nor its own commands where
 * Althar passes a message's `/` on to it as words (`passesOn`).
 */
export const listedCommands = (
  said: ReadonlyArray<AgentCommand> | undefined,
  found: ReadonlyArray<AgentCommand>,
  agent: { readonly readsFolders: boolean; readonly passesOn: boolean; readonly turnedOff: ReadonlySet<string> },
): ReadonlyArray<AgentCommand> => {
  const skills = new Map(found.map((one) => [one.name, one]))
  const named = new Set(said?.map((one) => one.name))
  const all =
    said === undefined
      ? found
      : !agent.readsFolders
        ? said
        : [
            ...said.map((one) => {
              const skill = skills.get(one.name)
              if (skill === undefined) return one
              return {
                ...one,
                skill: true,
                ...(one.description === undefined && skill.description !== undefined ? { description: skill.description } : {}),
              }
            }),
            ...found.filter((one) => !named.has(one.name)),
          ]
  return all.filter((one) => (one.skill ? !agent.turnedOff.has(one.name) : !agent.passesOn))
}
