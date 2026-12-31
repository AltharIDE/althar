import {
  BRANCH_EVENTS,
  EventFilter,
  FILTER_FIELDS,
  FILTER_MATCHES,
  ISSUE_EVENTS,
  LABEL_MATCHES,
  PULL_REQUEST_EVENTS,
} from '@althar/contracts'
import { Schema } from 'effect'

import { StepPick } from '../workflow/plans/stepPick'

/*
 * What the coordinator's automation tools take, as it says them: when one runs, what each run ends in, and what a
 * proposal or a change of one names. The tools themselves are the coordinator's (coordinator.ts).
 */

/* When an automation runs, as the coordinator says it: on days of the week at a time, every hour at a minute past, once on a date at a time, or on an event. */
export const DAY_NAMES = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'] as const
export const EVENTS = [...PULL_REQUEST_EVENTS, ...BRANCH_EVENTS, ...ISSUE_EVENTS] as const
export const When = Schema.Struct({
  days: Schema.optional(Schema.Array(Schema.Literals(DAY_NAMES))),
  at: Schema.optional(Schema.String),
  every_hour_at: Schema.optional(Schema.Int),
  once_on: Schema.optional(Schema.String),
  on: Schema.optional(Schema.Literals(EVENTS)),
  label: Schema.optional(Schema.String),
  label_match: Schema.optional(Schema.Literals(LABEL_MATCHES)),
  only: Schema.optional(Schema.Array(EventFilter)),
})
/** What the coordinator is told when what it said isn't a schedule. */
export const WHEN_REFUSED =
  'Say when as days and a time, such as days ["monday", "friday"] and at "09:00" (leave days out for every day), as every_hour_at, the minutes past the hour, once only as once_on, a date such as "2026-12-04", with at and nothing else, or as on, an event (on issueLabeled with its label), narrowed with only by what that event has.'

/** What it said as a schedule, still to be decoded. Once is a date and a time alone: with days or an hour beside it, it says nothing. */
export const askedSchedule = (when: typeof When.Type): unknown => {
  const at = /^\d:/.test(when.at ?? '') ? `0${when.at ?? ''}` : (when.at ?? '')
  if (when.on !== undefined)
    return {
      every: when.on,
      ...(when.on === 'issueLabeled' ? { label: when.label ?? '' } : {}),
      ...(when.on === 'issueLabeled' && when.label_match !== undefined ? { match: when.label_match } : {}),
      ...(when.only === undefined || when.only.length === 0 ? {} : { only: when.only }),
    }
  if (when.once_on !== undefined)
    return when.days === undefined && when.every_hour_at === undefined ? { every: 'once', at: `${when.once_on}T${at}` } : null
  if (when.every_hour_at !== undefined) return { every: 'hour', minute: when.every_hour_at }
  return { every: 'week', days: (when.days ?? DAY_NAMES).map((day) => DAY_NAMES.indexOf(day) + 1), at }
}

/* The date a `when` may name instead of days: once only, at its time. */
export const whenOnce = {
  once_on: {
    type: 'string',
    description:
      'Instead of days: once only, on this date where the computer is, such as "2026-12-04", at the time in at; a time still to come. After it runs, the automation is finished.',
  },
} as const
/* The event a `when` may name instead of a time, as the tools offer it. */
export const whenOn = {
  on: {
    type: 'string',
    enum: [...EVENTS],
    description:
      'Instead of a time, an event, looked for every few minutes, each run on one thing it happened to after it was turned on. Pull requests (anyone’s but those Althar’s tasks opened, while open): pullRequestOpened (ready for review, by anyone but you), reviewRequested (your review asked), pullRequestPushed, checksFailed, pullRequestConflicted, pullRequestApproved, changesRequested, pullRequestCommented, mentioned (you, in a comment), pullRequestMerged, pullRequestClosed (unmerged). The default branch: branchPushed, branchChecksFailed. Issues on the project’s trackers: issueOpened, issueAssigned (to you), issueLabeled (give label). Reviews only follow a pull request’s event.',
  },
  label: { type: 'string', description: 'For on: issueLabeled, the label, as the tracker names it.' },
  label_match: {
    type: 'string',
    enum: [...LABEL_MATCHES],
    description:
      'How label is compared: is it (when left out), contains it, or matches it as a JavaScript regular expression. In any case.',
  },
  only: {
    type: 'array',
    description:
      'With on: runs only where every one of these holds. Pull requests: title, author (login), source (its branch), target (the branch it goes into); for checksFailed and branchChecksFailed also check (a failed check’s name), for pullRequestCommented and mentioned also comment and commenter. Issues: title, label. branchPushed takes none.',
    items: {
      type: 'object',
      properties: {
        field: { type: 'string', enum: [...FILTER_FIELDS] },
        match: {
          type: 'string',
          enum: [...FILTER_MATCHES],
          description: 'excludes is doesn’t contain; matches takes a JavaScript regular expression. Any case.',
        },
        value: { type: 'string' },
      },
      required: ['field', 'match', 'value'],
    },
  },
} as const
/* What each run ends in: nothing outside this computer, a draft pull request, one ready for review, or a review of each pull request it runs on. */
export const EndsIn = Schema.Literals(['nothing', 'draft', 'ready', 'reviews'])
export const reviewRequested = {
  type: 'boolean',
  description: 'For ends_in: reviews, only pull requests asking you or your team for review. False means every eligible pull request.',
} as const
export const newPushes = {
  type: 'boolean',
  description:
    'For ends_in: reviews, review a pull request again once new commits are pushed to it and its last review is over, each review told what the last one saw. False reviews each once.',
} as const
/* An automation the coordinator proposes. */
export const ProposedAutomation = Schema.Struct({
  name: Schema.String,
  prompt: Schema.String,
  when: When,
  lead: StepPick,
  review: Schema.optional(Schema.NullOr(StepPick)),
  ends_in: EndsIn,
  review_requested: Schema.optional(Schema.Boolean),
  new_pushes: Schema.optional(Schema.Boolean),
  minutes: Schema.optional(Schema.Int),
})
/* A change to an automation: what changes, the rest as it is. */
export const ChangedAutomation = Schema.Struct({
  automation: Schema.String,
  name: Schema.optional(Schema.String),
  prompt: Schema.optional(Schema.String),
  when: Schema.optional(When),
  lead: Schema.optional(StepPick),
  review: Schema.optional(Schema.NullOr(StepPick)),
  ends_in: Schema.optional(EndsIn),
  review_requested: Schema.optional(Schema.Boolean),
  new_pushes: Schema.optional(Schema.Boolean),
  minutes: Schema.optional(Schema.Int),
})
export const NamedAutomation = Schema.Struct({ automation: Schema.String })
