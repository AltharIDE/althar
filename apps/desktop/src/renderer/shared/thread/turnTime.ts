import type { ThreadItem, TurnTime } from '@althar/contracts'
import { words } from '@althar/words'

/*
 * Where a turn's time went (a task is a conversation plus parts, "Where a
 * turn's time goes"), as its line says it: the total, and, where one part
 * took most of it and wasn't the agent's own work, that part after it,
 * "Worked for 4m · 3m 10s waiting for a place". Opening the line says every
 * part. A block of the thread may hold several of the runtime's turns, as a
 * step's report and the words that close it: their times add up.
 */

/** Where a block's time went, its turns added up, in milliseconds. */
export interface Spent {
  readonly total: number
  readonly place: number
  readonly session: number
  /** A session's first turn that handed it over to a fresh one, rather than starting it for the work. */
  readonly handover: boolean
  readonly work: number
  readonly tools: number
  /** In a task of several changes, where its commits went: each change by name, its commits added up, in the order first made. */
  readonly went: ReadonlyArray<{ readonly name: string; readonly commits: number }>
}

/** A part names itself on the line only where it took at least this long, and at least a quarter of the whole. */
const NAMED_FROM = 10_000

/** How long, as a turn's line says it: "12s", "3m 5s", "1h 4m". */
export const duration = (ms: number): string => {
  const seconds = Math.max(0, Math.round(ms / 1000))
  const said = words.app.conversation.turnTime
  if (seconds < 60) return said.seconds(seconds)
  const minutes = Math.floor(seconds / 60)
  if (minutes < 60) return said.minutes(minutes, seconds % 60)
  return said.hours(Math.floor(minutes / 60), minutes % 60)
}

/** The runtime's turns, by id, as a snapshot carries them. */
export const turnsById = (turns: ReadonlyArray<TurnTime> | undefined): ReadonlyMap<string, TurnTime> =>
  new Map((turns ?? []).map((turn) => [turn.id, turn]))

/** Each item's turn, by the item's id. */
export const turnOfItems = (items: ReadonlyArray<ThreadItem>): ReadonlyMap<string, string> =>
  new Map(items.flatMap((item) => (item.turn === undefined ? [] : [[item.id, item.turn] as const])))

/** Where the time went of the turns its items came in, added up; null where none of them kept it. */
export const spentOf = (turns: Iterable<string>, kept: ReadonlyMap<string, TurnTime>): Spent | null => {
  let found = false
  const sum = { total: 0, place: 0, session: 0, handover: false, work: 0, tools: 0 }
  const went = new Map<string, number>()
  for (const id of new Set(turns)) {
    const turn = kept.get(id)
    if (turn === undefined) continue
    found = true
    sum.place += turn.place
    sum.session += turn.session
    sum.handover ||= turn.starting === 'handover'
    sum.work += turn.work
    sum.tools += turn.tools
    for (const one of turn.changes ?? []) went.set(one.name, (went.get(one.name) ?? 0) + one.commits)
  }
  if (!found) return null
  return {
    ...sum,
    total: sum.place + sum.session + sum.work,
    went: [...went].map(([name, commits]) => ({ name, commits })),
  }
}

/** Where the time went, a few words each part that took a second or more, in the order the turn spent it. */
export const spentWords = (spent: Spent): ReadonlyArray<string> => {
  const said = words.app.conversation.turnTime
  const parts: Array<readonly [number, (time: string) => string]> = [
    [spent.place, said.place],
    [spent.session, spent.handover ? said.handover : said.starting],
    [spent.work - spent.tools, said.thinking],
    [spent.tools, said.tools],
  ]
  return parts.filter(([ms]) => ms >= 1000).map(([ms, part]) => part(duration(ms)))
}

/** Where its commits went, in a task of several changes: "2 commits to Lane heights", "2 commits to Lane heights, 1 to Card sizes". */
export const wentWords = (spent: Spent): string | undefined => {
  const [first, ...rest] = spent.went
  if (first === undefined) return undefined
  const said = words.app.conversation.turnTime
  return said.went([said.commitsTo(first.commits, first.name), ...rest.map((one) => said.moreTo(one.commits, one.name))])
}

/** What a turn's line says after its total: the part that took most, where one did, and where its commits went. */
export const lineOf = (spent: Spent): string | undefined => {
  const line = [mostOf(spent), wentWords(spent)].filter((one) => one !== undefined)
  return line.length === 0 ? undefined : line.join(' · ')
}

/** The part that took most, where one did and it wasn't the agent's thinking and writing: what its line names after the total. */
export const mostOf = (spent: Spent): string | undefined => {
  const said = words.app.conversation.turnTime
  // Thinking and writing is never named.
  const parts: Array<readonly [number, ((time: string) => string) | null]> = [
    [spent.place, said.place],
    [spent.session, spent.handover ? said.handover : said.starting],
    [spent.tools, said.tools],
    [spent.work - spent.tools, null],
  ]
  const [ms, named] = parts.reduce((most, part) => (part[0] > most[0] ? part : most))
  if (named === null || ms < NAMED_FROM || ms * 4 < spent.total) return undefined
  return named(duration(ms))
}
