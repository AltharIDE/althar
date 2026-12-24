/*
 * Writes the native app's copy of the wire, crates/contract/src/generated/, from the contract's own record of it,
 * packages/contracts/api.schema.json: a Rust type for every definition there and for each call's payload and answer,
 * each call's rules as data, and a method on the client for each call. The schema is JSON Schema of what crosses (the
 * contract's schemas' JSON form, as Effect's RPC sends it over a port), so the types here are of that form too.
 *
 *   bun apps/native/scripts/contract.ts           writes the files
 *   bun apps/native/scripts/contract.ts --check   fails, naming them, where the files differ from what it would write
 *
 * How the schema's shapes become Rust (crates/contract/src/wire.rs has the pieces the generated code stands on):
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
 *   integer `i64`. Patterns, lengths and ranges are the workspace's to check, and aren't kept.
 */
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

type Schema = { readonly [key: string]: unknown }

const native = join(import.meta.dirname, '..')
const schemaFile = join(native, '../../packages/contracts/api.schema.json')
const crate = join(native, 'crates/contract')
const generated = join(crate, 'src/generated')
const testTable = join(crate, 'tests/support/types.rs')

const document = JSON.parse(readFileSync(schemaFile, 'utf8')) as {
  readonly apiVersion: number
  readonly $defs: Record<string, Schema>
  readonly rpcs: Record<string, Rpc>
}
interface Rpc {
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

type Ty =
  | { readonly t: 'string' | 'bool' | 'int' | 'f64' | 'float' | 'unit' | 'value' | 'object' | 'never' }
  | { readonly t: 'lit'; readonly value: string }
  | { readonly t: 'flag'; readonly value: boolean }
  | { readonly t: 'named'; readonly name: string }
  | { readonly t: 'vec' | 'map'; readonly of: Ty }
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
      return { t: 'int' }
    }
    throw new Error(`Literals of no type Rust has at ${where}: ${JSON.stringify(schema)}`)
  }
  switch (schema.type) {
    case 'string':
      return { t: 'string' }
    case 'boolean':
      return { t: 'bool' }
    case 'integer':
      return { t: 'int' }
    case 'number':
      return { t: 'f64' }
    case 'null':
      return { t: 'unit' }
    case 'array':
      if (typeof schema.items !== 'object' || schema.items === null) throw new Error(`An array without its items at ${where}`)
      return { t: 'vec', of: typeOf(schema.items as Schema, hint, `${where}[]`) }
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

const HEADER = "// Written by apps/native/scripts/contract.ts from packages/contracts/api.schema.json. Don't edit it: run the script.\n"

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
  'use crate::wire::{Flag, Float, Lit, Never};',
].join('\n')

// The types, a few hundred to a file, in the order of their names, so a change to one shows in one place.
const names = [...named.keys()].sort()
const TYPES_PER_FILE = 160
const typeFiles: Array<string> = []
for (let at = 0; at * TYPES_PER_FILE < names.length; at += 1) {
  const part = names.slice(at * TYPES_PER_FILE, (at + 1) * TYPES_PER_FILE)
  const file = `types_${String(at).padStart(2, '0')}`
  typeFiles.push(file)
  files.set(`${file}.rs`, `${HEADER}//! The wire's types, ${part[0]} to ${part.at(-1)}.\n\n${IMPORTS}\n\n${part.map(emit).join('\n\n')}\n`)
}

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
const kindOf = (rpc: Rpc) => (rpc.kind === 'stream' ? 'Stream' : rpc.kind === 'command' ? 'Command' : 'Call')
const rulesOf = (call: Call) =>
  `CallRules { tag: ${quote(call.tag)}, kind: CallKind::${kindOf(call.rpc)}, socket: ${call.rpc.socket}, admin: ${call.rpc.admin}, here: ${call.rpc.here}, lane: Lane::${call.rpc.lane === 'background' ? 'Background' : 'Immediate'} }`
const ruleWords = (rpc: Rpc) => {
  const said = [rpc.kind === 'stream' ? 'A stream' : rpc.kind === 'command' ? 'A command' : 'A call']
  said.push(rpc.socket ? 'a socket may make it' : 'a socket may not make it')
  if (rpc.admin) said.push("only the person's own clients may")
  if (rpc.here) said.push("only a window on the workspace's own computer may")
  if (rpc.lane === 'background') said.push('in the background lane')
  return `${said.join('; ')}.`
}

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
    const head = `/// \`${call.tag}\`. ${ruleWords(call.rpc)}\npub struct ${typeName(call.tag)};`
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

files.set(
  'methods.rs',
  `${HEADER}//! A method on the client for each call: \`client.get_thread(payload)\` for \`GetThread\`.

#[allow(unused_imports)]
use super::*;
use crate::client::{Answer, Client};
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
`,
)

files.set(
  'mod.rs',
  `${HEADER}//! The wire's types and calls, as the contract's schema has them (apps/native/scripts/contract.ts says how each shape is read).

#![allow(clippy::all, clippy::pedantic, missing_docs, non_camel_case_types)]

pub mod calls;
mod literals;
mod methods;
${typeFiles.map((file) => `mod ${file};`).join('\n')}

pub use calls::API_VERSION;
pub use literals::{LITERALS, lit};
${typeFiles.map((file) => `pub use ${file}::*;`).join('\n')}
`,
)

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
wanted.set(testTable, table)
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
    console.error('Run bun apps/native/scripts/contract.ts to write them again.')
    process.exit(1)
  }
} else {
  mkdirSync(generated, { recursive: true })
  mkdirSync(join(crate, 'tests/support'), { recursive: true })
  for (const file of extra) rmSync(join(generated, file))
  for (const path of stale) writeFileSync(path, wanted.get(path)!)
}

const count = (kind: Named['kind']) => [...named.values()].filter((type) => type.kind === kind).length
process.stdout.write(
  `${defNames.length} definitions and ${calls.length} calls (${calls.filter((call) => call.rpc.kind === 'stream').length} streams): ` +
    `${named.size} types (${count('struct')} structs, ${count('literals')} literals, ${count('union')} unions, ${count('alias')} aliases), ` +
    `${lits.size} single literals, ${boxed.size} boxed${check ? '' : `; ${stale.length} files written`}\n`,
)
if (process.argv.includes('--loose'))
  for (const [why, where] of loose) process.stdout.write(`\n${why}: ${where.length}\n  ${[...new Set(where)].join('\n  ')}\n`)
