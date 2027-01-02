/*
 * What words.ts reads @althar/words as: the English locale walked at once two ways, as the values Bun loads (every
 * string exactly as the app shows it) and as the TypeScript that makes them (a function's body, and the types the
 * locale is held to). This file makes the tree of words and the Rust shape of every value in it; wordsTranslate.ts
 * writes the bodies, wordsRust.ts the files.
 */
import { join } from 'node:path'
// TypeScript 7's package has no types for the classic API: these are those of 5.4, the version loadTypeScript loads.
import type * as TS from '../../../node_modules/.bun/typescript@5.4.5/node_modules/typescript'

export type { TS }

export const native = join(import.meta.dirname, '..')
export const repository = join(native, '../..')
export const wordsPackage = join(repository, 'packages/words')
export const crate = join(native, 'crates/words')

/**
 * TypeScript's own compiler is native from 7 on, and its JavaScript API is unstable and doesn't run under Bun; 5.4's
 * classic API reads these files the same way, in this process. It is the one @bufbuild/protoplugin pins, which the
 * worker protocol's code generation already installs.
 */
const loadTypeScript = async (): Promise<typeof TS> => {
  const protocGen = Bun.resolveSync('@bufbuild/protoc-gen-es/package.json', join(repository, 'packages/worker-protocol/package.json'))
  const plugin = Bun.resolveSync('@bufbuild/protoplugin/package.json', protocGen)
  return (await import(Bun.resolveSync('typescript', plugin))).default
}

export const ts = await loadTypeScript()

/** A failure the generator can't go past: it names the word, so the fix starts there. */
export class Refusal extends Error {}
export const refuse = (where: string, why: string): never => {
  throw new Refusal(`${where}: ${why}`)
}

// ---------------------------------------------------------------------------------------------------------------------
// The program

const entry = join(wordsPackage, 'src/en/index.ts')
export const program = ts.createProgram({
  rootNames: [entry],
  options: {
    target: ts.ScriptTarget.ES2022,
    lib: ['lib.es2023.d.ts'],
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    strict: true,
    noUncheckedIndexedAccess: true,
    exactOptionalPropertyTypes: true,
    noEmit: true,
  },
})
export const checker = program.getTypeChecker()

/** Where a node is, for a refusal: its file under src/en and its line. */
export const at = (node: TS.Node): string => {
  const file = node.getSourceFile()
  const { line } = file.getLineAndCharacterOfPosition(node.getStart())
  return `${file.fileName.replace(`${wordsPackage}/src/en/`, '')}:${line + 1}`
}

export const symbolOf = (node: TS.Node): TS.Symbol | undefined => {
  const symbol = checker.getSymbolAtLocation(node)
  return symbol && symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol
}

// ---------------------------------------------------------------------------------------------------------------------
// Names in Rust

const KEYWORDS = new Set(
  'as async await break const continue crate dyn else enum extern false fn for gen if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while abstract become box do final macro override priv typeof unsized virtual yield try'.split(
    ' ',
  ),
)
/** Words raw identifiers can't take. */
const UNRAWABLE = new Set(['crate', 'self', 'Self', 'super', '_'])

export const snake = (name: string): string =>
  name
    .replace(/([a-z0-9])([A-Z])/g, '$1_$2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1_$2')
    .replace(/[^A-Za-z0-9_]/g, '_')
    .toLowerCase()

export const pascal = (name: string): string =>
  snake(name)
    .split('_')
    .filter((part) => part !== '')
    .map((part) => part[0]!.toUpperCase() + part.slice(1))
    .join('')

/** A Rust identifier for a name already in Rust's case: raw where it is a keyword. */
export const ident = (name: string): string => {
  if (UNRAWABLE.has(name)) return `${name}_`
  if (/^[0-9]/.test(name)) return `_${name}`
  return KEYWORDS.has(name) ? `r#${name}` : name
}

/**
 * The fields of a struct for a table's keys: each key in snake case, unless that makes two keys one (`this` and `This`
 * are both words of a device), where those keys keep their own spelling.
 */
export const fieldNames = (keys: readonly string[], where: string): Map<string, string> => {
  const bySnake = new Map<string, string[]>()
  for (const key of keys) bySnake.set(snake(key), [...(bySnake.get(snake(key)) ?? []), key])
  const names = new Map<string, string>()
  for (const [name, same] of bySnake) {
    if (same.length === 1) names.set(same[0]!, ident(name))
    else for (const key of same) names.set(key, ident(key.replace(/[^A-Za-z0-9_]/g, '_')))
  }
  const taken = new Set<string>()
  for (const [key, name] of names) {
    if (taken.has(name)) refuse(where, `two keys are both ${name} in Rust (${key})`)
    taken.add(name)
  }
  return names
}

// ---------------------------------------------------------------------------------------------------------------------
// What a value is, in Rust

/** A parameter's, a field's or an answer's type, as the Rust it is. */
export type RT =
  /** `lits`, where it is a union of literals: what a caller can pass, and what a sample tries. */
  | { readonly k: 'str'; readonly lits?: readonly string[] }
  | { readonly k: 'num'; readonly lits?: readonly number[] }
  | { readonly k: 'bool' }
  /** Null or undefined as well: `Option`. `none` says which, so `=== null` and `=== undefined` can be told apart. */
  | { readonly k: 'opt'; readonly of: RT; readonly none: 'null' | 'undefined' | 'both' }
  | { readonly k: 'arr'; readonly of: RT }
  | { readonly k: 'tuple'; readonly of: readonly RT[] }
  /** An object a caller passes in: a struct of borrowed fields (args.rs). */
  | { readonly k: 'args'; readonly s: ArgStruct }
  /** An object a sentence gives back: a table of owned words. */
  | { readonly k: 'table'; readonly s: TableStruct }
  /** A type parameter: an element a sentence holds in its place, which only the caller knows. */
  | { readonly k: 'slot'; readonly name: string }
  /** `string | T`: a piece of a sentence that holds an element. */
  | { readonly k: 'part' }
  /** `number | 'failed'`: a number or a word, which a sentence tells apart (`NumOrStr`). */
  | { readonly k: 'numstr'; readonly lits?: readonly (string | number)[] }
  | { readonly k: 'fn'; readonly params: readonly RT[]; readonly ret: RT; readonly slots: readonly string[] }
  | { readonly k: 'unknown' }

export interface ArgField {
  readonly key: string
  readonly name: string
  readonly rt: RT
  /** Absent where not given: an `Option` that is `None`. */
  readonly optional: boolean
}

/** An object a caller passes to a sentence, with every field borrowed from it. */
export interface ArgStruct {
  readonly kind: 'args'
  name: string
  readonly fields: ArgField[]
  /** Whether it borrows anything, so takes a lifetime. */
  lifetime: boolean
  /** Its union's members, where it is one, each its fields: the tag a sample is made of. */
  readonly members: readonly (readonly ArgField[])[]
  readonly doc: string
}

export interface TableField {
  readonly key: string
  readonly name: string
  readonly rt: RT
}

/** An object a sentence gives back, its words owned: a table made of what it was given. */
export interface TableStruct {
  readonly kind: 'table'
  name: string
  readonly fields: TableField[]
  readonly doc: string
}

const optOf = (of: RT, none: 'null' | 'undefined' | 'both'): RT => ({ k: 'opt', of, none })

const isStringy = (type: TS.Type) => (type.flags & (ts.TypeFlags.StringLike | ts.TypeFlags.TemplateLiteral)) !== 0
const isNumbery = (type: TS.Type) => (type.flags & ts.TypeFlags.NumberLike) !== 0
const isBooly = (type: TS.Type) => (type.flags & ts.TypeFlags.BooleanLike) !== 0
const isFalse = (type: TS.Type) =>
  (type.flags & ts.TypeFlags.BooleanLiteral) !== 0 && (type as { intrinsicName?: string }).intrinsicName === 'false'

/** The name TypeScript gives a type of its own: an interface's or a plain alias's, never a generic one's (Record). */
export const typeName = (type: TS.Type): string | undefined => {
  const alias = type.aliasSymbol
  if (alias !== undefined && (type.aliasTypeArguments?.length ?? 0) === 0) return alias.name
  const symbol = type.getSymbol()
  if (symbol !== undefined && symbol.flags & ts.SymbolFlags.Interface && !symbol.name.startsWith('__')) return symbol.name
  return undefined
}

/** A symbol's doc comment, where the words declare it: TypeScript's own (Record's) says nothing of a word. */
const docOf = (symbol: TS.Symbol | undefined): string =>
  symbol === undefined || !(symbol.declarations ?? []).some((declaration) => declaration.getSourceFile().fileName.startsWith(wordsPackage))
    ? ''
    : ts.displayPartsToString(symbol.getDocumentationComment(checker))

/** The names every generated type has taken, one namespace for all of them. */
const takenNames = new Map<string, string>()
const claim = (wanted: readonly string[], identity: string): string => {
  for (const name of wanted) {
    const holder = takenNames.get(name)
    if (holder === undefined || holder === identity) {
      takenNames.set(name, identity)
      return name
    }
  }
  for (let n = 2; ; n++) {
    const name = `${wanted[wanted.length - 1]}${n}`
    if (!takenNames.has(name)) {
      takenNames.set(name, identity)
      return name
    }
  }
}
/** Names the Rust around the generated types already uses. */
for (const name of ['Locale', 'Part', 'Slot', 'Slots', 'Formats', 'Plural', 'ListType', 'Dict', 'NumOrStr'])
  takenNames.set(name, `reserved ${name}`)

const typeId = (type: TS.Type) => (type as unknown as { id: number }).id

export const argStructs: ArgStruct[] = []
const argsByType = new Map<number, ArgStruct>()
export const tableStructs: TableStruct[] = []
const tablesByType = new Map<number, TableStruct>()

const rustShape = (rt: RT): string => {
  switch (rt.k) {
    case 'opt':
      return `opt(${rustShape(rt.of)})`
    case 'arr':
      return `arr(${rustShape(rt.of)})`
    case 'tuple':
      return `tuple(${rt.of.map(rustShape).join(',')})`
    case 'args':
      return `args(${rt.s.name})`
    case 'table':
      return `table(${rt.s.name})`
    case 'fn':
      return `fn(${rt.params.map(rustShape).join(',')})->${rustShape(rt.ret)}`
    case 'slot':
      return 'slot'
    default:
      return rt.k
  }
}
export const sameRT = (a: RT, b: RT) => rustShape(a) === rustShape(b)

/** Whether a type holds an element a caller places (a type parameter), outside the tables and objects it names. */
export const holdsSlot = (rt: RT): boolean => {
  switch (rt.k) {
    case 'slot':
    case 'part':
      return true
    case 'opt':
    case 'arr':
      return holdsSlot(rt.of)
    case 'tuple':
      return rt.of.some(holdsSlot)
    default:
      return false
  }
}

/** Whether a value of this type borrows from its caller, so a struct holding it takes a lifetime. */
const borrows = (rt: RT): boolean => {
  switch (rt.k) {
    case 'str':
    case 'arr':
    case 'fn':
    case 'numstr':
      return true
    case 'opt':
      return borrows(rt.of)
    case 'tuple':
      return rt.of.some(borrows)
    case 'args':
      return rt.s.lifetime
    default:
      return false
  }
}

type Role = 'args' | 'table'

/**
 * A TypeScript type as Rust. `role` says what an object is: what a caller passes in (`args`) or what a sentence gives
 * back (`table`); `hint` names a struct that TypeScript doesn't, from where it is.
 */
const rtOf = (type: TS.Type, role: Role, hint: string, where: string): RT => {
  if (type.flags & ts.TypeFlags.TypeParameter) return { k: 'slot', name: type.getSymbol()?.name ?? 'T' }
  if (type.flags & ts.TypeFlags.Boolean) return { k: 'bool' }
  if (type.flags & (ts.TypeFlags.Unknown | ts.TypeFlags.Any | ts.TypeFlags.NonPrimitive)) return { k: 'unknown' }
  // A sentence that says nothing for a case, so its caller says its own: a word that is never there.
  if (role === 'table' && type.flags & (ts.TypeFlags.Undefined | ts.TypeFlags.Void | ts.TypeFlags.Null))
    return optOf({ k: 'str' }, type.flags & ts.TypeFlags.Null ? 'null' : 'undefined')
  if (type.isUnion()) {
    const members = type.types
    const hasNull = members.some((member) => member.flags & ts.TypeFlags.Null)
    const hasUndefined = members.some((member) => member.flags & (ts.TypeFlags.Undefined | ts.TypeFlags.Void))
    let rest = members.filter((member) => !(member.flags & (ts.TypeFlags.Null | ts.TypeFlags.Undefined | ts.TypeFlags.Void)))
    // `held > 0 && word` is `false | string`: a word or none.
    const falsy = rest.some(isFalse) && !rest.every(isBooly)
    if (falsy) rest = rest.filter((member) => !isFalse(member))
    const none = hasNull && hasUndefined ? 'both' : hasNull ? 'null' : 'undefined'
    const wrap = (of: RT): RT => (hasNull || hasUndefined || falsy ? optOf(of, falsy ? 'undefined' : none) : of)
    if (rest.length === 0) return refuse(where, `${checker.typeToString(type)} is only null or undefined`)
    if (rest.every(isBooly)) return wrap({ k: 'bool' })
    if (rest.every(isStringy))
      return wrap(
        rest.every((member) => member.isStringLiteral())
          ? { k: 'str', lits: rest.map((member) => (member as TS.StringLiteralType).value) }
          : { k: 'str' },
      )
    if (rest.every(isNumbery))
      return wrap(
        rest.every((member) => member.isNumberLiteral())
          ? { k: 'num', lits: rest.map((member) => (member as TS.NumberLiteralType).value) }
          : { k: 'num' },
      )
    if (rest.length === 1) return wrap(rtOf(rest[0]!, role, hint, where))
    if (rest.every((member) => isStringy(member) || member.flags & ts.TypeFlags.TypeParameter)) return wrap({ k: 'part' })
    if (rest.every((member) => isStringy(member) || isNumbery(member)))
      return wrap({
        k: 'numstr',
        lits: rest.flatMap((member) => (member.isStringLiteral() || member.isNumberLiteral() ? [member.value] : [])),
      })
    if (
      rest.every((member) => member.flags & ts.TypeFlags.Object && !checker.isArrayType(member) && member.getCallSignatures().length === 0)
    ) {
      return wrap(
        role === 'args'
          ? argsOf(type, rest, hint, where)
          : refuse(where, `a sentence gives back one of several objects: ${checker.typeToString(type)}`),
      )
    }
    return refuse(where, `can't say ${checker.typeToString(type)} in Rust`)
  }
  if (isStringy(type)) return type.isStringLiteral() ? { k: 'str', lits: [type.value] } : { k: 'str' }
  if (isNumbery(type)) return type.isNumberLiteral() ? { k: 'num', lits: [type.value] } : { k: 'num' }
  if (isBooly(type)) return { k: 'bool' }
  if (type.flags & ts.TypeFlags.Intersection || type.flags & ts.TypeFlags.Object) {
    if (checker.isTupleType(type)) {
      const of = checker.getTypeArguments(type as TS.TypeReference).map((each, i) => rtOf(each, role, `${hint}${i}`, where))
      return { k: 'tuple', of }
    }
    if (checker.isArrayType(type)) {
      const [element] = checker.getTypeArguments(type as TS.TypeReference)
      const of = rtOf(element!, role, `${hint}Item`, where)
      // `['… ', more]` where `more` may be false: a piece that may not be there is one React draws as nothing.
      return { k: 'arr', of: of.k === 'opt' && of.of.k === 'part' ? of.of : of }
    }
    const calls = type.getCallSignatures()
    if (calls.length > 0) {
      if (calls.length > 1 || type.getProperties().length > 0)
        return refuse(where, `${checker.typeToString(type)} is more than one function`)
      const signature = calls[0]!
      const params = signature.getParameters().map((param, i) => rtOf(checker.getTypeOfSymbol(param), 'args', `${hint}Arg${i}`, where))
      const slots = (signature.getTypeParameters() ?? []).map((param) => param.getSymbol()?.name ?? 'T')
      return { k: 'fn', params, ret: rtOf(signature.getReturnType(), 'table', `${hint}Answer`, where), slots }
    }
    // `object`, which a sentence only asks is there: nothing more than that it is, `()`.
    if (type.getProperties().length === 0) return { k: 'unknown' }
    return role === 'args' ? argsOf(type, [type], hint, where) : tableOf(type, hint, where)
  }
  return refuse(where, `can't say ${checker.typeToString(type)} in Rust`)
}

/** An object a caller passes, or a union of them flattened into one struct: a field any member lacks is optional. */
const argsOf = (type: TS.Type, members: readonly TS.Type[], hint: string, where: string): RT => {
  const known = argsByType.get(typeId(type))
  if (known !== undefined) return { k: 'args', s: known }
  const memberFields = members.map((member) =>
    checker.getPropertiesOfType(member).map((prop) => {
      const propType = checker.getTypeOfSymbol(prop)
      const optional = (prop.flags & ts.SymbolFlags.Optional) !== 0
      return { key: prop.name, type: propType, optional, doc: docOf(prop) }
    }),
  )
  const keys = [...new Set(memberFields.flatMap((fields) => fields.map((field) => field.key)))]
  const names = fieldNames(keys, where)
  const name = typeName(type) ?? pascal(hint)
  const struct: ArgStruct = {
    kind: 'args',
    name,
    fields: [],
    lifetime: false,
    members: [],
    doc: docOf(type.aliasSymbol ?? type.getSymbol()),
  }
  argsByType.set(typeId(type), struct)
  const fieldRT = (key: string, propType: TS.Type) => {
    const rt = rtOf(propType, 'args', `${name}${pascal(key)}`, `${where} › ${key}`)
    if (rt.k === 'slot') refuse(where, `${key} is a type parameter inside an object`)
    return rt
  }
  const members2 = memberFields.map((fields) =>
    fields.map((field) => ({ key: field.key, name: names.get(field.key)!, rt: fieldRT(field.key, field.type), optional: field.optional })),
  )
  for (const key of keys) {
    const each = members2.map((fields) => fields.find((field) => field.key === key))
    const present = each.filter((field) => field !== undefined)
    const first = present[0]!
    // A tag's literals are one string across members, as any string field's are.
    const differ = present.find((field) => !sameRT(field.rt, first.rt) && !sameRT(stripOpt(field.rt), stripOpt(first.rt)))
    if (differ !== undefined) refuse(where, `${key} is ${rustShape(first.rt)} in one member and ${rustShape(differ.rt)} in another`)
    const optional = present.length < members2.length || present.some((field) => field.optional)
    // A tag's literals, from every member that has it.
    const lits = present.every(
      (field) => stripOpt(field.rt).k === 'str' && (stripOpt(field.rt) as { lits?: readonly string[] }).lits !== undefined,
    )
      ? [...new Set(present.flatMap((field) => (stripOpt(field.rt) as { lits: readonly string[] }).lits))]
      : undefined
    const firstRT: RT = lits === undefined ? first.rt : first.rt.k === 'opt' ? optOf({ k: 'str', lits }, first.rt.none) : { k: 'str', lits }
    const inner = stripOpt(firstRT)
    const rt = present.some((field) => field.rt.k === 'opt')
      ? firstRT.k === 'opt'
        ? firstRT
        : present.find((field) => field.rt.k === 'opt')!.rt
      : inner
    struct.fields.push({ key, name: names.get(key)!, rt: optional && rt.k !== 'opt' ? optOf(rt, 'undefined') : rt, optional })
  }
  ;(struct.members as (readonly ArgField[])[]).push(...members2)
  struct.lifetime = struct.fields.some((field) => borrows(field.rt))
  // The same fields under a name already given are the same struct, as two files' `{ repository }` are.
  const twin = argStructs.find((other) => sameFields(other, struct))
  if (twin !== undefined) {
    argsByType.set(typeId(type), twin)
    return { k: 'args', s: twin }
  }
  struct.name = claim([name, pascal(hint)], `args ${struct.fields.map((field) => `${field.key}:${rustShape(field.rt)}`).join(',')}`)
  argStructs.push(struct)
  return { k: 'args', s: struct }
}

const sameFields = (a: ArgStruct, b: ArgStruct) =>
  a.fields.length === b.fields.length &&
  a.fields.every((field, i) => field.key === b.fields[i]!.key && sameRT(field.rt, b.fields[i]!.rt)) &&
  a.members.length === b.members.length

const stripOpt = (rt: RT): RT => (rt.k === 'opt' ? stripOpt(rt.of) : rt)

/** What a sentence gives back as an object: a struct of owned words, its functions closures over what made it. */
const tableOf = (type: TS.Type, hint: string, where: string): RT => {
  const known = tablesByType.get(typeId(type))
  if (known !== undefined) return { k: 'table', s: known }
  const props = checker.getPropertiesOfType(type)
  const names = fieldNames(
    props.map((prop) => prop.name),
    where,
  )
  const name = claim([typeName(type) ?? pascal(hint), pascal(hint)], `table ${typeId(type)}`)
  const struct: TableStruct = { kind: 'table', name, fields: [], doc: docOf(type.aliasSymbol ?? type.getSymbol()) }
  tablesByType.set(typeId(type), struct)
  tableStructs.push(struct)
  for (const prop of props) {
    const optional = (prop.flags & ts.SymbolFlags.Optional) !== 0
    let rt = rtOf(checker.getTypeOfSymbol(prop), 'table', `${name}${pascal(prop.name)}`, `${where} › ${prop.name}`)
    if (optional && rt.k !== 'opt') rt = optOf(rt, 'undefined')
    struct.fields.push({ key: prop.name, name: names.get(prop.name)!, rt })
  }
  return { k: 'table', s: struct }
}

// ---------------------------------------------------------------------------------------------------------------------
// A function's signature

export interface Param {
  /** Its name in TypeScript, or the declared one where the function destructures it. */
  readonly name: string
  readonly rt: RT
  /** Optional, or given a default: an `Option` the body fills. */
  readonly optional: boolean
}

export interface Sig {
  readonly params: readonly Param[]
  readonly ret: RT
  /** The type parameters, each an element the caller places. */
  readonly slots: readonly string[]
}

export const sigOf = (signature: TS.Signature, hint: string, where: string): Sig => {
  const params = signature.getParameters().map((param, i) => {
    const declaration = param.valueDeclaration
    const optional =
      declaration !== undefined && ts.isParameter(declaration)
        ? checker.isOptionalParameter(declaration)
        : (param.flags & ts.SymbolFlags.Optional) !== 0
    if (declaration !== undefined && ts.isParameter(declaration) && declaration.dotDotDotToken) refuse(where, 'a rest parameter')
    let rt = rtOf(checker.getTypeOfSymbol(param), 'args', `${hint}${pascal(param.name.startsWith('__') ? `arg${i}` : param.name)}`, where)
    if (optional && rt.k !== 'opt') rt = optOf(rt, 'undefined')
    const name = param.name.startsWith('__') ? `arg${i}` : param.name
    return { name, rt, optional }
  })
  const slots = (signature.getTypeParameters() ?? []).map((param) => param.getSymbol()?.name ?? 'T')
  const ret = rtOf(signature.getReturnType(), 'table', `${hint}Answer`, where)
  return { params, ret, slots }
}

// ---------------------------------------------------------------------------------------------------------------------
// The tree of words

export type Path = readonly string[]
export const dotted = (path: Path) => path.join('.')

/** A field of a table of words in the locale, as data. */
export type DataRT =
  | { readonly k: 'text' }
  | { readonly k: 'opt'; readonly of: DataRT }
  | { readonly k: 'list'; readonly of: DataRT }
  | { readonly k: 'tuple'; readonly of: readonly DataRT[] }
  | { readonly k: 'group'; readonly s: DataStruct }
  /** A sentence; `sig` is null where Rust can't take its signature as TypeScript has it, and manual.rs says it. */
  | { readonly k: 'fn'; readonly sig: Sig | null }
  /** A table by any key, as a record of strings is: what English has under each, looked up by key. */
  | { readonly k: 'dict'; readonly of: DataRT }

export interface DataField {
  readonly key: string
  readonly name: string
  readonly rt: DataRT
  readonly doc: string
}

/** A table of words: a struct each locale fills with its words, and its sentences as functions. */
export interface DataStruct {
  readonly kind: 'data'
  readonly name: string
  readonly fields: DataField[]
  /** The area whose file holds it: errors, kit, app or main. */
  readonly area: string
  readonly doc: string
  /** The values that fill it: its paths in the locale. */
  readonly paths: Path[]
}

export type Word =
  | { readonly kind: 'group'; readonly path: Path; readonly s: DataStruct; readonly entries: ReadonlyMap<string, Word> }
  | { readonly kind: 'text'; readonly path: Path; readonly value: string }
  /** No word there: `null` where English says null (a key with no word), else undefined or left out. */
  | { readonly kind: 'none'; readonly path: Path; readonly isNull: boolean }
  | { readonly kind: 'list'; readonly path: Path; readonly value: readonly unknown[]; readonly rt: DataRT }
  | { readonly kind: 'dict'; readonly path: Path; readonly value: Readonly<Record<string, unknown>>; readonly rt: DataRT }
  | { readonly kind: 'fn'; readonly path: Path; readonly node: TS.SignatureDeclaration; readonly sig: Sig | null }

export const dataStructs: DataStruct[] = []
/** Signatures Rust can't take as they are: manual.rs gives each its type, function and method (`byHand`). */
export const unsaid: string[] = []

/** What manual.rs names a sentence whose signature it says: a type alias of its function, and the function. */
export const byHand = (path: Path) => ({ type: `${pascal(path.join('_'))}Fn`, fn: snake(path.join('_')).replace(/__+/g, '_') })
const dataByType = new Map<number, DataStruct>()

/** What an expression in the locale is, statically: where a function's body is, which the values Bun loads can't say. */
type Static =
  | { readonly kind: 'object'; readonly entries: ReadonlyMap<string, Static> }
  | { readonly kind: 'fn'; readonly node: TS.SignatureDeclaration }
  | { readonly kind: 'other'; readonly node: TS.Node }

export const declarationOf = (node: TS.Node): TS.Declaration | undefined => {
  const symbol = ts.isShorthandPropertyAssignment(node) ? checker.getShorthandAssignmentValueSymbol(node) : symbolOf(node)
  const target = symbol && symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol
  return target?.valueDeclaration ?? target?.declarations?.[0]
}

/** An expression's value where it is a name, a property of a table or a table of names: what it stands for. */
export const staticOf = (node: TS.Node): Static => {
  if (ts.isParenthesizedExpression(node) || ts.isAsExpression(node) || ts.isSatisfiesExpression(node)) return staticOf(node.expression)
  if (ts.isArrowFunction(node) || ts.isFunctionExpression(node) || ts.isFunctionDeclaration(node) || ts.isMethodDeclaration(node))
    return { kind: 'fn', node }
  if (ts.isIdentifier(node) || ts.isShorthandPropertyAssignment(node)) {
    const declaration = declarationOf(node)
    if (
      declaration !== undefined &&
      ts.isVariableDeclaration(declaration) &&
      declaration.initializer !== undefined &&
      ts.isIdentifier(declaration.name)
    )
      return staticOf(declaration.initializer)
    if (declaration !== undefined && ts.isFunctionDeclaration(declaration)) return { kind: 'fn', node: declaration }
    return { kind: 'other', node }
  }
  if (ts.isPropertyAccessExpression(node)) {
    const object = staticOf(node.expression)
    const entry = object.kind === 'object' ? object.entries.get(node.name.text) : undefined
    return entry ?? { kind: 'other', node }
  }
  if (ts.isObjectLiteralExpression(node)) {
    const entries = new Map<string, Static>()
    for (const property of node.properties) {
      if (ts.isSpreadAssignment(property)) {
        const spread = staticOf(property.expression)
        if (spread.kind !== 'object') refuse(at(property), 'spreads what isn’t a table')
        if (spread.kind === 'object') for (const [key, value] of spread.entries) entries.set(key, value)
      } else if (ts.isShorthandPropertyAssignment(property)) entries.set(property.name.text, staticOf(property))
      else if (ts.isPropertyAssignment(property)) entries.set(keyOf(property.name), staticOf(property.initializer))
      else if (ts.isMethodDeclaration(property)) entries.set(keyOf(property.name), { kind: 'fn', node: property })
      else refuse(at(property), `a ${ts.SyntaxKind[property.kind]} in a table`)
    }
    return { kind: 'object', entries }
  }
  return { kind: 'other', node }
}

export const keyOf = (name: TS.PropertyName): string => {
  if (ts.isIdentifier(name) || ts.isStringLiteral(name) || ts.isNumericLiteral(name) || ts.isPrivateIdentifier(name)) return name.text
  return refuse(at(name), `a computed key, ${name.getText()}`)
}

const areaOf = (path: Path) => path[0] ?? 'root'

/** A table's fields, from the type the locale holds it to, each as the value at its path says it is. */
const dataStructOf = (type: TS.Type, path: Path, value: Record<string, unknown>): DataStruct => {
  const known = dataByType.get(typeId(type))
  if (known !== undefined) {
    known.paths.push(path)
    return known
  }
  const where = dotted(path)
  const props = checker.getPropertiesOfType(type)
  for (const key of Object.keys(value))
    if (!props.some((prop) => prop.name === key)) refuse(where, `${key} is in the words but not in their type`)
  const names = fieldNames(
    props.map((prop) => prop.name),
    where,
  )
  const name = claim(
    path.length === 0 ? ['Words'] : [typeName(type) ?? pascal(path.join('_')), pascal(path.join('_'))],
    `data ${typeId(type)}`,
  )
  const struct: DataStruct = {
    kind: 'data',
    name,
    fields: [],
    area: areaOf(path),
    doc: docOf(type.aliasSymbol ?? type.getSymbol()),
    paths: [path],
  }
  dataByType.set(typeId(type), struct)
  dataStructs.push(struct)
  for (const prop of props) {
    const key = prop.name
    const fieldPath = [...path, key]
    const optional = (prop.flags & ts.SymbolFlags.Optional) !== 0
    const rt = dataRTOf(checker.getTypeOfSymbol(prop), fieldPath, value[key], optional)
    struct.fields.push({ key, name: names.get(key)!, rt, doc: docOf(prop) })
  }
  return struct
}

/** A field's type in a table, from its TypeScript type and, where a table is nested, its value in English. */
const dataRTOf = (type: TS.Type, path: Path, value: unknown, optional: boolean): DataRT => {
  const where = dotted(path)
  // A key set to undefined, as a table of reasons says it has no words for one: a word that is never there.
  if (type.flags & (ts.TypeFlags.Undefined | ts.TypeFlags.Null)) return { k: 'opt', of: { k: 'text' } }
  let nullable = optional
  let inner = type
  if (type.isUnion()) {
    const rest = type.types.filter((member) => !(member.flags & (ts.TypeFlags.Null | ts.TypeFlags.Undefined)))
    if (rest.length < type.types.length) nullable = true
    if (rest.every(isStringy)) inner = checker.getStringType()
    else if (rest.length === 1) inner = rest[0]!
    else if (!(type.flags & ts.TypeFlags.Boolean)) refuse(where, `a table holds ${checker.typeToString(type)}`)
  }
  const rt = ((): DataRT => {
    if (isStringy(inner)) return { k: 'text' }
    if (inner.getCallSignatures().length > 0) {
      const calls = inner.getCallSignatures()
      if (calls.length > 1) refuse(where, 'a sentence with overloads')
      try {
        return { k: 'fn', sig: sigOf(calls[0]!, pascal(path.join('_')), where) }
      } catch (error) {
        if (!(error instanceof Refusal)) throw error
        unsaid.push(error.message)
        return { k: 'fn', sig: null }
      }
    }
    if (checker.isTupleType(inner))
      return {
        k: 'tuple',
        of: checker.getTypeArguments(inner as TS.TypeReference).map((each, i) => dataRTOf(each, [...path, `${i}`], undefined, false)),
      }
    if (checker.isArrayType(inner)) {
      const [element] = checker.getTypeArguments(inner as TS.TypeReference)
      const sample = Array.isArray(value) ? value[0] : undefined
      return { k: 'list', of: dataRTOf(element!, [...path, 'item'], sample, false) }
    }
    if (inner.flags & (ts.TypeFlags.Object | ts.TypeFlags.Intersection)) {
      const index = checker.getIndexInfosOfType(inner)
      if (index.length > 0) {
        if (index.length > 1 || inner.getProperties().length > 0 || !(index[0]!.keyType.flags & ts.TypeFlags.String))
          refuse(where, `a table by key that is more than one: ${checker.typeToString(inner)}`)
        return { k: 'dict', of: dataRTOf(index[0]!.type, [...path, 'entry'], undefined, false) }
      }
      if (value === undefined || value === null) {
        // An optional table no locale fills yet: its shape all the same, from its type.
        return { k: 'group', s: dataStructOf(inner, path, {}) }
      }
      return { k: 'group', s: dataStructOf(inner, path, value as Record<string, unknown>) }
    }
    return refuse(where, `a table holds ${checker.typeToString(inner)}`)
  })()
  return nullable ? { k: 'opt', of: rt } : rt
}

/** The English locale as a tree of words, each as Bun loads it and, for a sentence, where its body is. */
export const englishTree = async (): Promise<Word> => {
  const { en } = (await import(entry)) as { en: Record<string, unknown> }
  const file = program.getSourceFile(entry)!
  let declaration: TS.VariableDeclaration | undefined
  file.forEachChild((node) => {
    if (ts.isVariableStatement(node))
      for (const each of node.declarationList.declarations) if (each.name.getText() === 'en') declaration = each
  })
  if (declaration?.initializer === undefined) return refuse('en', 'no `en` in src/en/index.ts')
  const type = checker.getTypeAtLocation(declaration.name)
  const root = dataStructOf(type, [], en)
  return wordOf({ k: 'group', s: root }, [], en, staticOf(declaration.initializer))
}

const wordOf = (rt: DataRT, path: Path, value: unknown, made: Static | undefined): Word => {
  const where = dotted(path)
  if (rt.k === 'opt')
    return value === undefined || value === null ? { kind: 'none', path, isNull: value === null } : wordOf(rt.of, path, value, made)
  switch (rt.k) {
    case 'text':
      if (typeof value !== 'string') refuse(where, `is ${typeof value} where its type says a string`)
      return { kind: 'text', path, value: value as string }
    case 'fn':
      if (typeof value !== 'function') refuse(where, `is ${typeof value} where its type says a sentence`)
      if (made?.kind !== 'fn') return refuse(where, 'is a sentence whose body the generator can’t find')
      return { kind: 'fn', path, node: made.node, sig: rt.sig }
    case 'list':
    case 'tuple':
      if (!Array.isArray(value)) refuse(where, `is ${typeof value} where its type says a list`)
      return { kind: 'list', path, value: value as unknown[], rt }
    case 'dict':
      if (typeof value !== 'object' || value === null) return refuse(where, `is ${typeof value} where its type says a table`)
      for (const [key, each] of Object.entries(value as object))
        if (typeof each !== 'string') refuse(`${where}.${key}`, 'a table by key holds what isn’t a string')
      return { kind: 'dict', path, value: value as Record<string, unknown>, rt }
    case 'group': {
      if (typeof value !== 'object' || value === null) return refuse(where, `is ${typeof value} where its type says a table`)
      const entries = new Map<string, Word>()
      for (const field of rt.s.fields) {
        const inner = made?.kind === 'object' ? made.entries.get(field.key) : undefined
        entries.set(field.key, wordOf(field.rt, [...path, field.key], (value as Record<string, unknown>)[field.key], inner))
      }
      return { kind: 'group', path, s: rt.s, entries }
    }
  }
}
