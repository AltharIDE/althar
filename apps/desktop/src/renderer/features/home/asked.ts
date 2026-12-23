import type { Choice } from '../../shared/models/models'

/*
 * Where the person last asked from the home, and who answered a chat there:
 * kept by this window across launches, as their habit, and picked again as
 * the home next opens. A project since gone, or an agent that can't answer
 * now, is the home's own pick again (useAsk). Storage that can't be read or
 * written keeps nothing.
 */

const STORED = 'althar.home.ask'

export interface Asked {
  /** The project it went to; null for a chat on no project. */
  readonly place: string | null
  /** Who answered a chat on no project, as its picker said it; null where none was picked. */
  readonly lead: Choice | null
}

const text = (value: unknown): value is string => typeof value === 'string'
const textOrNull = (value: unknown): value is string | null => value === null || typeof value === 'string'

const choiceOf = (value: unknown): Choice | null => {
  if (typeof value !== 'object' || value === null) return null
  const { agentId, model, effort } = value as Record<string, unknown>
  return text(agentId) && textOrNull(model) && textOrNull(effort) ? { agentId, model, effort } : null
}

/** Where the person last asked, and on whom; null where nothing is kept. */
export const askedBefore = (): Asked | null => {
  try {
    const parsed: unknown = JSON.parse(window.localStorage.getItem(STORED) ?? 'null')
    if (typeof parsed !== 'object' || parsed === null) return null
    const { place, lead } = parsed as Record<string, unknown>
    return textOrNull(place) ? { place, lead: choiceOf(lead) } : null
  } catch {
    return null
  }
}

/** Keeps where the person asked, and on whom, for the next time. */
export const keepAsked = (asked: Asked) => {
  try {
    window.localStorage.setItem(STORED, JSON.stringify(asked))
  } catch {
    // Kept nowhere: the home picks its own next time.
  }
}
