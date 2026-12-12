import type { Handed, ReviewBrief, TaskKind } from '@althar/contracts'

import { evidenceOf } from '../../store/artifacts/evidence'
import { filesOf } from '../../store/artifacts/handed'
import type { ItemContent } from '../../store/threads/itemContent'
import { field } from '../../store/tools/toolCalls'

/*
 * What a task makes, read from what it has and never stored (DEV-96, the
 * plan in docs/plans/task-as-container.md). Whether a task ends in a pull
 * request is the person's intent, never a side effect of the files its lead
 * writes (14 October). A plain task is a quick task: one the coordinator
 * started at once with start_task, whose plan says it stays on this Mac
 * (`PlanParameters.here`) and ends in nothing, with no pull request of its
 * own, whatever it wrote or committed and whether or not it has a branch. It
 * stays plain until the person asks its lead to make it a change
 * (make_it_a_change), which gives its plan a review and an ending. A review
 * reads someone else's pull request, with nothing of its own. A change is
 * everything else: every planned task, a quick task made one, and any task
 * with a pull request; a task with no `here` is never a quick one, as a quick
 * task started before Althar wrote it was a change once it had a branch.
 */

/** What a task's kind is read from. */
export interface KindFacts {
  /** The pull request it reviews, if it reviews one. */
  readonly reviewing: ReviewBrief | null
  /** How its plan ends; null where nothing of it reaches a host, or it has no plan. */
  readonly end: string | null
  /** How many pull requests of its own it has, open, merged or closed. */
  readonly changes: number
  /** It has commits on its branch, or changes there not committed yet: what makes a review the person took over a change. */
  readonly made: boolean
  /** Its plan says it stays on this Mac (`here`): a task the coordinator started at once, not made a change since. */
  readonly quick: boolean
}

/** Whether a plan's end makes a task a change by itself: a pull request, or its branch pushed. */
export const endsInChange = (end: string | null): boolean => end === 'draft' || end === 'ready' || end === 'none'

/** A task's kind, from what it has now. A quick task stays plain whatever it writes; a review is a change once it has work of its own. */
export const kindOf = (facts: KindFacts): TaskKind => {
  if (facts.reviewing !== null && facts.changes === 0 && !facts.made) return 'review'
  return facts.quick && facts.changes === 0 && !endsInChange(facts.end) ? 'plain' : 'change'
}

/**
 * Whether the task `task` (a table alias) is a review whose review was
 * posted, with nothing drafted since that waits on the person or is being
 * posted, as SQL: written to again, its lead answered, it is finished as a
 * quick task is, the person's to settle (ADR-051).
 */
export const answeredIn = (task: string) =>
  `(EXISTS (SELECT 1 FROM review_drafts ad WHERE ad.task_id = ${task}.id AND ad.state = 'posted')
    AND NOT EXISTS (SELECT 1 FROM review_drafts ad WHERE ad.task_id = ${task}.id AND ad.state IN ('pending', 'posting', 'failed', 'uncertain')))`

/**
 * Whether the task `task` (a table alias) is a review of someone else's pull request, with no work of its own beside it, that
 * never had a draft saved, as SQL: as where its draft couldn't be (DEV-315). Once its lead has finished, nothing of it will
 * ever post, so it is the person's to settle with Done. One whose draft the person discarded is theirs as before.
 */
export const undraftedIn = (task: string) =>
  `(EXISTS (SELECT 1 FROM external_links ul WHERE ul.task_id = ${task}.id AND ul.kind = 'review')
    AND NOT EXISTS (SELECT 1 FROM workspaces uw WHERE uw.task_id = ${task}.id AND uw.access = 'write' AND uw.state <> 'cleaned')
    AND NOT EXISTS (SELECT 1 FROM review_drafts ud WHERE ud.task_id = ${task}.id))`

/**
 * Whether the task `task` (a table alias) is an aside, a chat on Scratch (`tasks.shelf`), as SQL: the one rule for it, so
 * none is listed or counted as a task.
 */
export const asideIn = (task: string) => `coalesce(${task}.shelf, '') = 'scratch'`

/**
 * Whether the task `task` (a table alias) is an aside the coordinator started at once with start_task, where it left it, as SQL:
 * work, which becomes a task by itself as it needs an install or a run. One put on Scratch since, by anyone, stays there. It is
 * marked as it starts; one from before that was (4 Dec 2026) is the one the coordinator made on Scratch, which nothing else is
 * but an artifact's chat.
 */
export const startedAtOnceIn = (task: string) => {
  const shelved = `SELECT max(sh.sequence) FROM record_events sh
    WHERE sh.aggregate_type = 'task' AND sh.aggregate_id = ${task}.id AND sh.type = 'task.shelved'`
  return `(${asideIn(task)} AND ${task}.artifact_chat = 0 AND (EXISTS (SELECT 1 FROM record_events se
      WHERE se.aggregate_type = 'task' AND se.aggregate_id = ${task}.id AND se.type = 'task.started_at_once'
        AND se.sequence > coalesce((${shelved}), 0))
    OR EXISTS (SELECT 1 FROM record_events sm JOIN actors sa ON sa.id = sm.actor_id AND sa.agent_id = 'coordinator'
      WHERE sm.sequence = (${shelved}) AND sm.aggregate_revision = 1)))`
}

/**
 * Whether the task `task` (a table alias) has a pull request of its own open, as SQL: it waits on the person there, to accept
 * on its host, which a kept row doesn't show, so such a task isn't kept for later, nor read as kept. Commits held for Ship
 * don't stop it: kept, they stay held on its branch, and Accept or Ship are there when it is opened.
 */
export const keepWaitsIn = (task: string) =>
  `EXISTS (SELECT 1 FROM external_links kl WHERE kl.task_id = ${task}.id AND kl.kind = 'change'
      AND coalesce(kl.state, 'open') = 'open')`

/**
 * Whether the task `task` (a table alias) is a quick task still, as SQL:
 * its latest plan says it stays on this Mac and ends in nothing, and it has
 * no pull request of its own. What makes it plain, as `kindOf` reads it.
 */
export const quickIn = (task: string) =>
  `(coalesce((SELECT json_extract(qp.parameters, '$.here') = 1
      AND coalesce(json_extract(qp.parameters, '$.end'), '') NOT IN ('draft', 'ready', 'none')
    FROM task_plans qp WHERE qp.task_id = ${task}.id AND qp.state IN ('proposed', 'accepted') ORDER BY qp.proposed_at DESC LIMIT 1), 0) = 1
    AND NOT EXISTS (SELECT 1 FROM external_links ql WHERE ql.task_id = ${task}.id AND ql.kind = 'change'))`

/**
 * How many issue cards wait on the person in the task `task`'s thread (a
 * table alias), as SQL: issues its lead drafted and not filed or discarded,
 * or not filed the last time; and changes to issues its lead proposed, not
 * applied or discarded, or not all applied the last time. Each is a call on
 * the person, as an open one is (`attention_requests`), though no row of that
 * table stands for it. Althar's own offer to move the issue to review, as the
 * task's pull request opens, isn't: the task is ready for the person then, and
 * its card waits in the thread they open.
 */
export const issueCardsWaiting = (task: string) => `(${issueDraftsWaiting(task)} + ${issueChangesWaiting(task)})`

/**
 * How many issues a task's lead drafted wait for the person to file, as SQL over a task row aliased `task`. Only while the
 * task is open: a settled one (done, merged, abandoned) never waits on its drafts. What it left is the person's to file or
 * discard from the project's list of drafts (`settledDrafts`), not a decision that holds the task.
 */
export const issueDraftsWaiting = (task: string) =>
  `(SELECT count(*) FROM issue_drafts wd JOIN threads wt ON wt.id = wd.thread_id
    WHERE wt.task_id = ${task}.id AND ${task}.state NOT IN ('done', 'abandoned') AND wd.state IN ('pending', 'failed', 'uncertain'))`

/** Where an issue draft a settled task left still stands before the person: not yet filed or discarded, or being filed. */
export const DRAFT_LEFT = ['pending', 'waiting', 'filing', 'failed', 'uncertain'] as const

/**
 * The issue drafts a settled task left unfiled, oldest first, by id and title, as a JSON array in SQL over a task row aliased
 * `task`; null while it is open, or left none. Its card carries them, so filing or discarding one changes it, and every
 * window reads the project's list of drafts again.
 */
export const issueDraftsLeft = (task: string) =>
  `(CASE WHEN ${task}.state IN ('done', 'abandoned') THEN (SELECT CASE WHEN count(*) = 0 THEN NULL
      ELSE json_group_array(json_object('draftId', id, 'title', title, 'state', state)) END
    FROM (SELECT ld.id, ld.title, ld.state FROM issue_drafts ld JOIN threads lt ON lt.id = ld.thread_id
      WHERE lt.task_id = ${task}.id AND ld.state IN (${DRAFT_LEFT.map((one) => `'${one}'`).join(', ')}) ORDER BY ld.created_at, ld.rowid)) END)`

/** A settled task's card's drafts left (`issueDraftsLeft`), from the JSON SQL gives: none where it left none. */
export const draftsLeftOf = (json: string | null) => {
  const read: unknown = json === null ? [] : JSON.parse(json)
  const left = (Array.isArray(read) ? read : []).flatMap((one: unknown) => {
    const draftId = field(one, 'draftId')
    const title = field(one, 'title')
    const state = field(one, 'state')
    return typeof draftId === 'string' && typeof title === 'string' && typeof state === 'string' ? [{ draftId, title, state }] : []
  })
  return left.length === 0 ? {} : { draftsLeft: left }
}

/** How many changes a task's lead proposed to its issue wait for the person to apply, as SQL over a task row aliased `task`. */
export const issueChangesWaiting = (task: string) =>
  `(SELECT count(*) FROM issue_changes wc JOIN threads wct ON wct.id = wc.thread_id
    WHERE wct.task_id = ${task}.id AND wc.proposed_by = 'lead' AND wc.state IN ('pending', 'failed'))`

/**
 * What a plain task handed back, for its card: the pictures its lead showed
 * as evidence when it last reported, kept ones only, and the files it wrote
 * or pointed at in what it said since its latest run began, each once, in
 * the order it named them. Neither is read from git, so no file says how
 * many lines it added. Null with neither.
 */
export const handedOf = (
  report: ItemContent<'step_result'> | undefined,
  messages: ReadonlyArray<ItemContent<'agent_message'>>,
): Handed | null => {
  const pictures = evidenceOf(report?.evidence).flatMap((piece) =>
    piece.picture !== null && piece.picture.digest !== null ? [piece.picture] : [],
  )
  const paths = [...new Set(messages.flatMap((message) => filesOf(message.files).map((file) => file.path)))]
  if (pictures.length === 0 && paths.length === 0) return null
  return { pictures, files: paths.map((path) => ({ path, add: null })) }
}

/**
 * Whether a chat with no project is at rest, to be put away once it has been quiet long enough (workflow/tasks/computerChats.ts),
 * as SQL over a task row aliased `task`: no one has pinned it, its lead is at no turn nor has one waiting to go to it, and
 * nothing of it waits on the person, a call or a card.
 */
export const quietChat = (task: string) =>
  `(NOT EXISTS (SELECT 1 FROM pins qn WHERE qn.task_id = ${task}.id)
    AND NOT EXISTS (SELECT 1 FROM turn_deliveries qd JOIN threads qt ON qt.id = qd.thread_id
      WHERE qt.task_id = ${task}.id AND qd.state IN ('pending', 'delivered'))
    AND NOT EXISTS (SELECT 1 FROM attention_requests qa WHERE qa.task_id = ${task}.id AND qa.state = 'open')
    AND ${issueCardsWaiting(task)} = 0)`
