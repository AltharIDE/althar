import type { IconName } from '../../foundations/Icon/icons'

/*
 * What is picked into the composer's words by a sign at the start of a word: after `/`, one of the skills and commands
 * the conversation's agent has (DEV-276); `@`, later, a file, a task or an issue (DEV-272). Unlike a command of Althar's,
 * which is the whole message, a pick goes anywhere in it, and the person goes on writing around it. Typed, the picks it
 * could be open in the commands' panel, each list under its heading; one taken is written into the words, as its sign and
 * name, and drawn there as a chip (`PickedWords`). What it is said as to the agent is the screen's to make of it.
 */

/** Something that can be picked into the words. */
export interface ComposerPick {
  /** What is written for it after its sign, one word: review, docs:search. */
  name: string
  /** What it does or is, in a line, quieter after it. */
  does?: string
  /** The list it is under, as its heading says: Skills, Claude Code's commands. */
  group: string
  /** Its mark; the sign's place is kept without one. */
  icon?: IconName
}

/** What a sign picks from: `/` the agent's skills and commands. */
export interface PickSource {
  /** The sign that opens it at the start of a word. */
  sign: string
  /** What it picks from, each list in the order it is to be shown. */
  picks: readonly ComposerPick[]
  /** A line under the lists, where what they hold needs saying: that the agent hasn't started yet, so these are what was found. */
  note?: string
}

export type PickState =
  | { readonly kind: 'none' }
  | {
      readonly kind: 'picking'
      readonly source: PickSource
      /** What is typed after the sign. */
      readonly query: string
      /** Where the word starts, at its sign, and ends, in what is written. */
      readonly start: number
      readonly end: number
      /** The picks it could be, by name, those whose names start with it first. */
      readonly matches: readonly ComposerPick[]
    }

/** Whether a letter ends a word. */
const SPACE = /\s/

/**
 * What the word the caret is in says of what can be picked: the sign at its start and what follows it, up to the caret,
 * finding the picks it could be. Nothing where the caret is elsewhere, a selection is made, or none could be.
 */
export const pickState = (value: string, caret: number | null, sources: readonly PickSource[]): PickState => {
  if (caret === null || sources.length === 0) return { kind: 'none' }
  let start = caret
  while (start > 0 && !SPACE.test(value[start - 1] ?? '')) start -= 1
  let end = caret
  while (end < value.length && !SPACE.test(value[end] ?? '')) end += 1
  const source = sources.find((one) => value.startsWith(one.sign, start))
  if (source === undefined) return { kind: 'none' }
  const query = value.slice(start + source.sign.length, caret).toLowerCase()
  const matches = matching(source.picks, query)
  // A word none of them could be, as a path, is only words; and with nothing to pick, the sign is a letter like any other.
  return matches.length === 0 ? { kind: 'none' } : { kind: 'picking', source, query, start, end, matches }
}

/**
 * The picks a query could be, by their names alone, never what they do, so a word that is a path or a route seldom opens
 * the list: those whose names start with it first, then those with a word in the name that does (`docs:search`,
 * `release-notes`); each list as it came.
 */
const matching = (picks: readonly ComposerPick[], query: string): readonly ComposerPick[] => {
  const starts = picks.filter((one) => namedBy(one, query))
  const within = picks.filter((one) => !namedBy(one, query) && wordsOf(one).some((word) => word.startsWith(query)))
  // Grouped as given, so each list stays under its one heading.
  const found = new Set([...starts, ...within])
  const groups = [...new Set(picks.map((one) => one.group))]
  return groups.flatMap((group) => [...starts, ...within].filter((one) => one.group === group && found.has(one)))
}

/** Whether a pick's name starts with what is typed: what Enter takes without the keys having moved onto it. */
export const namedBy = (pick: ComposerPick, query: string) => pick.name.toLowerCase().startsWith(query.toLowerCase())

/** The words of a pick's name, after its first: `search` of `docs:search`, `notes` of `release-notes`. */
const wordsOf = (pick: ComposerPick) =>
  pick.name
    .toLowerCase()
    .split(/[:\-_./]+/)
    .slice(1)

/** The words with a pick taken in place of the word being typed, and a space after it to go on from, with where the caret goes. */
export const takePick = (
  value: string,
  state: Extract<PickState, { kind: 'picking' }>,
  pick: ComposerPick,
): { readonly text: string; readonly caret: number } => {
  const before = value.slice(0, state.start)
  const after = value.slice(state.end)
  const put = `${state.source.sign}${pick.name}`
  // One space after it, where none follows already.
  const spaced = after.startsWith(' ') ? after : ` ${after}`
  return { text: `${before}${put}${spaced}`, caret: before.length + put.length + 1 }
}

/** A run of the words that is a pick: where it starts and ends. */
export interface PickedRange {
  readonly start: number
  readonly end: number
}

/** Where picks stand in the words: each word that is a sign and the name of one of its source's picks, whole. */
export const pickedIn = (value: string, sources: readonly PickSource[]): readonly PickedRange[] => {
  if (sources.length === 0 || value === '') return []
  const ranges: PickedRange[] = []
  for (const word of value.matchAll(/\S+/g)) {
    const source = sources.find((one) => word[0].startsWith(one.sign))
    const name = source === undefined ? '' : word[0].slice(source.sign.length)
    if (source !== undefined && source.picks.some((one) => one.name === name))
      ranges.push({ start: word.index, end: word.index + word[0].length })
  }
  return ranges
}
