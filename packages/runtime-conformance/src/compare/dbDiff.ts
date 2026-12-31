import type { Ran } from '../scenario/run'
import type { Table } from '../scenario/tables'
import { type Difference, differencesIn } from './differences'
import { inOneOrder } from './feedTables'
import { rowAlike, type Naming } from './normalize'

/*
 * Two profiles' stores, table by table, row by row and column by column. A run's rows are put in order by what they
 * hold with their new ids masked, those alike by when they were made, and then named in that order; the two are matched
 * by key. A column that holds JSON is compared as the text it is, then, where that differs, as the value it says.
 */

const DIGEST = /^[0-9a-f]{64}$/

/** Columns that hold what is each run's own, which nothing names: compared by the shape of what they hold alone. */
const VARIES: Readonly<Record<string, RegExp>> = {
  // SQLite's own time, as each migration ran.
  'schema_migrations.created_at': /./,
  // The process's own.
  'runtime_instances.pid': /^\d+$/,
  'processes.pid': /^\d+$/,
  'processes.process_group_id': /^\d+$/,
  'processes.os_started_at': /./,
  // Of the variables a process started with, its folders and its token among them.
  'processes.environment_digest': DIGEST,
  // The finder's own number for a row, a new one each time what it is of is read again, however often that is.
  'finder_rows.id': /^\d+$/,
  // Where the finder's first walk through what an older profile holds ended: before or after what the run made meanwhile.
  'finder_progress.after_id': /^/,
  // How far the cards are worked out, in the workspace's order (normalize.ts, `isOrder`).
  'board_cards_as_of.cursor': /^\d+$/,
  // Of what a command was given, its paths, its grants and the ids made before it among it.
  'api_commands.request_digest': DIGEST,
  'command_receipts.payload_digest': DIGEST,
}

/** What is each run's own within the JSON a column holds, a field each. */
const VARIES_WITHIN: Readonly<Record<string, readonly [RegExp, string]>> = {
  // Of the call a plan was proposed by, its task's id with it.
  'task_plans.parameters': [/("proposal":")[0-9a-f]{64}"/, '$1<of the call>"'],
  'runs.parameters': [/("proposal":")[0-9a-f]{64}"/, '$1<of the call>"'],
  // Where a worker was told it reaches the workspace: the port it was given.
  'api_commands.result': [/(\["serverName","[^"]*"\]),\["port",\d+\],\["addresses",\{[^{}]*\}\]/, '$1'],
}

/** What a table's rows are told apart by where its key varies. */
const KEYS: Readonly<Record<string, ReadonlyArray<string>>> = { finder_rows: ['source', 'source_id'] }

type Row = Readonly<Record<string, unknown>>
/** A table's rows by their key, each as another run has it too. */
export type Named = Readonly<Record<string, ReadonlyMap<string, Row>>>

const rowsNamed = (name: string, table: Table, { named, ordered }: Naming): ReadonlyMap<string, Row> => {
  const varying = Object.entries(VARIES).flatMap(([column, shape]) =>
    column.startsWith(`${name}.`) ? [[column.slice(name.length + 1), shape] as const] : [],
  )
  const within = Object.entries(VARIES_WITHIN).flatMap(([column, field]) =>
    column.startsWith(`${name}.`) ? [[column.slice(name.length + 1), field] as const] : [],
  )
  /** The row, what varies in it by its shape. */
  const shaped = (row: Row): Row => ({
    ...row,
    ...Object.fromEntries(
      within.map(([column, [field, said]]) => [column, typeof row[column] === 'string' ? row[column].replace(field, said) : row[column]]),
    ),
    ...Object.fromEntries(varying.flatMap(([column, shape]) => (shape.test(String(row[column])) ? [[column, `<${column}>`]] : []))),
  })
  const inOrder = table.rows
    .map(shaped)
    .map((row, made) => ({ row, made, by: JSON.stringify(rowAlike(row, ordered)) }))
    .toSorted((a, b) => (a.by < b.by ? -1 : a.by > b.by ? 1 : a.made - b.made))
  const columns = KEYS[name] ?? table.key
  const rows = new Map<string, Row>()
  for (const { row } of inOrder) {
    const one = rowAlike(row, named) as Row
    const key = columns.length === 0 ? '' : columns.map((column) => String(one[column])).join(', ')
    // A table with no key of its own has its rows by the order they are in.
    rows.set(key === '' || rows.has(key) ? `${key}(${rows.size + 1})` : key, one)
  }
  return rows
}

/** A run's tables, their rows named after everything it answered (`naming`). */
export const tablesNamed = (ran: Ran, names: Naming): Named =>
  Object.fromEntries(
    Object.entries(inOneOrder(ran, (row) => JSON.stringify(rowAlike({ ...row, id: null }, names.ordered)))).map(([name, table]) => [
      name,
      rowsNamed(name, table, names),
    ]),
  )

const json = (value: unknown) => {
  if (typeof value !== 'string' || !/^\s*[[{]/.test(value)) return undefined
  try {
    return JSON.parse(value) as unknown
  } catch {
    return undefined
  }
}

const columnDiffers = (one: unknown, other: unknown, at: string): ReadonlyArray<Difference> => {
  const [here, there] = [json(one), json(other)]
  if (one === other || here === undefined || there === undefined) return differencesIn(one, other, at)
  const inside = differencesIn(here, there, at)
  return inside.length > 0 ? inside : differencesIn(one, other, `${at} (the same value, written otherwise)`)
}

export const dbDiff = (one: Named, other: Named): ReadonlyArray<Difference> =>
  [...new Set([...Object.keys(one), ...Object.keys(other)])].toSorted().flatMap((table) => {
    const [here, there] = [one[table], other[table]]
    if (here === undefined || there === undefined) return differencesIn(here && 'a table', there && 'a table', `database › ${table}`)
    return [...new Set([...here.keys(), ...there.keys()])].flatMap((key) => {
      const [row, match] = [here.get(key), there.get(key)]
      const at = `database › ${table} › ${key}`
      if (row === undefined || match === undefined) return differencesIn(row, match, at)
      return [...new Set([...Object.keys(row), ...Object.keys(match)])].flatMap((column) =>
        columnDiffers(row[column], match[column], `${at} › ${column}`),
      )
    })
  })
