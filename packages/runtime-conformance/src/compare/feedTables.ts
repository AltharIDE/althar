import type { Ran } from '../scenario/run'
import type { Table, Tables } from '../scenario/tables'
import { causesTold, objectByObject } from './normalize'

/*
 * What the store keeps in the order it was made, as two runs have it alike: the feed and the record. Between one settle
 * and the next, and past the last, which stopping wrote, each object's own are in their order and the objects in the
 * order of what they say (normalize.ts, `objectByObject`).
 *
 * The feed as the store keeps it, in four tables by the change's place in the workspace's one order, as one: each log's
 * changes, with what each is of and what caused it. The cards that moved are apart, each once, and no place is compared,
 * as in what a client hears (normalize.ts, `isOrder`).
 */

type Row = Table['rows'][number]

const PARTS = ['change_log', 'change_log_of', 'change_log_causes', 'change_log_places']

const byCursor = (table: Table | undefined) => new Map((table?.rows ?? []).map((row) => [row.cursor, row]))

const changed = (row: Row) => ({ log: row.log ?? null, kind: row.aggregate_type, id: row.aggregate_id, command: row.command_id })

/** Rows in order, in windows that each end where a settle found the store. */
const windows = (rows: ReadonlyArray<Row>, place: string, ends: ReadonlyArray<number>): ReadonlyArray<ReadonlyArray<Row>> => {
  let from = 0
  return [...ends, Infinity].map((end) => {
    const next = rows.findIndex((row, at) => at >= from && Number(row[place]) > end)
    const window = rows.slice(from, next === -1 ? rows.length : next)
    from += window.length
    return window
  })
}

/** A run's tables, its feed and its record so; `said`, a row as text another run has alike. */
export const inOneOrder = ({ tables, settles }: Pick<Ran, 'tables' | 'settles'>, said: (row: Row) => string): Tables => {
  const { change_log: changes, record_events: record } = tables
  if (changes === undefined || record === undefined) return tables
  const [of, causes, places] = PARTS.slice(1).map((name) => byCursor(tables[name]))
  const cards = new Map<string, Row>()
  const feed: Array<Row> = []
  for (const { checkpoint: _checkpoint, ...change } of changes.rows) {
    const log = places?.get(change.cursor)?.log ?? null
    if (change.aggregate_type === 'card') cards.set(JSON.stringify([log, change.aggregate_id]), { log, card: change.aggregate_id })
    else feed.push({ log, ...change, ...of?.get(change.cursor) })
  }
  const told = causesTold()
  const counts = new Map<unknown, number>()
  const cursors = settles.map(({ cursor }) => cursor)
  const placed = windows(feed, 'cursor', cursors).flatMap((window) => {
    const compared = told(window.map((change) => changed({ ...change, ...causes?.get(change.cursor) })))
    const alike = window.map(({ cursor, ...change }): Row => {
      const cause = causes?.get(cursor)
      return { ...change, ...(compared(changed({ ...change, ...cause })) ? cause : {}), cursor: null }
    })
    return objectByObject(alike, changed, said).map(({ cursor: _cursor, log, ...change }) => {
      const place = (counts.get(log) ?? 0) + 1
      counts.set(log, place)
      // Its log and its place first: rows are named in the order of what they say.
      return { log, place, ...change }
    })
  })
  const sequences = settles.map(({ sequence }) => sequence)
  const recorded = windows(record.rows, 'sequence', sequences).flatMap((window) =>
    objectByObject(window, changed, (row) => said({ ...row, sequence: null })).map((row, at) => ({
      ...row,
      sequence: window[at]?.sequence,
    })),
  )
  return {
    ...Object.fromEntries(Object.entries(tables).filter(([name]) => !PARTS.includes(name))),
    change_log: { key: ['log', 'place'], rows: placed },
    'change_log (cards)': { key: ['log', 'card'], rows: [...cards.values()] },
    record_events: { ...record, rows: recorded },
  }
}
