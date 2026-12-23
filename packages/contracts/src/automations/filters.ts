import { Schema } from 'effect'

/*
 * What narrows an event an automation runs on (docs/plans/automations.md,
 * "Events"): only pull requests whose title contains “fix”, only issues whose
 * label matches a pattern. Each filter is a field of what the event happens
 * to, how it is compared, and what with; every one of them must hold. Text is
 * compared in any case, as people write titles and labels. A field with
 * several values, an issue's labels or the checks that failed, is so where any
 * of them is, and isn't where none is.
 */

/** What a filter reads: of a pull request, its title, author, branch and the branch it goes into; the failed checks' names; a comment and who wrote it; an issue's labels. */
export const FILTER_FIELDS = ['title', 'author', 'source', 'target', 'check', 'comment', 'commenter', 'label'] as const
export type FilterField = (typeof FILTER_FIELDS)[number]

/** How a filter compares: contains it, doesn't, is it, isn't it, or matches it as a regular expression. */
export const FILTER_MATCHES = ['contains', 'excludes', 'is', 'isNot', 'matches'] as const
export type FilterMatch = (typeof FILTER_MATCHES)[number]

/** How the label an issue comes to have is compared: what it isn't says nothing it could come to have. */
export const LABEL_MATCHES = ['is', 'contains', 'matches'] as const satisfies ReadonlyArray<FilterMatch>

/** How long what a filter compares with may be. */
export const FILTER_LENGTH = 200

/** How many filters an event takes. */
export const FILTERS_MOST = 10

/** The pattern a filter that matches one reads, in any case; null where it isn't one. */
export const patternOf = (value: string): RegExp | null => {
  try {
    return new RegExp(value, 'i')
  } catch {
    return null
  }
}

/** A filter's `matches` is given a pattern that reads as one. */
export const readsAsPattern = Schema.makeFilter<{ readonly match?: string | undefined; readonly value: string }>(
  ({ match, value }) => match !== 'matches' || patternOf(value) !== null,
  { expected: 'a regular expression' },
)

export const EventFilter = Schema.Struct({
  field: Schema.Literals(FILTER_FIELDS),
  match: Schema.Literals(FILTER_MATCHES),
  value: Schema.String.check(Schema.isPattern(/\S/), Schema.isMaxLength(FILTER_LENGTH)),
}).check(readsAsPattern)
export type EventFilter = typeof EventFilter.Type

/** Whether a filter holds of a field's values, short of a pattern, which its reader matches in its own way (`matches`). */
export const holds = (
  filter: Pick<EventFilter, 'match' | 'value'>,
  values: ReadonlyArray<string>,
  matches: (value: string) => boolean,
): boolean => {
  const wanted = filter.value.trim().toLowerCase()
  switch (filter.match) {
    case 'contains':
      return values.some((value) => value.toLowerCase().includes(wanted))
    case 'excludes':
      return !values.some((value) => value.toLowerCase().includes(wanted))
    case 'is':
      return values.some((value) => value.trim().toLowerCase() === wanted)
    case 'isNot':
      return !values.some((value) => value.trim().toLowerCase() === wanted)
    case 'matches':
      return values.some(matches)
  }
}
