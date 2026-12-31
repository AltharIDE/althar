import type { Ran } from '../scenario/run'
import type { Table } from '../scenario/tables'

type Row = Table['rows'][number]

const RECEIPTS = 'mutation_receipts'

/**
 * A run without its receipts of what `operations` asked outside Althar: the receipts, their work items, and what the
 * record and the feed say of them, as if it never kept any. What comes after them in the record's order moves up, so the
 * rest is compared place by place all the same.
 */
export const withoutReceipts = (ran: Ran, operations: ReadonlySet<string>): Ran => {
  const kept = (ran.tables[RECEIPTS]?.rows ?? []).filter((row) => operations.has(String(row.operation)))
  if (kept.length === 0) return ran
  const gone = new Set(kept.flatMap((row) => [row.id, row.work_item_id]))
  const cursors = new Set((ran.tables.change_log?.rows ?? []).flatMap((row) => (gone.has(row.aggregate_id) ? [row.cursor] : [])))
  const places = (ran.tables.record_events?.rows ?? []).flatMap((row) => (gone.has(row.aggregate_id) ? [Number(row.sequence)] : []))
  const moved = (sequence: number) => sequence - places.filter((place) => place <= sequence).length
  const through: Readonly<Record<string, (rows: ReadonlyArray<Row>) => ReadonlyArray<Row>>> = {
    [RECEIPTS]: (rows) => rows.filter((row) => !gone.has(row.id)),
    work_items: (rows) => rows.filter((row) => !gone.has(row.id)),
    change_log: (rows) => rows.filter((row) => !cursors.has(row.cursor)),
    record_events: (rows) => rows.flatMap((row) => (gone.has(row.aggregate_id) ? [] : [{ ...row, sequence: moved(Number(row.sequence)) }])),
  }
  return {
    ...ran,
    steps: ran.steps.map((step) => ({
      ...step,
      feed: step.feed.filter((change) => !gone.has((change as { readonly aggregateId?: unknown }).aggregateId)),
    })),
    settles: ran.settles.map((settle) => ({ ...settle, sequence: moved(settle.sequence) })),
    tables: Object.fromEntries(
      Object.entries(ran.tables).map(([name, table]) => [name, { ...table, rows: through[name]?.(table.rows) ?? table.rows }]),
    ),
  }
}

/** A run without its observations of `kinds`, each as `subject_type.kind`, as if it never made any: nothing else names one. */
export const withoutObserved = (ran: Ran, kinds: ReadonlySet<string>): Ran => {
  const { observations } = ran.tables
  if (observations === undefined || kinds.size === 0) return ran
  const rows = observations.rows.filter((row) => !kinds.has(`${String(row.subject_type)}.${String(row.kind)}`))
  return { ...ran, tables: { ...ran.tables, observations: { ...observations, rows } } }
}

/** A run whose follow-ups of `kinds` say nothing of how far they are: each is there, of what it is, owed or done with. */
export const withoutDone = (ran: Ran, kinds: ReadonlySet<string>): Ran => {
  const { work_items: items } = ran.tables
  if (items === undefined || kinds.size === 0) return ran
  const rows = items.rows.map((row) => {
    if (!kinds.has(String(row.kind))) return row
    const { state: _state, claimed_by_instance_id: _by, lease_expires_at: _until, revision: _revision, updated_at: _at, ...rest } = row
    return rest
  })
  return { ...ran, tables: { ...ran.tables, work_items: { ...items, rows } } }
}

/**
 * A run whose record says nothing of the looks at what a task follows on its host, nor how many there were: what listens to it
 * looks in its own time, before what is asked or after. The record as one window (`Scenario.recordInAnyOrder`), as its places move up.
 */
export const withoutLooks = (ran: Ran): Ran => {
  const { record_events: record } = ran.tables
  if (record === undefined) return ran
  const rows = record.rows
    .filter((row) => row.type !== 'external_link.seen')
    .map((row, at) => ({ ...row, sequence: at + 1, ...(row.aggregate_type === 'external_link' ? { aggregate_revision: null } : {}) }))
  return { ...ran, tables: { ...ran.tables, record_events: { ...record, rows } } }
}
