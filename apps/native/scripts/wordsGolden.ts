/*
 * The golden test: every key English has, and every sentence called on inputs made from its parameters' types, as Bun
 * gives them (crates/words/tests/golden.json), which tests/golden.rs holds Rust to, case by case. A case is data: the
 * sentence's path, the arguments Bun called it with and what it said. tests/golden/calls.rs, written here, calls each
 * sentence by its path on a case's arguments, read as its parameters' types say, so a case more is no more Rust to
 * build.
 *
 * A parameter's samples are what its type allows: each literal of a union, else a few strings ("A", accented and
 * beyond the first plane, empty, two lines with what replace reads in them) and numbers (0, 1, 2, 5, 21, 1.5, -1.5,
 * one past a thousand with digits after its point, one in billions), both booleans, null or undefined where it may be
 * missing, lists of none, one, two and seven. A sentence's cases are every combination of its parameters' samples
 * where there are a hundred or fewer, else each parameter's samples in turn with the others at their first, and each
 * pair of parameters on their first three. An object's samples vary its fields the same way, its literals' fields
 * together, member by member where it is a union.
 *
 * Then each sentence's further cases: each parameter in turn on a few more of what its type allows, the others at their
 * first, a different few for each sentence so that every sentence meets some and every value some sentence (`MORE`):
 * strings that start beyond the first plane, run long, or carry what replace, trim and case read, keys a sentence looks
 * up by, and the strings its own body compares with; numbers at JavaScript's and Intl's edges and the ordinals'; lists
 * of three to six; an object's literals crossed with its other fields. And numbers, each as Intl writes it and the form
 * its count takes, which tests/golden.rs holds `EN_GB` to.
 */
import type { ArgStruct, DataRT, DataStruct, Path, RT, TableStruct, Word } from './wordsModel.ts'
import { argStructs, dotted, refuse, wordsPackage } from './wordsModel.ts'
import { HEADER } from './wordsRust.ts'
import { rustString } from './wordsTranslate.ts'

// A word, one beyond ASCII and the first plane, none, and one with what trim, split and replace read ($& is the match).
const STRINGS = ['A', 'Résumé ünïcode 😀', '', ' Two\nlines, $& $$ ']
const NUMBERS = [0, 1, 2, 5, 21, 1.5, -1.5, 1234.5678, 3_500_000_000]

/** An element a sentence places: what it is in JavaScript, and its name, which Rust's `String` carries. */
interface SlotValue {
  readonly slot: string
}
const isSlot = (value: unknown): value is SlotValue =>
  typeof value === 'object' && value !== null && 'slot' in value && Object.keys(value).length === 1

/** A callback a sentence calls: what it gives back says what it was given. */
type Callback = ((...args: string[]) => unknown) & { readonly callback: { readonly params: number; readonly slot: boolean } }
const callback = (params: number, slot: boolean): Callback =>
  Object.assign((...args: string[]) => (slot ? { slot: `fn(${args.join(',')})` } : `fn(${args.join(',')})`), { callback: { params, slot } })

const MAX_STRUCT = 48
const MAX_CASES = 160

// The further samples: starting beyond the first plane, long, what replace reads besides `$&` and `$$`, spaces that
// aren't ASCII's, capitals whose lower case depends on where they stand, a character and its accent apart, keys a
// sentence looks up by (a tool's verb, a switch's name) and what every object has.
const MORE_STRINGS = [
  '𝐀𝐁𝐂',
  'x'.repeat(40),
  'word '.repeat(12).trim(),
  'a😀'.repeat(8),
  "$` and $' and $1 and $<n> and $$$&",
  '\u00a0\u2028 spaced\ufeff\t',
  'Ends with a point.',
  'ΣΊΣΥΦΟΣ ΟΔΟΣ',
  'İstanbul ǅ ﬁ straße',
  'e\u0301clair',
  'constructor',
  '__proto__',
]
// What every string parameter is given: words that start beyond the first plane, which a sentence that cuts its first
// letter off cuts in two; and keys sentences look a string up by (a tool's verb, with words after it and alone; a
// switch's name), and one every object has, which none of them may find.
const EVERY_STRING = ['😀 starts beyond the first plane', 'Read the file', 'Ship', 'writeSkills', 'toString']
// Zero's sign, what isn't finite, where JavaScript and Intl change how they write (1e21, 1e-7, 2^53), halves and ties
// at each rounding, the ordinals' edges, durations' edges and binary sizes.
const MORE_NUMBERS = [
  -0,
  NaN,
  Infinity,
  -Infinity,
  1e21,
  1e-7,
  5e-324,
  Number.MAX_VALUE,
  2 ** 53,
  2 ** 53 + 2,
  0.5,
  -0.5,
  2.5,
  -2.5,
  0.1 + 0.2,
  0.05,
  0.005,
  0.0005,
  0.0004999999999999999,
  0.95,
  0.9995,
  1.0005,
  1.005,
  2.0005,
  4.35,
  8.345,
  9.95,
  99.5,
  999.9995,
  1e15 + 0.5,
  // A double with two shortest decimals, of which JavaScript writes the nearer (…28.2, by its bits).
  new DataView(BigUint64Array.of(0x430bfd0557ee2ac2n).buffer).getFloat64(0, true),
  208551168441.77246,
  9.804687499999999e23,
  3,
  4,
  11,
  12,
  13,
  22,
  23,
  101,
  102,
  103,
  111,
  112,
  113,
  59,
  60,
  61,
  3599,
  3600,
  86399,
  86400,
  1000,
  1023,
  1024,
  1_048_576,
  1e6,
  123_456_789.987,
  -1234.5678,
]
const MORE = 4

/** Of a list, `count` from a place each sentence begins at its own, in turn. */
const some = <A>(list: readonly A[], from: number, count: number): A[] =>
  Array.from({ length: Math.min(count, list.length) }, (_, i) => list[(from + i) % list.length]!)

/** The strings a sentence's own body says, quoted, that may be what it compares a parameter with. */
const literalsOf = (fn: unknown): string[] => {
  if (typeof fn !== 'function') return []
  const said = [...fn.toString().matchAll(/'((?:[^'\\\n]|\\.){1,40})'|"((?:[^"\\\n]|\\.){1,40})"/g)].map(
    (match) => match[1] ?? match[2] ?? '',
  )
  return [...new Set(said.filter((each) => !each.includes('\\')))].slice(0, 6)
}

// ---------------------------------------------------------------------------------------------------------------------
// Samples

const samples = (rt: RT, name: string, where: string): unknown[] => {
  switch (rt.k) {
    case 'str':
      return [...(rt.lits ?? STRINGS)]
    case 'num':
      return [...(rt.lits ?? NUMBERS)]
    case 'bool':
      return [true, false]
    case 'opt': {
      const inner = samples(rt.of, name, where)
      const none = rt.none === 'null' ? [null] : rt.none === 'undefined' ? [undefined] : [null, undefined]
      // Something there first, so a case with the others at their first says something.
      return [inner[0], ...none, ...inner.slice(1)]
    }
    case 'arr': {
      const items = samples(rt.of, name, where)
      const at = (i: number) => items[i % items.length]
      if (rt.of.k === 'args' || rt.of.k === 'arr') return [[], [at(0)], [at(0), at(1)]]
      return [
        [],
        [at(0)],
        [at(0), at(1)],
        [0, 1, 2, 3, 4, 5, 6].map((i) =>
          rt.of.k === 'str' && rt.of.lits === undefined ? `${['a.ts', 'b', 'Résumé', 'd/e.ts', 'f', 'g', 'h'][i]}` : at(i),
        ),
      ]
    }
    case 'tuple':
      return [rt.of.map((each, i) => samples(each, `${name}${i}`, where)[0])]
    case 'args':
      return structSamples(rt.s, where)
    case 'slot':
      return [{ slot: name }]
    case 'fn':
      if (!rt.params.every((param) => param.k === 'str')) return refuse(where, 'a callback that takes more than strings')
      return [callback(rt.params.length, rt.ret.k === 'slot')]
    case 'numstr':
      return [...(rt.lits ?? []), ...NUMBERS.slice(0, 6)]
    case 'unknown':
      return [{}]
    default:
      return refuse(where, `no samples of a ${rt.k}`)
  }
}

/** Every combination of each dimension's values, while there are few; else each in turn, and each pair on three. */
const combine = (dims: readonly (readonly unknown[])[], most: number): unknown[][] => {
  const total = dims.reduce((acc, dim) => acc * Math.max(dim.length, 1), 1)
  // Every combination where there are few: two numbers' samples are 81.
  if (total <= 100) {
    let out: unknown[][] = [[]]
    for (const dim of dims) out = out.flatMap((prefix) => dim.map((value) => [...prefix, value]))
    return out
  }
  const base = dims.map((dim) => dim[0])
  const out: unknown[][] = [base]
  for (const [i, dim] of dims.entries()) for (const value of dim.slice(1)) out.push(base.map((each, j) => (j === i ? value : each)))
  for (let i = 0; i < dims.length; i++)
    for (let j = i + 1; j < dims.length; j++)
      for (const a of dims[i]!.slice(1, 3))
        for (const b of dims[j]!.slice(1, 3)) out.push(base.map((each, k) => (k === i ? a : k === j ? b : each)))
  return out.slice(0, most)
}

const structCache = new Map<ArgStruct, unknown[]>()

/** An object's samples: member by member, its literals' fields together, the rest in turn. */
const structSamples = (struct: ArgStruct, where: string): unknown[] => {
  const known = structCache.get(struct)
  if (known !== undefined) return known
  structCache.set(struct, [])
  const members = struct.members.length > 0 ? struct.members : [struct.fields]
  const out: unknown[] = []
  for (const member of members) {
    const fields = member.map((field) => {
      const rt: RT = field.optional && field.rt.k !== 'opt' ? { k: 'opt', of: field.rt, none: 'undefined' } : field.rt
      return { key: field.key, values: samples(rt, field.key, where) }
    })
    const literal = (rt: RT) => (rt.k === 'str' && rt.lits !== undefined) || rt.k === 'bool'
    const tags = fields.filter((_, i) => literal(member[i]!.rt))
    const rest = fields.filter((_, i) => !literal(member[i]!.rt))
    const tagCombos = combine(
      tags.map((tag) => tag.values),
      MAX_STRUCT,
    )
    const restCombos = combine(
      rest.map((field) => field.values),
      MAX_STRUCT,
    )
    const made = (tagValues: unknown[], restValues: unknown[]) => {
      const object: Record<string, unknown> = {}
      tags.forEach((tag, i) => (object[tag.key] = tagValues[i]))
      rest.forEach((field, i) => {
        if (restValues[i] !== undefined) object[field.key] = restValues[i]
      })
      return object
    }
    for (const tagValues of tagCombos) out.push(made(tagValues, restCombos[0] ?? []))
    for (const restValues of restCombos.slice(1)) out.push(made(tagCombos[0] ?? [], restValues))
  }
  const capped = out.slice(0, MAX_STRUCT)
  structCache.set(struct, capped)
  return capped
}

/** A parameter's further samples (`MORE`), from `from` on: none where its type is literals only. */
const furtherSamples = (rt: RT, name: string, where: string, from: number, literals: readonly string[]): unknown[] => {
  switch (rt.k) {
    case 'str':
      return rt.lits !== undefined ? [] : [...new Set([...literals, ...EVERY_STRING, ...some(MORE_STRINGS, from, MORE)])]
    case 'num':
      return rt.lits !== undefined ? [] : some(MORE_NUMBERS, from, MORE)
    case 'numstr':
      return some(MORE_NUMBERS, from, MORE / 2)
    case 'opt':
      return furtherSamples(rt.of, name, where, from, literals)
    case 'arr': {
      const items = samples(rt.of, name, where)
      const more = furtherSamples(rt.of, name, where, from, literals)
      const pool = [...items, ...more]
      const lists = some([3, 4, 5, 6], from, 2).map((length) => some(pool, from + length, length))
      // A list of what sentences look up, two of which they find.
      return rt.of.k === 'str' && rt.of.lits === undefined ? [...lists, ['writeSkills', 'toString', 'pushProtected']] : lists
    }
    case 'args':
      return crossedSamples(rt.s, where, from, literals)
    default:
      return []
  }
}

/** An object's literals crossed with its other fields, and each of those on a further sample of its own. */
const crossedSamples = (struct: ArgStruct, where: string, from: number, literals: readonly string[]): unknown[] => {
  const members = struct.members.length > 0 ? struct.members : [struct.fields]
  const out: unknown[] = []
  for (const member of members) {
    const literal = (rt: RT) => (rt.k === 'str' && rt.lits !== undefined) || rt.k === 'bool'
    const fields = member.map((field) => {
      const rt: RT = field.optional && field.rt.k !== 'opt' ? { k: 'opt', of: field.rt, none: 'undefined' } : field.rt
      return { key: field.key, rt, values: samples(rt, field.key, where), literal: literal(field.rt) }
    })
    const made = (pick: (field: (typeof fields)[number], index: number) => unknown) => {
      const object: Record<string, unknown> = {}
      fields.forEach((field, index) => {
        const value = pick(field, index)
        if (value !== undefined) object[field.key] = value
      })
      return object
    }
    const tags = fields.filter((field) => field.literal)
    const rest = fields.filter((field) => !field.literal)
    // Each literal's every value, with every other field on its second and third.
    for (const tag of tags)
      for (const value of tag.values.slice(1))
        for (const at of [1, 2])
          out.push(made((field) => (field === tag ? value : field.literal ? field.values[0] : (field.values[at] ?? field.values[0]))))
    // Each other field of strings, numbers or lists of them on a further sample, the rest at their first.
    const plain = (rt: RT): boolean =>
      rt.k === 'opt' || rt.k === 'arr' ? plain(rt.of) : rt.k === 'str' || rt.k === 'num' || rt.k === 'numstr'
    for (const field of rest.filter((one) => plain(one.rt)))
      for (const value of furtherSamples(field.rt, field.key, where, from, literals).slice(0, 2))
        out.push(made((each) => (each === field ? value : each.values[0])))
  }
  return some(out, from, 16)
}

/** A number JSON can't hold, as golden.json writes it: `{ "$n": "-0" }`, and NaN and the infinities by their names. */
const special = (value: unknown): unknown =>
  typeof value === 'number' && (!Number.isFinite(value) || Object.is(value, -0))
    ? { $n: Object.is(value, -0) ? '-0' : String(value) }
    : Array.isArray(value)
      ? value.map(special)
      : typeof value === 'object' && value !== null && !isSlot(value)
        ? Object.fromEntries(Object.entries(value).map(([key, each]) => [key, special(each)]))
        : value

/**
 * Numbers as Intl writes them for the locale and the form a count of each takes: a double's every bit as hex, so
 * nothing reads it otherwise. Drawn from bits, from decimals with a half at the last place, and across magnitudes.
 */
const numberCases = (tag: string): [string, string, string][] => {
  const view = new DataView(new ArrayBuffer(8))
  let seed = 7n
  const next = () => {
    seed = (seed * 6364136223846793005n + 1442695040888963407n) & ((1n << 64n) - 1n)
    return seed
  }
  const out: [string, string, string][] = []
  const rules = new Intl.PluralRules(tag)
  const add = (value: number) => {
    view.setFloat64(0, value)
    out.push([view.getBigUint64(0).toString(16).padStart(16, '0'), value.toLocaleString(tag), rules.select(value)])
  }
  for (const value of [...NUMBERS, ...MORE_NUMBERS]) add(value)
  while (out.length < 1_200) {
    view.setBigUint64(0, next())
    const value = view.getFloat64(0)
    if (!Number.isNaN(value)) add(value)
  }
  for (let i = 0; i < 1_200; i++) {
    const places = 1 + Number(next() % 4n)
    add(Number(next() % 10_000_000_000n) / 10 ** places + 5 / 10 ** (places + 1))
  }
  for (let i = 0; i < 1_200; i++) add((Number(next() % 1_000_000n) / 1_000_000) * 10 ** (Number(next() % 34n) - 8))
  return out
}

// ---------------------------------------------------------------------------------------------------------------------
// The same values in Rust

/**
 * A value of golden.json as the Rust parameter its type says, read from `v`, a `&'static Value` (the test leaks the
 * golden file, so what it reads borrows from it for as long as it likes). A list is leaked too.
 */
const decode = (rt: RT, v: string, field: boolean, where: string): string => {
  switch (rt.k) {
    case 'str':
      return `s(${v})`
    case 'num':
      return `n(${v})`
    case 'bool':
      return `b(${v})`
    case 'opt':
      return `opt(${v}, |v| ${decode(rt.of, 'v', field, where)})`
    case 'arr':
      return `leak(list(${v}, |v| ${decode(rt.of, 'v', true, where)}))`
    case 'tuple':
      return `(${rt.of.map((each, i) => decode(each, `&${v}[${i}]`, field, where)).join(', ')})`
    case 'args':
      return field ? `${argsFn(rt.s)}(${v})` : `kept(${argsFn(rt.s)}(${v}))`
    case 'slot':
      return `slot(${v})`
    case 'fn': {
      const names = rt.params.map((_, i) => `a${i}`)
      return `|${names.map((name) => `${name}: &str`).join(', ')}| format!("fn(${names.map(() => '{}').join(',')})", ${names.join(', ')})`
    }
    case 'numstr':
      return `num_or_str(${v})`
    case 'unknown':
      return '()'
    default:
      return refuse(where, `no Rust for a sample of a ${rt.k}`)
  }
}

const argsFn = (struct: ArgStruct): string => `args_${snakeOf(struct.name)}`
const tableFn = (struct: TableStruct): string => `table_${snakeOf(struct.name)}`
const snakeOf = (name: string): string => name.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase()

/** An object of `args` read from golden.json, each field as its type says; a field Bun's object leaves out is null. */
const argsDecoder = (struct: ArgStruct): string => {
  const lifetime = struct.lifetime ? "<'static>" : ''
  const fields = struct.fields.map((field) => {
    const rt: RT = field.rt.k === 'opt' || !field.optional ? field.rt : { k: 'opt', of: field.rt, none: 'undefined' }
    return `${field.name}: ${decode(rt, `&v[${rustString(field.key)}]`, true, struct.name)}`
  })
  return `fn ${argsFn(struct)}(v: &'static Value) -> ${struct.name}${lifetime} {\n    ${struct.name} { ${fields.join(', ')} }\n}`
}

/** Each word of a table a sentence gave back, by the steps a case takes into it: a key, and a sentence's arguments. */
const tableDecoder = (struct: TableStruct): string => {
  const arms = struct.fields.map((field) => {
    const inner = field.rt.k === 'opt' ? field.rt.of : field.rt
    const optional = field.rt.k === 'opt'
    let body: string
    if (inner.k === 'fn') {
      const args = inner.params.map((param, i) => decode(param, `&a[${i}]`, false, `${struct.name}.${field.key}`))
      body = `each(t.${field.name}(${args.join(', ')})${optional ? '.expect("a sentence Bun has")' : ''})`
    } else if (inner.k === 'table') {
      body = `${tableFn(inner.s)}(${optional ? `t.${field.name}.as_ref().expect("a table Bun has")` : `&t.${field.name}`}, &at[1..])`
    } else body = `each(t.${field.name}.clone())`
    return `        ${rustString(field.key)} => ${body},`
  })
  return `fn ${tableFn(struct)}(t: &${struct.name}, at: &'static [Value]) -> Value {
    let (key, a) = step(at);
    match key {
${arms.join('\n')}
        _ => panic!("${struct.name} has no {key}"),
    }
}`
}

/** A value as a case's call shows it. */
const shown = (value: unknown): string => {
  if (value === undefined) return 'undefined'
  if (typeof value === 'function') return 'fn'
  if (isSlot(value)) return `⟨${value.slot}⟩`
  if (Array.isArray(value)) return `[${value.map(shown).join(', ')}]`
  if (typeof value === 'object' && value !== null)
    return `{ ${Object.entries(value)
      .map(([key, each]) => `${key}: ${shown(each)}`)
      .join(', ')} }`
  return JSON.stringify(value)
}

// ---------------------------------------------------------------------------------------------------------------------
// What a sentence gives back, as both sides write it down

type Out = string | number | boolean | null | Out[] | { item: string }

/** The words with each half of a character split in two made the replacement character, as Rust's lossy UTF-16 makes it. */
const wellFormed = (text: string): string =>
  text.replace(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/g, '\uFFFD')

const canonical = (value: unknown, rt: RT, where: string): Out => {
  switch (rt.k) {
    case 'str':
      if (typeof value !== 'string') refuse(where, `gave back ${typeof value} where its type says a string`)
      // Half of a character split in two is no character Rust can hold: both sides say the replacement character.
      return wellFormed(value as string)
    case 'num':
    case 'bool':
      return value as number | boolean
    case 'opt':
      return value === null || value === undefined ? null : canonical(value, rt.of, where)
    case 'arr':
      // A piece of a sentence that is false or null is drawn as nothing, and isn't in Rust's parts.
      return (value as unknown[])
        .filter((each) => !(rt.of.k === 'part' && (each === false || each === null || each === undefined)))
        .map((each) => canonical(each, rt.of, where))
    case 'tuple':
      return (value as unknown[]).map((each, i) => canonical(each, rt.of[i]!, where))
    case 'part':
    case 'slot':
      return typeof value === 'string'
        ? wellFormed(value)
        : isSlot(value)
          ? { item: value.slot }
          : refuse(where, 'a piece that is neither words nor an element')
    default:
      return refuse(where, `gives back a ${rt.k}`)
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// The cases

/**
 * A case: the sentence's path and the arguments it was called with, the steps into the table it gave back where it gave
 * one (a key, and that sentence's arguments), and what Bun said. An argument Bun's JSON can't hold is read as its type
 * says in Rust: undefined is null, as an `Option` holds both as `None`, and a callback is the one `decode` writes.
 */
interface Case {
  readonly call: string
  readonly path: string
  readonly args: readonly unknown[]
  readonly at: readonly (readonly [string, readonly unknown[]])[]
  readonly out: Out
}

/** Sentences whose signature manual.rs says: their inputs, which tests/golden.rs reads into the types they take by hand. */
const BY_HAND: Record<string, { readonly args: readonly unknown[][]; readonly canon: (value: unknown) => Out }> = {
  'app.projects.setup.putsOn': {
    args: [[undefined], ['GitHub']],
    canon: (value) => {
      const doing = value as { kind: string; host: string }
      return [doing.kind, doing.host]
    },
  },
  'app.task.reports.reviewedWith': {
    args: [
      [[{ whose: null, files: [{ slot: 'AGENTS.md' }], branch: { slot: 'main' } }], null],
      [
        [
          { whose: 'api', files: [{ slot: 'AGENTS.md' }, { slot: 'REVIEW.md' }], branch: { slot: 'main' } },
          { whose: 'web', files: [{ slot: 'AGENTS.md' }], branch: { slot: 'dev' } },
          { whose: null, files: [], branch: { slot: 'trunk' } },
        ],
        { whose: 'api', path: { slot: 'long.md' } },
      ],
      [[], { whose: null, path: { slot: 'long.md' } }],
    ],
    canon: (value) => (value as unknown[]).map((each) => (typeof each === 'string' ? each : { item: (each as SlotValue).slot })),
  },
}

export const goldenFiles = async (tree: Word): Promise<Record<string, string>> => {
  const { en } = (await import(`${wordsPackage}/src/en/index.ts`)) as { en: Record<string, unknown> }
  const cases: Case[] = []
  const arms: string[] = []
  const tables = new Map<string, TableStruct>()

  /** The value at a path in the locale Bun loaded. */
  const valueAt = (path: Path): unknown => path.reduce<unknown>((value, key) => (value as Record<string, unknown>)[key], en)

  const visit = (word: Word, rust: string, optional = false) => {
    if (word.kind === 'group') {
      for (const field of word.s.fields) {
        const entry = word.entries.get(field.key)!
        const present = field.rt.k === 'opt' && entry.kind !== 'none'
        visit(entry, present && entry.kind === 'group' ? `${rust}.${field.name}.unwrap()` : `${rust}.${field.name}`, present)
      }
      return
    }
    if (word.kind !== 'fn') return
    const path = dotted(word.path)
    const fn = valueAt(word.path) as (...args: unknown[]) => unknown
    if (word.sig === null) {
      const hand = BY_HAND[path] ?? refuse(path, 'a sentence by hand with no cases in wordsGolden.ts')
      for (const args of hand.args)
        cases.push({ call: `${path}(${args.map(shown).join(', ')})`, path, args, at: [], out: hand.canon(fn(...args)) })
      arms.push(`        ${rustString(path)} => by_hand(w, path, a),`)
      return
    }
    const sig = word.sig
    const args = sig.params.map((param, i) => decode(param.rt, `&a[${i}]`, false, path))
    const call = `${rust}(${args.join(', ')})${optional ? '.expect("a sentence Bun has")' : ''}`
    if (sig.ret.k === 'table') {
      noteTable(sig.ret.s)
      arms.push(`        ${rustString(path)} => ${tableFn(sig.ret.s)}(&${call}, at),`)
    } else arms.push(`        ${rustString(path)} => each(${call}),`)
    const dims = sig.params.map((param) => samples(param.rt, param.name, path))
    for (const args of combine(dims, sig.ret.k === 'table' ? 2 : MAX_CASES)) {
      const shownCall = `${path}(${args.map(shown).join(', ')})`
      const out = fn(...args)
      if (sig.ret.k === 'table') tableCases(out as Record<string, unknown>, sig.ret, shownCall, path, args, [])
      else cases.push({ call: shownCall, path, args, at: [], out: canonical(out, sig.ret, shownCall) })
    }
    // Its further cases: each parameter in turn on more samples, the others at their first.
    if (sig.ret.k === 'table') return
    sentence += 1
    const literals = literalsOf(fn)
    const first = dims.map((dim) => dim[0])
    for (const [i, param] of sig.params.entries())
      for (const value of furtherSamples(param.rt, param.name, path, sentence * 7 + i * 3, literals)) {
        const args = first.map((each, j) => (j === i ? value : each))
        const shownCall = `${path}(${args.map(shown).join(', ')})`
        cases.push({ call: shownCall, path, args, at: [], out: canonical(fn(...args), sig.ret, shownCall) })
      }
  }
  let sentence = 0

  const noteTable = (struct: TableStruct) => {
    if (tables.has(struct.name)) return
    tables.set(struct.name, struct)
    for (const field of struct.fields) {
      const inner = field.rt.k === 'opt' ? field.rt.of : field.rt
      if (inner.k === 'table') noteTable(inner.s)
    }
  }

  /** A table a sentence gave back: each word in it, and each sentence in it called on its own samples. */
  const tableCases = (
    table: Record<string, unknown>,
    rt: Extract<RT, { k: 'table' }>,
    call: string,
    path: string,
    args: readonly unknown[],
    at: Case['at'],
  ) => {
    for (const field of rt.s.fields) {
      const value = table[field.key]
      const shownAt = `${call}.${field.key}`
      const inner = field.rt.k === 'opt' ? field.rt.of : field.rt
      if (inner.k === 'fn') {
        if (typeof value !== 'function') {
          if (field.rt.k === 'opt' && value === undefined) continue
          refuse(shownAt, 'is no sentence')
        }
        const dims = inner.params.map((param, i) => samples(param, `arg${i}`, path))
        for (const fieldArgs of combine(dims, 24)) {
          const out = (value as (...a: unknown[]) => unknown)(...fieldArgs)
          const shownCall = `${shownAt}(${fieldArgs.map(shown).join(', ')})`
          cases.push({ call: shownCall, path, args, at: [...at, [field.key, fieldArgs]], out: canonical(out, inner.ret, shownCall) })
        }
      } else if (inner.k === 'table') {
        if (value === undefined && field.rt.k === 'opt') continue
        tableCases(value as Record<string, unknown>, inner, shownAt, path, args, [...at, [field.key, []]])
      } else cases.push({ call: shownAt, path, args, at: [...at, [field.key, []]], out: canonical(value, field.rt, shownAt) })
    }
  }

  visit(tree, 'w')

  // Every key in the locale as Bun loaded it, walked apart from the generator's model: its kind and, for words, its text.
  const keys: [string, string, unknown][] = []
  const walk = (value: unknown, path: string) => {
    if (value === undefined) return
    if (typeof value === 'string') keys.push([path, 'text', value])
    else if (typeof value === 'function') keys.push([path, 'fn', null])
    else if (value === null) keys.push([path, 'null', null])
    else if (Array.isArray(value)) keys.push([path, 'list', value])
    else if (typeof value === 'object') for (const [key, each] of Object.entries(value)) walk(each, path === '' ? key : `${path}.${key}`)
  }
  walk(en, '')

  // A callback is no JSON: it is written as null, and read as the one `decode` writes for its parameter.
  const json = (value: unknown) => JSON.stringify(value, (_, each: unknown) => (typeof each === 'function' ? null : each))
  // A case's call as Bun's was is said again from these where it fails (tests/golden.rs), not kept beside them.
  const caseLines = cases.map(({ path, args, at, out }) => json({ path, args: special(args), at: special(at), out: special(out) }))
  const keyLines = keys.map((key) => json(key))
  const numberLines = numberCases('en-GB').map((one) => json(one))
  return {
    'tests/golden.json': `{"keys":[\n${keyLines.join(',\n')}\n],"cases":[\n${caseLines.join(',\n')}\n],"numbers":[\n${numberLines.join(',\n')}\n]}\n`,
    'tests/golden/calls.rs': callsFile(tree, arms, [...tables.values()]),
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// The Rust side

/** Each sentence called by its path on a case's arguments, and the keys and words of English, as Rust has them. */
const callsFile = (tree: Word, arms: readonly string[], tables: readonly TableStruct[]): string => {
  const keys: string[] = []
  const sentences: string[] = []
  const listed = new Map<string, DataStruct>()
  const visit = (word: Word, rust: string) => {
    const path = dotted(word.path)
    switch (word.kind) {
      case 'group':
        for (const field of word.s.fields) {
          const entry = word.entries.get(field.key)!
          const present = field.rt.k === 'opt' && entry.kind === 'group'
          visit(entry, present ? `${rust}.${field.name}.unwrap()` : `${rust}.${field.name}`)
        }
        return
      case 'text':
        keys.push(`        (${rustString(path)}, "text", Value::from(${rust})),`)
        return
      case 'none':
        // Undefined, or left out, isn't a key Bun walks: the field is there, and holds nothing.
        keys.push(`        (${word.isNull ? rustString(path) : '""'}, "null", none(${rustString(path)}, ${rust}.is_none())),`)
        return
      case 'list': {
        const note = (rt: DataRT) => {
          if (rt.k === 'group') listed.set(rt.s.name, rt.s)
          if (rt.k === 'list' || rt.k === 'opt') note(rt.of)
          if (rt.k === 'tuple') rt.of.forEach(note)
        }
        note(word.rt)
        keys.push(`        (${rustString(path)}, "list", json_of(&${rust})),`)
        return
      }
      case 'dict':
        keys.push(`        ("", "", dict(${rustString(path)}, &${rust}, &mut more)),`)
        return
      case 'fn':
        sentences.push(`        ${rustString(path)},`)
        return
    }
  }
  visit(tree, 'w')
  return `${HEADER}// Each sentence called by its path on a golden case's arguments, and the keys and words of English, as Rust has them.

// A table's step that is a word, and a parameter of no use to a sentence (\`unknown\`), read nothing.
#![allow(unused_variables)]

use althar_words::{args::*, types::*};
use serde_json::Value;

use super::{ToJson, b, by_hand, dict, each, json_of, kept, leak, list, n, none, num_or_str, opt, s, slot, step};

/// A sentence, by its path, called on a case's arguments, and the steps into the table it gives back where it gives one.
pub fn call(w: &'static Words, path: &str, a: &'static [Value], at: &'static [Value]) -> Value {
    match path {
${arms.join('\n')}
        _ => panic!("no sentence {path}: run apps/native/scripts/words.ts"),
    }
}

${argStructs.map(argsDecoder).join('\n\n')}

${tables.map(tableDecoder).join('\n\n')}

/** Every key English has, with its kind and its words, as Rust has them. */
pub fn keys(w: &Words) -> Vec<(String, &'static str, Value)> {
    let mut more = Vec::new();
    let found: Vec<(&str, &str, Value)> = vec![
${keys.join('\n')}
    ];
    let sentences: &[&str] = &[
${sentences.join('\n')}
    ];
    found
        .into_iter()
        .filter(|(path, _, _)| !path.is_empty())
        .map(|(path, kind, value)| (path.to_string(), kind, value))
        .chain(more)
        .chain(sentences.iter().map(|path| (path.to_string(), "fn", Value::Null)))
        .collect()
}
${[...listed.values()]
  .map(
    (struct) =>
      `\nimpl ToJson for ${struct.name} {\n    fn json(&self) -> Value {\n        serde_json::json!({ ${struct.fields.map((field) => `${rustString(field.key)}: self.${field.name}.json()`).join(', ')} })\n    }\n}\n`,
  )
  .join('')}`
}
