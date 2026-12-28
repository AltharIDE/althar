import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

/*
 * Rows of every shape: what a store may hold after years of releases, made from the contract's own schema
 * (`api.schema.json`) and then spoiled a field at a time, from a seed of its own, so a run is the same as the last. It
 * finds where the two runtimes read what an older release kept differently, which no store made today holds.
 */

type Json = null | boolean | number | string | ReadonlyArray<Json> | { readonly [key: string]: Json }
interface Shape {
  readonly $ref?: string
  readonly anyOf?: ReadonlyArray<Shape>
  readonly enum?: ReadonlyArray<Json>
  /** A word beside those known: one the contract doesn't have. */
  readonly allOf?: ReadonlyArray<unknown>
  readonly type?: string
  readonly items?: Shape
  readonly properties?: Readonly<Record<string, Shape>>
  readonly required?: ReadonlyArray<string>
  readonly additionalProperties?: boolean | Shape
}

const { $defs: defs } = JSON.parse(readFileSync(join(import.meta.dirname, '../../../packages/contracts/api.schema.json'), 'utf8')) as {
  readonly $defs: Readonly<Record<string, Shape>>
}

/** Numbers from a seed, the same each run (mulberry32). */
const rolls = (seed: number) => {
  let at = seed
  return (below: number) => {
    at = (at + 0x6d2b79f5) | 0
    let mixed = Math.imul(at ^ (at >>> 15), 1 | at)
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed
    return Math.floor((((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296) * below)
  }
}
type Roll = ReturnType<typeof rolls>

const TEXTS = [
  '',
  ' ',
  'a',
  '  spaced  ',
  'Zoë — “naïve” 😀',
  'https://example.com/a?b=c',
  'http://a.b',
  'src/a b.ts',
  'line\nline',
  'claude-code',
]
const NUMBERS = [0, 1, 2, 41, 3.5, -1, 1e21, 0.1]
const pick = <A>(roll: Roll, from: ReadonlyArray<A>): A => from[roll(from.length)] as A

/** A key's shape where it is there: the schema says one that may be left out as null too, which no release writes for it. */
const there = (shape: Shape, required: boolean): Shape => {
  if (required || shape.anyOf === undefined) return shape
  const nothing = shape.anyOf.findIndex(({ type }) => type === 'null')
  return nothing === -1 ? shape : { ...shape, anyOf: shape.anyOf.filter((_, index) => index !== nothing) }
}

/**
 * Whether a store may hold one of a union's shapes: not the name of a number no JSON holds, which goes over the wire so
 * and into the store as null, nor what a client makes of a member it doesn't know, which is never sent.
 */
const kept = ({ enum: words, allOf, properties }: Shape): boolean =>
  allOf === undefined &&
  words?.includes('NaN') !== true &&
  Object.values(properties ?? {}).every((one) => one.allOf === undefined && one.enum?.every((word) => word === 'unknown') !== true)

/** Something of a shape: a key it may leave out is there two times in three. */
const made = (roll: Roll, shape: Shape): Json => {
  if (shape.$ref !== undefined) return made(roll, defs[shape.$ref.replace('#/$defs/', '')] ?? {})
  if (shape.enum !== undefined) return pick(roll, shape.enum)
  if (shape.anyOf !== undefined) return made(roll, pick(roll, shape.anyOf.filter(kept)))
  switch (shape.type) {
    case 'string':
      return pick(roll, TEXTS)
    case 'number':
      return pick(roll, NUMBERS)
    case 'integer':
      return roll(9)
    case 'boolean':
      return roll(2) === 1
    case 'array':
      return Array.from({ length: roll(4) }, () => made(roll, shape.items ?? {}))
    case 'object': {
      const { properties = {}, required = [], additionalProperties: more } = shape
      const own = Object.entries(properties).flatMap(([key, one]) =>
        required.includes(key) || roll(3) > 0 ? [[key, made(roll, there(one, required.includes(key)))] as const] : [],
      )
      return Object.fromEntries([...own, ...(typeof more === 'object' ? [['a', made(roll, more)] as const] : [])])
    }
    default:
      return null
  }
}

/** Null isn't one: a key that may only be left out, given null, refuses the whole here and is read as left out by the Rust. */
const WRONG: ReadonlyArray<Json> = [7, 'text', '', true, [], {}, ['text', 7], { a: 1 }]

/**
 * The same with one thing in it, however deep, another: gone, or of another shape. Never the `kind` of a part: a word no
 * release wrote there is one the TypeScript refuses to send, and its whole page with it.
 */
const spoiled = (roll: Roll, value: Json, part = false): Json => {
  if (typeof value !== 'object' || value === null || roll(4) === 0) return pick(roll, WRONG)
  if (Array.isArray(value)) {
    if (value.length === 0) return pick(roll, WRONG)
    const at = roll(value.length)
    return value.map((one: Json, index) => (index === at ? spoiled(roll, one, true) : one))
  }
  const keys = Object.keys(value).filter((key) => !part || key !== 'kind')
  if (keys.length === 0) return pick(roll, WRONG)
  const key = pick(roll, keys)
  const { [key]: one = null, ...rest } = value as Readonly<Record<string, Json>>
  return roll(3) === 0 ? rest : { ...rest, [key]: spoiled(roll, one, true) }
}

/** A content as the store keeps it, where its names there aren't the contract's. */
const stored = (roll: Roll, kind: string, content: Json): Json => {
  if (kind !== 'tool_call' || typeof content !== 'object' || content === null || Array.isArray(content)) return content
  const { toolKind = null, command = null, ...rest } = content as Readonly<Record<string, Json>>
  const words = pick<Json>(roll, [
    command,
    ['bash', '-lc', 'cd /a && bun test | tail'],
    ['git', 'commit', '-m', "it's"],
    'cd /x && npx vitest run a',
    5,
  ])
  return { ...rest, kind: toolKind, rawInput: { [pick(roll, ['command', 'cmd', 'other'])]: words } }
}

const contentOf = (item: string) => {
  const shape = defs[item]?.properties?.content
  const kind = defs[item]?.properties?.kind?.enum ?? []
  if (shape === undefined || kind.length === 0) throw new Error(`The contract has no ${item}.`)
  return { shape, kinds: kind.map(String) }
}

const ITEMS = Object.keys(defs).filter((name) => name.endsWith('Item') && defs[name]?.properties?.content !== undefined)

const hex = (roll: Roll) => Array.from({ length: 32 }, () => roll(16).toString(16)).join('')
const AT = '2026-11-02T10:00:00.000Z'

/**
 * Adds to a coordinator's thread `each` items of every kind but those whose rows stand for others (a message, a task),
 * half of them spoiled; and to its project, questions of its coordinator in every state, open ones among the calls that
 * wait. Gives how many items it added.
 */
export const oddItems = (database: string, threadId: string, each: number, seed = 1) => {
  const roll = rolls(seed)
  const store = new DatabaseSync(database)
  store.exec('PRAGMA foreign_keys = OFF; BEGIN')
  const thread = store.prepare('SELECT project_id AS project FROM threads WHERE id = ?').get(threadId) as { project: string }
  const { session } = store.prepare('SELECT id AS session FROM provider_sessions LIMIT 1').get() as { session: string }
  let { top: sequence } = store.prepare('SELECT max(sequence) AS top FROM thread_items WHERE thread_id = ?').get(threadId) as {
    top: number
  }
  const first = sequence
  const item = store.prepare(
    `INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, provider_session_id, tool_call_id, content, subject_id, created_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  )
  const attention = store.prepare(
    `INSERT INTO attention_requests (id, project_id, thread_id, provider_session_id, kind, payload, state, created_at)
     VALUES (?, ?, ?, ?, 'question', ?, ?, ?)`,
  )
  const add = (kind: string, content: Json, subject: string | null = null) => {
    sequence += 1
    const call = kind === 'tool_call' ? `call-${sequence}` : null
    item.run(`item_${hex(roll)}`, thread.project, threadId, sequence, kind, session, call, JSON.stringify(content), subject, AT)
  }
  for (const name of ITEMS) {
    const { shape, kinds } = contentOf(name)
    for (const kind of kinds) {
      if (kind === 'user_message' || kind === 'task') continue
      for (let index = 0; index < each; index += 1) {
        const whole = stored(roll, kind, made(roll, shape))
        const content = index % 2 === 0 ? whole : spoiled(roll, whole)
        if (kind !== 'question') {
          add(kind, content)
          continue
        }
        // Its call, in every state it may be in, with what the person answered.
        const id = `attn_${hex(roll)}`
        const said = typeof content === 'object' && content !== null && !Array.isArray(content) ? (content as Record<string, Json>) : {}
        const answers = pick<Json>(roll, [{ a: 'yes' }, { a: ['x', 'y'], b: 3 }, { a: true }, null, 7])
        const payload = { ...said, answers, withdrawn: pick<Json>(roll, ['turn', 'task', null]) }
        attention.run(id, thread.project, threadId, session, JSON.stringify(payload), pick(roll, ['open', 'answered', 'withdrawn']), AT)
        add(kind, content, id)
      }
    }
  }
  store.exec('COMMIT')
  store.close()
  return sequence - first
}
