/*
 * Whether a query finds its rows by an index, by the plan SQLite makes of it: SQLite plans the same with a few rows as with
 * many, so a small store shows the plan a large one gets. Held of the reads of a thread, here and in Rust
 * (apps/runtime/compare/threadPlans.test.ts).
 */

/** The tables that grow with every item of a thread: never read whole. */
const PER_ITEM = [
  'artifact_links',
  'artifacts',
  'attention_requests',
  'change_log',
  'command_receipts',
  'decisions',
  'permission_requests',
  'record_events',
  'thread_items',
  'turn_deliveries',
  'turn_delivery_inputs',
  'user_inputs',
]

/*
 * Read whole for each task card today, with a few dozen rows in a store of
 * hundreds of tasks: one for each conflict settled, issue drafted or change a
 * task attached.
 */
const FEW = ['conflict_resolutions', 'issue_drafts', 'repository_changes']

/** Any other table grows with tasks and sessions: read whole once at most, never once for each row or each card. */
const checked = (table: string) => !table.startsWith('vocab_') && !FEW.includes(table)

/** A step of a statement's plan, as SQLite says it (EXPLAIN QUERY PLAN). */
export interface PlanStep {
  readonly id: number
  readonly parent: number
  readonly detail: string
}

/**
 * A step that reads its table whole: a scan, or an index SQLite builds for the
 * statement by reading it. Not `json_each` over one row's JSON, a virtual table.
 */
const WHOLE = /^(?:SCAN (\w+)\b(?! VIRTUAL TABLE)|SEARCH (\w+) USING AUTOMATIC )/

/** The steps of a statement's plan that read a growing table whole where it costs a store with a long history. */
export const scansOf = (text: string, plan: ReadonlyArray<PlanStep>, times: number): ReadonlyArray<string> => {
  // A plan names a table by its alias where the query gives one; an alias used twice may be either table.
  const aliases = new Map<string, Set<string>>()
  for (const [, table, alias] of text.matchAll(/\b(?:FROM|JOIN)\s+(\w+)\s+(?:AS\s+)?(\w+)/gi))
    aliases.set(alias!, (aliases.get(alias!) ?? new Set()).add(table!))
  const byId = new Map(plan.map((step) => [step.id, step]))
  const loop = (detail: string) => /^(SCAN|SEARCH) /.test(detail)
  // Run once for each row: within a correlated subquery, or a join's inner loop, after the first loop of its level.
  const repeated = (step: PlanStep): boolean => {
    if (loop(step.detail) && plan.find((other) => other.parent === step.parent && loop(other.detail))?.id !== step.id) return true
    const parent = byId.get(step.parent)
    return parent !== undefined && (parent.detail.startsWith('CORRELATED') || repeated(parent))
  }
  return plan.flatMap((step) => {
    const match = WHOLE.exec(step.detail)
    const name = match?.[1] ?? match?.[2]
    if (name === undefined) return []
    const tables = [...(aliases.get(name) ?? [name])]
    const costly = tables.some((table) => PER_ITEM.includes(table) || (checked(table) && (times > 1 || repeated(step))))
    return costly ? [`${tables.join(' or ')}: ${step.detail}`] : []
  })
}

/** The tables that grow with every agent's turn: what the window asks for as it opens Home never reads one whole. */
const GROWING = new Set([
  'thread_items',
  'change_log',
  'change_log_of',
  'change_log_history',
  'change_log_causes',
  'record_events',
  'observations',
  'finder_rows',
  'turn_deliveries',
  'tool_call_stops',
])

/** Each step of a statement's plan that reads the whole of a table that grows with every agent's turn. */
export const growingScansOf = (text: string, plan: ReadonlyArray<Pick<PlanStep, 'detail'>>): ReadonlyArray<string> =>
  plan.flatMap(({ detail }) => {
    const table = /^SCAN (\w+)/.exec(detail)?.[1]
    if (table === undefined) return []
    const named = new RegExp(`\\b(?:FROM|JOIN)\\s+(\\w+)\\s+(?:AS\\s+)?${table}\\b`, 'i').exec(text)?.[1] ?? table
    return GROWING.has(named) ? [`${detail} (${named})`] : []
  })
