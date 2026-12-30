/*
 * Writes the wire in Rust, `althar-wire` (packages/contracts/rust/src/generated/), from the contract's own record of it,
 * api.schema.json: a Rust type for every definition there and for each call's payload and answer, each call's rules and
 * area as data, what a payload is checked against (its patterns, lengths and ranges), and a trait for each area, the
 * workspace's side of its calls, with what routes a call to its handler. And for the native app's client
 * (apps/native/crates/contract), a method for each call and its conformance test's table of every type. The schema is
 * JSON Schema of what crosses (the contract's schemas' JSON form, as Effect's RPC sends it over a port), so the types
 * here are of that form too.
 *
 *   bun packages/contracts/scripts/rust.ts           writes the files
 *   bun packages/contracts/scripts/rust.ts --check   fails, naming them, where the files differ from what it would write
 *
 * How the schema's shapes become Rust (packages/contracts/rust/src/wire/ has the pieces the generated code stands on):
 *
 * - An object is a struct, and every one keeps what it doesn't know (`additionalProperties: true`) in `extra`, so a
 *   newer workspace's fields survive a round trip. A field the schema doesn't require is an `Option`, left out when
 *   `None`; one it requires that may be null is an `Option` sent as null. Where a payload's field may be left out or be
 *   null, and the two mean different things (`optional(NullOr(…))`: null clears it), it is `Option<Option<T>>`.
 * - Literals are an enum; an open one (`OpenLiterals`, which a newer workspace may add to) has `Unknown(String)` for a
 *   literal this client doesn't know. A field that can only be one literal, as a struct's tag, is `Lit`.
 * - A union of structs told apart by a field is an enum read by that field; an open one (`OpenUnion`, `KnownArray`,
 *   `KnownOrNull`) reads a member it doesn't know as `Unknown(Value)`, kept whole. A union with no such field is tried
 *   member by member, in order, as Effect's union is.
 * - A number that may be Infinity or NaN, which the JSON form sends as a string, is `Float`; a finite one is `f64`, an
 *   integer `i64`.
 * - Patterns, lengths and ranges are the workspace's to check: what a payload reaches is `Validate`, which checks them
 *   as Effect's schema does (a text's length in UTF-16 units, as JavaScript counts it). A client doesn't check them.
 */
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

type Schema = { readonly [key: string]: unknown }

const contracts = join(import.meta.dirname, '..')
const schemaFile = join(contracts, 'api.schema.json')
const generated = join(contracts, 'rust/src/generated')
const native = join(contracts, '../../apps/native/crates/contract')
const methodsFile = join(native, 'src/methods.rs')
const testTable = join(native, 'tests/support/types.rs')

const document = JSON.parse(readFileSync(schemaFile, 'utf8')) as {
  readonly apiVersion: number
  readonly $defs: Record<string, Schema>
  readonly rpcs: Record<string, Rpc>
}
interface Rpc {
  readonly area: string
  readonly kind: 'call' | 'command' | 'stream'
  readonly socket: boolean
  readonly admin: boolean
  readonly here: boolean
  readonly lane: 'immediate' | 'background'
  readonly payload: Schema
  readonly success: Schema
  readonly error: Schema
}

// ---------------------------------------------------------------------------------------------------------------------
// Names

/** What a definition is called in Rust where its name in the schema says how it's encoded, not what it is. */
const RENAMED: Record<string, string> = { ApiErrorEncoded: 'ApiError' }
/**
 * Unions read leniently: a member this client knows whose facts don't read is taken as one it doesn't know. An error's
 * code is (`HeardCode`), so a code costs a client at most its words, never the error.
 */
const LENIENT = new Set(['ErrorCode'])

/**
 * Fields of an answer that may be left out or be null, the two meaning different things (`optionalKey(NullOr(…))`, which
 * the schema writes as it writes `optional(…)`): read apart, as a payload's are. `seen` is null for a worker that never
 * connected, and left out where the workspace can't say; `now` where the lines a message named were rewritten since, and
 * left out where it named none.
 */
const TOLD_APART = new Set(['WorkspaceWorker.seen', 'CodeFileSince.now'])

const KEYWORDS = new Set(
  'as async await break const continue crate do dyn else enum extern false fn for gen if impl in let loop macro match mod move mut priv pub ref return self static struct super trait true try type typeof unsafe unsized use virtual where while yield abstract become box final override'.split(
    ' ',
  ),
)
const words = (text: string): Array<string> =>
  text
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2')
    .split(/[^A-Za-z0-9]+/)
    .filter((word) => word.length > 0)
const pascal = (text: string): string => {
  const joined = words(text)
    .map((word) => word[0]!.toUpperCase() + word.slice(1).toLowerCase())
    .join('')
  if (joined === '') return text.startsWith('-') ? 'Minus' : 'Empty'
  return /^[0-9]/.test(joined) ? `V${joined}` : joined
}
/** Text that becomes a type's name keeps its own capitals: `GetThread` stays so, `agent_message` is `AgentMessage`. */
const typeName = (text: string): string => {
  const joined = words(text)
    .map((word) => word[0]!.toUpperCase() + word.slice(1))
    .join('')
  return /^[0-9]/.test(joined) ? `V${joined}` : joined === '' ? 'Empty' : joined
}
const snake = (text: string): string => {
  const joined = words(text)
    .map((word) => word.toLowerCase())
    .join('_')
  const safe = /^[0-9]/.test(joined) ? `n_${joined}` : joined === '' ? 'empty' : joined
  if (safe === 'self' || safe === 'crate' || safe === 'super') return `${safe}_`
  return KEYWORDS.has(safe) ? `r#${safe}` : safe
}
const screaming = (text: string): string => {
  const joined = words(text)
    .map((word) => word.toUpperCase())
    .join('_')
  return /^[0-9]/.test(joined) || joined === '' ? `L_${joined}` : joined
}
/** A list's member, named from the list: `connections` holds a `Connection`. */
const singular = (text: string): string => {
  if (text.endsWith('ies')) return text.replace(/ies$/, 'y')
  if (/(ss|sh|ch|x|us)es$/.test(text)) return text.replace(/es$/, '')
  if (text.endsWith('ss')) return text
  if (text.endsWith('s')) return text.replace(/s$/, '')
  return `${text}Item`
}

const taken = new Set<string>()
/** A name not yet taken, the hint itself where it's free. */
const claim = (hint: string): string => {
  let name = hint
  for (let at = 2; taken.has(name); at += 1) name = `${hint}${at}`
  taken.add(name)
  return name
}

// ---------------------------------------------------------------------------------------------------------------------
// The model: what each schema is, as Rust

/** What the schema checks of a value beside its type: a text's length and pattern, a number's range, a list's length. */
interface Checks {
  readonly minLength?: number
  readonly maxLength?: number
  readonly pattern?: string
  readonly minimum?: number
  readonly maximum?: number
  readonly exclusiveMinimum?: number
  readonly exclusiveMaximum?: number
  readonly minItems?: number
  readonly maxItems?: number
  /** The numbers an integer may be, where it is one of some literals. */
  readonly oneOf?: ReadonlyArray<number>
}
const CHECKS = [
  'minLength',
  'maxLength',
  'pattern',
  'minimum',
  'maximum',
  'exclusiveMinimum',
  'exclusiveMaximum',
  'minItems',
  'maxItems',
] as const
/** The checks a schema says, where it says any. */
const checksOf = (schema: Schema): Checks | undefined => {
  const found = Object.fromEntries(CHECKS.filter((key) => schema[key] !== undefined).map((key) => [key, schema[key]]))
  return Object.keys(found).length === 0 ? undefined : (found as Checks)
}

type Ty =
  | { readonly t: 'string' | 'int' | 'f64'; readonly checks?: Checks | undefined }
  | { readonly t: 'bool' | 'float' | 'unit' | 'value' | 'object' | 'never' }
  | { readonly t: 'lit'; readonly value: string }
  | { readonly t: 'flag'; readonly value: boolean }
  | { readonly t: 'named'; readonly name: string }
  | { readonly t: 'vec'; readonly of: Ty; readonly checks?: Checks | undefined }
  | { readonly t: 'map'; readonly of: Ty }
  | { readonly t: 'option'; readonly of: Ty }

interface Field {
  readonly json: string
  rust: string
  readonly ty: Ty
  readonly required: boolean
  /** How many null members the field's union has: two for `optional(NullOr(…))`, one where null and absent are alike. */
  readonly nulls: number
}
interface Member {
  readonly variant: string
  readonly ty: Ty
  /** The literals of the union's field that say it's this member; none for a union tried in order. */
  readonly tags: ReadonlyArray<string>
}
type Named =
  | { readonly kind: 'struct'; readonly name: string; readonly fields: Array<Field> }
  | { readonly kind: 'literals'; readonly name: string; readonly values: ReadonlyArray<string>; readonly open: boolean }
  | {
      readonly kind: 'union'
      readonly name: string
      /** The field that tells members apart, where one does. */
      readonly by: string | undefined
      readonly open: boolean
      readonly members: Array<Member>
    }
  | { readonly kind: 'alias'; readonly name: string; readonly ty: Ty }

const named = new Map<string, Named>()
/** Every type made of a schema, by the schema's text, so a shape the contract repeats is one type, named where it's first met. */
const bySchema = new Map<string, string>()
/** Where the generated types read loosely, and why, for the report. */
const loose = new Map<string, Array<string>>()
const note = (why: string, where: string) => {
  const list = loose.get(why) ?? []
  list.push(where)
  loose.set(why, list)
}

const defName = (ref: string): string => {
  const name = ref.replace(/^#\/\$defs\//, '')
  if (document.$defs[name] === undefined) throw new Error(`No definition ${name}`)
  return RENAMED[name] ?? name
}
const resolve = (schema: Schema): Schema => {
  let at = schema
  while (typeof at.$ref === 'string') at = document.$defs[(at.$ref as string).replace(/^#\/\$defs\//, '')]!
  return at
}
const isNull = (schema: Schema) => schema.type === 'null' && Object.keys(schema).length === 1
const isAny = (schema: Schema) => Object.keys(schema).length === 0
const isNever = (schema: Schema) => Object.keys(schema).length === 1 && isAny((schema.not ?? { x: 1 }) as Schema)
/** `{ not: { type: 'null' } }`: anything but null, as an empty struct's JSON form is. */
const isNotNull = (schema: Schema) => Object.keys(schema).length === 1 && schema.not !== undefined && isNull(schema.not as Schema)
/** What isn't one of some literals: an open union's member for what a client doesn't know. */
const notLiterals = (schema: Schema): ReadonlyArray<string> | undefined => {
  if (schema.type !== 'string' || !Array.isArray(schema.allOf)) return undefined
  const [only, ...rest] = schema.allOf as Array<Schema>
  if (rest.length > 0 || only === undefined || only.not === undefined) return undefined
  return (only.not as Schema).enum as ReadonlyArray<string>
}
/** Text literals; a number's or a flag's are read in `typeOf`. */
const literalsOf = (schema: Schema): ReadonlyArray<string> | undefined =>
  Array.isArray(schema.enum) && schema.enum.every((value) => typeof value === 'string') ? (schema.enum as ReadonlyArray<string>) : undefined
const isFloat = (members: ReadonlyArray<Schema>) =>
  members.length === 2 &&
  members[0]!.type === 'number' &&
  Object.keys(members[0]!).length === 1 &&
  JSON.stringify(literalsOf(members[1]!) ?? []) === JSON.stringify(['Infinity', '-Infinity', 'NaN'])

/** Whether every member is text: literals, any text, or text that isn't some literals. */
const textual = (members: ReadonlyArray<Schema>) =>
  members.every((member) => {
    const at = resolve(member)
    return at.type === 'string' && (literalsOf(at) !== undefined || notLiterals(at) !== undefined || Object.keys(at).length === 1)
  })

const lits = new Map<string, string>()
const literal = (value: string): Ty => {
  if (!lits.has(value)) {
    let name = screaming(value)
    const used = new Set(lits.values())
    for (let at = 2; used.has(name); at += 1) name = `${screaming(value)}_${at}`
    lits.set(value, name)
  }
  return { t: 'lit', value }
}

/** A union's members with nulls apart: a nullable union is an `Option` of the rest. */
const split = (schema: Schema): { readonly members: ReadonlyArray<Schema>; readonly nulls: number } => {
  if (!Array.isArray(schema.anyOf)) return { members: [schema], nulls: 0 }
  const all = schema.anyOf as ReadonlyArray<Schema>
  return { members: all.filter((member) => !isNull(member)), nulls: all.filter(isNull).length }
}

/**
 * The type of a schema met inside another, named from `hint` where it needs a name of its own. Where the contract
 * names the same shape as a definition, it's that definition's type.
 */
const typeOf = (schema: Schema, hint: string, where: string): Ty => {
  if (typeof schema.$ref === 'string') return { t: 'named', name: defName(schema.$ref) }
  const { members, nulls } = split(schema)
  if (nulls > 0) {
    if (members.length === 0) return { t: 'unit' }
    return { t: 'option', of: typeOf(members.length === 1 ? members[0]! : { anyOf: members }, hint, where) }
  }
  if (Array.isArray(schema.anyOf)) {
    if (members.length === 1) return typeOf(members[0]!, hint, where)
    if (isFloat(members)) return { t: 'float' }
    return { t: 'named', name: define(schema, hint, where) }
  }
  if (isAny(schema)) {
    note('any JSON value (`Value`): the schema says nothing of it', where)
    return { t: 'value' }
  }
  if (isNever(schema)) return { t: 'never' }
  if (isNotNull(schema)) {
    note('anything but null (`Value`): an empty struct, which takes any object', where)
    return { t: 'value' }
  }
  const values = literalsOf(schema)
  if (values !== undefined) return values.length === 1 ? literal(values[0]!) : { t: 'named', name: define(schema, hint, where) }
  if (Array.isArray(schema.enum)) {
    const [first, ...rest] = schema.enum as ReadonlyArray<unknown>
    if (typeof first === 'boolean' && rest.length === 0) return { t: 'flag', value: first }
    if (schema.enum.every((value) => Number.isInteger(value))) {
      note(`a number that is one of some (\`i64\`), as ${JSON.stringify(schema.enum)}: Rust has no literal numbers`, where)
      return { t: 'int', checks: { oneOf: schema.enum as ReadonlyArray<number> } }
    }
    throw new Error(`Literals of no type Rust has at ${where}: ${JSON.stringify(schema)}`)
  }
  switch (schema.type) {
    case 'string':
      return { t: 'string', checks: checksOf(schema) }
    case 'boolean':
      return { t: 'bool' }
    case 'integer':
      return { t: 'int', checks: checksOf(schema) }
    case 'number':
      return { t: 'f64', checks: checksOf(schema) }
    case 'null':
      return { t: 'unit' }
    case 'array':
      if (typeof schema.items !== 'object' || schema.items === null) throw new Error(`An array without its items at ${where}`)
      return { t: 'vec', of: typeOf(schema.items as Schema, hint, `${where}[]`), checks: checksOf(schema) }
    case 'object': {
      if (schema.properties !== undefined) return { t: 'named', name: define(schema, hint, where) }
      const rest = schema.additionalProperties
      if (rest === true || rest === undefined) {
        note('any JSON object (`Map<String, Value>`): the schema says nothing of its fields', where)
        return { t: 'object' }
      }
      return { t: 'map', of: typeOf(rest as Schema, hint, `${where}{}`) }
    }
  }
  throw new Error(`No Rust for ${JSON.stringify(schema).slice(0, 200)} at ${where}`)
}

/** The literals of a union's member for `key`, where it has them: its own, or every one of a union it is. */
const tagsOf = (member: Schema, key: string): ReadonlyArray<string> | 'open' | undefined => {
  const at = resolve(member)
  if (Array.isArray(at.anyOf)) {
    const tags: Array<string> = []
    for (const inner of split(at).members) {
      const found = tagsOf(inner, key)
      if (found === undefined || found === 'open') return undefined
      tags.push(...found)
    }
    return tags
  }
  if (at.type !== 'object' || at.properties === undefined) return undefined
  const property = (at.properties as Record<string, Schema>)[key]
  if (property === undefined || !((at.required as ReadonlyArray<string> | undefined) ?? []).includes(key)) return undefined
  const field = resolve(property)
  if (notLiterals(field) !== undefined) return 'open'
  return literalsOf(field)
}
/** The field that tells a union's members apart, and whether a member stands for those this client doesn't know. */
const discriminator = (members: ReadonlyArray<Schema>) => {
  const keys = new Set<string>()
  for (const member of members) {
    const at = resolve(member)
    for (const key of Object.keys((at.properties as Record<string, unknown> | undefined) ?? {})) keys.add(key)
    if (Array.isArray(at.anyOf))
      for (const inner of split(at).members)
        for (const key of Object.keys((resolve(inner).properties as object | undefined) ?? {})) keys.add(key)
  }
  const order = ['_tag', 'kind', 'type', ...[...keys].sort()]
  for (const key of order) {
    if (!keys.has(key)) continue
    const found = members.map((member) => tagsOf(member, key))
    if (found.some((tags) => tags === undefined)) continue
    const known = found.filter((tags): tags is ReadonlyArray<string> => tags !== 'open')
    const all = known.flat()
    if (new Set(all).size !== all.length || known.length === 0) continue
    if (found.filter((tags) => tags === 'open').length > 1) continue
    return { key, found }
  }
  return undefined
}

/**
 * Makes a named type of a schema, or finds the one made of the same shape, and gives its name. A struct of one or two
 * fields is its own wherever it's met: `{ id, name }` is a project in one place and a model's effort in another, and
 * would be misnamed by either.
 */
const define = (schema: Schema, hint: string, where: string, exact?: string): string => {
  const text = JSON.stringify(schema)
  const small = schema.properties !== undefined && Object.keys(schema.properties as object).length <= 2
  const seen = exact === undefined && !small ? bySchema.get(text) : undefined
  if (seen !== undefined) return seen
  const name = exact ?? claim(hint)
  if (!bySchema.has(text) && !small) bySchema.set(text, name)
  const { members, nulls } = split(schema)
  if (nulls > 0 || (members.length === 1 && Array.isArray(schema.anyOf))) {
    named.set(name, { kind: 'alias', name, ty: typeOf(schema, name, where) })
    return name
  }
  if (Array.isArray(schema.anyOf)) {
    if (isFloat(members)) {
      named.set(name, { kind: 'alias', name, ty: { t: 'float' } })
      return name
    }
    if (textual(members)) {
      // Literals; and where a member is text that's none of them, or any text, literals a newer workspace may add to.
      const values: Array<string> = []
      for (const member of members) values.push(...(literalsOf(resolve(member)) ?? []))
      const open = members.some((member) => notLiterals(resolve(member)) !== undefined || literalsOf(resolve(member)) === undefined)
      named.set(name, { kind: 'literals', name, values, open })
      return name
    }
    return union(name, members, where)
  }
  const values = literalsOf(schema)
  if (values !== undefined) {
    named.set(name, { kind: 'literals', name, values, open: false })
    return name
  }
  if (schema.type === 'object' && schema.properties !== undefined) {
    if (schema.additionalProperties !== true) throw new Error(`A struct that doesn't take more fields at ${where}`)
    const required = new Set((schema.required as ReadonlyArray<string> | undefined) ?? [])
    const fields: Array<Field> = []
    const struct: Named = { kind: 'struct', name, fields }
    named.set(name, struct)
    const rustNames = new Set<string>(['extra'])
    for (const [key, property] of Object.entries(schema.properties as Record<string, Schema>)) {
      let rust = snake(key)
      for (let at = 2; rustNames.has(rust); at += 1) rust = `${snake(key)}_${at}`
      rustNames.add(rust)
      const { nulls: fieldNulls } = split(property)
      const list = split(property).members.length === 1 && resolve(split(property).members[0]!).type === 'array'
      fields.push({
        json: key,
        rust,
        ty: typeOf(property, `${name}${typeName(list ? singular(key) : key)}`, `${where}.${key}`),
        required: required.has(key),
        nulls: fieldNulls,
      })
    }
    return name
  }
  named.set(name, { kind: 'alias', name, ty: typeOf(schema, schema.type === 'array' ? `${name}Item` : name, where) })
  return name
}

const union = (name: string, members: ReadonlyArray<Schema>, where: string): string => {
  const found = discriminator(members)
  const made: Array<Member> = []
  const union: Named = { kind: 'union', name, by: found?.key, open: false, members: made }
  named.set(name, union)
  const variants = new Set<string>()
  const variantOf = (hint: string) => {
    let variant = hint
    for (let at = 2; variants.has(variant); at += 1) variant = `${hint}${at}`
    variants.add(variant)
    return variant
  }
  let open = false
  members.forEach((member, at) => {
    const tags = found?.found[at]
    if (tags === 'open') {
      open = true
      return
    }
    const ref = typeof member.$ref === 'string' ? defName(member.$ref) : undefined
    let variant: string
    if (ref !== undefined) variant = ref
    else if (tags !== undefined && tags.length > 0) variant = pascal(tags[0]!)
    else variant = untaggedVariant(member, members, at)
    variant = variantOf(variant)
    const ty = ref !== undefined ? { t: 'named' as const, name: ref } : typeOf(member, `${name}${variant}`, `${where}|${variant}`)
    made.push({ variant, ty, tags: tags ?? [] })
  })
  if (found === undefined) note('tried member by member, in order: no field tells the members apart', `${name} (${where})`)
  named.set(name, { ...union, open })
  return name
}

/** A member of a union no field tells apart, named by a field it alone requires, or by what it is. */
const untaggedVariant = (member: Schema, members: ReadonlyArray<Schema>, at: number): string => {
  const requiredOf = (schema: Schema) => new Set((resolve(schema).required as ReadonlyArray<string> | undefined) ?? [])
  const own = [...requiredOf(member)].filter((key) => members.every((other, index) => index === at || !requiredOf(other).has(key)))
  if (own.length > 0) return pascal(own[0]!)
  const at_ = resolve(member)
  if (at_.type === 'string') return 'Text'
  if (at_.type === 'number' || at_.type === 'integer') return 'Number'
  if (at_.type === 'boolean') return 'Flag'
  if (at_.type === 'array') return 'List'
  return 'Plain'
}

// The definitions first, each under its own name, so a shape met inline that the contract names is that type.
const defNames = Object.keys(document.$defs).sort()
for (const def of defNames) taken.add(RENAMED[def] ?? def)
for (const def of defNames) {
  const schema = document.$defs[def]!
  const text = JSON.stringify(schema)
  if (!bySchema.has(text) && (schema.properties !== undefined || schema.enum !== undefined || Array.isArray(schema.anyOf)))
    bySchema.set(text, RENAMED[def] ?? def)
}
/**
 * Shapes the contract builds in place, as an open union is, but names in its code: the window's words for them. Each is
 * named here first, so wherever else it's met it's this type.
 */
const PREFERRED: ReadonlyArray<readonly [string, string]> = [
  ['$defs/ThreadSnapshot/properties/items/items', 'ThreadItem'],
  ['$defs/CollectionChanges/properties/members/items', 'FeedObject'],
  ['$defs/HomeSnapshot/properties/events/items', 'HomeEvent'],
  ['$defs/BoardSnapshot/properties/calls/items', 'HeardBoardCall'],
  ['$defs/HomeSnapshot/properties/calls/items', 'HeardHomeCall'],
  ['$defs/ThreadSnapshot/properties/attention/items', 'HeardAttentionRequest'],
  ['$defs/ConnectionList/properties/connections/items', 'HeardConnectionSummary'],
  ['$defs/ConnectionList/properties/products/items', 'HeardProductOption'],
  ['$defs/ConnectionList/properties/places/items', 'HeardConnectPlace'],
]
for (const [path, name] of PREFERRED) {
  let at: unknown = document
  for (const step of path.split('/')) at = (at as Record<string, unknown> | undefined)?.[step]
  if (at === undefined) throw new Error(`Nothing at ${path} to name ${name}`)
  taken.add(name)
  define(at as Schema, name, path, name)
  bySchema.set(JSON.stringify(at), name)
}
for (const def of defNames) define(document.$defs[def]!, RENAMED[def] ?? def, def, RENAMED[def] ?? def)

/** What each call takes and answers, as Rust. A payload of anything but null is no payload: `{}` is sent. */
interface Call {
  readonly tag: string
  readonly rpc: Rpc
  readonly method: string
  readonly payload: Ty | 'none' | 'null'
  readonly success: Ty
}
const calls: Array<Call> = []
const methods = new Set<string>()
for (const tag of Object.keys(document.rpcs).sort()) {
  const rpc = document.rpcs[tag]!
  if (JSON.stringify(rpc.error) !== JSON.stringify({ $ref: '#/$defs/ApiErrorEncoded' }))
    throw new Error(`${tag} fails with something other than ApiError`)
  // A call's payload is its own, and so is an answer the contract writes in place: two calls that take the same fields
  // still take different things.
  const own = (schema: Schema, hint: string, where: string): Ty =>
    schema.properties !== undefined || (Array.isArray(schema.anyOf) && split(schema).nulls === 0 && !isFloat(split(schema).members))
      ? { t: 'named', name: define(schema, hint, where, claim(hint)) }
      : typeOf(schema, schema.type === 'array' ? `${typeName(tag)}Item` : hint, where)
  const payload = isNotNull(rpc.payload)
    ? 'none'
    : isNull(rpc.payload)
      ? 'null'
      : own(rpc.payload, `${typeName(tag)}Payload`, `${tag}.payload`)
  const success = own(rpc.success, `${typeName(tag)}${rpc.kind === 'stream' ? 'Chunk' : 'Success'}`, `${tag}.success`)
  const method = snake(tag)
  if (methods.has(method)) throw new Error(`Two calls are ${method}`)
  methods.add(method)
  calls.push({ tag, rpc, method, payload, success })
}

// ---------------------------------------------------------------------------------------------------------------------
// What a payload reaches, where null and absent differ, and what needs a box to have a size

const reach = (ty: Ty, into: Set<string>) => {
  switch (ty.t) {
    case 'named': {
      if (into.has(ty.name)) return
      into.add(ty.name)
      const type = named.get(ty.name)!
      if (type.kind === 'struct') for (const field of type.fields) reach(field.ty, into)
      if (type.kind === 'union') for (const member of type.members) reach(member.ty, into)
      if (type.kind === 'alias') reach(type.ty, into)
      return
    }
    case 'vec':
    case 'map':
    case 'option':
      return reach(ty.of, into)
  }
}
const sent = new Set<string>()
for (const call of calls) if (typeof call.payload === 'object') reach(call.payload, sent)

/** Named types a type holds by value, not through a list or a map, which would need a box were they to hold it back. */
const direct = (ty: Ty): Array<string> => (ty.t === 'named' ? [ty.name] : ty.t === 'option' ? direct(ty.of) : [])
const holds = (name: string): Array<string> => {
  const type = named.get(name)!
  if (type.kind === 'struct') return type.fields.flatMap((field) => direct(field.ty))
  if (type.kind === 'union') return type.members.flatMap((member) => direct(member.ty))
  if (type.kind === 'alias') return direct(type.ty)
  return []
}
const cyclic = (from: string): boolean => {
  const seen = new Set<string>()
  const stack = [...holds(from)]
  while (stack.length > 0) {
    const at = stack.pop()!
    if (at === from) return true
    if (seen.has(at)) continue
    seen.add(at)
    stack.push(...holds(at))
  }
  return false
}
const boxed = new Set([...named.keys()].filter(cyclic))

/** Whether a type has a default: a struct does when each of its fields does, so a payload is written with `..Default::default()`. */
const defaults = new Map<string, boolean>()
const hasDefault = (ty: Ty): boolean => {
  switch (ty.t) {
    case 'named': {
      const known = defaults.get(ty.name)
      if (known !== undefined) return known
      defaults.set(ty.name, false)
      const type = named.get(ty.name)!
      const result =
        type.kind === 'struct'
          ? type.fields.every((field) => !field.required || field.nulls > 0 || hasDefault(field.ty))
          : type.kind === 'alias'
            ? hasDefault(type.ty)
            : false
      defaults.set(ty.name, result)
      return result
    }
    case 'never':
      return false
    default:
      return true
  }
}
for (const name of named.keys()) hasDefault({ t: 'named', name })

// ---------------------------------------------------------------------------------------------------------------------
// Rust

/** A type as Rust writes it; `at` is put before a named type's name where a module's own names would hide it. */
const rust = (ty: Ty, at = ''): string => {
  switch (ty.t) {
    case 'string':
      return 'String'
    case 'bool':
      return 'bool'
    case 'int':
      return 'i64'
    case 'f64':
      return 'f64'
    case 'float':
      return 'Float'
    case 'unit':
      return '()'
    case 'value':
      return 'Value'
    case 'object':
      return 'Map<String, Value>'
    case 'never':
      return 'Never'
    case 'lit':
      return `Lit<{ lit::${lits.get(ty.value)} }>`
    case 'flag':
      return `Flag<${ty.value}>`
    case 'named':
      return boxed.has(ty.name) ? `Box<${at}${ty.name}>` : `${at}${ty.name}`
    case 'vec':
      return `Vec<${rust(ty.of, at)}>`
    case 'map':
      return `BTreeMap<String, ${rust(ty.of, at)}>`
    case 'option':
      return `Option<${rust(ty.of, at)}>`
  }
}
const boxedRust = rust
const quote = (text: string) => JSON.stringify(text)

const HEADER = "// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.\n"

const emitStruct = (type: Extract<Named, { kind: 'struct' }>, owner: string): string => {
  const derives = ['Clone', 'Debug', 'PartialEq', 'Serialize', 'Deserialize', ...(defaults.get(type.name) === true ? ['Default'] : [])]
  const lines = [`/// ${owner}`, `#[derive(${derives.join(', ')})]`, `pub struct ${type.name} {`]
  for (const field of type.fields) {
    const attributes: Array<string> = []
    if (field.rust.replace(/^r#/, '') !== field.json) attributes.push(`rename = ${quote(field.json)}`)
    let ty = boxedRust(field.ty)
    const tri = !field.required && ((field.nulls === 2 && sent.has(type.name)) || TOLD_APART.has(`${type.name}.${field.json}`))
    if (!field.required) {
      if (tri) {
        ty = `Option<${ty}>`
        attributes.push('default', 'skip_serializing_if = "Option::is_none"', 'deserialize_with = "crate::wire::tri"')
      } else {
        if (field.ty.t !== 'option') ty = `Option<${ty}>`
        attributes.push('default', 'skip_serializing_if = "Option::is_none"')
      }
    }
    if (attributes.length > 0) lines.push(`    #[serde(${attributes.join(', ')})]`)
    lines.push(`    pub ${field.rust}: ${ty},`)
  }
  lines.push("    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.")
  lines.push('    #[serde(flatten)]')
  lines.push('    pub extra: Map<String, Value>,')
  lines.push('}')
  return lines.join('\n')
}

const emitLiterals = (type: Extract<Named, { kind: 'literals' }>, owner: string): string => {
  const variants = new Set<string>()
  const pairs = type.values.map((value) => {
    let variant = pascal(value)
    for (let at = 2; variants.has(variant); at += 1) variant = `${pascal(value)}${at}`
    variants.add(variant)
    return `    ${variant} = ${quote(value)},`
  })
  if (!type.open)
    return [`literals! {`, `    /// ${owner}`, `    pub enum ${type.name} {`, ...pairs.map((pair) => `    ${pair}`), `    }`, `}`].join(
      '\n',
    )
  const unknown = ['Unknown', 'Unrecognized', 'Unheard'].find((candidate) => !variants.has(candidate))!
  return [
    `open_literals! {`,
    `    /// ${owner} A newer workspace may send others: \`${unknown}\` holds one.`,
    `    pub enum ${type.name} / ${unknown} {`,
    ...pairs.map((pair) => `    ${pair}`),
    `    }`,
    `}`,
  ].join('\n')
}

const emitUnion = (type: Extract<Named, { kind: 'union' }>, owner: string): string => {
  const variants = new Set(type.members.map((member) => member.variant))
  const unknown = ['Unknown', 'Unrecognized', 'Unheard'].find((candidate) => !variants.has(candidate))!
  const member = (each: Member) => {
    const ty = rust(each.ty)
    return each.tags.length > 0
      ? `        ${each.variant}(${ty}) = ${each.tags.map(quote).join(' | ')},`
      : `        ${each.variant}(${ty}),`
  }
  if (type.by === undefined)
    return [`untagged_union! {`, `    /// ${owner}`, `    pub enum ${type.name} {`, ...type.members.map(member), `    }`, `}`].join('\n')
  const how = LENIENT.has(type.name) ? `lenient ${unknown}` : type.open ? `open ${unknown}` : 'closed'
  const said = type.open
    ? ` A newer workspace may send others${LENIENT.has(type.name) ? ", or a known one this client can't read" : ''}: \`${unknown}\` holds it whole.`
    : ''
  return [
    `tagged_union! {`,
    `    /// ${owner} Told apart by \`${type.by}\`.${said}`,
    `    pub enum ${type.name} by ${quote(type.by)}, ${how} {`,
    ...type.members.map(member),
    `    }`,
    `}`,
  ].join('\n')
}

/** Where a type comes from, for its doc comment. */
const origins = new Map<string, string>()
for (const def of defNames) origins.set(RENAMED[def] ?? def, `The contract's \`${def}\`.`)
const ownerOf = (name: string): string =>
  origins.get(name) ?? `Part of \`${[...origins.keys()].find((origin) => name.startsWith(origin)) ?? name}\`, as the wire has it.`

const emit = (name: string): string => {
  const type = named.get(name)!
  const owner = ownerOf(name)
  switch (type.kind) {
    case 'struct':
      return emitStruct(type, owner)
    case 'literals':
      return emitLiterals(type, owner)
    case 'union':
      return emitUnion(type, owner)
    case 'alias':
      return `/// ${owner}\npub type ${name} = ${boxedRust(type.ty)};`
  }
}

// Calls' own types take the names of their calls, for the report of where each is.
for (const call of calls) {
  for (const [ty, part] of [
    [call.payload, 'payload'],
    [call.success, call.rpc.kind === 'stream' ? 'chunks' : 'answer'],
  ] as const) {
    if (typeof ty === 'object' && ty.t === 'named' && !origins.has(ty.name))
      origins.set(ty.name, `What \`${call.tag}\` ${part === 'payload' ? 'takes' : part === 'chunks' ? 'streams' : 'answers'}.`)
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// What a payload is checked against

/** Every pattern a payload's text is checked against, by JavaScript's text of it, with its static's name. */
const patterns = new Map<string, { readonly name: string; readonly rust: string }>()

/**
 * A pattern as Rust's regex reads it, matching what JavaScript's does: the schema keeps no flags, so it is JavaScript's
 * default mode, where `.` stops at a line's end and `\d` and `\w` are ASCII. Only a pattern made of what reads alike in
 * both is taken, ASCII alone, so counting characters and UTF-16 units is the same; anything else fails the script, to be
 * said here first.
 */
const rustPattern = (source: string): string => {
  if (!/^[\x20-\x7e]*$/.test(source) || /\(\?[=!<]|\[\^/.test(source))
    throw new Error(`A pattern Rust may read otherwise than JavaScript: ${source}`)
  let out = ''
  let inClass = false
  for (let at = 0; at < source.length; at += 1) {
    const char = source[at]!
    if (char === '\\') {
      const next = source[at + 1]
      at += 1
      if (next === 'd') out += inClass ? '0-9' : '[0-9]'
      else if (next === 'w') out += inClass ? 'A-Za-z0-9_' : '[A-Za-z0-9_]'
      else if (next !== undefined && /[.\-\\/^$*+?()[\]{}|]/.test(next)) out += `\\${next}`
      else throw new Error(`A pattern with an escape Rust may read otherwise than JavaScript: ${source}`)
      continue
    }
    if (char === '[') inClass = true
    else if (char === ']') inClass = false
    if (char === '.' && !inClass) out += '[^\\n\\r\\u{2028}\\u{2029}]'
    else out += char
  }
  return out
}
const patternOf = (source: string): string => {
  const known = patterns.get(source)
  if (known !== undefined) return known.name
  const name = `PATTERN_${patterns.size}`
  patterns.set(source, { name, rust: rustPattern(source) })
  return name
}

/** Whether a type has anything to check, through all it holds. A type that holds itself is taken to, while it's worked out. */
const checked = new Map<string, boolean>()
const needs = (ty: Ty): boolean => {
  switch (ty.t) {
    case 'string':
    case 'int':
    case 'f64':
      return ty.checks !== undefined
    case 'vec':
      return ty.checks !== undefined || needs(ty.of)
    case 'map':
    case 'option':
      return needs(ty.of)
    case 'named': {
      const known = checked.get(ty.name)
      if (known !== undefined) return known
      checked.set(ty.name, true)
      const type = named.get(ty.name)!
      const result =
        type.kind === 'struct'
          ? type.fields.some((field) => needs(field.ty))
          : type.kind === 'union'
            ? type.members.some((member) => needs(member.ty))
            : type.kind === 'alias'
              ? needs(type.ty)
              : false
      checked.set(ty.name, result)
      return result
    }
    default:
      return false
  }
}

/** A number as JavaScript writes it, for a message, and as Rust writes it, for code. */
const jsNumber = (number: number) => String(number)
const rustFloat = (number: number) => (Number.isInteger(number) ? `${number}.0` : String(number))
const MAX_SAFE = 9_007_199_254_740_991

/** Checks of a text's length and pattern, in the order Effect's schema makes them. */
const textChecks = (checks: Checks | undefined, value: string): Array<string> => {
  const out: Array<string> = []
  if (checks?.minLength !== undefined)
    out.push(
      `check::min_length(${value}, ${checks.minLength}, ${quote(`Expected a value with a length of at least ${checks.minLength}`)})?;`,
    )
  if (checks?.maxLength !== undefined)
    out.push(
      `check::max_length(${value}, ${checks.maxLength}, ${quote(`Expected a value with a length of at most ${checks.maxLength}`)})?;`,
    )
  if (checks?.pattern !== undefined) out.push(`check::pattern(${value}, &patterns::${patternOf(checks.pattern)})?;`)
  return out
}
/** Checks of a number's range, said as Effect's schema says each. */
const rangeChecks = (checks: Checks | undefined, number: string, integer: boolean): Array<string> => {
  if (checks === undefined) return []
  const out: Array<string> = []
  if (checks.oneOf !== undefined)
    out.push(`check::one_of(${number}, &[${checks.oneOf.join(', ')}], ${quote(`Expected ${checks.oneOf.map(jsNumber).join(' | ')}`)})?;`)
  const { minimum, maximum, exclusiveMinimum, exclusiveMaximum } = checks
  const asFloat = integer ? `${number} as f64` : number
  if (integer && minimum === -MAX_SAFE && maximum === MAX_SAFE)
    out.push(`check::between(${asFloat}, ${rustFloat(minimum)}, ${rustFloat(maximum)}, "Expected an integer")?;`)
  else if (minimum !== undefined && maximum !== undefined)
    out.push(
      `check::between(${asFloat}, ${rustFloat(minimum)}, ${rustFloat(maximum)}, ${quote(`Expected a value between ${jsNumber(minimum)} and ${jsNumber(maximum)}`)})?;`,
    )
  else {
    if (minimum !== undefined)
      out.push(
        `check::at_least(${asFloat}, ${rustFloat(minimum)}, ${quote(`Expected a value greater than or equal to ${jsNumber(minimum)}`)})?;`,
      )
    if (maximum !== undefined)
      out.push(
        `check::at_most(${asFloat}, ${rustFloat(maximum)}, ${quote(`Expected a value less than or equal to ${jsNumber(maximum)}`)})?;`,
      )
  }
  if (exclusiveMinimum !== undefined)
    out.push(
      `check::above(${asFloat}, ${rustFloat(exclusiveMinimum)}, ${quote(`Expected a value greater than ${jsNumber(exclusiveMinimum)}`)})?;`,
    )
  if (exclusiveMaximum !== undefined)
    out.push(
      `check::below(${asFloat}, ${rustFloat(exclusiveMaximum)}, ${quote(`Expected a value less than ${jsNumber(exclusiveMaximum)}`)})?;`,
    )
  return out
}
/** Checks of a list's length. */
const itemsChecks = (checks: Checks | undefined, value: string): Array<string> => {
  const out: Array<string> = []
  if (checks?.minItems !== undefined)
    out.push(
      `check::min_items(${value}.len(), ${checks.minItems}, ${quote(`Expected a value with a length of at least ${checks.minItems}`)})?;`,
    )
  if (checks?.maxItems !== undefined)
    out.push(
      `check::max_items(${value}.len(), ${checks.maxItems}, ${quote(`Expected a value with a length of at most ${checks.maxItems}`)})?;`,
    )
  return out
}
const indent = (lines: ReadonlyArray<string>, by = '    ') => lines.map((line) => `${by}${line}`)

/** Rust that checks `value`, a reference to a value of `ty`, failing with `?`: none where there's nothing to check. */
const validation = (ty: Ty, value: string, depth: number): Array<string> => {
  switch (ty.t) {
    case 'string':
      return textChecks(ty.checks, value)
    case 'int':
      return rangeChecks(ty.checks, `*${value}`, true)
    case 'f64':
      return rangeChecks(ty.checks, `*${value}`, false)
    case 'vec': {
      const item = `item${depth}`
      const inner = validation(ty.of, item, depth + 1)
      return [
        ...itemsChecks(ty.checks, value),
        ...(inner.length === 0 ? [] : [`check::each(${value}, |${item}| {`, ...indent(inner), '    Ok(())', '})?;']),
      ]
    }
    case 'map': {
      const item = `item${depth}`
      const inner = validation(ty.of, item, depth + 1)
      return inner.length === 0 ? [] : [`check::entries(${value}, |${item}| {`, ...indent(inner), '    Ok(())', '})?;']
    }
    case 'option': {
      const item = `item${depth}`
      const inner = validation(ty.of, item, depth + 1)
      return inner.length === 0 ? [] : [`if let Some(${item}) = ${value} {`, ...indent(inner), '}']
    }
    case 'named': {
      const type = named.get(ty.name)!
      if (type.kind === 'alias') return validation(type.ty, value, depth)
      return needs(ty) ? [`${value}.validate()?;`] : []
    }
    default:
      return []
  }
}

/** A struct's or a union's check, for one a payload reaches: what each field or member holds, each failure said where. */
/** A struct's JSON is an object, as Effect's schema says where a payload isn't one. */
const ADMITS_OBJECT =
  '    fn admits(json: &Value) -> Result<(), Invalid> {\n        if json.is_object() {\n            Ok(())\n        } else {\n            Err(Invalid::new("Expected object"))\n        }\n    }\n\n'
const emitValidate = (type: Named): string | undefined => {
  if (type.kind === 'alias') return undefined
  const head = `impl Validate for ${type.name} {\n${type.kind === 'struct' ? ADMITS_OBJECT : ''}`
  if (!needs({ t: 'named', name: type.name })) return `${head}    fn validate(&self) -> Result<(), Invalid> {\n        Ok(())\n    }\n}`
  const lines: Array<string> = []
  if (type.kind === 'struct') {
    for (const field of type.fields) {
      // The `Option`s the struct wraps the field's own type in, each one more `Some` to look through.
      const tri = !field.required && field.nulls === 2 && sent.has(type.name)
      const wraps = field.required ? 0 : tri ? 1 : field.ty.t === 'option' ? 0 : 1
      let inner = validation(field.ty, 'value', 0)
      if (inner.length === 0) continue
      for (let at = 0; at < wraps; at += 1) inner = ['if let Some(value) = value {', ...indent(inner), '}']
      lines.push(`check::at(${quote(field.json)}, || {`, `    let value = &self.${field.rust};`, ...indent(inner), '    Ok(())', '})?;')
    }
    lines.push('Ok(())')
  } else if (type.kind === 'union') {
    lines.push('match self {')
    for (const member of type.members) {
      const inner = validation(member.ty, 'value', 0)
      lines.push(
        inner.length === 0
          ? `    ${type.name}::${member.variant}(_) => Ok(()),`
          : `    ${type.name}::${member.variant}(value) => {\n${indent(inner, '        ').join('\n')}\n        Ok(())\n    }`,
      )
    }
    if (type.open || LENIENT.has(type.name)) {
      const variants = new Set(type.members.map((member) => member.variant))
      const unknown = ['Unknown', 'Unrecognized', 'Unheard'].find((candidate) => !variants.has(candidate))!
      lines.push(`    ${type.name}::${unknown}(_) => Ok(()),`)
    }
    lines.push('}')
  } else return `${head}    fn validate(&self) -> Result<(), Invalid> {\n        Ok(())\n    }\n}`
  return `${head}    fn validate(&self) -> Result<(), Invalid> {\n${indent(lines, '        ').join('\n')}\n    }\n}`
}

// ---------------------------------------------------------------------------------------------------------------------
// The files

const files = new Map<string, string>()
const IMPORTS = [
  '#[allow(unused_imports)]',
  'use std::collections::BTreeMap;',
  '',
  '#[allow(unused_imports)]',
  'use serde::{Deserialize, Serialize};',
  '#[allow(unused_imports)]',
  'use serde_json::{Map, Value};',
  '',
  '#[allow(unused_imports)]',
  'use super::*;',
  '#[allow(unused_imports)]',
  'use super::patterns;',
  '#[allow(unused_imports)]',
  'use crate::validate::{Invalid, Validate, check};',
  '#[allow(unused_imports)]',
  'use crate::wire::{Flag, Float, Lit, Never};',
].join('\n')

// The types, a few hundred to a file, in the order of their names, so a change to one shows in one place; each that a
// payload reaches with its check after it.
const names = [...named.keys()].sort()
const TYPES_PER_FILE = 160
const typeFiles: Array<string> = []
for (let at = 0; at * TYPES_PER_FILE < names.length; at += 1) {
  const part = names.slice(at * TYPES_PER_FILE, (at + 1) * TYPES_PER_FILE)
  const file = `types_${String(at).padStart(2, '0')}`
  typeFiles.push(file)
  const emitted = part.map((name) => {
    const checking = sent.has(name) ? emitValidate(named.get(name)!) : undefined
    return checking === undefined ? emit(name) : `${emit(name)}\n\n${checking}`
  })
  files.set(`${file}.rs`, `${HEADER}//! The wire's types, ${part[0]} to ${part.at(-1)}.\n\n${IMPORTS}\n\n${emitted.join('\n\n')}\n`)
}

files.set(
  'patterns.rs',
  `${HEADER}//! The patterns a payload's text is checked against, each as JavaScript says it and as Rust's regex reads it alike.

use crate::validate::{Pattern, compile};

${[...patterns]
  .map(
    ([source, { name, rust: translated }]) =>
      `pub(crate) static ${name}: Pattern = Pattern::new(${quote(source)}, || compile(${quote(translated)}));`,
  )
  .join('\n')}

/// Every pattern, for the test that compiles each.
pub static PATTERNS: [&Pattern; ${patterns.size}] = [${[...patterns.values()].map(({ name }) => `&${name}`).join(', ')}];
`,
)

const litEntries = [...lits.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
files.set(
  'literals.rs',
  `${HEADER}//! The literals a field can only be one of, as a struct's tag is: \`Lit<{ lit::X }>\` is \`LITERALS[lit::X]\`.

/// Every literal a field can only be, by its index.
pub const LITERALS: &[&str] = &[
${litEntries.map(([value]) => `    ${quote(value)},`).join('\n')}
];

/// Each literal's index in \`LITERALS\`, by its name.
pub mod lit {
${litEntries.map(([, name], at) => `    pub const ${name}: usize = ${at};`).join('\n')}
}
`,
)

const payloadType = (call: Call, at = '') =>
  call.payload === 'none' ? 'NoPayload' : call.payload === 'null' ? '()' : rust(call.payload, at)
for (const call of calls)
  if (typeof call.payload === 'object' && call.payload.t !== 'named')
    throw new Error(`${call.tag} takes what isn't a type of its own, which its check wouldn't reach: ${JSON.stringify(call.payload)}`)
const kindOf = (rpc: Rpc) => (rpc.kind === 'stream' ? 'Stream' : rpc.kind === 'command' ? 'Command' : 'Call')
const rulesOf = (call: Call) =>
  `CallRules { tag: ${quote(call.tag)}, area: ${quote(call.rpc.area)}, kind: CallKind::${kindOf(call.rpc)}, socket: ${call.rpc.socket}, admin: ${call.rpc.admin}, here: ${call.rpc.here}, lane: Lane::${call.rpc.lane === 'background' ? 'Background' : 'Immediate'} }`
const ruleWords = (rpc: Rpc) => {
  const said = [rpc.kind === 'stream' ? 'A stream' : rpc.kind === 'command' ? 'A command' : 'A call']
  said.push(rpc.socket ? 'a socket may make it' : 'a socket may not make it')
  if (rpc.admin) said.push("only the person's own clients may")
  if (rpc.here) said.push("only a window on the workspace's own computer may")
  if (rpc.lane === 'background') said.push('in the background lane')
  return `${said.join('; ')}.`
}

for (const call of calls)
  if (typeof call.rpc.area !== 'string' || !/^[a-z]+$/.test(call.rpc.area))
    throw new Error(`${call.tag} has no area: run \`bun run snapshot\` in packages/contracts`)

files.set(
  'calls.rs',
  `${HEADER}//! Every call of the API, as a type naming what it takes and answers, and its rules as data.

#[allow(unused_imports)]
use serde_json::{Map, Value};

use crate::rpc::{Call, CallKind, CallRules, Lane, NoPayload, StreamCall};
#[allow(unused_imports)]
use crate::wire::{Flag, Float, Lit, Never};

/// The API's major version, which the schema was written for: a workspace of another refuses this client.
pub const API_VERSION: i64 = ${document.apiVersion};

${calls
  .map((call) => {
    const head = `/// \`${call.tag}\`, of \`${call.rpc.area}\`. ${ruleWords(call.rpc)}\npub struct ${typeName(call.tag)};`
    if (call.rpc.kind === 'stream')
      return `${head}\nimpl StreamCall for ${typeName(call.tag)} {\n    const RULES: CallRules = ${rulesOf(call)};\n    type Payload = ${payloadType(call, 'super::')};\n    type Chunk = ${rust(call.success, 'super::')};\n}`
    return `${head}\nimpl Call for ${typeName(call.tag)} {\n    const RULES: CallRules = ${rulesOf(call)};\n    type Payload = ${payloadType(call, 'super::')};\n    type Success = ${rust(call.success, 'super::')};\n}`
  })
  .join('\n\n')}

/// Every call's rules, in the order of their names.
pub static CALLS: [CallRules; ${calls.length}] = [
${calls.map((call) => `    <${typeName(call.tag)} as ${call.rpc.kind === 'stream' ? 'StreamCall' : 'Call'}>::RULES,`).join('\n')}
];
`,
)

// The workspace's side: a trait for each area, a method for each of its calls, and what routes a call to its method.
const areaNames = [...new Set(calls.map((call) => call.rpc.area))].sort()
const traitOf = (area: string) => `${typeName(area)}Calls`
const methodOf = (call: Call) => {
  const argument = call.payload === 'none' ? '' : `, payload: ${payloadType(call)}`
  const doc = `    /// \`${call.tag}\`. ${ruleWords(call.rpc)}`
  if (call.rpc.kind === 'stream')
    return `${doc}\n    fn ${call.method}(&self, cx: &Cx${argument}) -> impl Stream<Item = Answered<Vec<${boxedRust(call.success)}>>> + Send + 'static + use<Self, Cx>;`
  return `${doc}\n    fn ${call.method}(&self, cx: &Cx${argument}) -> impl Future<Output = Answered<${boxedRust(call.success)}>> + Send;`
}
const routeOf = (call: Call) => {
  const given = call.payload === 'none' ? '|_|' : '|payload|'
  const argument = call.payload === 'none' ? '' : ', payload'
  if (call.rpc.kind === 'stream')
    return `        ${quote(call.tag)} => stream::<calls::${typeName(call.tag)}, _>(payload, move ${given} handler.${call.method}(&cx${argument})),`
  return `        ${quote(call.tag)} => answer::<calls::${typeName(call.tag)}, _>(payload, move ${given} async move { handler.${call.method}(&cx${argument}).await }),`
}
files.set(
  'areas.rs',
  `${HEADER}//! The workspace's side of the API: a trait for each area of it (\`packages/contracts/src/api/<area>.ts\`, answered in
//! \`packages/runtime/src/api/<area>.ts\`), with a method for each of the area's calls, and \`route\`, which gives a call to
//! its method, its payload read and checked first. A workspace answers the API by implementing every area's trait
//! (\`Api\`): a call it leaves out, one that isn't the API's, or one it answers twice doesn't compile.
//!
//! \`Cx\` is what the server says of the call: who makes it, and how it's served. A call's answer may borrow the handler
//! and \`Cx\` while it's made; a stream outlives its method, so holds what it needs itself (\`'static\`). A method's future
//! should do nothing until it's polled: the server makes it as the payload is read, and drops it unpolled where the call's
//! rules refuse the call.

use std::future::Future;
use std::sync::Arc;

use futures_core::Stream;
use serde_json::Value;

#[allow(unused_imports)]
use super::*;
use crate::rpc::{Call, StreamCall};
use crate::server::{Answered, Routed, answer, decode, stream};
#[allow(unused_imports)]
use crate::wire::{Flag, Float, Lit, Never};

${areaNames
  .map(
    (area) => `/// The \`${area}\` area's calls, as a workspace answers them.
pub trait ${traitOf(area)}<Cx: Sync + ?Sized>: Send + Sync {
${calls
  .filter((call) => call.rpc.area === area)
  .map(methodOf)
  .join('\n\n')}
}`,
  )
  .join('\n\n')}

/// Every area's calls: what a workspace implements to answer the whole API.
pub trait Api<Cx: Sync + ?Sized>:
${areaNames.map((area) => `    ${traitOf(area)}<Cx>`).join(' +\n')}
{
}

impl<Cx: Sync + ?Sized, H> Api<Cx> for H where
    H: ${areaNames.map((area) => `${traitOf(area)}<Cx>`).join('\n        + ')}
{
}

/// A call by its name, given to its method: its payload read and checked, and what it answers or streams written as the
/// wire's JSON. \`None\` for a name the API doesn't have.
pub fn route<Cx: Send + Sync + 'static, H: Api<Cx> + 'static>(
    handler: &Arc<H>,
    cx: &Arc<Cx>,
    tag: &str,
    payload: Value,
) -> Option<Routed> {
    let (handler, cx) = (handler.clone(), cx.clone());
    Some(match tag {
${calls.map(routeOf).join('\n')}
        _ => return None,
    })
}

/// A call's payload read and checked, as \`route\` reads it before its method: why, where it doesn't. \`None\` for a name
/// the API doesn't have.
pub fn check(tag: &str, payload: Value) -> Option<Result<(), String>> {
    Some(match tag {
${calls.map((call) => `        ${quote(call.tag)} => decode::<<calls::${typeName(call.tag)} as ${call.rpc.kind === 'stream' ? 'StreamCall' : 'Call'}>::Payload>(payload).map(drop),`).join('\n')}
        _ => return None,
    })
}
`,
)

files.set(
  'mod.rs',
  `${HEADER}//! The wire's types and calls, as the contract's schema has them (packages/contracts/scripts/rust.ts says how each shape is read).

#![allow(clippy::all, clippy::pedantic, missing_docs, non_camel_case_types)]

pub mod areas;
pub mod calls;
mod literals;
pub mod patterns;
${typeFiles.map((file) => `mod ${file};`).join('\n')}

pub use calls::API_VERSION;
pub use literals::{LITERALS, lit};
${typeFiles.map((file) => `pub use ${file}::*;`).join('\n')}
`,
)

// The native app's client: a method for each call.
const methodsRust = `${HEADER}//! A method on the client for each call: \`client.get_thread(payload)\` for \`GetThread\`.

#![allow(clippy::all, clippy::pedantic)]

use crate::client::{Answer, Client};
#[allow(unused_imports)]
use crate::generated::*;
use crate::rpc::NoPayload;
use crate::subscription::Subscription;
#[allow(unused_imports)]
use crate::wire::{Flag, Float, Lit, Never};

impl Client {
${calls
  .map((call) => {
    const argument = call.payload === 'none' ? '' : `, payload: ${payloadType(call)}`
    const given = call.payload === 'none' ? 'NoPayload' : 'payload'
    const doc = `    /// \`${call.tag}\`. ${ruleWords(call.rpc)}`
    if (call.rpc.kind === 'stream')
      return `${doc}\n    pub fn ${call.method}(&self${argument}) -> Subscription<${boxedRust(call.success)}> {\n        self.subscribe::<calls::${typeName(call.tag)}>(${given})\n    }`
    return `${doc}\n    pub fn ${call.method}(&self${argument}) -> Answer<${boxedRust(call.success)}> {\n        self.call::<calls::${typeName(call.tag)}>(${given})\n    }`
  })
  .join('\n\n')}
}
`

// The conformance test's table: every call's payload and answer, and every definition, by name, read and written back.
const tableEntries: Array<string> = []
for (const def of defNames) {
  const name = RENAMED[def] ?? def
  tableEntries.push(`    (${quote(`def:${def}`)}, round::<${boxed.has(name) ? `Box<${name}>` : name}>),`)
}
for (const call of calls) {
  tableEntries.push(`    (${quote(`payload:${call.tag}`)}, round::<${payloadType(call)}>),`)
  tableEntries.push(
    `    (${quote(`${call.rpc.kind === 'stream' ? 'chunk' : 'success'}:${call.tag}`)}, round::<${boxedRust(call.success)}>),`,
  )
}
const table = `${HEADER}//! Every type the wire has, by what it is (a definition, or a call's payload, answer or chunk), read from JSON and
//! written back, for the conformance tests.

#[allow(unused_imports)]
use althar_contract::wire::{Flag, Float, Lit, Never};
use althar_contract::*;
use serde_json::Value;

/// A type's round trip: a value read as the type and written back, or why it didn't read.
pub type Round = fn(Value) -> Result<Value, String>;

/// Reads a value as the type, and writes it back.
pub fn round<T: serde::de::DeserializeOwned + serde::Serialize>(value: Value) -> Result<Value, String> {
    let typed: T = serde_json::from_value(value).map_err(|error| error.to_string())?;
    serde_json::to_value(&typed).map_err(|error| error.to_string())
}

/// What each type is called, with its round trip.
pub static TYPES: &[(&str, Round)] = &[
${tableEntries.join('\n')}
];
`

// ---------------------------------------------------------------------------------------------------------------------
// Writing, or checking

const check = process.argv.includes('--check')
const wanted = new Map([...files].map(([file, text]) => [join(generated, file), text]))
// The native app's two, where the app is: it comes to main after this (apps/native/scripts/landing.ts).
const app = existsSync(native)
if (app) {
  wanted.set(methodsFile, methodsRust)
  wanted.set(testTable, table)
}
const stale: Array<string> = []
for (const [path, text] of wanted) {
  const now = existsSync(path) ? readFileSync(path, 'utf8') : undefined
  if (now !== text) stale.push(path)
}
const extra = existsSync(generated) ? readdirSync(generated).filter((file) => !files.has(file)) : []
if (check) {
  if (stale.length > 0 || extra.length > 0) {
    for (const path of stale) console.error(`stale: ${path}`)
    for (const file of extra) console.error(`not written by the script: ${join(generated, file)}`)
    console.error('Run bun packages/contracts/scripts/rust.ts to write them again.')
    process.exit(1)
  }
} else {
  mkdirSync(generated, { recursive: true })
  if (app) mkdirSync(join(native, 'tests/support'), { recursive: true })
  for (const file of extra) rmSync(join(generated, file))
  for (const path of stale) writeFileSync(path, wanted.get(path)!)
}

const count = (kind: Named['kind']) => [...named.values()].filter((type) => type.kind === kind).length
process.stdout.write(
  `${defNames.length} definitions and ${calls.length} calls (${calls.filter((call) => call.rpc.kind === 'stream').length} streams) in ${areaNames.length} areas: ` +
    `${named.size} types (${count('struct')} structs, ${count('literals')} literals, ${count('union')} unions, ${count('alias')} aliases), ` +
    `${lits.size} single literals, ${boxed.size} boxed, ${patterns.size} patterns${check ? '' : `; ${stale.length} files written`}\n`,
)
if (process.argv.includes('--loose'))
  for (const [why, where] of loose) process.stdout.write(`\n${why}: ${where.length}\n  ${[...new Set(where)].join('\n  ')}\n`)
