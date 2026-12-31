import { Priority, StatusCategory } from '@althar/connectors'
import type { ProjectId } from '@althar/domain'
import { Effect, Schema } from 'effect'

import type { ToolAccess } from '../../agents/tools/toolServer'
import { AskedFields, fieldSchema, wantedFields } from '../../connections/issues/fields'
import { findWords, foundLine, Issues, keysOf, stoppedAt } from '../../connections/issues/issues'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { Instance } from '../../store/instance/instance'
import { defineTool, POOL } from '../../store/tools/toolDefinition'
import { IssueDrafts, refusedDraft } from '../issueDrafts'

/*
 * Finding issues on the person's trackers and drafting one there, as the coordinator and the leads do: what each tool
 * takes, how it says what it found or drafted, and the tool itself. The coordinator serves them among its pool
 * (coordinator.ts); what a draft is, and filing it, is issueDrafts.ts'.
 */

const DraftedIssue = Schema.Struct({
  ...AskedFields.fields,
  title: Schema.String,
  description: Schema.optional(Schema.String),
  tracker: Schema.optional(Schema.String),
  container: Schema.optional(Schema.String),
  labels: Schema.optional(Schema.Array(Schema.String)),
  file_now: Schema.optional(Schema.Boolean),
})

/** What was given of what a tool takes: what was left out isn't there at all, as `exactOptionalPropertyTypes` reads it. */
const given = <A extends object>(asked: A) =>
  Object.fromEntries(Object.entries(asked).filter(([, value]) => value !== undefined)) as { [K in keyof A]?: Exclude<A[K], undefined> }

/** A search for issues: words, where, how they stand, whose, what they are in and part of, when they changed, or keys; and where the page before stopped. */
const SoughtIssues = Schema.Struct({
  text: Schema.optional(Schema.String),
  tracker: Schema.optional(Schema.String),
  container: Schema.optional(Schema.String),
  state: Schema.optional(Schema.Literals(['open', 'closed', 'all'])),
  mine: Schema.optional(Schema.Boolean),
  labels: Schema.optional(Schema.Array(Schema.String)),
  status: Schema.optional(Schema.Array(Schema.String)),
  category: Schema.optional(Schema.Array(StatusCategory)),
  project: Schema.optional(Schema.String),
  milestone: Schema.optional(Schema.String),
  cycle: Schema.optional(Schema.String),
  assignee: Schema.optional(Schema.String),
  unassigned: Schema.optional(Schema.Boolean),
  priority: Schema.optional(Schema.Array(Priority)),
  parent: Schema.optional(Schema.String),
  updated_since: Schema.optional(Schema.String),
  keys: Schema.optional(Schema.Union([Schema.String, Schema.Array(Schema.String)])),
  cursor: Schema.optional(Schema.String),
  limit: Schema.optional(Schema.Number),
})

/**
 * Issues as a search narrows them, a line each, and where to read on from; each tracker it couldn't read or didn't search
 * said as such, never as none found.
 */
const findIssues = (access: ToolAccess, { updated_since: updatedSince, unassigned, assignee, ...asked }: typeof SoughtIssues.Type) =>
  Effect.gen(function* () {
    const issues = yield* Issues
    if (asked.keys !== undefined && keysOf(asked.keys) === null)
      return yield* new ToolRefused({
        message: `“${String(asked.keys)}” isn’t a run or a list of keys: say it as DEV-170..DEV-185, or DEV-3, DEV-9; at most 50.`,
      })
    if (asked.cursor !== undefined && stoppedAt(asked.cursor) === null)
      return yield* new ToolRefused({ message: 'That cursor isn’t one find_issues gave: give the one its last page ended with.' })
    if (updatedSince !== undefined && Number.isNaN(Date.parse(updatedSince)))
      return yield* new ToolRefused({ message: `“${updatedSince}” isn’t a day or a moment: say it as 2026-11-01, or with a time.` })
    if (unassigned === true && assignee !== undefined)
      return yield* new ToolRefused({ message: 'Ask for unassigned issues, or for someone’s: not both.' })
    const found = yield* issues.find(access.projectId, {
      ...given(asked),
      ...(updatedSince === undefined ? {} : { updatedSince }),
      ...(unassigned === true ? { assignee: null } : assignee === undefined ? {} : { assignee }),
    })
    const asSaid =
      Object.keys(asked).every((key) => key === 'mine' || key === 'limit' || key === 'tracker') &&
      assignee === undefined &&
      unassigned !== true &&
      updatedSince === undefined
    const none = asSaid && asked.mine !== false ? 'The person has no open issues on the connected trackers.' : 'No issues found.'
    return [
      found.issues.length === 0 ? (found.failed.length === 0 && found.next === null ? none : '') : found.issues.map(foundLine).join('\n'),
      ...found.failed,
      ...(found.next === null ? [] : [`More: call find_issues again with the same filters and cursor "${found.next}".`]),
    ]
      .filter((line) => line !== '')
      .join('\n')
  })

/**
 * Drafts an issue on a connected tracker, and files nothing: the person
 * sees it as a card and files it, changes it or discards it there. A
 * lead's goes where its task's own issue came from, unless it names
 * another place, and is in its task's thread; Althar is its drafter.
 */
const draftIssue = (
  access: ToolAccess,
  { title, description, tracker, container, labels, file_now: fileNow, ...asked }: typeof DraftedIssue.Type,
) =>
  Effect.gen(function* () {
    const issueDrafts = yield* IssueDrafts
    const instance = yield* Instance
    const { priority, ...fields } = yield* wantedFields(asked)
    const card = yield* issueDrafts
      .draft({
        projectId: access.projectId as ProjectId,
        threadId: access.threadId,
        ...(tracker === undefined ? {} : { tracker }),
        ...(container === undefined ? {} : { container }),
        title,
        body: description ?? '',
        labels: labels ?? [],
        ...(priority === undefined ? {} : { priority }),
        ...(Object.keys(fields).length === 0 ? {} : { fields }),
        ...(fileNow === true ? { direct: true } : {}),
        ...(access.taskId === null ? {} : { taskId: access.taskId }),
        actorId: access.role === 'coordinator' ? instance.coordinatorId : instance.systemId,
      })
      .pipe(Effect.catch((error) => Effect.fail(refusedDraft(error))))
    // What of what was asked was left off as it was drafted, and why: the agent hears it, rather than writing it in the description.
    const left = [
      ...(priority !== undefined && priority !== 'none' && card.priority === null ? [`${card.tracker}'s issues have no priority.`] : []),
      ...card.left.map((why) => `${why}.`),
    ]
    const leftWords = left.length === 0 ? '' : ` Left off: ${left.join(' ')}`
    // Filed at once, it is said as its card ended: filed, discarded while it waited its turn, perhaps filed, or not.
    if (fileNow === true)
      return card.state === 'discarded'
        ? `Drafted the issue “${card.title}”, but the person discarded it while it waited its turn on ${card.tracker}, so nothing was sent. Don't draft it again unless they ask.`
        : card.state === 'uncertain'
          ? `Drafted the issue “${card.title}” and asked ${card.tracker} to file it, but Althar can't tell whether it did: ${card.error ?? 'its answer was lost.'} Its card says so. Don't draft or file it again: the person looks on ${card.tracker} first.`
          : card.issue === null
            ? `Drafted the issue “${card.title}”, but it wasn't filed: ${card.error ?? 'the tracker did not take it'}.${leftWords} The person can file it again from its card.`
            : `Filed the issue “${card.title}” on ${card.tracker}, in ${card.container}, as ${card.issue.key}: ${card.issue.url}. Its card in this thread is the record of it.${leftWords}${card.leftOff.length === 0 ? '' : ` ${card.tracker} left off: ${card.leftOff.join(' ')}`}`
    return `Drafted the issue “${card.title}” on ${card.tracker}, in ${card.container}.${leftWords} Nothing is filed until the person files it from its card, where they can change it or discard it; they see it there, so there's no need to repeat it. You'll hear what they decide.`
  })

// The person's issues and drafting one are the coordinator's, and a task's lead's: it drafts what it finds along the way, and the
// person files it from a card in the task's thread. Finding only reads, so a reviewer and a review's lead find too.
export const findIssuesTool = defineTool({
  name: 'find_issues',
  roles: ['coordinator', 'lead', 'reviewer'],
  inReview: true,
  inHelper: true,
  description: `Finds issues on the connected trackers and in the project’s repository, newest change first, a page at a time: each a line with its key, title, status, link, who has it and its labels. With nothing given, the person’s open issues. Narrow by words, a tracker, where on it (a team, project, repository or list), open, closed or all, the person’s own, labels (all of them), status by name or category, project, milestone, cycle, assignee (anyone, by name) or unassigned, priority, parent, when they last changed, or keys (a run or a list, in their order). A page that stops short of the end says the cursor to read on from: call again with the same filters and it. A tracker that couldn’t be searched is said, never taken for none found. Reads only. ${findWords()}`,
  input: {
    type: 'object',
    properties: {
      text: { type: 'string', description: 'Words in its title or description: all of them.' },
      tracker: {
        type: 'string',
        description: 'The tracker, by name: Linear, Jira, Trello, ClickUp, GitHub, GitLab, or a workspace.',
      },
      container: {
        type: 'string',
        description: "Where on it: a Linear team's key, a Jira project's key, a repository as owner/name, a Trello list, a ClickUp list.",
      },
      state: { type: 'string', enum: ['open', 'closed', 'all'], description: 'Open unless said; with keys, all unless said.' },
      mine: {
        type: 'boolean',
        description: 'Only those assigned to the person. So with nothing else given; otherwise everyone’s.',
      },
      labels: { type: 'array', items: { type: 'string' }, description: 'Only those with every one of these labels.' },
      status: {
        type: 'array',
        items: { type: 'string' },
        description: 'Only those in one of these statuses, by its tracker’s name: In Review.',
      },
      category: {
        type: 'array',
        items: { type: 'string', enum: StatusCategory.literals },
        description: 'Only those in a status of one of these categories, as every tracker’s fall into; with status, either.',
      },
      project: { type: 'string', description: 'Only those in the project of this name: Linear’s project, a GitHub project board.' },
      milestone: {
        type: 'string',
        description: 'Only those in this milestone: Linear’s project milestone, GitHub’s or GitLab’s milestone, Jira’s fix version.',
      },
      cycle: { type: 'string', description: 'Only those in this cycle (Jira’s sprint), by name or number, or current.' },
      assignee: { type: 'string', description: 'Only those assigned to this person, by name, login or email.' },
      unassigned: { type: 'boolean', description: 'Only those assigned to no one.' },
      priority: {
        type: 'array',
        items: { type: 'string', enum: Priority.literals },
        description: 'Only those of one of these priorities.',
      },
      parent: { type: 'string', description: 'Only those part of this issue, by its key.' },
      updated_since: { type: 'string', description: 'Only those changed since this day or moment: 2026-11-01.' },
      keys: {
        description: 'Only these, in their order: a run (DEV-170..DEV-185, #10..#20) or a list (DEV-3, DEV-9); at most 50.',
        anyOf: [{ type: 'string' }, { type: 'array', items: { type: 'string' } }],
      },
      cursor: { type: 'string', description: 'Where the page before stopped, as it said: with the same filters.' },
      limit: { type: 'number', description: 'How many to a page: 50 unless said, 100 at most.' },
    },
  },
  decode: SoughtIssues,
  call: (asked, access) => findIssues(access, asked),
})

export const draftIssueTool = defineTool({
  name: 'draft_issue',
  roles: POOL,
  description:
    "Drafts an issue on one of the person's connected trackers, for something to track rather than do now: a bug found, follow-up work, an idea. As a card the person files, changes or discards, unless file_now: where the project's notes say issues are filed at once, or the person just said to. Give it a title and a description in Markdown with what whoever picks it up needs, and any of its tracker's fields: its project, milestone, cycle, parent, assignee, status, estimate, type, components or due date, each set as it is filed. Without tracker and container, it goes where the project's issues come from, or its repository's issues; when that isn't clear, Althar says what to name. Althar reads each name against the tracker and says what it left off and why. A task's lead drafts one only where the person asks; before drafting one for something the person asked for that is outside your brief, check find_tasks: when a task covers it, say so in your report instead of drafting.",
  input: {
    type: 'object',
    properties: {
      title: { type: 'string' },
      description: { type: 'string', description: 'Markdown.' },
      tracker: {
        type: 'string',
        description:
          'The tracker, by name: Linear, Jira, Trello, ClickUp, GitHub, GitLab; where two connections share a name, as Althar names them, or by site.',
      },
      container: {
        type: 'string',
        description:
          "Where on the tracker: a Linear team's key, a Jira project's key, a Trello list as Board / List, a ClickUp list as Space / Folder / List, a repository as owner/name.",
      },
      labels: { type: 'array', items: { type: 'string' }, description: 'Labels the tracker has; Althar says which it left off.' },
      ...fieldSchema,
      priority: {
        type: 'string',
        enum: ['urgent', 'high', 'medium', 'low', 'none'],
        description: 'Its priority, where the tracker has priorities: set it here, not in the description.',
      },
      file_now: {
        type: 'boolean',
        description:
          'File it at once rather than as a card, where the project’s notes say issues are filed at once, or the person just said to. Its card is the record of it.',
      },
    },
    required: ['title'],
  },
  decode: DraftedIssue,
  call: (asked, access) => draftIssue(access, asked),
})
