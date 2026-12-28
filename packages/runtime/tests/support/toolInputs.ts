import type { Takes } from './toolTakes'

/*
 * Inputs an agent may send a tool, right and wrong, made from a seed: right ones from what the tool reads its input as, or
 * from the schema it lists where it reads it itself, and wrong ones from those, by what agents get wrong. A field is left
 * out, or added, or given something of another type, or null, or a word that isn't one of those it may be, or too long.
 */

type Json = null | boolean | number | string | ReadonlyArray<Json> | { readonly [key: string]: Json }
type Schema = Readonly<Record<string, unknown>>

/** mulberry32: numbers from 0 up to 1, the same for the same seed. */
const numbersOf = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0
  let mixed = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed
  return ((mixed ^ (mixed >>> 14)) >>> 0) / 4_294_967_296
}

const TEXTS = ['Send back', 'x', 'web#3', 'e12', 'http://localhost:5173/settings', 'main', '2027-01-02T03:04:05.678Z', 'Größe “12” 👋']
/** What a value is made instead: of every type there is, and texts at the edges of what a check takes. */
const WRONG: ReadonlyArray<Json> = [
  ...[
    null,
    true,
    0,
    -1,
    7,
    1.5,
    1e21,
    9_007_199_254_740_992,
    '',
    '   ',
    '\u00a0',
    'nope',
    '7',
    'a"b\\c\nd',
    '(',
    'matches',
    'x'.repeat(201),
  ],
  ...[[], {}, [null], ['x', 7], { op: 'status' }, { kind: 'time' }, { model: 7 }, Array.from({ length: 17 }, () => ({ kind: 'time' }))],
]
const EXTRA = ['more', 'constructor', '0', 'a "quoted" name', '__proto__']

export const inputsOf = (seed: number) => {
  const next = numbersOf(seed)
  const pick = <A>(all: ReadonlyArray<A>): A => all[Math.floor(next() * all.length)] as A

  const right = (takes: Takes): Json => {
    switch (takes.type) {
      case 'string': {
        const pattern = takes.checks?.find((check) => 'pattern' in check)?.pattern ?? ''
        if (pattern.startsWith('^\\d{4}')) return '2027-01-02T03:04:05.678Z'
        if (pattern === '^[0-9a-f-]{36}$') return '0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f'
        if (pattern === '^e[1-9][0-9]{0,3}$') return 'e4'
        return pattern === '^[A-Za-z0-9_+.-]{1,32}$' ? pick(['cmd', 'space']) : pick(TEXTS)
      }
      case 'number':
        return pick([0, 1, 12, 300])
      case 'boolean':
        return next() < 0.5
      case 'null':
      case 'undefined':
        return null
      case 'unknown':
        return pick<Json>(['x', 7, null, { a: [1, { b: null }] }, [true]])
      case 'literal':
        return takes.value
      case 'list':
        return Array.from({ length: 1 + Math.floor(next() * 3) }, () => right(takes.of))
      case 'object':
        return Object.fromEntries([
          ...takes.fields.flatMap(([name, value, optional]) => (optional && next() < 0.4 ? [] : [[name, right(value)] as const])),
          ...(takes.rest === undefined ? [] : [['some', right(takes.rest)] as const]),
        ])
      case 'one':
        return right(pick(takes.of.filter((one) => one.type !== 'undefined')))
    }
  }

  const listed = (schema: Schema): Json => {
    const anyOf = schema.anyOf as ReadonlyArray<Schema> | undefined
    if (anyOf !== undefined) return listed(pick(anyOf))
    if (Array.isArray(schema.enum)) return pick(schema.enum as ReadonlyArray<Json>)
    switch (schema.type) {
      case 'object':
        return Object.fromEntries(
          Object.entries((schema.properties ?? {}) as Readonly<Record<string, Schema>>).flatMap(([name, value]) =>
            !(schema.required as ReadonlyArray<string> | undefined)?.includes(name) && next() < 0.5 ? [] : [[name, listed(value)]],
          ),
        )
      case 'array':
        return Array.from({ length: 1 + Math.floor(next() * 3) }, () => listed(schema.items as Schema))
      case 'integer':
      case 'number':
        return pick([0, 1, 12, 300, -250.5, 100_001])
      case 'boolean':
        return next() < 0.5
      case 'null':
        return null
    }
    return pick(TEXTS)
  }

  /** The value with one place in it made wrong, the deeper ones as often as the first. */
  const wronged = (value: Json): Json => {
    const inside = typeof value === 'object' && value !== null ? Object.keys(value) : []
    if (inside.length === 0 || next() < 0.2) return pick(WRONG)
    const key = pick(inside)
    if (Array.isArray(value)) return value.map((one: Json, at) => (String(at) === key ? wronged(one) : one))
    const fields = value as { readonly [key: string]: Json }
    const chance = next()
    if (chance < 0.25) return Object.fromEntries(Object.entries(fields).filter(([name]) => name !== key))
    // One of these is a name every object has already: made as a field of its own, as JSON.parse makes it.
    if (chance < 0.35)
      return Object.fromEntries([...Object.entries(fields), [pick(EXTRA), pick(WRONG)]]) as { readonly [key: string]: Json }
    return Object.fromEntries(Object.entries(fields).map(([name, one]) => [name, name === key ? wronged(one) : one]))
  }

  return {
    /** An input the tool takes: what it is read as, or, where it reads it itself, what it lists. */
    right: (takes: Takes | 'nothing' | 'its own', schema: Schema): { readonly [key: string]: Json } =>
      (typeof takes === 'string' ? listed(schema) : right(takes)) as { readonly [key: string]: Json },
    /** One with something wrong in it, or two things. An agent's arguments are always an object: the protocol refuses others. */
    wrong: (input: { readonly [key: string]: Json }): { readonly [key: string]: Json } => {
      let made: Json = input
      for (let times = next() < 0.3 ? 2 : 1; times > 0; times--) {
        const more = wronged(made)
        made = typeof more === 'object' && more !== null && !Array.isArray(more) ? more : {}
      }
      return made as { readonly [key: string]: Json }
    },
    next,
    pick,
  }
}
