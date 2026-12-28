import type { Ran } from '../scenario/run'
import type { Table, Tables } from '../scenario/tables'
import { causesTold } from './normalize'

/*
 * What the store keeps in the order it was made, as two runs have it alike: the feed and the record. What stopping
 * wrote, past the last settle (`settled`), is in the order of what it says, as sessions stop at once and either may be
 * over first.
 *
 * The feed as the store keeps it, in four tables by the change's place in the workspace's one order, as one: each log's
 * changes, in its order, with what each is of and what caused it. The cards that moved are apart, each once, and no place
 * is compared, as in what a client hears (normalize.ts, `isOrder`).
 */

type Row = Table['rows'][number]

const PARTS = ['change_log', 'change_log_of', 'change_log_causes', 'change_log_places']

const byCursor = (table: Table | undefined) => new Map((table?.rows ?? []).map((row) => [row.cursor, row]))

/** Rows in order, those past `settled` by what they say, each given back the place of the one it now stands for. */
const inOrder = (rows: ReadonlyArray<Row>, place: string, settled: number, said: (row: Row) => string): ReadonlyArray<Row> => {
  const past = rows.filter((row) => Number(row[place]) > settled)
  const sorted = past
    .map((row) => ({ row, by: said({ ...row, [place]: null }) }))
    .toSorted((a, b) => (a.by < b.by ? -1 : a.by > b.by ? 1 : 0))
  return [...rows.slice(0, rows.length - past.length), ...sorted.map(({ row }, at) => ({ ...row, [place]: past[at]?.[place] }))]
}

/** A run's tables, its feed and its record so; `said`, a row as text another run has alike. */
export const inOneOrder = ({ tables, settled }: Pick<Ran, 'tables' | 'settled'>, said: (row: Row) => string): Tables => {
  const { change_log: changes, record_events: record } = tables
  if (changes === undefined || record === undefined) return tables
  const [of, causes, places] = PARTS.slice(1).map((name) => byCursor(tables[name]))
  const cards = new Map<string, Row>()
  const feed: Array<Row> = []
  const told = causesTold()
  for (const { checkpoint: _checkpoint, ...change } of changes.rows) {
    const log = places?.get(change.cursor)?.log ?? null
    if (change.aggregate_type === 'card') cards.set(JSON.stringify([log, change.aggregate_id]), { log, card: change.aggregate_id })
    else {
      const cause = causes?.get(change.cursor)
      const compared = told(log, change.aggregate_type, cause?.command_id)
      feed.push({ log, ...change, ...of?.get(change.cursor), ...(compared ? cause : {}) })
    }
  }
  const counts = new Map<unknown, number>()
  const placed = inOrder(feed, 'cursor', settled.cursor, said).map(({ cursor: _cursor, log, ...change }) => {
    const place = (counts.get(log) ?? 0) + 1
    counts.set(log, place)
    return { log, place, ...change }
  })
  return {
    ...Object.fromEntries(Object.entries(tables).filter(([name]) => !PARTS.includes(name))),
    change_log: { key: ['log', 'place'], rows: placed },
    'change_log (cards)': { key: ['log', 'card'], rows: [...cards.values()] },
    record_events: { ...record, rows: inOrder(record.rows, 'sequence', settled.sequence, said) },
  }
}
