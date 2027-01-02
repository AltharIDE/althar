/*
 * A sentence's body as Rust, mechanically, from its TypeScript: templates, plurals, lists, conditionals, its locals and
 * its helpers, typed by what TypeScript says each expression is at that point (narrowed, as `x === undefined ? …`
 * leaves x). What it can't say exactly it refuses, naming the word, and the word is written in manual.rs instead.
 *
 * Inside a body every value has a Rust form beside its type: a string is a literal, borrowed or owned (`&'static str`,
 * `&str`, `String`), a list borrowed or owned (`&[T]`, `Vec<T>`), and `coerce` moves a value between them where the
 * place it goes needs another. Numbers are f64, as JavaScript's are, and say themselves as JavaScript does (js.rs).
 */
import { relative } from 'node:path'
import {
  type ArgStruct,
  type Param,
  Refusal,
  type RT,
  type Sig,
  type TableStruct,
  type TS,
  at,
  checker,
  declarationOf,
  ident,
  keyOf,
  refuse,
  sigOf,
  snake,
  staticOf,
  symbolOf,
  ts,
  wordsPackage,
} from './wordsModel.ts'

// ---------------------------------------------------------------------------------------------------------------------
// Values in Rust

/** A value's type and its form in Rust. */
export type VT =
  | { readonly k: 'str'; readonly f: 'lit' | 'ref' | 'own' }
  | { readonly k: 'num' }
  | { readonly k: 'bool' }
  /** `none` says what JavaScript has where it is missing, which a template says: null or undefined. */
  | { readonly k: 'opt'; readonly of: VT; readonly none?: 'null' | 'undefined' | 'both' }
  | { readonly k: 'arr'; readonly of: VT; readonly f: 'ref' | 'own' }
  | { readonly k: 'tuple'; readonly of: readonly VT[] }
  | { readonly k: 'args'; readonly s: ArgStruct }
  | { readonly k: 'table'; readonly s: TableStruct }
  | { readonly k: 'slot' }
  | { readonly k: 'part' }
  | { readonly k: 'fn'; readonly params: readonly RT[]; readonly ret: RT }
  /** A closure the body made, called by its name. */
  | { readonly k: 'closure'; readonly params: readonly VT[]; readonly ret: VT }
  | { readonly k: 'unit' }
  /** null or undefined: whatever `Option` it meets. */
  | { readonly k: 'none'; readonly which?: 'null' | 'undefined' }
  /** `number | 'failed'`: `NumOrStr`. */
  | { readonly k: 'numstr' }
  /** An object a table's closure captured, as owned copies of the fields it reads. */
  | { readonly k: 'record'; readonly fields: ReadonlyMap<string, Val> }

export interface Val {
  readonly code: string
  readonly t: VT
}

const LIT: VT = { k: 'str', f: 'lit' }
const REF: VT = { k: 'str', f: 'ref' }
const OWN: VT = { k: 'str', f: 'own' }
const NUM: VT = { k: 'num' }
const BOOL: VT = { k: 'bool' }

/** A parameter's form: what the caller lends. */
export const lent = (rt: RT): VT => {
  switch (rt.k) {
    case 'str':
      return REF
    case 'num':
      return NUM
    case 'bool':
      return BOOL
    case 'opt':
      return { k: 'opt', of: lent(rt.of), none: rt.none }
    case 'arr':
      return { k: 'arr', of: lent(rt.of), f: 'ref' }
    case 'numstr':
      return { k: 'numstr' }
    case 'tuple':
      return { k: 'tuple', of: rt.of.map(lent) }
    case 'args':
      return { k: 'args', s: rt.s }
    case 'table':
      return { k: 'table', s: rt.s }
    case 'slot':
      return { k: 'slot' }
    case 'part':
      return { k: 'part' }
    case 'fn':
      return { k: 'fn', params: rt.params, ret: rt.ret }
    case 'unknown':
      return { k: 'unit' }
  }
}

/** An answer's form: what the function gives back, owned. */
export const owned = (rt: RT): VT => {
  switch (rt.k) {
    case 'str':
      return OWN
    case 'opt':
      return { k: 'opt', of: owned(rt.of), none: rt.none }
    case 'arr':
      return { k: 'arr', of: owned(rt.of), f: 'own' }
    case 'tuple':
      return { k: 'tuple', of: rt.of.map(owned) }
    default:
      return lent(rt)
  }
}

const lifetimeOf = (s: ArgStruct) => (s.lifetime ? "<'_>" : '')

/** The Rust type of a value in this form. */
export const rustType = (t: VT): string => {
  switch (t.k) {
    case 'str':
      return t.f === 'own' ? 'String' : '&str'
    case 'num':
      return 'f64'
    case 'bool':
      return 'bool'
    case 'opt':
      return `Option<${rustType(t.of)}>`
    case 'arr':
      return t.f === 'own' ? `Vec<${rustElement(t.of)}>` : `&[${rustElement(t.of)}]`
    case 'tuple':
      return `(${t.of.map(rustType).join(', ')})`
    case 'args':
      return `&${t.s.name}${lifetimeOf(t.s)}`
    case 'table':
      return t.s.name
    case 'slot':
      return 'Slot'
    case 'part':
      return 'Part<Slot>'
    case 'fn':
      return `&dyn Fn(${t.params.map((param) => rustType(lent(param))).join(', ')}) -> ${rustType(owned(t.ret))}`
    case 'closure':
      return refuse('a closure', 'has no type to name')
    case 'unit':
      return '()'
    case 'none':
      return refuse('null', 'has no type of its own')
    case 'numstr':
      return "NumOrStr<'_>"
    case 'record':
      return refuse('a captured object', 'has no type to name')
  }
}

/** The Rust type of an element a list holds: an object by value, the rest as themselves. */
const rustElement = (t: VT): string => (t.k === 'args' ? `${t.s.name}${lifetimeOf(t.s)}` : rustType(t))

/** A field's type in a struct a caller passes: borrowed for the struct's lifetime. */
export const argFieldType = (rt: RT): string => {
  switch (rt.k) {
    case 'str':
      return "&'a str"
    case 'num':
      return 'f64'
    case 'bool':
      return 'bool'
    case 'opt':
      return `Option<${argFieldType(rt.of)}>`
    case 'arr':
      return `&'a [${argFieldType(rt.of)}]`
    case 'tuple':
      return `(${rt.of.map(argFieldType).join(', ')})`
    case 'args':
      return `${rt.s.name}${rt.s.lifetime ? "<'a>" : ''}`
    case 'unknown':
      return '()'
    case 'numstr':
      return "NumOrStr<'a>"
    default:
      return refuse('an object a caller passes', `holds a ${rt.k}`)
  }
}

/** A field of an object a caller passes, as a value in a body: its struct is lent, so it is too. */
const argFieldVT = (rt: RT): VT => (rt.k === 'args' ? { k: 'args', s: rt.s } : lent(rt))

const same = (a: VT, b: VT): boolean => {
  if (a.k !== b.k) return false
  switch (a.k) {
    case 'str':
      return a.f === (b as typeof a).f || (a.f !== 'own' && (b as typeof a).f !== 'own')
    case 'opt':
      return same(a.of, (b as typeof a).of)
    case 'arr':
      return a.f === (b as typeof a).f && rustElement(a.of) === rustElement((b as typeof a).of)
    case 'tuple':
      return a.of.length === (b as typeof a).of.length && a.of.every((each, i) => same(each, (b as typeof a).of[i]!))
    case 'args':
    case 'table':
      return a.s === (b as typeof a).s
    default:
      return true
  }
}

/** Whether a string of this form can be borrowed where it is, rather than made. */
const isLent = (t: VT) => t.k === 'str' && t.f !== 'own'

const paren = (code: string) => (/^[\w.:&]+$/.test(code) || /^"([^"\\]|\\.)*"$/.test(code) ? code : `(${code})`)

/** A Rust string literal. */
export const rustString = (text: string): string =>
  // By code point, as a Rust string literal holds them.
  `"${Array.from(text)
    .map((char) => {
      if (char === '"') return '\\"'
      if (char === '\\') return '\\\\'
      if (char === '\n') return '\\n'
      if (char === '\r') return '\\r'
      if (char === '\t') return '\\t'
      const code = char.codePointAt(0)!
      if (code < 0x20 || code === 0x7f || (code >= 0x80 && code < 0xa0) || code === 0x2028 || code === 0x2029 || code === 0xfeff)
        return `\\u{${code.toString(16)}}`
      return char
    })
    .join('')}"`

let fresh = 0
const freshName = (base: string) => `${base}_${++fresh}`

/** A value moved to the form another place needs. */
export const coerce = (value: Val, to: VT, where: string): string => {
  const { code, t } = value
  if (t.k === 'none') {
    if (to.k === 'opt') return 'None'
    return refuse(where, `null where ${to.k} is needed`)
  }
  if (isEmptyList(t) && to.k === 'arr') return to.f === 'own' ? 'Vec::new()' : '&[]'
  switch (to.k) {
    case 'str':
      if (t.k !== 'str') break
      if (to.f === 'own') return t.f === 'own' ? code : t.f === 'lit' ? `String::from(${code})` : `${paren(code)}.to_string()`
      return t.f === 'own' ? `${paren(code)}.as_str()` : code
    case 'opt': {
      if (t.k === 'opt') {
        if (same(t.of, to.of)) return code
        if (t.of.k === 'str' && to.of.k === 'str')
          return to.of.f === 'own' ? `${paren(code)}.map(|v| v.to_string())` : `${paren(code)}.as_deref()`
        const v = freshName('v')
        return `${paren(code)}.map(|${v}| ${coerce({ code: v, t: t.of }, to.of, where)})`
      }
      return `Some(${coerce(value, to.of, where)})`
    }
    case 'arr': {
      if (t.k !== 'arr') break
      if (same(t, to)) return code
      if (to.f === 'ref' && t.f === 'own' && rustElement(t.of) === rustElement(to.of)) return `${paren(code)}.as_slice()`
      if (to.f === 'ref' && t.f === 'ref' && same(t.of, to.of)) return code
      const items = elements(value, where, to.f === 'ref')
      const e = freshName('e')
      const mapped = same(items.el, to.of) ? items.code : `${items.code}.map(|${e}| ${coerce({ code: e, t: items.el }, to.of, where)})`
      const made = `${mapped}.collect::<Vec<${rustElement(to.of)}>>()`
      return to.f === 'own' ? made : `${made}.as_slice()`
    }
    case 'part':
      if (t.k === 'slot') return `Part::Item(${code})`
      if (t.k === 'part') return code
      if (t.k === 'str')
        return t.f === 'lit' ? `Part::Words(Cow::Borrowed(${code}))` : `Part::Words(Cow::Owned(${coerce(value, OWN, where)}))`
      break
    case 'tuple':
      if (t.k === 'tuple' && t.of.length === to.of.length) {
        if (t.of.every((each, i) => same(each, to.of[i]!))) return code
        const names = t.of.map(() => freshName('t'))
        return `{ let (${names.join(', ')}) = ${code}; (${names.map((name, i) => coerce({ code: name, t: t.of[i]! }, to.of[i]!, where)).join(', ')}) }`
      }
      break
    default:
      if (same(t, to)) return code
  }
  return refuse(where, `a ${describe(t)} where a ${describe(to)} is needed`)
}

const describe = (t: VT): string =>
  t.k === 'opt'
    ? `${describe(t.of)} or null`
    : t.k === 'arr'
      ? `list of ${describe(t.of)}`
      : t.k === 'args' || t.k === 'table'
        ? t.s.name
        : t.k

/** A list's elements as an iterator, each in the form iterating it gives. */
const elements = (list: Val, where: string, borrow = false): { code: string; el: VT } => {
  const t = list.t
  if (t.k !== 'arr') return refuse(where, `iterates a ${describe(t)}`)
  if (isEmptyList(t)) return refuse(where, 'iterates an empty list nothing says the type of')
  // A list made in place is moved out of, so what it holds outlives it; one in a local or a field is borrowed.
  if (!borrow && t.f === 'own' && !isPlace(list.code) && t.of.k !== 'args') return { code: `${paren(list.code)}.into_iter()`, el: t.of }
  const iter = `${paren(list.code)}.iter()`
  switch (t.of.k) {
    case 'str':
      return t.of.f === 'own' ? { code: `${iter}.map(String::as_str)`, el: REF } : { code: `${iter}.copied()`, el: REF }
    case 'num':
    case 'bool':
    case 'slot':
    case 'unit':
      return { code: `${iter}.copied()`, el: t.of }
    case 'args':
      return { code: iter, el: t.of }
    case 'opt':
      if (t.of.of.k === 'str')
        return t.of.of.f === 'own'
          ? { code: `${iter}.map(Option::as_deref)`, el: { k: 'opt', of: REF } }
          : { code: `${iter}.copied()`, el: { k: 'opt', of: REF } }
      if (t.of.of.k === 'num' || t.of.of.k === 'bool') return { code: `${iter}.copied()`, el: t.of }
      break
    case 'arr':
      if (t.of.f === 'ref') return { code: `${iter}.copied()`, el: t.of }
      break
    case 'part':
      return { code: `${paren(list.code)}.into_iter()`, el: t.of }
  }
  return refuse(where, `iterates a list of ${describe(t.of)}`)
}

/** The narrowest form two values share, for the arms of a conditional. */
const noneOf = (t: VT): 'null' | 'undefined' | 'both' | undefined =>
  t.k === 'none' ? (t.which ?? 'undefined') : t.k === 'opt' ? (t.none ?? 'undefined') : undefined
const bothNone = (a: VT, b: VT) => {
  const [x, y] = [noneOf(a), noneOf(b)]
  return x === undefined ? y : y === undefined ? x : x === y ? x : 'both'
}

const unify = (a: VT, b: VT, where: string): VT => {
  if (a.k === 'none')
    return b.k === 'none' ? (a.which === b.which ? a : { k: 'none' }) : { k: 'opt', of: b.k === 'opt' ? b.of : b, none: bothNone(a, b) }
  if (b.k === 'none') return unify(b, a, where)
  if (isEmptyList(a) && b.k === 'arr') return b
  if (isEmptyList(b) && a.k === 'arr') return a
  if (a.k === 'opt' || b.k === 'opt') {
    const inner = unify(a.k === 'opt' ? a.of : a, b.k === 'opt' ? b.of : b, where)
    return { k: 'opt', of: inner, none: bothNone(a, b) }
  }
  if (a.k === 'str' && b.k === 'str') return a.f === b.f ? a : a.f === 'own' || b.f === 'own' ? OWN : REF
  if (
    (a.k === 'part' || a.k === 'slot' || a.k === 'str') &&
    (b.k === 'part' || b.k === 'slot' || b.k === 'str') &&
    (a.k !== 'str' || b.k !== 'str')
  )
    return { k: 'part' }
  if (a.k === 'arr' && b.k === 'arr') {
    const of = unify(a.of, b.of, where)
    return a.f === 'ref' && b.f === 'ref' && same(of, a.of) && same(of, b.of)
      ? a
      : { k: 'arr', of: of.k === 'str' && of.f === 'lit' ? REF : of, f: 'own' }
  }
  if (a.k === 'tuple' && b.k === 'tuple' && a.of.length === b.of.length)
    return { k: 'tuple', of: a.of.map((each, i) => unify(each, b.of[i]!, where)) }
  if (same(a, b)) return a
  return refuse(where, `one arm is a ${describe(a)} and the other a ${describe(b)}`)
}

/** `[]` where nothing says what it would hold: any list's empty one. */
const EMPTY: VT = { k: 'arr', of: { k: 'unit' }, f: 'own' }
const isEmptyList = (t: VT) => t === EMPTY

/** Whether code names a place (a local or a field), which a list can be borrowed from past the statement it is in. */
const isPlace = (code: string) => /^[\w.]+$/.test(code)

/** What makes a value true, as JavaScript reads it. */
const truthy = (value: Val, where: string): string => {
  const { code, t } = value
  switch (t.k) {
    case 'bool':
      return code
    case 'str':
      return `!${paren(code)}.is_empty()`
    case 'num':
      return `js::truthy(${code})`
    case 'none':
      return 'false'
    case 'numstr':
      return `${paren(code)}.truthy()`
    case 'opt': {
      const v = freshName('v')
      if (t.of.k === 'str') return `${paren(code)}${t.of.f === 'own' ? '.as_deref()' : ''}.is_some_and(|${v}| !${v}.is_empty())`
      const inner = truthy({ code: v, t: t.of }, where)
      return inner === 'true' ? `${paren(code)}.is_some()` : `${paren(code)}.is_some_and(|${v}| ${inner})`
    }
    case 'arr':
    case 'args':
    case 'table':
    case 'tuple':
    case 'fn':
    case 'closure':
    case 'unit':
    case 'record':
      return 'true'
    default:
      return refuse(where, `asks whether a ${describe(t)} is true`)
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// Where a function goes

export interface Unit {
  readonly node: TS.SignatureDeclaration
  /** The Rust module of its file: crate::generated::en::<area>::<file>. */
  readonly module: string
  readonly name: string
  readonly sig: Sig
  /** Paths of the words it is, where it is one. */
  readonly paths: string[]
  code?: string
  refusal?: string
}

/** A table's value a body reads: a Rust const in its file's module. */
interface Item {
  readonly module: string
  readonly name: string
  readonly code: string
}

const areaFile = (node: TS.Node) => {
  const file = relative(`${wordsPackage}/src/en`, node.getSourceFile().fileName).replace(/\.ts$/, '')
  const [area, ...rest] = file.split('/')
  return { area: area!, file: snake(rest.length === 0 ? area! : rest.join('_')) }
}

export const moduleOf = (node: TS.Node) => {
  const { area, file } = areaFile(node)
  return { area, file, path: `crate::generated::en::${ident(area)}::${ident(file)}` }
}

/** What a function is called in its file: its name, or its keys from the table it is in. */
const nameIn = (node: TS.Node): string => {
  const parent = node.parent
  if (ts.isFunctionDeclaration(node) && node.name !== undefined) return node.name.text
  if (ts.isVariableDeclaration(parent) && ts.isIdentifier(parent.name)) return parent.name.text
  if ((ts.isPropertyAssignment(parent) && parent.initializer === node) || ts.isMethodDeclaration(node)) {
    const key = keyOf((ts.isMethodDeclaration(node) ? node : (parent as TS.PropertyAssignment)).name)
    const table = (ts.isMethodDeclaration(node) ? node : parent).parent
    return ts.isObjectLiteralExpression(table) ? `${nameIn(table)}_${key}` : key
  }
  if (ts.isParenthesizedExpression(parent) || ts.isAsExpression(parent) || ts.isSatisfiesExpression(parent)) return nameIn(parent)
  return `line_${node.getSourceFile().getLineAndCharacterOfPosition(node.getStart()).line + 1}`
}

// ---------------------------------------------------------------------------------------------------------------------
// Scope

interface Binding {
  readonly code: string
  readonly t: VT
}

class Scope {
  private readonly names = new Map<TS.Symbol, Binding>()
  private readonly rust = new Set<string>()
  constructor(
    readonly parent: Scope | undefined,
    /** The function this scope is in: where a capture of an owned table's closure starts. */
    readonly fn: number,
  ) {}
  find(symbol: TS.Symbol): (Binding & { fn: number }) | undefined {
    const here = this.names.get(symbol)
    return here !== undefined ? { ...here, fn: this.fn } : this.parent?.find(symbol)
  }
  /** Binds a name, as a Rust name not used above it. */
  bind(symbol: TS.Symbol | undefined, base: string, t: VT): string {
    let name = ident(snake(base))
    while (this.taken(name)) name = `${name}_`
    this.rust.add(name)
    if (symbol !== undefined) this.names.set(symbol, { code: name, t })
    return name
  }
  alias(symbol: TS.Symbol, binding: Binding) {
    this.names.set(symbol, binding)
  }
  private taken(name: string): boolean {
    return this.rust.has(name) || (this.parent?.taken(name) ?? false)
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// The translator

export class Translator {
  readonly units = new Map<TS.Node, Unit>()
  readonly items = new Map<TS.Node, Item>()
  private readonly namesIn = new Map<string, Set<string>>()
  private fnDepth = 0
  private returns: VT[] = []

  /** A word's function: what its table's field holds, with the signature the locale's type gives it. */
  word(node: TS.SignatureDeclaration, sig: Sig, path: string): Unit {
    const known = this.units.get(node)
    if (known !== undefined) {
      if (signature(known.sig) !== signature(sig)) refuse(path, `is also ${known.paths[0] ?? known.name}, whose signature differs`)
      known.paths.push(path)
      return known
    }
    return this.unit(node, sig, [path])
  }

  private unit(node: TS.SignatureDeclaration, sig: Sig, paths: string[]): Unit {
    const { path } = moduleOf(node)
    const taken = this.namesIn.get(path) ?? new Set()
    this.namesIn.set(path, taken)
    let name = ident(snake(nameIn(node)))
    while (taken.has(name)) name = `${name}_`
    taken.add(name)
    const unit: Unit = { node, module: path, name, sig, paths }
    this.units.set(node, unit)
    return unit
  }

  /** A helper a body calls: its own signature. */
  private helper(node: TS.SignatureDeclaration, where: string): Unit {
    const known = this.units.get(node)
    if (known !== undefined) return known
    const signatureOf = checker.getSignatureFromDeclaration(node)
    if (signatureOf === undefined) return refuse(where, 'calls a function with no signature')
    return this.unit(node, sigOf(signatureOf, `${nameIn(node)}`, where), [])
  }

  /** Writes every unit's body, and the helpers they call, until none is left. */
  translateAll() {
    for (let done = 0; ;) {
      const pending = [...this.units.values()].filter((unit) => unit.code === undefined && unit.refusal === undefined)
      if (pending.length === 0) return
      for (const unit of pending) {
        try {
          unit.code = this.translate(unit)
        } catch (error) {
          if (!(error instanceof Refusal)) throw error
          unit.refusal = error.message
        }
        done++
      }
    }
  }

  private translate(unit: Unit): string {
    fresh = 0
    const where = unit.paths[0] ?? `${unit.module}::${unit.name}`
    const node = unit.node
    const scope = new Scope(undefined, ++this.fnDepth)
    const lines: string[] = []
    const params = unit.sig.params.map((param, i) => this.param(scope, node.parameters[i], param, i, lines, where))
    const ret = owned(unit.sig.ret)
    this.returns.push(ret)
    try {
      const body = this.body(node, scope, ret, where, lines)
      const generics = ''
      return `pub(crate) fn ${unit.name}${generics}(${params.join(', ')}) -> ${rustType(ret)} {\n${body}\n}`
    } finally {
      this.returns.pop()
    }
  }

  /** A parameter in a signature, and the lines that destructure it or fill its default. */
  private param(
    scope: Scope,
    declaration: TS.ParameterDeclaration | undefined,
    param: Param,
    i: number,
    lines: string[],
    where: string,
  ): string {
    const t = lent(param.rt)
    if (declaration === undefined) return `_${ident(snake(param.name))}: ${rustType(t)}`
    if (declaration.dotDotDotToken) refuse(where, 'a rest parameter')
    const binding = declaration.name
    if (ts.isIdentifier(binding)) {
      const symbol = symbolOf(binding)
      if (declaration.initializer !== undefined) {
        const raw = scope.bind(undefined, `${binding.text}_given`, t)
        if (t.k !== 'opt') return refuse(where, `${binding.text} has a default but isn't optional`)
        const fallback = this.tx(declaration.initializer, scope, where)
        const inner = unify(t.of, fallback.t, where)
        const name = scope.bind(symbol, binding.text, inner)
        lines.push(
          `let ${name} = match ${raw} { Some(v) => ${coerce({ code: 'v', t: t.of }, inner, where)}, None => ${coerce(fallback, inner, where)} };`,
        )
        return `${raw}: ${rustType(t)}`
      }
      const name = scope.bind(symbol, binding.text, t)
      return `${name}: ${rustType(t)}`
    }
    const name = scope.bind(undefined, param.name.startsWith('arg') ? `arg${i}` : param.name, t)
    this.destructure(binding, { code: name, t }, scope, lines, where)
    return `${name}: ${rustType(t)}`
  }

  /** `{ a, b = 1, c: d }` or `[first, ...rest]` of a value: a `let` for each. */
  private destructure(pattern: TS.BindingName, value: Val, scope: Scope, lines: string[], where: string) {
    if (ts.isIdentifier(pattern)) {
      const name = scope.bind(symbolOf(pattern), pattern.text, value.t)
      lines.push(`let ${name} = ${value.code};`)
      return
    }
    if (ts.isObjectBindingPattern(pattern)) {
      let t = value.t
      if (t.k === 'opt') return refuse(where, 'destructures what may be null')
      for (const element of pattern.elements) {
        if (element.dotDotDotToken) refuse(where, 'a rest in an object pattern')
        const key = element.propertyName === undefined ? (element.name as TS.Identifier).text : keyOf(element.propertyName)
        const field = this.field({ code: value.code, t }, key, where)
        if (element.initializer !== undefined) {
          if (field.t.k !== 'opt') refuse(where, `${key} has a default but is always there`)
          const fallback = this.tx(element.initializer, scope, where)
          const inner = unify((field.t as { of: VT }).of, fallback.t, where)
          const filled = {
            code: `match ${field.code} { Some(v) => ${coerce({ code: 'v', t: (field.t as { of: VT }).of }, inner, where)}, None => ${coerce(fallback, inner, where)} }`,
            t: inner,
          }
          this.destructure(element.name, filled, scope, lines, where)
        } else this.destructure(element.name, field, scope, lines, where)
      }
      return
    }
    // An array pattern: its elements by index, and the rest as a slice.
    for (const [i, element] of pattern.elements.entries()) {
      if (ts.isOmittedExpression(element)) continue
      if (element.dotDotDotToken) {
        this.destructure(
          element.name,
          { code: `js::rest(${coerceToSlice(value, where)}, ${i})`, t: sliceOf(value.t, where) },
          scope,
          lines,
          where,
        )
        continue
      }
      const el = elementOf(value, i, where)
      if (element.initializer !== undefined) refuse(where, 'a default in an array pattern')
      this.destructure(element.name, el, scope, lines, where)
    }
  }

  /** A function's body: an expression, or statements that return one. */
  private body(node: TS.SignatureDeclaration, scope: Scope, ret: VT, where: string, lines: string[]): string {
    const body = (node as TS.FunctionLikeDeclaration).body
    if (body === undefined) return refuse(where, 'has no body')
    if (!ts.isBlock(body)) {
      const value = this.tx(body, scope, where, ret)
      return [...lines, coerce(value, ret, where)].map((line) => `    ${line}`).join('\n')
    }
    const statements = this.statements(body.statements, scope, where)
    const last = body.statements[body.statements.length - 1]
    const ends = last !== undefined && (ts.isReturnStatement(last) || ts.isThrowStatement(last))
    // TypeScript knows a switch over every case returns; Rust wants a value after it all the same.
    return [...lines, ...statements, ...(ends ? [] : ['#[allow(unreachable_code)]', 'Default::default()'])]
      .map((line) => `    ${line}`)
      .join('\n')
  }

  private statements(statements: readonly TS.Statement[], scope: Scope, where: string): string[] {
    return statements.flatMap((statement) => this.statement(statement, scope, where))
  }

  private statement(statement: TS.Statement, scope: Scope, where: string): string[] {
    const ret = this.returns[this.returns.length - 1]!
    if (ts.isReturnStatement(statement)) {
      if (statement.expression === undefined) return [`return ${coerce({ code: 'None', t: { k: 'none' } }, ret, where)};`]
      return [`return ${coerce(this.tx(statement.expression, scope, where, ret), ret, where)};`]
    }
    if (ts.isVariableStatement(statement)) {
      if (!(statement.declarationList.flags & ts.NodeFlags.Const)) refuse(where, 'a `let`, which a sentence shouldn’t need')
      const lines: string[] = []
      for (const declaration of statement.declarationList.declarations) {
        if (declaration.initializer === undefined) refuse(where, 'a const without a value')
        const init = declaration.initializer!
        if (ts.isIdentifier(declaration.name) && (ts.isArrowFunction(init) || ts.isFunctionExpression(init))) {
          lines.push(...this.closure(declaration.name, init, scope, where))
          continue
        }
        const value = this.tx(init, scope, where)
        if (ts.isIdentifier(declaration.name)) {
          const name = scope.bind(symbolOf(declaration.name), declaration.name.text, value.t)
          lines.push(`let ${name} = ${value.code};`)
        } else if (isPlace(value.code)) {
          this.destructure(declaration.name, value, scope, lines, where)
        } else {
          const name = scope.bind(undefined, 'whole', value.t)
          lines.push(`let ${name} = ${value.code};`)
          this.destructure(declaration.name, { code: name, t: value.t }, scope, lines, where)
        }
      }
      return lines
    }
    if (ts.isIfStatement(statement)) {
      const condition = truthy(this.tx(statement.expression, scope, where), where)
      const then = this.block(statement.thenStatement, scope, where)
      if (statement.elseStatement === undefined) return [`if ${condition} {`, ...then, '}']
      const otherwise = this.block(statement.elseStatement, scope, where)
      return [`if ${condition} {`, ...then, '} else {', ...otherwise, '}']
    }
    if (ts.isBlock(statement)) return ['{', ...this.block(statement, scope, where), '}']
    if (ts.isSwitchStatement(statement)) return this.switch(statement, scope, where)
    if (ts.isBreakStatement(statement)) return refuse(where, 'a break outside the end of a case')
    return refuse(where, `a ${ts.SyntaxKind[statement.kind]}`)
  }

  private block(statement: TS.Statement, scope: Scope, where: string): string[] {
    const inner = new Scope(scope, scope.fn)
    const statements = ts.isBlock(statement) ? statement.statements : [statement]
    return this.statements(statements, inner, where).map((line) => `    ${line}`)
  }

  /** A switch as a chain of ifs: each case its tests, falling through only where a case is empty. */
  private switch(statement: TS.SwitchStatement, scope: Scope, where: string): string[] {
    const subject = this.tx(statement.expression, scope, where)
    const name = scope.bind(undefined, 'subject', subject.t)
    const lines = [`let ${name} = ${subject.code};`]
    let tests: string[] = []
    let first = true
    let fallback: string[] | undefined
    for (const clause of statement.caseBlock.clauses) {
      if (ts.isCaseClause(clause)) {
        const test = this.equal({ code: name, t: subject.t }, this.tx(clause.expression, scope, where), where)
        tests.push(test)
      }
      if (clause.statements.length === 0) {
        if (ts.isDefaultClause(clause)) refuse(where, 'a default that falls through')
        continue
      }
      let body = [...clause.statements]
      const last = body[body.length - 1]!
      if (ts.isBreakStatement(last)) body = body.slice(0, -1)
      else if (!(ts.isReturnStatement(last) || ts.isThrowStatement(last) || (ts.isBlock(last) && endsInReturn(last))))
        refuse(where, 'a case that falls through')
      const inner = new Scope(scope, scope.fn)
      const translated = this.statements(body.length === 1 && ts.isBlock(body[0]!) ? body[0].statements : body, inner, where).map(
        (line) => `    ${line}`,
      )
      if (ts.isDefaultClause(clause)) {
        if (tests.length > 0) refuse(where, 'a default sharing its body with cases')
        fallback = translated
        continue
      }
      lines.push(`${first ? 'if' : '} else if'} ${tests.join(' || ')} {`, ...translated)
      first = false
      tests = []
    }
    if (fallback !== undefined) lines.push(...(first ? ['{', ...fallback, '}'] : ['} else {', ...fallback, '}']))
    else if (!first) lines.push('}')
    return lines
  }

  /** `const say = (what: string) => …` in a body: a Rust closure over what it reads around it. */
  private closure(name: TS.Identifier, fn: TS.ArrowFunction | TS.FunctionExpression, scope: Scope, where: string): string[] {
    const signatureOf = checker.getSignatureFromDeclaration(fn)!
    const sig = sigOf(signatureOf, name.text, where)
    if (sig.slots.length > 0) refuse(where, 'a generic closure')
    const inner = new Scope(scope, scope.fn)
    const lines: string[] = []
    const params = sig.params.map((param, i) => this.param(inner, fn.parameters[i], param, i, lines, where))
    const ret = owned(sig.ret)
    this.returns.push(ret)
    try {
      const body = this.body(fn, inner, ret, where, lines)
      const rustName = scope.bind(symbolOf(name), name.text, { k: 'closure', params: sig.params.map((param) => lent(param.rt)), ret })
      return [`let ${rustName} = |${params.join(', ')}| -> ${rustType(ret)} {`, body, '};']
    } finally {
      this.returns.pop()
    }
  }

  // -------------------------------------------------------------------------------------------------------------------
  // Expressions

  /** An expression as Rust, in the form it is made in; `want`, where known, shapes literals that could be several. */
  tx(node: TS.Expression, scope: Scope, where: string, want?: VT): Val {
    if (ts.isParenthesizedExpression(node) || ts.isAsExpression(node) || ts.isSatisfiesExpression(node) || ts.isNonNullExpression(node)) {
      const inner = this.tx(node.expression, scope, where, want)
      if (ts.isNonNullExpression(node) && inner.t.k === 'opt') return this.unwrap(inner)
      return { code: inner.code.startsWith('(') ? inner.code : paren(inner.code), t: inner.t }
    }
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return { code: rustString(node.text), t: LIT }
    if (ts.isNumericLiteral(node)) return { code: numberLiteral(Number(node.text)), t: NUM }
    if (node.kind === ts.SyntaxKind.TrueKeyword) return { code: 'true', t: BOOL }
    if (node.kind === ts.SyntaxKind.FalseKeyword) return { code: 'false', t: BOOL }
    if (node.kind === ts.SyntaxKind.NullKeyword) return { code: 'None', t: { k: 'none' } }
    if (ts.isTemplateExpression(node)) return this.template(node, scope, where)
    if (ts.isIdentifier(node)) return this.identifier(node, scope, where)
    if (ts.isPropertyAccessExpression(node)) return this.property(node, scope, where)
    if (ts.isElementAccessExpression(node)) return this.element(node, scope, where)
    if (ts.isCallExpression(node)) return this.call(node, scope, where)
    if (ts.isConditionalExpression(node)) {
      const condition = truthy(this.tx(node.condition, scope, where), where)
      const yes = this.tx(node.whenTrue, scope, where, want)
      const no = this.tx(node.whenFalse, scope, where, want)
      // A list's or a string's form is the arms' own: a wanted one could only borrow what an arm made.
      const t = want !== undefined && want.k !== 'str' && want.k !== 'arr' ? want : unify(yes.t, no.t, where)
      return { code: `if ${condition} { ${coerce(yes, t, where)} } else { ${coerce(no, t, where)} }`, t }
    }
    if (ts.isBinaryExpression(node)) return this.binary(node, scope, where, want)
    if (ts.isPrefixUnaryExpression(node)) {
      const operand = this.tx(node.operand, scope, where)
      if (node.operator === ts.SyntaxKind.ExclamationToken) return { code: `!${paren(truthy(operand, where))}`, t: BOOL }
      if (node.operator === ts.SyntaxKind.MinusToken && operand.t.k === 'num') return { code: `-${paren(operand.code)}`, t: NUM }
      return refuse(where, `the prefix ${ts.tokenToString(node.operator)}`)
    }
    if (ts.isArrayLiteralExpression(node)) return this.array(node, scope, where, want)
    if (ts.isObjectLiteralExpression(node)) {
      if (want?.k === 'table') return this.table(node, want.s, scope, where)
      if (want?.k === 'args') return this.args(node, want.s, scope, where)
      return refuse(where, 'an object where nothing says what it is')
    }
    if (ts.isNewExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === 'Set' && node.arguments?.length === 1) {
      // A set made to drop repeats, then spread back to a list: the list without them, first ones kept.
      const items = elements(this.tx(node.arguments[0]!, scope, where), where)
      return { code: `js::unique(${items.code})`, t: { k: 'arr', of: items.el, f: 'own' } }
    }
    if (ts.isArrowFunction(node) || ts.isFunctionExpression(node)) return refuse(where, 'a function as a value')
    if (ts.isRegularExpressionLiteral(node)) return refuse(where, 'a regular expression on its own')
    return refuse(where, `a ${ts.SyntaxKind[node.kind]}`)
  }

  /** `{ name }`: the value of the name, not the property TypeScript's symbol at it is. */
  private shorthand(property: TS.ShorthandPropertyAssignment, scope: Scope, where: string): Val {
    const symbol = checker.getShorthandAssignmentValueSymbol(property)
    const bound = symbol === undefined ? undefined : scope.find(symbol)
    if (bound !== undefined) return { code: bound.code, t: bound.t }
    return this.moduleValue(property.name, where)
  }

  /** A value written in a table: an expression, or a shorthand's name. */
  private valueIn(node: TS.Node, scope: Scope, where: string, want?: VT): Val {
    if (ts.isShorthandPropertyAssignment(node)) return this.shorthand(node, scope, where)
    return this.tx(node as TS.Expression, scope, where, want)
  }

  private unwrap(value: Val): Val {
    if (value.t.k !== 'opt') return value
    const inner = value.t.of
    const defaults = inner.k === 'str' || inner.k === 'num' || inner.k === 'bool' || inner.k === 'arr' || inner.k === 'unit'
    return { code: `${paren(value.code)}.${defaults ? 'unwrap_or_default()' : 'unwrap()'}`, t: inner }
  }

  /** A value TypeScript has narrowed here past null: unwrapped, as the narrowing proves it is there. */
  private narrowed(value: Val, node: TS.Node): Val {
    const type = checker.getTypeAtLocation(node)
    if (value.t.k !== 'opt') return this.narrowedKind(value, type)
    // `T | false` is an Option too, its `false` the None: it is still there unless TypeScript has taken it out.
    const nullable = (t: TS.Type): boolean =>
      (t.flags & (ts.TypeFlags.Null | ts.TypeFlags.Undefined | ts.TypeFlags.Void | ts.TypeFlags.BooleanLike)) !== 0 ||
      (t.isUnion() && t.types.some(nullable))
    const present = nullable(type) ? value : this.unwrap(value)
    return this.narrowedKind(present, type)
  }

  /** A number or a word, read where TypeScript knows which. */
  private narrowedKind(value: Val, type: TS.Type): Val {
    if (value.t.k !== 'numstr') return value
    const kinds = type.isUnion() ? type.types : [type]
    if (kinds.every((each) => each.flags & ts.TypeFlags.NumberLike)) return { code: `${paren(value.code)}.num()`, t: NUM }
    if (kinds.every((each) => each.flags & ts.TypeFlags.StringLike)) return { code: `${paren(value.code)}.text()`, t: REF }
    return value
  }

  private identifier(node: TS.Identifier, scope: Scope, where: string): Val {
    if (node.text === 'undefined') return { code: 'None', t: { k: 'none' } }
    const symbol = symbolOf(node)
    if (symbol === undefined) return refuse(where, `${node.text} is nothing TypeScript knows`)
    const bound = scope.find(symbol)
    if (bound !== undefined) return this.narrowed({ code: bound.code, t: bound.t }, node)
    return this.moduleValue(node, where)
  }

  /** A name or table the body reads from its module: a string inlined, a list a const, a function a helper. */
  private moduleValue(node: TS.Expression, where: string): Val {
    const value = staticOf(node)
    if (value.kind === 'fn') return refuse(where, `${node.getText()} is a function read as a value`)
    if (value.kind === 'object') return refuse(where, `${node.getText()} is a table read whole`)
    const origin = value.node
    if (ts.isStringLiteral(origin) || ts.isNoSubstitutionTemplateLiteral(origin)) return { code: rustString(origin.text), t: LIT }
    if (ts.isNumericLiteral(origin)) return { code: numberLiteral(Number(origin.text)), t: NUM }
    if (ts.isArrayLiteralExpression(origin) || (ts.isNewExpression(origin) && origin.expression.getText() === 'Set')) {
      const list = ts.isArrayLiteralExpression(origin) ? origin : origin.arguments?.[0]
      const strings = list !== undefined ? staticStrings(list) : undefined
      if (strings === undefined) return refuse(where, `${node.getText()} is a list of more than strings`)
      const item = this.item(
        origin,
        `const ${constName(node.getText())}: &[&str] = &[${strings.map(rustString).join(', ')}];`,
        constName(node.getText()),
      )
      return { code: item, t: { k: 'arr', of: LIT, f: 'ref' } }
    }
    return refuse(where, `${node.getText()} is a ${ts.SyntaxKind[origin.kind]} the generator doesn’t read`)
  }

  private item(node: TS.Node, code: string, name: string): string {
    const { path } = moduleOf(node)
    const known = this.items.get(node)
    if (known !== undefined) return `${known.module}::${known.name}`
    this.items.set(node, { module: path, name, code })
    return `${path}::${name}`
  }

  private template(node: TS.TemplateExpression, scope: Scope, where: string): Val {
    let format = escapeFormat(node.head.text)
    const args: string[] = []
    for (const span of node.templateSpans) {
      format += '{}'
      args.push(this.span(span.expression, scope, where))
      format += escapeFormat(span.literal.text)
    }
    return { code: `format!(${rustString(format)}, ${args.join(', ')})`, t: OWN }
  }

  /** A value as a template says it. */
  private display(value: Val, where: string): string {
    switch (value.t.k) {
      case 'str':
      case 'bool':
        return value.code
      case 'num':
        return `js::Num(${value.code})`
      case 'numstr':
        return value.code
      case 'none':
        return rustString(value.t.which ?? 'undefined')
      case 'opt': {
        // JavaScript says what is missing as null or undefined; so does this.
        const none = value.t.none ?? 'undefined'
        if (none === 'both') return refuse(where, 'says what may be null or undefined, which Rust can’t tell apart')
        const v = freshName('v')
        return `js::Shown(${paren(value.code)}.map(|${v}| ${this.display({ code: v, t: value.t.of }, where)}), ${rustString(none)})`
      }
      default:
        return refuse(where, `says a ${describe(value.t)} in a sentence`)
    }
  }

  /** A template's span: as \`display\` says it, or each arm of a conditional said its own way where they differ. */
  private span(node: TS.Expression, scope: Scope, where: string): string {
    const inner = skipParens(node)
    if (ts.isConditionalExpression(inner)) {
      const yes = this.tx(inner.whenTrue, scope, where)
      const no = this.tx(inner.whenFalse, scope, where)
      if (yes.t.k !== no.t.k && !(yes.t.k === 'none' || no.t.k === 'none')) {
        const condition = truthy(this.tx(inner.condition, scope, where), where)
        return `if ${condition} { ${this.spanString(inner.whenTrue, scope, where)} } else { ${this.spanString(inner.whenFalse, scope, where)} }`
      }
    }
    return this.display(this.tx(node, scope, where), where)
  }

  private spanString(node: TS.Expression, scope: Scope, where: string): string {
    return `format!("{}", ${this.span(node, scope, where)})`
  }

  private property(node: TS.PropertyAccessExpression, scope: Scope, where: string): Val {
    const name = node.name.text
    // A table in the module the body reads a word of: the word, or the sentence to call.
    const fixed = staticOf(node)
    if (fixed.kind === 'other' && (ts.isStringLiteral(fixed.node) || ts.isNoSubstitutionTemplateLiteral(fixed.node)))
      return { code: rustString(fixed.node.text), t: LIT }
    if (ts.isIdentifier(node.expression) && node.expression.text === 'Math') return refuse(where, `Math.${name} read as a value`)
    const object = this.tx(node.expression, scope, where)
    if (node.questionDotToken !== undefined) {
      if (object.t.k !== 'opt') return this.field(object, name, where)
      const v = freshName('v')
      const inner = this.field({ code: v, t: object.t.of }, name, where)
      return inner.t.k === 'opt'
        ? { code: `${paren(object.code)}.and_then(|${v}| ${inner.code})`, t: inner.t }
        : { code: `${paren(object.code)}.map(|${v}| ${inner.code})`, t: { k: 'opt', of: inner.t } }
    }
    return this.narrowed(this.field(object, name, where), node)
  }

  /** A field of a value, or a string's or list's length. */
  private field(object: Val, name: string, where: string): Val {
    const { code, t } = object
    if (name === 'length') {
      if (t.k === 'str') return { code: `js::length(${coerce(object, REF, where)})`, t: NUM }
      if (t.k === 'arr') return { code: `(${paren(code)}.len() as f64)`, t: NUM }
    }
    if (t.k === 'args') {
      const field = t.s.fields.find((each) => each.key === name)
      if (field === undefined) return refuse(where, `${t.s.name} has no ${name}`)
      const vt = argFieldVT(field.rt)
      return { code: vt.k === 'args' ? `&${code}.${field.name}` : `${code}.${field.name}`, t: vt }
    }
    if (t.k === 'table') {
      const field = t.s.fields.find((each) => each.key === name)
      if (field === undefined) return refuse(where, `${t.s.name} has no ${name}`)
      return { code: `${paren(code)}.${field.name}.clone()`, t: owned(field.rt) }
    }
    if (t.k === 'record') {
      const field = t.fields.get(name)
      return field ?? refuse(where, `reads ${name}, which its closure didn't capture`)
    }
    if (t.k === 'opt') return refuse(where, `reads ${name} of what may be null`)
    return refuse(where, `reads ${name} of a ${describe(t)}`)
  }

  private element(node: TS.ElementAccessExpression, scope: Scope, where: string): Val {
    const index = node.argumentExpression
    // A table of words by key in the module, or written in place: a match on the key.
    const tableNode = ts.isObjectLiteralExpression(skipParens(node.expression)) ? skipParens(node.expression) : staticNode(node.expression)
    if (tableNode !== undefined && ts.isObjectLiteralExpression(tableNode)) {
      const key = this.tx(index, scope, where)
      const arms: [string, Val][] = []
      for (const property of tableNode.properties) {
        if (ts.isPropertyAssignment(property)) arms.push([keyOf(property.name), this.tx(property.initializer, scope, where)])
        else if (ts.isShorthandPropertyAssignment(property)) arms.push([property.name.text, this.shorthand(property, scope, where)])
        else return refuse(where, 'a table by key with more than keys and values')
      }
      if (arms.length === 0) return refuse(where, 'an empty table by key')
      let t = arms.reduce<VT>((acc, [, value]) => unify(acc, value.t, where), arms[0]![1].t)
      const keyCode =
        key.t.k === 'str'
          ? coerce(key, REF, where)
          : key.t.k === 'opt' && key.t.of.k === 'str'
            ? coerce(key, { k: 'opt', of: REF }, where)
            : refuse(where, 'looks up a table by what isn’t a string')
      const optKey = key.t.k === 'opt'
      // A key the table hasn't: undefined in JavaScript, nothing here.
      const fallbackT: VT = t.k === 'opt' ? t : { k: 'opt', of: t }
      const exhaustive =
        !optKey &&
        this.covers(
          index,
          arms.map(([k]) => k),
        )
      if (!exhaustive) t = fallbackT
      const lines = arms.map(([k, value]) => `${optKey ? `Some(${rustString(k)})` : rustString(k)} => ${coerce(value, t, where)},`)
      // Where the key's type rules the rest out, one a newer workspace sends all the same says nothing, never stopping
      // the window: JavaScript would say "undefined".
      lines.push(`_ => ${exhaustive ? 'Default::default()' : 'None'},`)
      return { code: `match ${keyCode} { ${lines.join(' ')} }`, t }
    }
    const object = this.tx(node.expression, scope, where)
    const at = this.tx(index, scope, where)
    if (object.t.k === 'tuple' && ts.isNumericLiteral(index)) {
      const i = Number(index.text)
      const t = object.t.of[i]
      if (t === undefined) return refuse(where, `reads past a tuple's end`)
      return { code: `${paren(object.code)}.${i}`, t }
    }
    if (object.t.k === 'arr' && at.t.k === 'num') return this.narrowed(elementAt(object, at.code, where), node)
    return refuse(where, `indexes a ${describe(object.t)} by a ${describe(at.t)}`)
  }

  /** Whether a key's type is exactly the table's keys, so a lookup always finds one. */
  private covers(index: TS.Expression, keys: readonly string[]): boolean {
    const type = checker.getTypeAtLocation(index)
    const literals = type.isUnion() ? type.types : [type]
    return literals.every((each) => each.isStringLiteral() && keys.includes(each.value))
  }

  private binary(node: TS.BinaryExpression, scope: Scope, where: string, want?: VT): Val {
    const op = node.operatorToken.kind
    const K = ts.SyntaxKind
    if (op === K.AmpersandAmpersandToken || op === K.BarBarToken || op === K.QuestionQuestionToken)
      return this.logical(node, scope, where, want)
    if (op === K.InKeyword) {
      // `'to' in change`: whether an object a caller passed has the field, which is an optional one's being there.
      const object = this.tx(node.right, scope, where)
      if (!ts.isStringLiteral(node.left) || object.t.k !== 'args') return refuse(where, '`in` of what isn’t a key and an object')
      const key = node.left.text
      const field = object.t.s.fields.find((each) => each.key === key)
      if (field === undefined) return { code: 'false', t: BOOL }
      return { code: field.rt.k === 'opt' ? `${paren(object.code)}.${field.name}.is_some()` : 'true', t: BOOL }
    }
    const left = this.tx(node.left, scope, where)
    const right = this.tx(node.right, scope, where)
    switch (op) {
      case K.EqualsEqualsEqualsToken:
      case K.EqualsEqualsToken:
        return { code: this.equal(left, right, where), t: BOOL }
      case K.ExclamationEqualsEqualsToken:
      case K.ExclamationEqualsToken:
        return { code: `!${paren(this.equal(left, right, where))}`, t: BOOL }
      case K.LessThanToken:
      case K.LessThanEqualsToken:
      case K.GreaterThanToken:
      case K.GreaterThanEqualsToken:
        if (left.t.k === 'num' && right.t.k === 'num')
          return { code: `${paren(left.code)} ${ts.tokenToString(op)} ${paren(right.code)}`, t: BOOL }
        return refuse(where, `compares a ${describe(left.t)} with a ${describe(right.t)}`)
      case K.PlusToken:
        if (left.t.k === 'num' && right.t.k === 'num') return { code: `${paren(left.code)} + ${paren(right.code)}`, t: NUM }
        if (left.t.k === 'str' || right.t.k === 'str')
          return { code: `format!("{}{}", ${this.display(left, where)}, ${this.display(right, where)})`, t: OWN }
        return refuse(where, `adds a ${describe(left.t)} to a ${describe(right.t)}`)
      case K.MinusToken:
      case K.AsteriskToken:
      case K.SlashToken:
      case K.PercentToken:
        if (left.t.k === 'num' && right.t.k === 'num')
          return { code: `${paren(left.code)} ${ts.tokenToString(op)} ${paren(right.code)}`, t: NUM }
        return refuse(where, `does arithmetic on a ${describe(left.t)}`)
      case K.AsteriskAsteriskToken:
        if (left.t.k === 'num' && right.t.k === 'num') return { code: `f64::powf(${left.code}, ${right.code})`, t: NUM }
        return refuse(where, 'raises what isn’t a number')
    }
    return refuse(where, `the operator ${ts.tokenToString(op)}`)
  }

  /**
   * `a === b` between two values, null among them. Strictly, null isn't undefined, but an `Option` holds them as one
   * `None`: the words never tell the two apart, so `=== null` and `== null` are the same here.
   */
  equal(left: Val, right: Val, where: string): string {
    if (right.t.k === 'none' || left.t.k === 'none') {
      const value = right.t.k === 'none' ? left : right
      if (value.t.k !== 'opt') return 'false'
      return `${paren(value.code)}.is_none()`
    }
    const lo = left.t.k === 'opt' ? left.t.of : left.t
    const ro = right.t.k === 'opt' ? right.t.of : right.t
    if (lo.k === 'str' && ro.k === 'str') {
      if (left.t.k === 'opt' || right.t.k === 'opt') {
        const l = left.t.k === 'opt' ? coerce(left, { k: 'opt', of: REF }, where) : `Some(${coerce(left, REF, where)})`
        const r = right.t.k === 'opt' ? coerce(right, { k: 'opt', of: REF }, where) : `Some(${coerce(right, REF, where)})`
        return `${l} == ${r}`
      }
      return `${coerce(left, REF, where)} == ${coerce(right, REF, where)}`
    }
    if ((lo.k === 'num' && ro.k === 'num') || (lo.k === 'bool' && ro.k === 'bool')) {
      if (left.t.k === 'opt' || right.t.k === 'opt') {
        const l = left.t.k === 'opt' ? left.code : `Some(${left.code})`
        const r = right.t.k === 'opt' ? right.code : `Some(${right.code})`
        return `${l} == ${r}`
      }
      return `${paren(left.code)} == ${paren(right.code)}`
    }
    if (lo.k === 'numstr' || ro.k === 'numstr') {
      const as = (value: Val, inner: VT) => {
        const made =
          inner.k === 'numstr'
            ? 'v'
            : inner.k === 'num'
              ? 'NumOrStr::Num(v)'
              : inner.k === 'str'
                ? 'NumOrStr::Str(v)'
                : refuse(where, `compares a number or word with a ${describe(inner)}`)
        if (value.t.k === 'opt')
          return made === 'v'
            ? value.code
            : `${paren(inner.k === 'str' ? coerce(value, { k: 'opt', of: REF }, where) : value.code)}.map(|v| ${made})`
        return `Some(${made.replace('v', inner.k === 'str' ? coerce(value, REF, where) : value.code)})`
      }
      return `${as(left, lo)} == ${as(right, ro)}`
    }
    return refuse(where, `compares a ${describe(left.t)} with a ${describe(right.t)}`)
  }

  private logical(node: TS.BinaryExpression, scope: Scope, where: string, want?: VT): Val {
    const K = ts.SyntaxKind
    const op = node.operatorToken.kind
    const left = this.tx(node.left, scope, where)
    const right = this.tx(node.right, scope, where, want)
    if (op === K.QuestionQuestionToken) {
      if (left.t.k !== 'opt' && left.t.k !== 'none') return left
      if (left.t.k === 'none') return right
      const t = unify(left.t.of, right.t, where)
      const v = freshName('v')
      return {
        code: `match ${left.code} { Some(${v}) => ${coerce({ code: v, t: left.t.of }, t, where)}, None => ${coerce(right, t, where)} }`,
        t,
      }
    }
    if (op === K.AmpersandAmpersandToken) {
      if (left.t.k === 'bool' && right.t.k === 'bool') return { code: `${paren(left.code)} && ${paren(right.code)}`, t: BOOL }
      if (right.t.k === 'bool') return { code: `${paren(truthy(left, where))} && ${paren(right.code)}`, t: BOOL }
      // `held > 0 && word`: the word where it holds, else nothing (false, which a list's filter drops).
      if (left.t.k === 'bool') {
        const t: VT = right.t.k === 'opt' ? right.t : { k: 'opt', of: right.t }
        return { code: `if ${left.code} { ${coerce(right, t, where)} } else { None }`, t }
      }
      return refuse(where, `a ${describe(left.t)} && a ${describe(right.t)}`)
    }
    // `a || b`: a where it is true, else b.
    if (left.t.k === 'bool' && right.t.k === 'bool') return { code: `${paren(left.code)} || ${paren(right.code)}`, t: BOOL }
    if (right.t.k === 'bool') return { code: `${paren(truthy(left, where))} || ${paren(right.code)}`, t: BOOL }
    const leftInner = left.t.k === 'opt' ? left.t.of : left.t
    const t = unify(leftInner, right.t, where)
    const v = freshName('v')
    if (left.t.k === 'opt') {
      const test = truthy({ code: v, t: left.t.of }, where)
      return {
        code: `match ${left.code} { Some(${v}) if ${test} => ${coerce({ code: v, t: left.t.of }, t, where)}, _ => ${coerce(right, t, where)} }`,
        t,
      }
    }
    return {
      code: `{ let ${v} = ${left.code}; if ${truthy({ code: v, t: left.t }, where)} { ${coerce({ code: v, t: left.t }, t, where)} } else { ${coerce(right, t, where)} } }`,
      t,
    }
  }

  private array(node: TS.ArrayLiteralExpression, scope: Scope, where: string, want?: VT): Val {
    const parts: { spread: boolean; value: Val; el: VT }[] = node.elements.map((element) => {
      if (ts.isSpreadElement(element)) {
        const value = this.tx(element.expression, scope, where, want?.k === 'arr' ? { k: 'arr', of: want.of, f: 'own' } : undefined)
        if (value.t.k !== 'arr') return refuse(where, `spreads a ${describe(value.t)}`)
        return {
          spread: true,
          value,
          el: value.t.of.k === 'str' && value.t.of.f === 'own' ? OWN : value.t.of.k === 'str' ? REF : value.t.of,
        }
      }
      const value = this.tx(element, scope, where, want?.k === 'arr' ? want.of : undefined)
      return { spread: false, value, el: value.t }
    })
    if (want?.k === 'tuple') {
      if (parts.some((part) => part.spread) || parts.length !== want.of.length) return refuse(where, 'a tuple of another length')
      return { code: `(${parts.map((part, i) => coerce(part.value, want.of[i]!, where)).join(', ')})`, t: want }
    }
    let el: VT | undefined = want?.k === 'arr' ? want.of : undefined
    // `[]`: whatever list it meets, made empty there.
    if (parts.length === 0) return { code: 'Vec::new()', t: EMPTY }
    if (el === undefined || el.k === 'str') {
      const known = parts.filter((part) => !(part.spread && isEmptyList(part.value.t)))
      if (known.length === 0) return { code: 'Vec::new()', t: EMPTY }
      el = known.map((part) => part.el).reduce((acc, each) => unify(acc, each, where))
      if (el.k === 'str' && el.f === 'lit') el = REF
    }
    if (el.k === 'str' && want?.k === 'arr' && want.of.k === 'str' && want.of.f === 'own') el = OWN
    const t: VT = { k: 'arr', of: el, f: 'own' }
    // A piece of a sentence that may be false or null is drawn as nothing: it is left out.
    const maybe = (part: { value: Val }) => el!.k === 'part' && (part.value.t.k === 'opt' || part.value.t.k === 'none')
    if (parts.every((part) => !part.spread && !maybe(part)))
      return { code: `vec![${parts.map((part) => coerce(part.value, el!, where)).join(', ')}]`, t }
    const v = freshName('list')
    const lines = parts.map((part) => {
      if (!part.spread && maybe(part)) {
        if (part.value.t.k === 'none') return ''
        const p = freshName('piece')
        return `if let Some(${p}) = ${part.value.code} { ${v}.push(${coerce({ code: p, t: (part.value.t as { of: VT }).of }, el!, where)}); }`
      }
      if (!part.spread) return `${v}.push(${coerce(part.value, el!, where)});`
      if (isEmptyList(part.value.t)) return ''
      const items = elements(part.value, where)
      const e = freshName('e')
      return `${v}.extend(${same(items.el, el!) ? items.code : `${items.code}.map(|${e}| ${coerce({ code: e, t: items.el }, el!, where)})`});`
    })
    return { code: `{ let mut ${v}: Vec<${rustElement(el)}> = Vec::new(); ${lines.join(' ')} ${v} }`, t }
  }

  /** An object a sentence gives back: its struct, its closures moving what they capture. */
  private table(node: TS.ObjectLiteralExpression, struct: TableStruct, scope: Scope, where: string): Val {
    const given = new Map<string, TS.Node>()
    for (const property of node.properties) {
      if (ts.isPropertyAssignment(property)) given.set(keyOf(property.name), property.initializer)
      else if (ts.isShorthandPropertyAssignment(property)) given.set(property.name.text, property)
      else if (ts.isMethodDeclaration(property)) given.set(keyOf(property.name), property)
      else return refuse(where, `a ${ts.SyntaxKind[property.kind]} in a table a sentence gives back`)
    }
    for (const key of given.keys()) if (!struct.fields.some((field) => field.key === key)) refuse(where, `${key} isn't in ${struct.name}`)
    const fields = struct.fields.map((field) => {
      const value = given.get(field.key)
      const at = `${where} › ${field.key}`
      if (value === undefined) {
        if (field.rt.k !== 'opt') refuse(at, 'is missing')
        return `${field.name}: None,`
      }
      if (field.rt.k === 'fn' || (field.rt.k === 'opt' && field.rt.of.k === 'fn')) {
        const fn = field.rt.k === 'fn' ? field.rt : (field.rt.of as Extract<RT, { k: 'fn' }>)
        const made = this.capturing(value, fn, scope, at)
        return `${field.name}: ${field.rt.k === 'opt' ? `Some(${made})` : made},`
      }
      const t = owned(field.rt)
      return `${field.name}: ${coerce(this.valueIn(value, scope, at, t), t, at)},`
    })
    return { code: `${struct.name} { ${fields.join(' ')} }`, t: { k: 'table', s: struct } }
  }

  /** A function in a table a sentence gives back: an Arc'd closure over owned copies of what it reads. */
  private capturing(node: TS.Node, fn: Extract<RT, { k: 'fn' }>, scope: Scope, where: string): string {
    const target = staticOf(node)
    if (target.kind !== 'fn') return refuse(where, 'a sentence in a table that isn’t written there')
    const decl = target.node
    const captures = new Map<TS.Symbol, Binding & { fn: number }>()
    const visit = (child: TS.Node) => {
      if (ts.isIdentifier(child)) {
        const symbol = symbolOf(child)
        const bound = symbol === undefined ? undefined : scope.find(symbol)
        if (symbol !== undefined && bound !== undefined) captures.set(symbol, bound)
      }
      child.forEachChild(visit)
    }
    decl.forEachChild(visit)
    const inner = new Scope(undefined, ++this.fnDepth)
    const moves: string[] = []
    for (const [symbol, binding] of captures) {
      if (binding.t.k === 'args') {
        // An object it reads fields of: each field it reads, copied, as a record.
        const fields = new Map<string, Val>()
        const read = (child: TS.Node) => {
          if (ts.isPropertyAccessExpression(child) && ts.isIdentifier(child.expression) && symbolOf(child.expression) === symbol) {
            const key = child.name.text
            if (!fields.has(key)) {
              const field = this.field({ code: binding.code, t: binding.t }, key, where)
              const kept: VT =
                field.t.k === 'str'
                  ? OWN
                  : field.t.k === 'opt' && field.t.of.k === 'str'
                    ? { k: 'opt', of: OWN, none: field.t.none }
                    : field.t
              if (!['str', 'num', 'bool', 'opt'].includes(kept.k))
                refuse(where, `a sentence in a table captures ${key}, a ${describe(field.t)}`)
              const name = inner.bind(undefined, `${binding.code}_${key}`, kept)
              moves.push(`let ${name} = ${coerce(field, kept, where)};`)
              fields.set(key, { code: name, t: kept })
            }
          } else if (
            ts.isIdentifier(child) &&
            symbolOf(child) === symbol &&
            !(ts.isPropertyAccessExpression(child.parent) && child.parent.expression === child)
          ) {
            refuse(where, `a sentence in a table uses ${child.text} whole`)
          }
          child.forEachChild(read)
        }
        decl.forEachChild(read)
        inner.alias(symbol, { code: binding.code, t: { k: 'record', fields } })
        continue
      }
      const t = binding.t
      const kept: VT =
        t.k === 'str'
          ? OWN
          : t.k === 'opt' && t.of.k === 'str'
            ? { k: 'opt', of: OWN }
            : t.k === 'arr' && t.of.k === 'str'
              ? { k: 'arr', of: OWN, f: 'own' }
              : t
      if (
        !['str', 'num', 'bool', 'opt', 'arr', 'slot', 'unit'].includes(kept.k) ||
        (kept.k === 'opt' && kept.of.k !== 'str' && kept.of.k !== 'num' && kept.of.k !== 'bool')
      )
        refuse(where, `a sentence in a table captures a ${describe(t)}`)
      const name = inner.bind(symbol, binding.code, kept)
      moves.push(`let ${name} = ${coerce({ code: binding.code, t }, kept, where)};`)
    }
    const lines: string[] = []
    const params = fn.params.map((rt, i) =>
      this.param(
        inner,
        decl.parameters[i],
        { name: decl.parameters[i]?.name.getText() ?? `arg${i}`, rt, optional: rt.k === 'opt' },
        i,
        lines,
        where,
      ),
    )
    const ret = owned(fn.ret)
    this.returns.push(ret)
    try {
      const body = this.body(decl, inner, ret, where, lines)
      return `{ ${moves.join(' ')} Arc::new(move |${params.join(', ')}| -> ${rustType(ret)} {\n${body}\n}) }`
    } finally {
      this.returns.pop()
    }
  }

  /** An object a sentence passes to another: its struct, borrowing. */
  private args(node: TS.ObjectLiteralExpression, struct: ArgStruct, scope: Scope, where: string): Val {
    const given = new Map<string, TS.Node>()
    for (const property of node.properties) {
      if (ts.isPropertyAssignment(property)) given.set(keyOf(property.name), property.initializer)
      else if (ts.isShorthandPropertyAssignment(property)) given.set(property.name.text, property)
      else return refuse(where, 'an object passed on with more than keys and values')
    }
    const fields = struct.fields.map((field) => {
      const value = given.get(field.key)
      if (value === undefined) return `${field.name}: None,`
      const t = argFieldVT(field.rt)
      const made = this.valueIn(value, scope, where, t)
      if (t.k === 'args') return `${field.name}: *${coerce(made, t, where)},`
      return `${field.name}: ${coerce(made, t, where)},`
    })
    return { code: `&${struct.name} { ${fields.join(' ')} }`, t: { k: 'args', s: struct } }
  }

  // -------------------------------------------------------------------------------------------------------------------
  // Calls

  private call(node: TS.CallExpression, scope: Scope, where: string): Val {
    const callee = node.expression
    const args = node.arguments
    // The locale's formats: number, plural and list.
    if (ts.isIdentifier(callee)) {
      const formats = formatsOf(callee)
      if (formats !== undefined) return this.formats(formats, args, scope, where)
      const symbol = symbolOf(callee)
      const bound = symbol === undefined ? undefined : scope.find(symbol)
      if (bound !== undefined) return this.callValue({ code: bound.code, t: bound.t }, args, scope, where)
      if (callee.text === 'String') {
        const value = this.tx(args[0]!, scope, where)
        if (value.t.k === 'num') return { code: `js::Num(${value.code}).to_string()`, t: OWN }
        if (value.t.k === 'str') return value
        return refuse(where, `String() of a ${describe(value.t)}`)
      }
    }
    if (ts.isPropertyAccessExpression(callee)) {
      const method = callee.name.text
      if (ts.isIdentifier(callee.expression) && callee.expression.text === 'Math') return this.math(method, args, scope, where)
      if (ts.isIdentifier(callee.expression) && callee.expression.text === 'Object' && method === 'hasOwn') {
        // Whether a table in the module has a key: one of its keys, written out.
        const table = staticNode(args[0]!)
        if (table === undefined || !ts.isObjectLiteralExpression(table))
          return refuse(where, 'Object.hasOwn of what isn’t a table in the module')
        const keys = table.properties.map((property) =>
          property.name === undefined ? refuse(where, 'a table with a spread') : keyOf(property.name),
        )
        const key = coerce(this.tx(args[1]!, scope, where), REF, where)
        return { code: `matches!(${key}, ${keys.map(rustString).join(' | ')})`, t: BOOL }
      }
      if (ts.isRegularExpressionLiteral(callee.expression) && method === 'test')
        return this.testRegex(callee.expression, args, scope, where)
      if (ts.isIdentifier(callee.expression) && callee.expression.text === 'String' && method === 'fromCharCode')
        return refuse(where, 'String.fromCharCode')
      const fixed = staticOf(callee)
      if (fixed.kind !== 'fn') {
        // A regular expression's replace: only those that are a literal at an end, or every one of a literal.
        if (method === 'replace' && args[0] !== undefined && ts.isRegularExpressionLiteral(args[0]))
          return this.replaceRegex(callee, args, scope, where)
        const receiver = this.tx(callee.expression, scope, where)
        return this.method(receiver, method, args, scope, where, callee.questionDotToken !== undefined)
      }
    }
    if (ts.isElementAccessExpression(callee)) return this.callByKey(callee, args, scope, where)
    const target = staticOf(callee)
    if (target.kind === 'fn') {
      const unit = this.units.get(target.node) ?? this.helper(target.node, where)
      if (unit.sig.slots.length > 0 && unit.paths.length === 0) {
        // A generic helper is called with slots, as the word fns are.
      }
      const values = unit.sig.params.map((param, i) => {
        const arg = args[i]
        const t = lent(param.rt)
        if (arg === undefined) {
          if (t.k !== 'opt') refuse(where, `calls ${unit.name} without ${param.name}`)
          return 'None'
        }
        return this.argument(arg, t, scope, where)
      })
      if (args.length > unit.sig.params.length) refuse(where, `calls ${unit.name} with more than it takes`)
      return { code: `${unitRef(unit)}(${values.join(', ')})`, t: owned(unit.sig.ret) }
    }
    return refuse(where, `calls ${callee.getText()}`)
  }

  /** `TABLE[key](args)`, a table of functions in the module called by key: a match, each arm its function's body. */
  private callByKey(callee: TS.ElementAccessExpression, args: readonly TS.Expression[], scope: Scope, where: string): Val {
    const table = staticNode(callee.expression)
    if (table === undefined || !ts.isObjectLiteralExpression(table)) return refuse(where, `calls ${callee.getText()}`)
    const key = coerce(this.tx(callee.argumentExpression, scope, where), REF, where)
    const want = this.returns[this.returns.length - 1]
    const values = args.map((arg) => this.tx(arg, scope, where))
    const arms = table.properties.map((property) => {
      if (
        !ts.isPropertyAssignment(property) ||
        !(ts.isArrowFunction(property.initializer) || ts.isFunctionExpression(property.initializer))
      )
        return refuse(where, `calls ${callee.getText()}, a table of more than functions`)
      const fn = property.initializer
      if (ts.isBlock(fn.body)) return refuse(where, `calls ${callee.getText()}, whose functions have statements`)
      const inner = new Scope(scope, scope.fn)
      const lines = fn.parameters.map((param, i) => {
        const value = values[i] ?? { code: 'None', t: { k: 'none' } as VT }
        const name = inner.bind(symbolOf(param.name), param.name.getText(), value.t)
        return `let ${name} = ${value.code};`
      })
      return { key: keyOf(property.name), lines, value: this.tx(fn.body, inner, where, want?.k === 'tuple' ? want : undefined) }
    })
    const t = want?.k === 'tuple' ? want : arms.map((arm) => arm.value.t).reduce((acc, each) => unify(acc, each, where))
    const lines = arms.map((arm) => `${rustString(arm.key)} => { ${arm.lines.join(' ')} ${coerce(arm.value, t, where)} },`)
    // A key the table hasn't is one its type rules out, where JavaScript would throw; the window says nothing rather than
    // stopping, as a switch's end does (`body`).
    return { code: `match ${key} { ${lines.join(' ')} _ => Default::default(), }`, t }
  }

  /** An argument in the form its parameter takes. */
  private argument(arg: TS.Expression, t: VT, scope: Scope, where: string): string {
    if (t.k === 'fn') {
      const value = this.tx(arg, scope, where)
      if (value.t.k === 'fn') return value.code
      return refuse(where, 'passes a function that isn’t a parameter')
    }
    const value = this.tx(arg, scope, where, t)
    return coerce(value, t, where)
  }

  /** A call of a callback a parameter is, or a closure the body made. */
  private callValue(callee: Val, args: readonly TS.Expression[], scope: Scope, where: string): Val {
    if (callee.t.k === 'fn') {
      const fn = callee.t
      const values = fn.params.map((rt, i) => (args[i] === undefined ? 'None' : this.argument(args[i]!, lent(rt), scope, where)))
      return { code: `${callee.code}(${values.join(', ')})`, t: owned(fn.ret) }
    }
    if (callee.t.k === 'closure') {
      const fn = callee.t
      const values = fn.params.map((t, i) => (args[i] === undefined ? 'None' : this.argument(args[i]!, t, scope, where)))
      return { code: `${callee.code}(${values.join(', ')})`, t: fn.ret }
    }
    return refuse(where, `calls a ${describe(callee.t)}`)
  }

  private formats(formats: { fn: string; tag: string }, args: readonly TS.Expression[], scope: Scope, where: string): Val {
    const locale = `crate::formats::${formats.tag.replace('-', '_').toUpperCase()}`
    switch (formats.fn) {
      case 'number': {
        const value = this.tx(args[0]!, scope, where)
        if (value.t.k !== 'num') return refuse(where, `number() of a ${describe(value.t)}`)
        return { code: `${locale}.number(${value.code})`, t: OWN }
      }
      case 'plural': {
        const count = this.tx(args[0]!, scope, where)
        const forms = args[1]
        if (count.t.k !== 'num') return refuse(where, `plural() of a ${describe(count.t)}`)
        if (forms === undefined || !ts.isObjectLiteralExpression(forms)) return refuse(where, 'plural() of forms not written in place')
        const arms: [string, Val][] = []
        for (const property of forms.properties) {
          if (!ts.isPropertyAssignment(property)) return refuse(where, 'plural() forms that aren’t keys and values')
          arms.push([keyOf(property.name), this.tx(property.initializer, scope, where)])
        }
        const other = arms.find(([key]) => key === 'other')
        if (other === undefined) return refuse(where, 'plural() with no other')
        const t = arms.reduce<VT>((acc, [, value]) => unify(acc, value.t, where), other[1].t)
        const lines = arms
          .filter(([key]) => key !== 'other')
          .map(([key, value]) => `Plural::${key[0]!.toUpperCase()}${key.slice(1)} => ${coerce(value, t, where)},`)
        lines.push(`_ => ${coerce(other[1], t, where)},`)
        return { code: `match ${locale}.plural(${count.code}) { ${lines.join(' ')} }`, t }
      }
      case 'list': {
        const items = this.tx(args[0]!, scope, where)
        if (items.t.k !== 'arr' || items.t.of.k !== 'str') return refuse(where, `list() of a ${describe(items.t)}`)
        const kind =
          args[1] === undefined
            ? 'Conjunction'
            : ts.isStringLiteral(args[1])
              ? `${args[1].text[0]!.toUpperCase()}${args[1].text.slice(1)}`
              : refuse(where, 'list() of a type not written in place')
        return { code: `${locale}.list(${items.t.f === 'own' ? `&${paren(items.code)}` : items.code}, ListType::${kind})`, t: OWN }
      }
    }
    return refuse(where, `formats().${formats.fn}`)
  }

  private math(method: string, args: readonly TS.Expression[], scope: Scope, where: string): Val {
    const values = args.map((arg) => this.tx(arg, scope, where))
    if (!values.every((value) => value.t.k === 'num')) return refuse(where, `Math.${method} of what isn’t a number`)
    const codes = values.map((value) => value.code)
    switch (method) {
      case 'round':
        return { code: `js::round(${codes[0]})`, t: NUM }
      case 'ceil':
      case 'floor':
      case 'abs':
        return { code: `${paren(codes[0]!)}.${method}()`, t: NUM }
      case 'max':
      case 'min':
        if (codes.length < 2) return refuse(where, `Math.${method} of one`)
        return { code: codes.slice(1).reduce((acc, code) => `js::${method}(${acc}, ${code})`, codes[0]!), t: NUM }
    }
    return refuse(where, `Math.${method}`)
  }

  /** `/[.!?…]$/.test(text)`: whether it ends, or starts, with one of a few characters, or a literal. */
  private testRegex(regex: TS.RegularExpressionLiteral, args: readonly TS.Expression[], scope: Scope, where: string): Val {
    const [, source, flags] = /^\/(.*)\/([a-z]*)$/.exec(regex.text) ?? []
    const text = coerce(this.tx(args[0]!, scope, where), REF, where)
    const set = /^(\^?)\[((?:\\.|[^\]\\^-])+)\](\$?)$/.exec(source ?? '')
    if (flags === '' && set !== null && (set[1] === '^') !== (set[3] === '$')) {
      const chars = Array.from(set[2]!.replace(/\\(.)/g, '$1')).map((char) => `'${char === "'" ? "\\'" : char === '\\' ? '\\\\' : char}'`)
      return { code: `${paren(text)}.${set[1] === '^' ? 'starts_with' : 'ends_with'}([${chars.join(', ')}])`, t: BOOL }
    }
    return refuse(where, `the regular expression ${regex.text}`)
  }

  private replaceRegex(callee: TS.PropertyAccessExpression, args: readonly TS.Expression[], scope: Scope, where: string): Val {
    const regex = args[0] as TS.RegularExpressionLiteral
    const [, source, flags] = /^\/(.*)\/([a-z]*)$/.exec(regex.text) ?? []
    const receiver = coerce(this.tx(callee.expression, scope, where), REF, where)
    const replacement = this.tx(args[1]!, scope, where)
    if (replacement.t.k !== 'str') return refuse(where, 'a replace by what isn’t a string')
    const literal = (text: string) => (/^(\\.|[^\\.*+?^$()[\]{}|])*$/.test(text) ? text.replace(/\\(.)/g, '$1') : undefined)
    const optionalEnd = /^(.*)\?\$$/.exec(source ?? '')
    const end = /^(.*)\$$/.exec(source ?? '')
    const repl = coerce(replacement, REF, where)
    if (
      flags === '' &&
      optionalEnd !== null &&
      literal(optionalEnd[1]!.replace(/^\\(.)$/, '\\$1')) !== undefined &&
      optionalEnd[1]!.replace(/\\/g, '').length === 1
    )
      return { code: `js::replace_end(${receiver}, ${rustString(literal(optionalEnd[1]!)!)}, true, ${repl})`, t: OWN }
    if (flags === '' && end !== null && literal(end[1]!) !== undefined)
      return { code: `js::replace_end(${receiver}, ${rustString(literal(end[1]!)!)}, false, ${repl})`, t: OWN }
    if (flags === 'g' && source !== undefined && literal(source) !== undefined && literal(source) !== '')
      return { code: `js::replace(${receiver}, ${rustString(literal(source)!)}, ${repl}, true)`, t: OWN }
    return refuse(where, `the regular expression ${regex.text}`)
  }

  /** A method of a string, a number or a list. */
  private method(receiver: Val, method: string, args: readonly TS.Expression[], scope: Scope, where: string, optional: boolean): Val {
    // An argument the translation below doesn't read would change what JavaScript says unnoticed (`split('/', 1)`).
    const most = ARGUMENTS[method]
    if (most !== undefined && args.length > most) return refuse(where, `${method}() with more than ${most} arguments`)
    if (optional && receiver.t.k === 'opt') {
      const v = freshName('v')
      const inner = this.method({ code: v, t: receiver.t.of }, method, args, scope, where, false)
      return { code: `${paren(receiver.code)}.map(|${v}| ${inner.code})`, t: { k: 'opt', of: inner.t } }
    }
    const t = receiver.t
    const arg = (i: number) => this.tx(args[i]!, scope, where)
    const str = (i: number) => coerce(arg(i), REF, where)
    const num = (i: number) => {
      const value = arg(i)
      return value.t.k === 'num' ? value.code : refuse(where, `${method}() of a ${describe(value.t)}`)
    }
    if (t.k === 'str') {
      const self = coerce(receiver, REF, where)
      switch (method) {
        case 'slice':
          return { code: `js::slice(${self}, ${num(0)}, ${args[1] === undefined ? 'None' : `Some(${num(1)})`})`, t: OWN }
        case 'charAt':
          return { code: `js::char_at(${self}, ${num(0)})`, t: OWN }
        case 'toLowerCase':
          return { code: `${paren(self)}.to_lowercase()`, t: OWN }
        case 'toUpperCase':
          return { code: `${paren(self)}.to_uppercase()`, t: OWN }
        case 'trim':
          return { code: `js::trim(${self}).to_string()`, t: OWN }
        case 'split':
          return args[1] === undefined
            ? { code: `js::split(${self}, ${str(0)})`, t: { k: 'arr', of: OWN, f: 'own' } }
            : { code: `js::split_at_most(${self}, ${str(0)}, ${num(1)})`, t: { k: 'arr', of: OWN, f: 'own' } }
        case 'replace':
        case 'replaceAll': {
          // An empty pattern matches between UTF-16 units, which Rust's strings don't have.
          if (args[0] === undefined || !ts.isStringLiteral(args[0]) || args[0].text === '')
            return refuse(where, `${method} of what isn’t a literal`)
          return { code: `js::replace(${self}, ${str(0)}, ${str(1)}, ${method === 'replaceAll'})`, t: OWN }
        }
        case 'startsWith':
          return { code: `${paren(self)}.starts_with(${str(0)})`, t: BOOL }
        case 'endsWith':
          return { code: `${paren(self)}.ends_with(${str(0)})`, t: BOOL }
        case 'includes':
          return { code: `${paren(self)}.contains(${str(0)})`, t: BOOL }
        case 'indexOf':
          return { code: `js::index_of(${self}, ${str(0)})`, t: NUM }
        case 'lastIndexOf':
          return { code: `js::last_index_of(${self}, ${str(0)})`, t: NUM }
      }
      return refuse(where, `the string method ${method}`)
    }
    if (t.k === 'num') {
      if (method === 'toFixed') return { code: `js::to_fixed(${receiver.code}, ${args[0] === undefined ? '0.0' : num(0)})`, t: OWN }
      if (method === 'toString' && args.length === 0) return { code: `js::Num(${receiver.code}).to_string()`, t: OWN }
      return refuse(where, `the number method ${method}`)
    }
    if (t.k === 'arr') {
      switch (method) {
        case 'join': {
          const separator = args[0] === undefined ? '","' : str(0)
          if (t.of.k === 'str') return { code: `${paren(receiver.code)}.join(${separator})`, t: OWN }
          if (t.of.k === 'opt' && t.of.of.k === 'str')
            return { code: `js::join_some(${coerceToSlice(receiver, where)}, ${separator})`, t: OWN }
          return refuse(where, `join of a list of ${describe(t.of)}`)
        }
        case 'includes':
        case 'has': {
          const value = arg(0)
          if (t.of.k !== 'str' || value.t.k !== 'str') return refuse(where, `${method} of what isn't a string`)
          return { code: `${elements(receiver, where).code}.any(|e| e == ${coerce(value, REF, where)})`, t: BOOL }
        }
        case 'slice':
          return {
            code: `js::slice_of(${coerceToSlice(receiver, where)}, ${num(0)}, ${args[1] === undefined ? 'None' : `Some(${num(1)})`})`,
            t: sliceOf(t, where),
          }
        case 'at':
          return elementAt(receiver, num(0), where, true)
        case 'map':
        case 'filter':
        case 'some':
        case 'every':
        case 'flatMap':
          return this.iterate(receiver, method, args, scope, where)
      }
      return refuse(where, `the list method ${method}`)
    }
    return refuse(where, `${method}() of a ${describe(t)}`)
  }

  /** map, filter, some, every and flatMap, each with a function written in place (or Boolean). */
  private iterate(receiver: Val, method: string, args: readonly TS.Expression[], scope: Scope, where: string): Val {
    const fn = args[0]
    const items = elements(receiver, where)
    if (fn !== undefined && ts.isIdentifier(fn) && fn.text === 'Boolean' && method === 'filter') {
      // Drops what JavaScript reads as false: null, false and the empty string.
      const e = freshName('e')
      const keep = truthy({ code: `*${e}`, t: items.el }, where)
      return { code: `${items.code}.filter(|${e}| ${keep}).collect::<Vec<_>>()`, t: { k: 'arr', of: items.el, f: 'own' } }
    }
    if (fn !== undefined && method === 'map' && (ts.isIdentifier(fn) || ts.isPropertyAccessExpression(fn))) {
      // A helper by name: called on each element.
      const target = staticOf(fn)
      if (target.kind !== 'fn') return refuse(where, `map of ${fn.getText()}, which isn’t a function the generator reads`)
      const unit = this.units.get(target.node) ?? this.helper(target.node, where)
      const param = unit.sig.params[0]
      if (param === undefined || unit.sig.params.length > 1)
        return refuse(where, `map of ${fn.getText()}, which takes more than an element`)
      const e = freshName('e')
      const out = owned(unit.sig.ret)
      return {
        code: `${items.code}.map(|${e}| ${unitRef(unit)}(${coerce({ code: e, t: items.el }, lent(param.rt), where)})).collect::<Vec<${rustElement(out)}>>()`,
        t: { k: 'arr', of: out, f: 'own' },
      }
    }
    if (fn === undefined || !(ts.isArrowFunction(fn) || ts.isFunctionExpression(fn)))
      return refuse(where, `${method} of a function not written in place`)
    if (method === 'filter' && items.el.k === 'opt' && isNotNull(fn)) {
      // `.filter((one) => one !== null)`: the ones there, as what they are.
      return { code: `${items.code}.flatten().collect::<Vec<_>>()`, t: { k: 'arr', of: items.el.of, f: 'own' } }
    }
    const inner = new Scope(scope, scope.fn)
    const element = fn.parameters[0]
    const index = fn.parameters[1]
    const lines: string[] = []
    const e = inner.bind(undefined, 'item', items.el)
    if (element !== undefined) this.destructure(element.name, { code: e, t: items.el }, inner, lines, where)
    let i: string | undefined
    if (index !== undefined) {
      i = inner.bind(undefined, 'index', NUM)
      lines.push(`let ${inner.bind(symbolOf(index.name), (index.name as TS.Identifier).text, NUM)} = ${i} as f64;`)
    }
    if (ts.isBlock(fn.body)) return refuse(where, `${method} of a function with statements`)
    const result = this.tx(fn.body, inner, where)
    const head = (body: string) =>
      i === undefined ? `|${e}| { ${lines.join(' ')} ${body} }` : `|(${i}, ${e})| { ${lines.join(' ')} ${body} }`
    const iter = i === undefined ? items.code : `${items.code}.enumerate()`
    switch (method) {
      case 'map': {
        const el = result.t.k === 'str' && result.t.f === 'lit' ? REF : result.t
        if (el.k === 'str' && el.f === 'ref' && !isLent(result.t)) return refuse(where, 'map gives what it borrows')
        const out: VT = el.k === 'str' && el.f === 'ref' ? OWN : el
        return {
          code: `${iter}.map(${head(coerce(result, out, where))}).collect::<Vec<${rustElement(out)}>>()`,
          t: { k: 'arr', of: out, f: 'own' },
        }
      }
      case 'flatMap': {
        if (result.t.k !== 'arr') return refuse(where, 'flatMap of what gives no list')
        const out: VT = { k: 'arr', of: result.t.of.k === 'str' ? OWN : result.t.of, f: 'own' }
        return { code: `${iter}.flat_map(${head(coerce(result, out, where))}).collect::<Vec<${rustElement(out.of)}>>()`, t: out }
      }
      case 'filter': {
        const keep = truthy(result, where)
        const filter =
          i === undefined ? `|${e}| { let ${e} = *${e}; ${lines.join(' ')} ${keep} }` : `|&(${i}, ${e})| { ${lines.join(' ')} ${keep} }`
        const kept = i === undefined ? '' : `.map(|(_, ${e})| ${e})`
        return {
          code: `${iter}.filter(${filter})${kept}.collect::<Vec<_>>()`,
          t: { k: 'arr', of: items.el.k === 'str' ? REF : items.el, f: 'own' },
        }
      }
      case 'some':
        return { code: `${iter}.any(${head(truthy(result, where))})`, t: BOOL }
      case 'every':
        return { code: `${iter}.all(${head(truthy(result, where))})`, t: BOOL }
    }
    return refuse(where, method)
  }
}

/** The most arguments each method the translator reads is given; more, and it refuses. */
const ARGUMENTS: Readonly<Record<string, number>> = {
  slice: 2,
  charAt: 1,
  toLowerCase: 0,
  toUpperCase: 0,
  trim: 0,
  split: 2,
  replace: 2,
  replaceAll: 2,
  startsWith: 1,
  endsWith: 1,
  includes: 1,
  indexOf: 1,
  lastIndexOf: 1,
  toFixed: 1,
  toString: 0,
  join: 1,
  has: 1,
  at: 1,
  map: 1,
  filter: 1,
  some: 1,
  every: 1,
  flatMap: 1,
}

/** `(one) => one !== null`, or `!= null`, or `!== undefined`. */
const isNotNull = (fn: TS.ArrowFunction | TS.FunctionExpression): boolean => {
  const [param] = fn.parameters
  const body = fn.body
  if (param === undefined || !ts.isIdentifier(param.name) || ts.isBlock(body) || !ts.isBinaryExpression(body)) return false
  const op = body.operatorToken.kind
  const nothing = body.right.kind === ts.SyntaxKind.NullKeyword || (ts.isIdentifier(body.right) && body.right.text === 'undefined')
  return (
    (op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken) &&
    ts.isIdentifier(body.left) &&
    body.left.text === param.name.text &&
    nothing
  )
}

const endsInReturn = (block: TS.Block): boolean => {
  const last = block.statements[block.statements.length - 1]
  return last !== undefined && (ts.isReturnStatement(last) || ts.isThrowStatement(last))
}

const skipParens = (node: TS.Expression): TS.Expression =>
  ts.isParenthesizedExpression(node) || ts.isAsExpression(node) || ts.isSatisfiesExpression(node) ? skipParens(node.expression) : node

/** The object literal a name in the module is, where it is one. */
const staticNode = (node: TS.Expression): TS.Node | undefined => {
  if (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) return undefined
  const declaration = ts.isIdentifier(node) ? declarationOf(node) : undefined
  if (
    declaration !== undefined &&
    ts.isVariableDeclaration(declaration) &&
    declaration.initializer !== undefined &&
    ts.isSourceFile(declaration.parent.parent.parent)
  )
    return skipParens(declaration.initializer)
  return undefined
}

/** The strings a list in a module holds, where it holds nothing else. */
const staticStrings = (node: TS.Node): string[] | undefined => {
  if (!ts.isArrayLiteralExpression(node)) return undefined
  const out: string[] = []
  for (const element of node.elements) {
    if (ts.isStringLiteral(element) || ts.isNoSubstitutionTemplateLiteral(element)) out.push(element.text)
    else return undefined
  }
  return out
}

const constName = (text: string) => snake(text.replace(/\W/g, '_')).toUpperCase()

/** A unit's function, by a mark the files resolve once every unit is translated: generated, or by hand. */
const unitIds = new Map<Unit, number>()
const unitRef = (unit: Unit) => {
  if (!unitIds.has(unit)) unitIds.set(unit, unitIds.size)
  return `__UNIT_${unitIds.get(unit)}__`
}
export const resolveUnits = (code: string, path: (unit: Unit) => string) => {
  const byId = new Map([...unitIds].map(([unit, id]) => [id, unit]))
  return code.replace(/__UNIT_(\d+)__/g, (_, id: string) => path(byId.get(Number(id))!))
}

const escapeFormat = (text: string) => text.replace(/\{/g, '{{').replace(/\}/g, '}}')

/** A number as a Rust f64 literal. */
export const numberLiteral = (value: number): string => {
  if (Number.isInteger(value)) return `${value}.0`
  return `${value}`
}

/** `number`, `plural` or `list` where a name is one of a locale's formats, and the locale it was made for. */
const formatsOf = (node: TS.Identifier): { fn: string; tag: string } | undefined => {
  const declaration = declarationOf(node)
  if (declaration === undefined || !ts.isBindingElement(declaration)) return undefined
  const pattern = declaration.parent
  const variable = pattern.parent
  if (!ts.isVariableDeclaration(variable) || variable.initializer === undefined || !ts.isCallExpression(variable.initializer))
    return undefined
  const call = variable.initializer
  if (!ts.isIdentifier(call.expression) || call.expression.text !== 'formats') return undefined
  const tag = call.arguments[0]
  if (tag === undefined || !ts.isStringLiteral(tag)) return refuse(at(node), 'formats() of a tag not written in place')
  const fn = declaration.propertyName === undefined ? (declaration.name as TS.Identifier).text : keyOf(declaration.propertyName)
  return { fn, tag: tag.text }
}

/** The element at an index of a list (from its end where negative, as `at` reads it): Some where it is that long. */
const elementAt = (list: Val, index: string, where: string, fromEnd = false): Val => {
  const t = list.t as Extract<VT, { k: 'arr' }>
  const el = elements({ code: 'list', t: { ...t, f: 'ref' } }, where)
  const read = el.code.replace(/^list\.iter\(\)/, '')
  const found = `js::${fromEnd ? 'at' : 'get'}(${coerceToSlice(list, where)}, ${index})`
  // An element read as iterating reads it: copied, or borrowed as a str.
  const mapped =
    read === '.copied()'
      ? `${found}.copied()`
      : read === '.map(String::as_str)'
        ? `${found}.map(String::as_str)`
        : read === '.map(Option::as_deref)'
          ? `${found}.and_then(Option::as_deref)`
          : read === ''
            ? found
            : refuse(where, `reads an element of a list of ${describe(t.of)}`)
  const inner = el.el.k === 'opt' ? el.el.of : el.el
  return { code: mapped, t: { k: 'opt', of: inner, none: 'undefined' } }
}

const elementOf = (list: Val, i: number, where: string): Val => {
  if (list.t.k === 'tuple') return { code: `${paren(list.code)}.${i}`, t: list.t.of[i]! }
  return elementAt(list, `${i}.0`, where)
}

/** A list as a slice, borrowed where it is owned. */
const coerceToSlice = (list: Val, where: string): string => {
  if (list.t.k !== 'arr') return refuse(where, `slices a ${describe(list.t)}`)
  return list.t.f === 'own' ? `${paren(list.code)}.as_slice()` : list.code
}

const sliceOf = (t: VT, where: string): VT => (t.k === 'arr' ? { k: 'arr', of: t.of, f: 'ref' } : refuse(where, `slices a ${describe(t)}`))

/** A signature as a string, to tell two apart. */
export const signature = (sig: Sig): string =>
  `<${sig.slots.join(',')}>(${sig.params.map((param) => rustTypeOfParam(param.rt)).join(', ')}) -> ${rustType(owned(sig.ret))}`

export const rustTypeOfParam = (rt: RT): string => rustType(lent(rt))
