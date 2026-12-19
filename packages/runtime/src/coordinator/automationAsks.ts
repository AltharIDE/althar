import { Schema } from 'effect'

import { StepPick } from '../workflow/plans/stepPick'

/*
 * What the coordinator's automation tools take, as it says them: when one runs, what each run ends in, and what a
 * proposal or a change of one names. The tools themselves are the coordinator's (coordinator.ts).
 */

/* When an automation runs, as the coordinator says it: on days of the week at a time, or every hour at a minute past. */
export const DAY_NAMES = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'] as const
export const When = Schema.Struct({
  days: Schema.optional(Schema.Array(Schema.Literals(DAY_NAMES))),
  at: Schema.optional(Schema.String),
  every_hour_at: Schema.optional(Schema.Int),
  as_pull_requests_come_in: Schema.optional(Schema.Boolean),
})
/* What each run ends in: nothing outside this computer, a draft pull request, one ready for review, or a review of each new pull request. */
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
