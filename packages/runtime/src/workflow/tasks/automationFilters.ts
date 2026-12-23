import { createContext, Script } from 'node:vm'

import { type EventFilter, type EventSchedule, type FilterField, filtersOf, holds } from '@althar/contracts'
import type { ListedChange } from '@althar/connectors'
import { Effect, Schema } from 'effect'

/*
 * What narrows an automation's event, read against what a look found (docs/plans/automations.md, "Events"): a pull
 * request's title, who opened it and its branches; the checks that failed; a comment and who wrote it; an issue's title
 * and labels. A look asks it as soon as it knows a field, so what the filters leave out costs no more calls to the host.
 *
 * A pattern is the person's, and what it reads is anyone's, so a title could be written to make a careless pattern
 * backtrack for hours: each is matched in a script of its own, stopped after a moment, which fails the look, saying so.
 */

/** How long one pattern may take on one text, in milliseconds. */
const PATTERN_TIME = 50

/** How much of a text a pattern reads. */
const PATTERN_READS = 10_000

/** A pattern took too long to match. */
export class PatternTooSlow extends Schema.TaggedError<PatternTooSlow>()('PatternTooSlow', { pattern: Schema.String }) {
  override get message() {
    return `The pattern /${this.pattern}/ takes too long to match. Make it simpler, or use “contains” instead.`
  }
}

const matching = new Script('new RegExp(pattern, "i").test(text)')

/** Where they are matched: what is matched and with what are only values there, so one place does for every match. */
const place = createContext(Object.assign(Object.create(null) as { pattern: string; text: string }, { pattern: '', text: '' }))

/** Whether a pattern matches a text, in any case, stopped where it takes too long. */
const matches = (pattern: string, text: string): boolean => {
  Object.assign(place, { pattern, text: text.slice(0, PATTERN_READS) })
  return matching.runInContext(place, { timeout: PATTERN_TIME }) === true
}

/** What a look knows of one thing, by field: what it doesn't say yet is asked again once it does. */
export type Known = Partial<Record<FilterField, ReadonlyArray<string>>>

/** Whether a filter holds of a field's values. A look can match hundreds, so what the person asks is answered between patterns. */
const heldOf = (filter: Pick<EventFilter, 'match' | 'value'>, values: ReadonlyArray<string>): Effect.Effect<boolean, PatternTooSlow> => {
  if (filter.match !== 'matches') return Effect.succeed(holds(filter, values, () => false))
  const pattern = filter.value.trim()
  return Effect.gen(function* () {
    for (const value of values) {
      yield* Effect.yieldNow
      if (yield* Effect.try({ try: () => matches(pattern, value), catch: () => new PatternTooSlow({ pattern }) })) return true
    }
    return false
  })
}

/** Whether what is known of one thing passes every filter that reads it. */
export const passes = (schedule: EventSchedule, known: Known): Effect.Effect<boolean, PatternTooSlow> =>
  Effect.gen(function* () {
    for (const filter of filtersOf(schedule)) {
      const values = known[filter.field]
      if (values === undefined) continue
      if (!(yield* heldOf(filter, values))) return false
    }
    return true
  })

/** Those of a look's things that pass, as they are known. */
export const passing = <A>(schedule: EventSchedule, all: ReadonlyArray<A>, known: (one: A) => Known) =>
  Effect.filter(all, (one) => passes(schedule, known(one)))

/** Whether an event's filters read a field, so a look reads it only where they do. */
export const reads = (schedule: EventSchedule, field: FilterField): boolean => filtersOf(schedule).some((filter) => filter.field === field)

/** What a listing says of a pull request, for the filters. */
export const ofChange = (one: ListedChange): Known => ({
  title: [one.title],
  author: one.author === null ? [] : [one.author.login],
  source: [one.source],
  target: [one.target],
})

/** Whether a label an issue has is the one its automation waits for, as it says to compare it. */
export const labelled = (schedule: Extract<EventSchedule, { readonly every: 'issueLabeled' }>, labels: ReadonlyArray<string>) =>
  heldOf({ match: schedule.match ?? 'is', value: schedule.label }, labels)
