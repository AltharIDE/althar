/*
 * The kit's plays as scripts, for the native gallery and the web side alike (docs/plans/native.md, C1: "Plays become
 * portable"). A story's play drives it in the browser through Testing Library, and Storybook runs it on render, so
 * what the conformance suite captures of a story is the state its play leaves it in. The native gallery can't run
 * Testing Library, so each play is written here as the steps it takes, in a small language both sides run: find an
 * element as Testing Library finds it (by its role and name, its label, its text…), act on it as a person would
 * (press, type, hover, keys), wait, and check what the person would see or what the story's handlers were called
 * with. The web side runs a script through Playwright (conformance/web/plays.ts), the native gallery through its
 * driver. crates/gallery/data/README.md, "Plays", says the format.
 *
 *   bun apps/native/scripts/plays.ts [--check] [--stories <glob>] [--unported]
 *
 * It writes crates/gallery/data/plays/<area>.json, keyed by story id, and says per area how many plays it wrote with
 * every step and how many with steps it couldn't say, and what those most often are; --unported lists every one.
 * With --check it writes nothing and fails where a file there isn't what it would write.
 *
 * Each stories file is read with TypeScript's classic API (as the words generator reads the locale) and each play's
 * body interpreted, statement by statement: what it finds, does and checks become steps, its local helpers and the
 * plays it calls are followed, and a loop over values it knows is unrolled. A value the play uses (a name, a
 * fixture's title, a loop's item, an arg) is worked out in its module's own scope, which is imported under Bun on
 * jsdom as stories.ts imports it, with the clock at the same instant. What can't be said as a step (a walk of the DOM
 * by CSS, a text selection, a drag by coordinates) is written as an `unported` step with its source and why, never
 * left out.
 */

// Before anything makes a Date: the kit's local dates are the same instant everywhere.
process.env.TZ = 'UTC'

import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, sep } from 'node:path'

// TypeScript 7's package has no types for the classic API: these are those of 5.4, the version loaded below.
import type * as TS from '../../../node_modules/.bun/typescript@5.4.5/node_modules/typescript'

const root = join(import.meta.dir, '../../..')
const kit = join(root, 'packages/ui')
const output = join(root, 'apps/native/crates/gallery/data/plays')

const argv = process.argv.slice(2)
const check = argv.includes('--check')
const listUnported = argv.includes('--unported')
const storiesPattern = argv.includes('--stories') ? argv[argv.indexOf('--stories') + 1] : undefined

/** Stops, saying why. */
const fail = (why: string): never => {
  console.error(`plays: ${why}`)
  process.exit(1)
}
/** Says a line on standard output: what the script made, for the person who ran it. */
const say = (line: string) => process.stdout.write(`${line}\n`)
const byCode = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0)
const posix = (path: string) => path.split(sep).join('/')
const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error)).split('\n')[0]!.slice(0, 300)
const fromKit = (name: string) => Bun.resolveSync(name, kit)

/* ---- The page: a clock, chance and a DOM, as stories.ts has them --------------------------------------------------- */

/** The instant the clock reads while values are worked out, stories.ts's: a play's `Date.now()` is relative to it. */
const NOW = Date.UTC(2026, 11, 10, 12)
const RealDate = Date
class FixedDate extends RealDate {
  constructor(...given: Array<string | number | Date>) {
    super(...((given.length === 0 ? [NOW] : given) as [number]))
  }
  static override now() {
    return NOW
  }
}
globalThis.Date = FixedDate as DateConstructor
let chance = 0x2f6b
Math.random = () => {
  chance = (chance + 0x6d2b79f5) | 0
  let t = Math.imul(chance ^ (chance >>> 15), chance | 1)
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}

interface Page {
  readonly window: Window & Record<string, unknown>
}
const { JSDOM } = (await import(fromKit('jsdom'))) as { JSDOM: new (html: string, options: object) => Page }
const page = new JSDOM('<!doctype html><html><body></body></html>', { url: 'http://localhost/', pretendToBeVisual: true })
for (const name of Object.getOwnPropertyNames(page.window)) {
  if (name in globalThis) continue
  Object.defineProperty(globalThis, name, { value: page.window[name], configurable: true, writable: true })
}
Object.assign(globalThis, { window: page.window, document: page.window.document, navigator: page.window.navigator })
page.window.matchMedia = (query: string) =>
  ({
    matches: false,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  }) as MediaQueryList
;(page.window.HTMLCanvasElement as typeof HTMLCanvasElement).prototype.getContext = () => null

/** The name each stories module exports beside its own, to work out an expression in the module's scope. */
const EVALUATE = '__plays_evaluate'
Bun.plugin({
  name: 'the kit as Vite reads it, and a way into each stories module',
  setup(build) {
    build.onLoad({ filter: /\.module\.css$/ }, ({ path }) => {
      const file = posix(relative(kit, path))
      return {
        loader: 'object',
        exports: { default: new Proxy({}, { get: (_, name) => (typeof name === 'string' ? `${file}#${name}` : undefined) }) },
      }
    })
    build.onLoad({ filter: /\.css$/ }, () => ({ loader: 'object', exports: {} }))
    build.onResolve({ filter: /\?url$/ }, ({ path, importer }) => ({ path: join(dirname(importer), path.slice(0, -'?url'.length)) }))
    build.onLoad({ filter: /\.(gif|png|jpg|webp|svg|webm|mp4)$/ }, ({ path }) => ({
      loader: 'object',
      exports: { default: posix(relative(root, path)) },
    }))
    // A direct eval inside the module sees its imports and its own declarations, exported or not.
    build.onLoad({ filter: /\.stories\.tsx$/ }, ({ path }) => ({
      loader: 'tsx',
      contents: `${readFileSync(path, 'utf8')}\nexport const ${EVALUATE} = (code: string): unknown => eval(code)\n`,
    }))
  },
})

/* ---- TypeScript and Storybook's own tools ------------------------------------------------------------------------ */

/** TypeScript 5.4's classic API, as wordsModel.ts loads it: 7's JavaScript API is unstable and doesn't run under Bun. */
const ts: typeof TS = await (async () => {
  const protocGen = Bun.resolveSync('@bufbuild/protoc-gen-es/package.json', join(root, 'packages/worker-protocol/package.json'))
  const plugin = Bun.resolveSync('@bufbuild/protoplugin/package.json', protocGen)
  return ((await import(Bun.resolveSync('typescript', plugin))) as { default: typeof TS }).default
})()

interface CsfInput {
  readonly exportName: string
  readonly title: string
  readonly name?: string
  readonly __id?: string
}
const { loadCsf } = (await import(fromKit('storybook/internal/csf-tools'))) as {
  loadCsf: (
    code: string,
    options: { fileName: string; makeTitle: (title?: string) => string },
  ) => { parse: () => { indexInputs: CsfInput[] } }
}
const { toId, storyNameFromExport } = (await import(fromKit('storybook/internal/csf'))) as {
  toId: (title: string, name: string) => string
  storyNameFromExport: (exportName: string) => string
}
interface Annotations {
  readonly args?: Readonly<Record<string, unknown>>
  readonly play?: unknown
  readonly render?: unknown
}
const preview = ((await import(join(kit, '.storybook/preview.tsx'))) as { default: Annotations }).default
const React: unknown = await import(fromKit('react'))
/** storybook/test's expect, as the play has it, for a check of a value the translator knows. */
type Matchers = Record<string, (...args: unknown[]) => unknown> & { not: Record<string, (...args: unknown[]) => unknown> }
const testing = (await import(fromKit('storybook/test'))) as { expect: (value: unknown) => Matchers }

/* ---- The format (crates/gallery/data/README.md, "Plays") ---------------------------------------------------------- */

type Json = null | boolean | number | string | Json[] | { [key: string]: Json | undefined }

/** What a name or a text is matched with: a string, exactly (Testing Library's, whitespace collapsed), or a pattern. */
type Text = string | { readonly regexp: string; readonly flags?: string }

/** An element, found the way Testing Library finds it. Exactly one of role, text, … ref says how. */
interface Target {
  readonly role?: string
  readonly name?: Text
  readonly description?: Text
  readonly selected?: boolean
  readonly checked?: boolean
  readonly pressed?: boolean
  readonly expanded?: boolean
  readonly current?: boolean | string
  readonly busy?: boolean
  readonly level?: number
  readonly hidden?: boolean
  readonly text?: Text
  readonly label?: Text
  readonly placeholder?: Text
  readonly testId?: Text
  readonly title?: Text
  readonly displayValue?: Text
  readonly altText?: Text
  /** Substring and any case, for a string (Testing Library's `exact: false`). */
  readonly exact?: false
  /** One found before by a `find` step's `as`. */
  readonly ref?: string
  /** Whatever has focus (`document.activeElement`). */
  readonly focused?: true
  /** The story's root itself (`canvasElement`). */
  readonly root?: true
  /** The document's body, where focus is when nothing has it. */
  readonly body?: true
  /** The nearest element with this role, or matching this selector, that holds `of`, or is it (`of.closest('li')`). */
  readonly closest?: string | { readonly selector: string }
  /** An element next to `of` in the document: its parent, the element before or after it, or its children (all). */
  readonly walk?: 'parent' | 'previous' | 'next' | 'children'
  readonly of?: Target
  /** The elements a CSS selector matches (`querySelector`), among those the kit's CSS engine drew. */
  readonly selector?: string
  /** getByText's `selector`: only the elements matching it are found by their text. */
  readonly matching?: string
  /** getByText's `ignore`: the elements matching it aren't found by their text. */
  readonly ignore?: string
  /** Where it is looked for: the story's root when left out, the whole document (what floats over it), or in an element. */
  readonly in?: 'document' | Target
  /** Every match (getAll…); with `index`, the one at that place, from the end when negative. */
  readonly all?: true
  readonly index?: number
  /** It may not be there yet: looked for again until it is, up to 1000 ms or this many (findBy…). */
  readonly wait?: true | number
  /** The element (or list) an expression of the play's comes to, worked out by the runner (README, "Expressions"). */
  readonly js?: Json
}

type Step = { readonly [key: string]: Json | undefined }

/* ---- What a play's names stand for ----------------------------------------------------------------------------- */

type FunctionLike = TS.ArrowFunction | TS.FunctionExpression | TS.FunctionDeclaration

/** What an expression in a play is, as far as the translator can tell. */
type V =
  /** A value worked out in the module's scope: a string, a fixture, an arg. */
  | { readonly k: 'static'; readonly v: unknown }
  /** The story's root (`canvasElement`), the document's body, the document. */
  | { readonly k: 'root' }
  | { readonly k: 'body' }
  | { readonly k: 'document' }
  /** Where Testing Library looks: `within(…)`, `screen`, the context's `canvas`. */
  | { readonly k: 'scope'; readonly in: 'story' | 'document' | Target }
  /** One element; `maybe` when it may be none (queryBy…). */
  | { readonly k: 'el'; readonly t: Target; readonly maybe?: boolean }
  /** All the elements a query matches. */
  | { readonly k: 'els'; readonly t: Target }
  /** What an element has that a check reads: `field.value`, `button.textContent`, `item.getAttribute('aria-x')`. */
  | {
      readonly k: 'prop'
      readonly t: Target
      readonly prop: 'text' | 'value' | 'checked' | 'disabled' | 'focused' | 'focusWithin' | 'tag'
      readonly attribute?: never
    }
  /** An element's inline style (`el.style`), and one property of it (`el.style.width`, `el.style.getPropertyValue('--w')`). */
  | { readonly k: 'style'; readonly t: Target }
  | { readonly k: 'prop'; readonly t: Target; readonly prop: 'style'; readonly attribute: string }
  /** An element's box, as getBoundingClientRect gives it: measured when read, or as it was when the play kept it. */
  | { readonly k: 'rect'; readonly t: Target; readonly measured?: string }
  /** A number measured from the page: a box's edge or size, a scroll, and sums of them (README, "Plays", measures). */
  | { readonly k: 'measure'; readonly m: Json }
  /** Where one element is from another in the document: `a.compareDocumentPosition(b)`, and that `& Node.DOCUMENT_POSITION_…`. */
  | { readonly k: 'position'; readonly t: Target; readonly other: Target; readonly follows?: boolean }
  | { readonly k: 'prop'; readonly t: Target; readonly prop: 'attribute' | 'hasAttribute'; readonly attribute: string }
  /** The text of each of several elements: `items.map((item) => item.textContent)`. */
  | { readonly k: 'texts'; readonly t: Target }
  /**
   * A mock handler (`fn()`), by the arg it is (its path in the args), or by its own name where it isn't one (`local`),
   * and then by the prop the story hands it to a component as, where it hands it to one alone (`prop`).
   */
  | { readonly k: 'spy'; readonly name: string; readonly local?: boolean; readonly prop?: string }
  /** An element's text with the space at an end of it taken off: `text.trimStart()`, `.trim()`. */
  | { readonly k: 'trimmed'; readonly t: Target; readonly ends: 'start' | 'end' | 'both' }
  /** Whether an element's text says something: `text.includes('·')`, `text.trimStart().startsWith('·')`. */
  | { readonly k: 'says'; readonly t: Target; readonly text: Text }
  /** What of an element's text a pattern finds: `text.match(/done/g)`. */
  | { readonly k: 'found'; readonly t: Target; readonly text: Text }
  /** How many elements a query finds, as a number: `items.length`. */
  | { readonly k: 'count'; readonly t: Target }
  /** An object the play makes, its members worked out when read: a story a function makes, a context passed on. */
  | { readonly k: 'object'; readonly props: ReadonlyMap<string, () => V>; readonly base?: V }
  /** A function the play can call: a helper of the file, a closure of the play. */
  | { readonly k: 'fn'; readonly node: FunctionLike; readonly env: Env }
  /** One of storybook/test's own, or the context's `step`. */
  | { readonly k: 'lib'; readonly name: string }
  /** A method of a scope taken off it: `const { getByRole } = within(…)`. */
  | { readonly k: 'method'; readonly of: V; readonly name: string }
  /** The play's context, as a whole. */
  | { readonly k: 'context'; readonly story: StoryPlay }
  /** document.activeElement. */
  | { readonly k: 'active' }
  /** What only the page can work out, as the expression the runner works out (README, "Expressions"). */
  | { readonly k: 'js'; readonly e: Json }
  /** A DOM event the play makes to dispatch: `new PointerEvent('pointerdown', { clientX })`. */
  | { readonly k: 'event'; readonly type: string; readonly init?: Json }
  /** The document's selection, and a range the play makes to select the words of an element. */
  | { readonly k: 'selection' }
  | { readonly k: 'range'; words?: Target }
  /** A name whose declaration couldn't be said: any later use of it can't either. */
  | { readonly k: 'unknown'; readonly why: string }

/** What can't be said as a step, and why: thrown where it's met, caught by the statement it's in. */
class Unported extends Error {}
const unported = (why: string): never => {
  throw new Unported(why)
}

class Env {
  private readonly names = new Map<string, V>()
  constructor(readonly parent: Env | null) {}
  get(name: string): V | undefined {
    return this.names.get(name) ?? this.parent?.get(name)
  }
  has(name: string): boolean {
    return this.names.has(name) || (this.parent?.has(name) ?? false)
  }
  set(name: string, value: V) {
    this.names.set(name, value)
  }
  /** Rebinds a name where it was bound (`let x` set again). */
  assign(name: string, value: V) {
    if (this.names.has(name) || !this.parent?.has(name)) this.names.set(name, value)
    else this.parent.assign(name, value)
  }
}

/* ---- A stories file -------------------------------------------------------------------------------------------- */

interface StoriesFile {
  readonly file: string
  readonly source: TS.SourceFile
  readonly module: Readonly<Record<string, unknown>>
  /** What each module-level name is declared as: a declaration, or an import from a module. */
  readonly declarations: ReadonlyMap<string, TS.VariableDeclaration | TS.FunctionDeclaration | TS.ClassDeclaration | TS.EnumDeclaration>
  readonly imports: ReadonlyMap<string, { readonly from: string; readonly name: string }>
  /** The meta's object, as written (the default export, or the const it names). */
  readonly meta: TS.ObjectLiteralExpression | undefined
  readonly scope: Env
  readonly safe: Map<string, boolean>
}

/** A story's play and what it runs with. */
interface StoryPlay {
  readonly id: string
  readonly exportName: string
  readonly file: StoriesFile
  readonly args: Readonly<Record<string, unknown>>
  /** Each mock handler among the args, by the arg it is. */
  readonly spies: ReadonlyMap<unknown, string>
  /** The mocks among them that share their key with another function of the args: a log kept by key can't tell them apart. */
  readonly shared: ReadonlySet<unknown>
  /** Whether the story has a render of its own, so its meta's draws nothing. */
  readonly ownRender: boolean
  /** Whether its args are on the page: its component is drawn from them, or its render takes them. */
  readonly drawsArgs: boolean
}

/** The modules whose names a play uses to drive and check: none of them is a value the translator works out. */
const TESTING = new Set([
  'storybook/test',
  '@storybook/test',
  '@testing-library/dom',
  '@testing-library/user-event',
  '@testing-library/react',
])

/** Globals whose values are the same here as in the page, so an expression that uses them is worked out here. */
const SAFE_GLOBALS = new Set([
  'undefined',
  'NaN',
  'Infinity',
  'Math',
  'JSON',
  'Object',
  'Array',
  'String',
  'Number',
  'Boolean',
  'Date',
  'RegExp',
  'Map',
  'Set',
  'Symbol',
  'Intl',
  'parseInt',
  'parseFloat',
  'isNaN',
  'isFinite',
  'encodeURIComponent',
  'btoa',
  'atob',
  'decodeURIComponent',
  'File',
  'Blob',
  'Error',
  'BigInt',
  'Uint8Array',
  'TextEncoder',
  'URL',
  'URLSearchParams',
  'structuredClone',
])

const readFile = (file: string, module: Readonly<Record<string, unknown>>): StoriesFile => {
  const text = readFileSync(join(kit, file), 'utf8')
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.ES2022, true, ts.ScriptKind.TSX)
  const declarations = new Map<string, TS.VariableDeclaration | TS.FunctionDeclaration | TS.ClassDeclaration | TS.EnumDeclaration>()
  const imports = new Map<string, { from: string; name: string }>()
  let metaName: string | undefined
  let meta: TS.ObjectLiteralExpression | undefined
  const bindNames = (name: TS.BindingName, declaration: TS.VariableDeclaration) => {
    if (ts.isIdentifier(name)) declarations.set(name.text, declaration)
    else for (const element of name.elements) if (!ts.isOmittedExpression(element)) bindNames(element.name, declaration)
  }
  for (const statement of source.statements) {
    if (ts.isImportDeclaration(statement) && ts.isStringLiteral(statement.moduleSpecifier)) {
      const from = statement.moduleSpecifier.text
      const clause = statement.importClause
      if (!clause || clause.isTypeOnly) continue
      if (clause.name) imports.set(clause.name.text, { from, name: 'default' })
      const bindings = clause.namedBindings
      if (bindings && ts.isNamespaceImport(bindings)) imports.set(bindings.name.text, { from, name: '*' })
      if (bindings && ts.isNamedImports(bindings))
        for (const element of bindings.elements)
          if (!element.isTypeOnly) imports.set(element.name.text, { from, name: (element.propertyName ?? element.name).text })
    } else if (ts.isVariableStatement(statement)) {
      for (const declaration of statement.declarationList.declarations) bindNames(declaration.name, declaration)
    } else if (ts.isFunctionDeclaration(statement) || ts.isClassDeclaration(statement) || ts.isEnumDeclaration(statement)) {
      if (statement.name) declarations.set(statement.name.text, statement)
    } else if (ts.isExportAssignment(statement)) {
      const value = unwrap(statement.expression)
      if (ts.isObjectLiteralExpression(value)) meta = value
      else if (ts.isIdentifier(value)) metaName = value.text
    }
  }
  if (metaName !== undefined) {
    const declared = declarations.get(metaName)
    const value = declared && ts.isVariableDeclaration(declared) && declared.initializer ? unwrap(declared.initializer) : undefined
    if (value && ts.isObjectLiteralExpression(value)) meta = value
  }
  return { file, source, module, declarations, imports, meta, scope: new Env(null), safe: new Map() }
}

/** An expression with what only types it taken away: parentheses, `as`, `satisfies`, `!`. */
const unwrap = (node: TS.Expression): TS.Expression => {
  let at = node
  for (;;) {
    if (
      ts.isParenthesizedExpression(at) ||
      ts.isAsExpression(at) ||
      ts.isNonNullExpression(at) ||
      ts.isSatisfiesExpression(at) ||
      ts.isTypeAssertionExpression(at)
    )
      at = at.expression
    else return at
  }
}

/** The source of a node, on one line, for an unported step. */
const sourceOf = (node: TS.Node) => {
  const text = node
    .getText()
    .replace(/\s*\n\s*/g, ' ')
    .trim()
  return text.length > 400 ? `${text.slice(0, 399)}…` : text
}

/* ---- Working a value out in the module's scope --------------------------------------------------------------- */

/** Whether a name is only a name here, not a value read: a property's, a declaration's, a label. */
const nameOnly = (node: TS.Identifier): 'declares' | 'name' | false => {
  const parent = node.parent
  if (ts.isPropertyAccessExpression(parent) && parent.name === node) return 'name'
  if (ts.isPropertyAssignment(parent) && parent.name === node) return 'name'
  if (ts.isBindingElement(parent) && parent.propertyName === node) return 'name'
  if (
    (ts.isMethodDeclaration(parent) || ts.isPropertyDeclaration(parent) || ts.isGetAccessor(parent) || ts.isSetAccessor(parent)) &&
    parent.name === node
  )
    return 'name'
  if ((ts.isLabeledStatement(parent) || ts.isBreakStatement(parent) || ts.isContinueStatement(parent)) && parent.label === node)
    return 'name'
  if (ts.isJsxAttribute(parent) || ts.isJsxOpeningElement(parent) || ts.isJsxSelfClosingElement(parent) || ts.isJsxClosingElement(parent))
    return 'name'
  if (
    (ts.isParameter(parent) ||
      ts.isVariableDeclaration(parent) ||
      ts.isBindingElement(parent) ||
      ts.isFunctionDeclaration(parent) ||
      ts.isFunctionExpression(parent) ||
      ts.isClassDeclaration(parent)) &&
    parent.name === node
  )
    return 'declares'
  return false
}

/** The names an expression reads that it doesn't declare itself. */
const freeNames = (node: TS.Node): Set<string> => {
  const read = new Set<string>()
  const declared = new Set<string>()
  const visit = (at: TS.Node) => {
    if (ts.isTypeNode(at) || ts.isTypeParameterDeclaration(at)) return
    if (ts.isIdentifier(at)) {
      const only = nameOnly(at)
      if (only === 'declares') declared.add(at.text)
      else if (only === false) read.add(at.text)
      return
    }
    if (ts.isShorthandPropertyAssignment(at)) {
      read.add(at.name.text)
      return
    }
    ts.forEachChild(at, visit)
  }
  visit(node)
  for (const name of declared) read.delete(name)
  return read
}

/** Whether a node does what working it out here mustn't: waits, reads a mock's calls, runs a play. */
const acts = (node: TS.Node): boolean => {
  let found = false
  const visit = (at: TS.Node) => {
    if (found) return
    if (ts.isAwaitExpression(at) || at.kind === ts.SyntaxKind.ThisKeyword) found = true
    else if (ts.isPropertyAccessExpression(at) && ['mock', 'play', 'mockClear', 'mockReset', 'mockImplementation'].includes(at.name.text))
      found = true
    else ts.forEachChild(at, visit)
  }
  visit(node)
  return found
}

/** Whether a module-level name can be read here: its value is the page's too, and reading it does nothing to the page. */
const safeName = (file: StoriesFile, name: string): boolean => {
  const known = file.safe.get(name)
  if (known !== undefined) return known
  file.safe.set(name, true) // a function that calls itself is as safe as the rest of it
  let safe: boolean
  const imported = file.imports.get(name)
  const declared = file.declarations.get(name)
  // storybook/test's fn() makes a mock, the same here as in the page; the rest of storybook/test drives the page.
  if (imported) safe = !TESTING.has(imported.from) || imported.name === 'fn'
  else if (declared) {
    const body = ts.isVariableDeclaration(declared) ? declared.initializer : declared
    const fn =
      body &&
      (ts.isFunctionDeclaration(body)
        ? body
        : ts.isArrowFunction(unwrap(body as TS.Expression)) || ts.isFunctionExpression(unwrap(body as TS.Expression))
          ? unwrap(body as TS.Expression)
          : undefined)
    if (fn && (ts.isArrowFunction(fn) || ts.isFunctionExpression(fn) || ts.isFunctionDeclaration(fn))) {
      // A function is safe to call here if it is synchronous and everything it reads is.
      const async = fn.modifiers?.some((modifier) => modifier.kind === ts.SyntaxKind.AsyncKeyword) ?? false
      safe = !async && !acts(fn) && [...freeNames(fn)].every((free) => free === name || safeName(file, free))
    } else if (body && !ts.isClassDeclaration(body) && !ts.isEnumDeclaration(body)) {
      // A value made as the module loads is the page's too, unless it is made of the page (`within(document.body)`).
      safe = !acts(body) && [...freeNames(body)].every((free) => free === name || safeName(file, free))
    } else safe = true
  } else safe = SAFE_GLOBALS.has(name)
  file.safe.set(name, safe)
  return safe
}

const isStatic = (node: TS.Node, env: Env, file: StoriesFile): boolean => {
  if (acts(node)) return false
  for (const name of freeNames(node)) {
    const bound = env.get(name)
    if (bound ? bound.k !== 'static' : !safeName(file, name)) return false
  }
  return true
}

const transpiled = new Map<string, string>()
/** An expression's value, worked out in its module's scope with the play's own names it reads given as they are. */
const staticValue = (node: TS.Expression, env: Env, file: StoriesFile): unknown => {
  const locals = [...freeNames(node)].filter((name) => env.has(name))
  const text = node.getText()
  let js = transpiled.get(text)
  if (js === undefined) {
    js = ts
      .transpile(`(${text})`, { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext, jsx: ts.JsxEmit.React })
      .trim()
      .replace(/;$/, '')
    transpiled.set(text, js)
  }
  const evaluate = file.module[EVALUATE] as (code: string) => unknown
  // Elements are made with React's createElement, given here: the module's own JSX doesn't name React.
  const made = evaluate(`(function (React, ${locals.join(', ')}) { return ${js} })`) as (...values: unknown[]) => unknown
  try {
    return made(React, ...locals.map((name) => (env.get(name) as { v: unknown }).v))
  } catch (error) {
    return unported(`working it out threw: ${messageOf(error)}`)
  }
}

const isMock = (value: unknown): value is ((...args: unknown[]) => unknown) & { getMockName?: () => string } =>
  typeof value === 'function' && (value as { _isMockFunction?: boolean })._isMockFunction === true

/** A value as JSON, with the stories data's placeholders (README.md, "Values") for what JSON hasn't. */
const json = (value: unknown, story: StoryPlay, seen = new Set<object>()): Json => {
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return value
  if (value === undefined) return { $undefined: true }
  if (typeof value === 'number') return Number.isFinite(value) ? value : { $number: String(value) }
  if (typeof value === 'bigint') return { $bigint: String(value) }
  if (typeof value === 'symbol') return { $symbol: value.description ?? '' }
  if (typeof value === 'function') {
    if (isMock(value)) return { $fn: story.spies.get(value) ?? value.getMockName?.() ?? 'fn', mock: true }
    return { $fn: value.name || 'anonymous' }
  }
  if (value instanceof RegExp) return { $regexp: value.source, ...(value.flags ? { flags: value.flags } : {}) }
  if (value instanceof RealDate) return { $date: Number.isNaN(value.getTime()) ? null : value.toISOString() }
  const object = value as object
  if (seen.has(object)) return { $cycle: true }
  seen.add(object)
  try {
    // A File the module made is Bun's (Bun has its own, which the page's globals leave in place), or the page's.
    if (object instanceof File || object instanceof (page.window as unknown as { File: typeof File }).File) {
      const file = object as File
      return { $file: file.name, type: file.type, size: file.size }
    }
    if (Array.isArray(object)) return object.map((item) => json(item, story, seen))
    if (object instanceof Set) return { $set: [...object].map((item) => json(item, story, seen)) }
    if (object instanceof Map) return { $map: [...object].map(([key, item]) => [json(key, story, seen), json(item, story, seen)]) }
    const entries = Object.entries(object).filter(([, item]) => item !== undefined)
    const written = Object.fromEntries(entries.map(([key, item]) => [key, json(item, story, seen)]))
    return entries.some(([key]) => key.startsWith('$')) ? { $object: written } : written
  } finally {
    seen.delete(object)
  }
}

/** A value a finder matches a text with. */
const textOf = (value: unknown): Text => {
  if (typeof value === 'string') return value
  if (typeof value === 'number') return String(value)
  if (value instanceof RegExp) return value.flags ? { regexp: value.source, flags: value.flags } : { regexp: value.source }
  return unported(typeof value === 'function' ? 'a function matches the text' : `a ${typeof value} matches the text`)
}

/* ---- Interpreting a play ----------------------------------------------------------------------------------------- */

interface Run {
  readonly story: StoryPlay
  /** Names given to found elements in this play, so one helper's `button` doesn't stand for another's. */
  readonly refs: Map<string, number>
  /** How deep in helpers and plays it is, so one that calls itself ends. */
  depth: number
}

const QUERIES: Record<string, keyof Target | 'testId'> = {
  Role: 'role',
  Text: 'text',
  LabelText: 'label',
  PlaceholderText: 'placeholder',
  TestId: 'testId',
  Title: 'title',
  DisplayValue: 'displayValue',
  AltText: 'altText',
}
const QUERY = /^(get|getAll|query|queryAll|find|findAll)By(Role|Text|LabelText|PlaceholderText|TestId|Title|DisplayValue|AltText)$/

/** getByRole's options a target keeps; any other is one it can't. */
const ROLE_OPTIONS = new Set(['name', 'description', 'selected', 'checked', 'pressed', 'expanded', 'current', 'busy', 'level', 'hidden'])

const withScope = (target: Target, scope: 'story' | 'document' | Target): Target => (scope === 'story' ? target : { ...target, in: scope })

/** A query of Testing Library's on a scope: the element (or elements) it finds, as a target. */
const query = (
  method: string,
  scope: 'story' | 'document' | Target,
  args: readonly TS.Expression[],
  env: Env,
  run: Run,
  out: Step[],
): V => {
  const match = QUERY.exec(method)
  if (!match) return unported(`Testing Library's ${method}`)
  const [, kind = '', by = ''] = match
  const first = args[0]
  if (!first) return unported(`${method} with nothing to match`)
  const key = QUERIES[by]!
  const value = evaluate(first, env, run, out)
  if (value.k !== 'static') return unported(`${method} matches something worked out from the page`)
  let target: Target = { [key]: key === 'role' ? String(value.v) : textOf(value.v) }
  const options = args[1] ? evaluate(args[1], env, run, out) : undefined
  if (options && options.k !== 'static') return unported(`${method}'s options are worked out from the page`)
  const given = (options?.v ?? {}) as Record<string, unknown>
  for (const [option, setting] of Object.entries(given)) {
    if (setting === undefined) continue
    if (by === 'Role' && ROLE_OPTIONS.has(option)) {
      const said = option === 'name' || option === 'description' ? textOf(setting) : (setting as boolean | number | string)
      target = { ...target, [option]: said }
    } else if (option === 'exact' && setting === false) target = { ...target, exact: false }
    else if (by === 'Text' && option === 'ignore' && typeof setting === 'string') target = { ...target, ignore: setting }
    else if (option === 'exact' || (option === 'selector' && setting === '*') || option === 'timeout') continue
    else if (by === 'Text' && option === 'selector' && typeof setting === 'string' && /^h[1-6]$/.test(setting)) {
      // A heading's text (`{ selector: 'h2' }`) is its name: found as the heading it is.
      const { text, ...rest } = target
      target = { ...rest, role: 'heading', level: Number(setting.slice(1)), ...(text === undefined ? {} : { name: text }) }
    } else if (by === 'Text' && option === 'selector' && typeof setting === 'string') target = { ...target, matching: setting }
    else return unported(`${method}'s option ${option}`)
  }
  if (kind.startsWith('find')) {
    const waitOptions = args[2] ? evaluate(args[2], env, run, out) : undefined
    const timeout = waitOptions?.k === 'static' ? (waitOptions.v as { timeout?: number } | undefined)?.timeout : undefined
    target = { ...target, wait: typeof timeout === 'number' ? timeout : true }
  }
  target = withScope(target, scope)
  if (kind.endsWith('All')) return { k: 'els', t: { ...target, all: true } }
  return { k: 'el', t: target, ...(kind === 'query' ? { maybe: true } : {}) }
}

/** A fresh name for an element a play keeps, as close to its own as it can be. */
const refName = (run: Run, name: string) => {
  const count = (run.refs.get(name) ?? 0) + 1
  run.refs.set(name, count)
  return count === 1 ? name : `${name}-${count}`
}

/** A found element or list kept under a name, so later steps act on the very one found then, as the play does. */
const keep = (value: V, name: string, run: Run, out: Step[]): V => {
  // A measure kept is the number it was then, as the play's const is.
  if (value.k === 'rect' && value.measured === undefined) {
    const as = refName(run, name)
    out.push({ measure: { rect: value.t as Json }, as })
    return { k: 'rect', t: value.t, measured: as }
  }
  if (value.k === 'measure' && !(typeof value.m === 'object' && value.m !== null && 'measured' in value.m && !('box' in value.m))) {
    const as = refName(run, name)
    out.push({ measure: value.m, as })
    return { k: 'measure', m: { measured: as } }
  }
  if (value.k === 'el' && value.t.ref === undefined) {
    const ref = refName(run, name)
    out.push({ find: value.t as Json, as: ref, ...(value.maybe ? { optional: true } : {}) })
    return { k: 'el', t: { ref }, ...(value.maybe ? { maybe: true } : {}) }
  }
  if (value.k === 'els' && value.t.ref === undefined) {
    const ref = refName(run, name)
    out.push({ find: value.t as Json, as: ref })
    return { k: 'els', t: { ref, all: true } }
  }
  // An object made of what the page shows (`{ clientX: box.left }`) is what it was then.
  if (value.k === 'object' && !value.base) {
    const made = [...value.props.values()].map((get) => get().k)
    if (made.some((k) => k !== 'static') && made.every((k) => k === 'static' || k === 'js' || k === 'measure'))
      return keep({ k: 'js', e: saidAs(value, run) }, name, run, out)
  }
  if (value.k === 'js') {
    const as = refName(run, name)
    out.push({ let: as, js: value.e })
    return { k: 'js', e: { n: as } }
  }
  // What an element said is what it said then (`const before = percent()`).
  if (value.k === 'prop') return keep({ k: 'js', e: saidAs(value, run) }, name, run, out)
  if (value.k === 'scope' && typeof value.in === 'object' && value.in.ref === undefined) {
    const ref = refName(run, name)
    out.push({ find: value.in as Json, as: ref })
    return { k: 'scope', in: { ref } }
  }
  return value
}

const elementOf = (value: V, what: string): Target => {
  if (value.k === 'el') return value.t
  if (value.k === 'root') return { root: true }
  if (value.k === 'js') return { js: value.e }
  if (value.k === 'body') return unported(`${what} the document's body`)
  if (value.k === 'active') return unported(`${what} whatever has focus`)
  return unported(`${what} something that isn't an element it found`)
}

/** The role an element of a tag has of its own, where a play checks the tag (`tagName`), as the native side can check its role. */
const ROLE_OF_TAG: Record<string, string> = {
  CODE: 'code',
  P: 'paragraph',
  LI: 'listitem',
  BUTTON: 'button',
  ARTICLE: 'article',
  BLOCKQUOTE: 'blockquote',
  STRONG: 'strong',
  EM: 'emphasis',
  DEL: 'deletion',
  INS: 'insertion',
  TABLE: 'table',
  UL: 'list',
  OL: 'list',
  NAV: 'navigation',
}

/** The role a CSS selector of `closest` stands for, where it names one: an element whose role is its own (`li`), or `[role="x"]`. */
const roleOfSelector = (selector: string): string | undefined => {
  const byTag: Record<string, string> = {
    li: 'listitem',
    p: 'paragraph',
    article: 'article',
    button: 'button',
    ul: 'list',
    ol: 'list',
    nav: 'navigation',
    dialog: 'dialog',
    table: 'table',
    tr: 'row',
  }
  const explicit = /^\[role=["']?([a-z]+)["']?\]$/.exec(selector.trim())
  return explicit ? explicit[1] : byTag[selector.trim()]
}

/** `Node`'s answers to compareDocumentPosition. */
const DOCUMENT_POSITION: Record<string, number> = {
  DOCUMENT_POSITION_DISCONNECTED: 1,
  DOCUMENT_POSITION_PRECEDING: 2,
  DOCUMENT_POSITION_FOLLOWING: 4,
  DOCUMENT_POSITION_CONTAINS: 8,
  DOCUMENT_POSITION_CONTAINED_BY: 16,
}

/** expect's matchers on a measure, as the comparison a `measure` check makes. */
const MEASURE_CHECKS: Record<string, string> = {
  toBe: '==',
  toEqual: '==',
  toBeGreaterThan: '>',
  toBeGreaterThanOrEqual: '>=',
  toBeLessThan: '<',
  toBeLessThanOrEqual: '<=',
  toBeCloseTo: '≈',
}
/** Math's functions a measure is made with. */
const MEASURE_OPS = new Set(['abs', 'min', 'max', 'round', 'floor', 'ceil'])
/** What an element's own measures are, by the property a play reads: its box's, its scroll's, its client area's. */
const ELEMENT_MEASURES: Record<string, Json> = {
  scrollTop: { scroll: 'top' },
  scrollLeft: { scroll: 'left' },
  scrollWidth: { scroll: 'width' },
  scrollHeight: { scroll: 'height' },
  clientWidth: { client: 'width' },
  clientHeight: { client: 'height' },
  offsetWidth: { offset: 'width' },
  offsetHeight: { offset: 'height' },
  offsetTop: { offset: 'top' },
  offsetLeft: { offset: 'left' },
}
const BOX = new Set(['top', 'left', 'bottom', 'right', 'width', 'height', 'x', 'y'])

/** A value as a measure: a number the play knows, or one measured from the page; undefined for anything else. */
const measureOf = (value: V): Json | undefined => {
  if (value.k === 'static' && typeof value.v === 'number') return value.v
  if (value.k === 'measure') return value.m
  if (value.k === 'js') return { js: value.e }
  return undefined
}

/** One of several: `items[1]`, `items.at(-1)`. */
const nth = (value: V, index: number): V => {
  if (value.k === 'js') return { k: 'js', e: { do: [value.e, 'at', [{ v: index }]] } }
  if (value.k !== 'els') return unported("an item of something that isn't a list it found")
  if (value.t.index !== undefined) return unported('an item of an item')
  return { k: 'el', t: { ...value.t, index } }
}

const contextMember = (name: string, story: StoryPlay): V => {
  switch (name) {
    case 'canvasElement':
      return { k: 'root' }
    case 'canvas':
      return { k: 'scope', in: 'story' }
    case 'args':
    case 'initialArgs':
    case 'allArgs':
      return { k: 'static', v: story.args }
    case 'step':
      return { k: 'lib', name: 'step' }
    case 'userEvent':
      return { k: 'lib', name: 'userEvent' }
    case 'id':
      return { k: 'static', v: story.id }
    case 'context':
      return { k: 'context', story }
    default:
      return unported(`the context's ${name}`)
  }
}

/** Binds what a declaration or a parameter names to a value, keeping found elements by their names. */
const bind = (name: TS.BindingName, value: V, env: Env, run: Run, out: Step[], reassign = false) => {
  if (ts.isIdentifier(name)) {
    const kept = keep(value, name.text, run, out)
    if (reassign) env.assign(name.text, kept)
    else env.set(name.text, kept)
    return
  }
  if (ts.isObjectBindingPattern(name)) {
    for (const element of name.elements) {
      if (element.dotDotDotToken) return unported('the rest of an object')
      const key = element.propertyName ?? element.name
      if (!ts.isIdentifier(key) && !ts.isStringLiteral(key)) return unported('a computed name in a pattern')
      const named = key.text
      let part: V
      if (value.k === 'context' || value.k === 'object') part = member(value, named, run)
      else if (value.k === 'static') {
        const got = (value.v as Record<string, unknown> | null | undefined)?.[named]
        part = { k: 'static', v: got === undefined && element.initializer ? staticValue(element.initializer, env, run.story.file) : got }
      } else if (value.k === 'scope' || value.k === 'lib') part = { k: 'method', of: value, name: named }
      else if (value.k === 'js') part = { k: 'js', e: { get: [value.e, named] } }
      else return unported('a pattern over something worked out from the page')
      bind(element.name, part, env, run, out, reassign)
    }
    return
  }
  // An array pattern.
  name.elements.forEach((element, index) => {
    if (ts.isOmittedExpression(element)) return
    if (element.dotDotDotToken) return unported('the rest of a list')
    let part: V
    if (value.k === 'static') part = { k: 'static', v: (value.v as unknown[] | null | undefined)?.[index] }
    else if (value.k === 'els') {
      const found = keep(value, 'items', run, out)
      part = nth(found, index)
      value = found
    } else if (value.k === 'js') {
      value = keep(value, 'items', run, out)
      part = nth(value, index)
    } else return unported('a pattern over something worked out from the page')
    bind(element.name, part, env, run, out, reassign)
  })
}

/** A function the play calls, run in place: its parameters bound to what it is given, its steps the play's. */
const callFunction = (fn: Extract<V, { k: 'fn' }>, given: readonly V[], run: Run, out: Step[]): V => {
  if (run.depth > 12) return unported('a helper that calls itself too deep')
  const env = new Env(fn.env)
  fn.node.parameters.forEach((parameter, index) => {
    let value = given[index]
    if (parameter.dotDotDotToken)
      value = {
        k: 'static',
        v: given.slice(index).map((one) => (one.k === 'static' ? one.v : unported('a rest parameter given elements'))),
      }
    if (value === undefined || (value.k === 'static' && value.v === undefined && parameter.initializer))
      value = parameter.initializer ? evaluate(parameter.initializer, env, run, out) : { k: 'static', v: undefined }
    bind(parameter.name, value, env, run, out)
  })
  run.depth += 1
  try {
    const body = fn.node.body
    if (!body) return unported('a function with no body')
    if (!ts.isBlock(body)) return evaluate(body, env, run, out)
    const ended = statements(body.statements, env, run, out, true)
    return ended ?? { k: 'static', v: undefined }
  } finally {
    run.depth -= 1
  }
}

/** A wait the play makes on a timer or for frames: `new Promise((r) => setTimeout(r, 300))`. */
const timerWait = (node: TS.NewExpression, env: Env, run: Run, out: Step[]): Step => {
  const executor = node.arguments?.[0] && unwrap(node.arguments[0])
  if (!executor || !(ts.isArrowFunction(executor) || ts.isFunctionExpression(executor))) return unported('a promise of its own')
  const resolve = executor.parameters[0]?.name
  const resolveName = resolve && ts.isIdentifier(resolve) ? resolve.text : undefined
  let body: TS.Node = executor.body
  if (ts.isBlock(body) && body.statements.length === 1 && ts.isExpressionStatement(body.statements[0]!))
    body = body.statements[0].expression
  // Frames: requestAnimationFrame(resolve), or one inside another.
  let frames = 0
  let at: TS.Node = body
  for (;;) {
    const call = ts.isExpressionStatement(at) ? at.expression : at
    if (!ts.isCallExpression(call as TS.Node)) break
    const callee = unwrap((call as TS.CallExpression).expression)
    const named = ts.isIdentifier(callee) ? callee.text : ts.isPropertyAccessExpression(callee) ? callee.name.text : ''
    if (named === 'requestAnimationFrame') {
      frames += 1
      const inner = (call as TS.CallExpression).arguments[0]
      if (!inner) break
      const next = unwrap(inner)
      if (ts.isIdentifier(next) && next.text === resolveName) return { do: 'wait', frames }
      if ((ts.isArrowFunction(next) || ts.isFunctionExpression(next)) && next.body) {
        at = ts.isBlock(next.body) && next.body.statements.length === 1 ? next.body.statements[0]! : next.body
        if (
          ts.isCallExpression(at) &&
          ts.isIdentifier(unwrap(at.expression)) &&
          (unwrap(at.expression) as TS.Identifier).text === resolveName
        )
          return { do: 'wait', frames }
        if (
          ts.isExpressionStatement(at) &&
          ts.isCallExpression(at.expression) &&
          ts.isIdentifier(at.expression.expression) &&
          at.expression.expression.text === resolveName
        )
          return { do: 'wait', frames }
        continue
      }
      break
    }
    if (named === 'setTimeout') {
      const [callback, delay] = (call as TS.CallExpression).arguments
      const ms = delay ? evaluate(delay, env, run, out) : ({ k: 'static', v: 0 } as V)
      if (ms.k !== 'static' || typeof ms.v !== 'number') return unported('a wait as long as the page says')
      const calls = callback && unwrap(callback)
      if (calls && ts.isIdentifier(calls) && calls.text === resolveName) return { do: 'wait', ms: ms.v, clock: 'real' }
      if (calls && (ts.isArrowFunction(calls) || ts.isFunctionExpression(calls))) return { do: 'wait', ms: ms.v, clock: 'real' }
    }
    break
  }
  return unported('a promise of its own')
}

const userEventSteps = new Set(['click', 'dblClick', 'tripleClick', 'hover', 'unhover', 'clear'])

/** One of user-event's: a press, a hover, typing, keys. */
const userEvent = (method: string, args: readonly TS.Expression[], env: Env, run: Run, out: Step[]): V => {
  const value = (index: number) => (args[index] ? evaluate(args[index], env, run, out) : ({ k: 'static', v: undefined } as V))
  const known = (index: number, what: string) => {
    const got = value(index)
    return got.k === 'static' ? got.v : unported(`${what} worked out from the page`)
  }
  if (userEventSteps.has(method)) {
    out.push({ do: method, target: elementOf(value(0), `${method} on`) as Json })
    return { k: 'static', v: undefined }
  }
  switch (method) {
    case 'type': {
      const target = elementOf(value(0), 'typing into')
      const text = known(1, 'typing')
      if (typeof text !== 'string') return unported("typing what isn't text")
      const options = (known(2, "typing's options") ?? {}) as Record<string, unknown>
      const extra: Record<string, Json> = {}
      for (const [option, setting] of Object.entries(options)) {
        if (option === 'skipClick' || option === 'initialSelectionStart' || option === 'initialSelectionEnd')
          extra[option] = setting as Json
        else if (option !== 'delay') return unported(`typing's option ${option}`)
      }
      out.push({ do: 'type', target: target as Json, text, ...extra })
      return { k: 'static', v: undefined }
    }
    case 'keyboard': {
      const keys = known(0, 'keys')
      if (typeof keys !== 'string') return unported("keys that aren't text")
      out.push({ do: 'keyboard', keys })
      return { k: 'static', v: undefined }
    }
    case 'tab': {
      const options = (known(0, "tab's options") ?? {}) as { shift?: boolean }
      out.push(options.shift ? { do: 'tab', shift: true } : { do: 'tab' })
      return { k: 'static', v: undefined }
    }
    case 'paste': {
      const text = known(0, 'pasting')
      if (typeof text !== 'string') return unported("pasting what isn't text")
      out.push({ do: 'paste', text })
      return { k: 'static', v: undefined }
    }
    case 'selectOptions':
    case 'deselectOptions': {
      const target = elementOf(value(0), 'choosing in')
      const chosen = value(1)
      const options: Json[] = []
      if (chosen.k === 'static')
        for (const one of [chosen.v].flat()) options.push(typeof one === 'string' ? one : unported("an option that isn't its value"))
      else options.push(elementOf(chosen, 'choosing') as Json)
      out.push({ do: method === 'selectOptions' ? 'select' : 'deselect', target: target as Json, options })
      return { k: 'static', v: undefined }
    }
    case 'upload': {
      const target = elementOf(value(0), 'uploading to')
      const files = [known(1, 'files')].flat().map((file) => json(file, run.story))
      out.push({ do: 'upload', target: target as Json, files })
      return { k: 'static', v: undefined }
    }
    case 'setup':
      return { k: 'lib', name: 'userEvent' }
    case 'pointer': {
      const given = args[0] && unwrap(args[0])
      if (!given) return unported('a pointer that does nothing')
      const each = ts.isArrayLiteralExpression(given) ? given.elements : [given]
      out.push({ do: 'pointer', actions: each.map((one) => pointerAction(unwrap(one), env, run, out)) })
      return { k: 'static', v: undefined }
    }
    default:
      return unported(`user-event's ${method}`)
  }
}

/** One of what `user.pointer([…])` does: a button pressed or let go, on an element, at a place in the window. */
const pointerAction = (node: TS.Expression, env: Env, run: Run, out: Step[]): Json => {
  if (!ts.isObjectLiteralExpression(node)) return unported("a pointer's action that isn't said outright")
  const action: Record<string, Json> = {}
  for (const property of node.properties) {
    if (!ts.isPropertyAssignment(property) || !ts.isIdentifier(property.name)) return unported("a pointer's action made of another")
    const name = property.name.text
    if (name === 'coords') action.coords = exprOf(property.initializer, env, run)
    else if (name === 'target') action.target = elementOf(evaluate(property.initializer, env, run, out), 'pointing at') as Json
    else if (name === 'keys') {
      const keys = evaluate(property.initializer, env, run, out)
      if (keys.k !== 'static' || !['[MouseLeft>]', '[/MouseLeft]', '[MouseLeft]'].includes(String(keys.v)))
        return unported("a pointer's button other than the first")
      action.keys = String(keys.v)
    } else return unported(`a pointer's ${name}`)
  }
  return action
}

/** Testing Library's fireEvent: one DOM event, as the play fires it. */
const fireEvent = (event: string, args: readonly TS.Expression[], env: Env, run: Run, out: Step[]): V => {
  const target = elementOf(args[0] ? evaluate(args[0], env, run, out) : { k: 'static', v: undefined }, `firing ${event} at`)
  const init = args[1] ? evaluate(args[1], env, run, out) : undefined
  if (init && init.k !== 'static') return unported(`${event}'s event worked out from the page`)
  out.push({ do: 'fire', event, target: target as Json, ...(init ? { init: json(init.v, run.story) } : {}) })
  return { k: 'static', v: undefined }
}

/** An argument a spy was called with, as JSON, with expect's asymmetric matchers as placeholders. */
const expected = (node: TS.Expression, env: Env, run: Run, out: Step[]): Json => {
  const at = unwrap(node)
  if (ts.isCallExpression(at) && ts.isPropertyAccessExpression(at.expression)) {
    const owner = unwrap(at.expression.expression)
    const matcher = at.expression.name.text
    if (ts.isIdentifier(owner) && !env.has(owner.text) && libName(owner.text, run, 'expect') !== undefined) {
      const [first] = at.arguments
      switch (matcher) {
        case 'anything':
          return { $anything: true }
        case 'any':
          return {
            $any:
              first && ts.isIdentifier(unwrap(first)) ? (unwrap(first) as TS.Identifier).text : unported('expect.any of something unnamed'),
          }
        case 'objectContaining':
        case 'arrayContaining':
          return { [`$${matcher}`]: first ? expected(first, env, run, out) : null }
        case 'stringContaining':
        case 'stringMatching': {
          const text = first ? evaluate(first, env, run, out) : undefined
          if (text?.k !== 'static') return unported(`expect.${matcher} of something worked out from the page`)
          return { [`$${matcher}`]: matcher === 'stringMatching' ? (textOf(text.v) as Json) : String(text.v) }
        }
        default:
          return unported(`expect.${matcher}`)
      }
    }
  }
  if (ts.isObjectLiteralExpression(at) && !isStatic(at, env, run.story.file)) {
    const written: Record<string, Json> = {}
    for (const property of at.properties) {
      if (ts.isPropertyAssignment(property) && (ts.isIdentifier(property.name) || ts.isStringLiteral(property.name)))
        written[property.name.text] = expected(property.initializer, env, run, out)
      else if (ts.isShorthandPropertyAssignment(property)) written[property.name.text] = expected(property.name, env, run, out)
      else return unported('an expected object with parts worked out from the page')
    }
    return written
  }
  if (ts.isArrayLiteralExpression(at) && !isStatic(at, env, run.story.file))
    return at.elements.map((element) => expected(element, env, run, out))
  const value = evaluate(at, env, run, out)
  if (value.k === 'static') return json(value.v, run.story)
  return unported('an expected value worked out from the page')
}

/** The name a storybook/test import goes by in this file (`expect`, or what it was imported as). */
const libName = (name: string, run: Run, wanted: string) => {
  const imported = run.story.file.imports.get(name)
  // Neither the file's import nor its own: a shared check's, whose module imports it (`declaredIn`).
  if (!imported && !run.story.file.declarations.has(name)) return name === wanted ? name : undefined
  return imported && TESTING.has(imported.from) && imported.name === wanted ? name : undefined
}

/** expect's matchers of any value, not of an element alone. */
const ANY_VALUE =
  /^(toBe|toEqual|toStrictEqual|toBeNull|toBeUndefined|toBeDefined|toBeTruthy|toBeFalsy|toContain|toMatch|toHaveLength|toBeCloseTo|toBe(Greater|Less)Than(OrEqual)?)$/

/** A check of what only the page can work out: the subject and what it is held to as expressions, by expect's matcher. */
const expectation = (
  subjectNode: TS.Expression,
  negated: boolean,
  matcher: string,
  args: readonly TS.Expression[],
  env: Env,
  run: Run,
  out: Step[],
  why: Unported,
): void => {
  try {
    const not = negated ? { not: true } : {}
    const subject = exprOf(subjectNode, env, run)
    const given = args.map((arg) => exprOf(arg, env, run))
    // `toHaveAttribute(name, value)`, its value worked out from the page.
    if (matcher === 'toHaveAttribute' && given.length === 2)
      out.push({ expect: { do: [subject, 'getAttribute', [given[0]!]] }, to: 'toEqual', args: [given[1]!], ...not })
    else if (ANY_VALUE.test(matcher)) out.push({ expect: subject, to: matcher, args: given, ...not })
    else throw why
  } catch (error) {
    if (!(error instanceof Unported)) throw error
    throw why
  }
}

/** What `expect(subject).matcher(…)` checks, as a step. */
const assertion = (
  subjectNode: TS.Expression,
  negated: boolean,
  matcher: string,
  args: readonly TS.Expression[],
  env: Env,
  run: Run,
  out: Step[],
  given?: V,
): void => {
  const subject = given ?? evaluate(subjectNode, env, run, out)
  const not = negated ? { not: true } : {}
  const arg = (index: number): unknown => {
    const node = args[index]
    if (!node) return undefined
    const value = evaluate(node, env, run, out)
    return value.k === 'static' ? value.v : unported(`checking against something worked out from the page`)
  }
  // A mock handler's calls: by the arg it is, or, `local`, by its own name where the story makes it for itself.
  const spy = subject.k === 'spy' ? subject.name : undefined
  const local = subject.k === 'spy' && subject.local ? { local: true, ...(subject.prop === undefined ? {} : { prop: subject.prop }) } : {}
  if (spy !== undefined) {
    switch (matcher) {
      case 'toHaveBeenCalled':
        out.push(negated ? { called: spy, ...local, times: 0 } : { called: spy, ...local })
        return
      case 'toHaveBeenCalledOnce':
        out.push({ called: spy, ...local, times: 1, ...not })
        return
      case 'toHaveBeenCalledTimes': {
        const times = arg(0)
        out.push({ called: spy, ...local, times: typeof times === 'number' ? times : unported('a count worked out from the page'), ...not })
        return
      }
      case 'toHaveBeenCalledWith':
      case 'toHaveBeenLastCalledWith': {
        const withArgs = args.map((node) => expected(node, env, run, out))
        out.push({ called: spy, ...local, with: withArgs, ...(matcher === 'toHaveBeenLastCalledWith' ? { last: true } : {}), ...not })
        return
      }
      case 'toHaveBeenNthCalledWith': {
        const [first, ...rest] = args
        const n = first ? arg(0) : undefined
        out.push({
          called: spy,
          ...local,
          with: rest.map((node) => expected(node, env, run, out)),
          nth: typeof n === 'number' ? n : unported('a call worked out from the page'),
          ...not,
        })
        return
      }
      default:
        return unported(`a mock's ${matcher}`)
    }
  }
  // What an element's text says, or how often.
  if (subject.k === 'says') {
    const want =
      matcher === 'toBeTruthy' ? true : matcher === 'toBeFalsy' ? false : matcher === 'toBe' || matcher === 'toEqual' ? arg(0) : undefined
    if (typeof want !== 'boolean') return unported(`whether its text says something ${matcher}`)
    out.push({ assert: 'text', target: subject.t as Json, text: subject.text as Json, ...(want === negated ? { not: true } : {}) })
    return
  }
  if (subject.k === 'found') {
    const target = subject.t as Json
    if (matcher === 'toHaveLength') {
      const times = arg(0)
      if (typeof times !== 'number') return unported('a count worked out from the page')
      out.push({ assert: 'text', target, text: subject.text as Json, times, ...not })
      return
    }
    if (matcher === 'toBeNull' || matcher === 'toBeTruthy' || matcher === 'toBeFalsy') {
      const holds = (matcher === 'toBeTruthy') !== negated
      out.push({ assert: 'text', target, text: subject.text as Json, ...(holds ? {} : { not: true }) })
      return
    }
    return unported(`what a pattern finds in its text ${matcher}`)
  }
  // What an element has.
  if (subject.k === 'prop') {
    const target = subject.t as Json
    const want = arg(0)
    if (matcher === 'toBe' || matcher === 'toEqual' || matcher === 'toStrictEqual') {
      if (subject.prop === 'text' && typeof want === 'string') out.push({ assert: 'text', target, equals: want, ...not })
      else if (subject.prop === 'tag' && typeof want === 'string' && ROLE_OF_TAG[want.toUpperCase()])
        out.push({ assert: 'role', target, role: ROLE_OF_TAG[want.toUpperCase()]!, ...not })
      else if (subject.prop === 'value') out.push({ assert: 'value', target, value: json(want, run.story), ...not })
      else if (subject.prop === 'attribute')
        out.push(
          want === null
            ? { assert: 'attribute', target, name: subject.attribute, not: !negated }
            : { assert: 'attribute', target, name: subject.attribute, value: String(want as string | number | boolean), ...not },
        )
      else if (subject.prop === 'style' && (typeof want === 'string' || typeof want === 'number'))
        out.push({ assert: 'style', target, property: subject.attribute, value: String(want), inline: true, ...not })
      else if (subject.prop === 'hasAttribute' && typeof want === 'boolean')
        out.push({ assert: 'attribute', target, name: subject.attribute, ...(want === negated ? { not: true } : {}) })
      else if (
        (subject.prop === 'checked' || subject.prop === 'disabled' || subject.prop === 'focused' || subject.prop === 'focusWithin') &&
        typeof want === 'boolean'
      )
        out.push({ assert: subject.prop, target, ...(want === negated ? { not: true } : {}) })
      else return unported(`${subject.prop} ${matcher} ${typeof want}`)
      return
    }
    if (matcher === 'toBeNull' && subject.prop === 'attribute') {
      out.push({ assert: 'attribute', target, name: subject.attribute, ...(negated ? {} : { not: true }) })
      return
    }
    if ((matcher === 'toContain' || matcher === 'toMatch') && subject.prop === 'text') {
      out.push({ assert: 'text', target, text: textOf(want) as Json, ...not })
      return
    }
    // An attribute against a pattern: `className` toMatch(/signal/), by its module's name in the hashed one.
    if (matcher === 'toMatch' && subject.prop === 'attribute' && want instanceof RegExp) {
      out.push({ assert: 'attribute', target, name: subject.attribute, value: textOf(want) as Json, ...not })
      return
    }
    if (
      (matcher === 'toBeTruthy' || matcher === 'toBeFalsy') &&
      (subject.prop === 'checked' ||
        subject.prop === 'disabled' ||
        subject.prop === 'focused' ||
        subject.prop === 'focusWithin' ||
        subject.prop === 'hasAttribute')
    ) {
      const holds = (matcher === 'toBeTruthy') !== negated
      out.push(
        subject.prop === 'hasAttribute'
          ? { assert: 'attribute', target, name: subject.attribute, ...(holds ? {} : { not: true }) }
          : { assert: subject.prop, target, ...(holds ? {} : { not: true }) },
      )
      return
    }
    return unported(`an element's ${subject.prop} ${matcher}`)
  }
  if (subject.k === 'texts') {
    if ((matcher === 'toEqual' || matcher === 'toStrictEqual') && args[0]) {
      // Each a string, whole, or one of expect's matchers (`expect.stringContaining`).
      const want = expected(args[0], env, run, out)
      if (Array.isArray(want)) {
        out.push({ assert: 'texts', target: subject.t as Json, texts: want, ...not })
        return
      }
    }
    if (matcher === 'toHaveLength') {
      const count = arg(0)
      if (typeof count !== 'number') return unported('a count worked out from the page')
      out.push({ assert: 'count', target: subject.t as Json, count, ...not })
      return
    }
    return unported(`the texts of a list ${matcher}`)
  }
  if (subject.k === 'active') {
    if (matcher === 'toBe' || matcher === 'toEqual') {
      const other = args[0] ? evaluate(args[0], env, run, out) : undefined
      if (other?.k === 'el') {
        out.push({ assert: 'focused', target: other.t as Json, ...not })
        return
      }
      if (other?.k === 'body') {
        out.push({ assert: 'focused', target: { body: true }, ...not })
        return
      }
      return unported(`whatever has focus ${matcher} something it didn't find`)
    }
    return assertion(subjectNode, negated, matcher, args, env, run, out, { k: 'el', t: { focused: true } })
  }
  if (subject.k === 'measure') {
    const right = args[0] ? measureOf(evaluate(args[0], env, run, out)) : undefined
    const is = MEASURE_CHECKS[matcher]
    if (right === undefined || !is) return unported(`a measure's ${matcher}`)
    const digits = matcher === 'toBeCloseTo' && args[1] ? arg(1) : undefined
    out.push({ assert: 'measure', left: subject.m, is, right, ...(typeof digits === 'number' ? { digits } : {}), ...not })
    return
  }
  if (subject.k === 'count') {
    const count = arg(0)
    if (typeof count !== 'number') return unported('a count checked against something worked out from the page')
    const bound =
      matcher === 'toBe' || matcher === 'toEqual'
        ? { count }
        : matcher === 'toBeGreaterThan'
          ? { min: count + 1 }
          : matcher === 'toBeGreaterThanOrEqual'
            ? { min: count }
            : matcher === 'toBeLessThan'
              ? { max: count - 1 }
              : matcher === 'toBeLessThanOrEqual'
                ? { max: count }
                : unported(`a count's ${matcher}`)
    out.push({ assert: 'count', target: subject.t as Json, ...bound, ...not })
    return
  }
  // An element, or several.
  if (subject.k === 'els') {
    if (matcher === 'toHaveLength') {
      const count = arg(0)
      if (typeof count !== 'number') return unported('a count worked out from the page')
      out.push({ assert: 'count', target: subject.t as Json, count, ...not })
      return
    }
    return unported(`a list's ${matcher}`)
  }
  // An element an expression comes to is checked as any other, but by a matcher any value has.
  if (subject.k === 'js' && ANY_VALUE.test(matcher)) return unported(`what the page works out ${matcher}`)
  if (subject.k === 'el' || subject.k === 'js') {
    const target = (subject.k === 'js' ? { js: subject.e } : subject.t) as Json
    switch (matcher) {
      case 'toBeInTheDocument':
      case 'toBeTruthy':
      case 'toBeDefined':
        out.push({ assert: negated ? 'absent' : 'present', target })
        return
      case 'toBeNull':
      case 'toBeFalsy':
        out.push({ assert: negated ? 'present' : 'absent', target })
        return
      case 'toBeVisible':
        out.push({ assert: 'visible', target, ...not })
        return
      case 'toHaveFocus':
        out.push({ assert: 'focused', target, ...not })
        return
      case 'toBeDisabled':
      case 'toBeEnabled':
        out.push({ assert: 'disabled', target, ...((matcher === 'toBeEnabled') !== negated ? { not: true } : {}) })
        return
      case 'toBeChecked':
        out.push({ assert: 'checked', target, ...not })
        return
      case 'toBePartiallyChecked':
        out.push({ assert: 'mixed', target, ...not })
        return
      case 'toBeRequired':
      case 'toBeInvalid':
      case 'toBeEmptyDOMElement':
        out.push({ assert: matcher === 'toBeRequired' ? 'required' : matcher === 'toBeInvalid' ? 'invalid' : 'empty', target, ...not })
        return
      case 'toHaveTextContent': {
        const want = arg(0)
        out.push({ assert: 'text', target, text: textOf(want) as Json, ...not })
        return
      }
      case 'toHaveAttribute': {
        const name = arg(0)
        if (typeof name !== 'string') return unported('an attribute worked out from the page')
        const value = args.length > 1 ? arg(1) : undefined
        out.push({ assert: 'attribute', target, name, ...(args.length > 1 ? { value: textOf(value) as Json } : {}), ...not })
        return
      }
      case 'toHaveValue': {
        const value = arg(0)
        out.push({ assert: 'value', target, value: json(value, run.story), ...not })
        return
      }
      case 'toHaveDisplayValue': {
        const value = arg(0)
        out.push({ assert: 'displayValue', target, value: [value].flat().map((one) => textOf(one)) as Json, ...not })
        return
      }
      case 'toHaveAccessibleName':
      case 'toHaveAccessibleDescription': {
        const what = matcher === 'toHaveAccessibleName' ? 'name' : 'description'
        out.push({ assert: what, target, ...(args.length > 0 ? { text: textOf(arg(0)) as Json } : {}), ...not })
        return
      }
      case 'toBe':
      case 'toEqual': {
        const other = args[0] ? evaluate(args[0], env, run, out) : undefined
        if (other?.k === 'active') {
          out.push({ assert: 'focused', target, ...not })
          return
        }
        if (other?.k === 'el') {
          out.push({ assert: 'same', target, other: other.t as Json, ...not })
          return
        }
        if (other?.k === 'static' && other.v === null) {
          out.push({ assert: negated ? 'present' : 'absent', target })
          return
        }
        return unported(`an element ${matcher} something else`)
      }
      case 'toContainElement': {
        const other = args[0] ? evaluate(args[0], env, run, out) : undefined
        if (other?.k === 'el') {
          out.push({ assert: 'contains', target, other: other.t as Json, ...not })
          return
        }
        return unported("containing something it didn't find")
      }
      case 'toHaveStyle': {
        // Its computed style, a property at a time, as an object of them says it.
        const want = args[0] ? evaluate(args[0], env, run, out) : undefined
        if (want?.k !== 'static' || typeof want.v !== 'object' || want.v === null) return unported(`its CSS (${matcher} of a string)`)
        for (const [name, value] of Object.entries(want.v as Record<string, unknown>)) {
          const property = name.replace(/[A-Z]/g, (capital) => `-${capital.toLowerCase()}`)
          out.push({ assert: 'style', target, property, value: String(value), ...not })
        }
        return
      }
      case 'toHaveClass': {
        // A class by a pattern reads its module's name in the hashed one, as the gallery has it; a class's whole name
        // is the build's.
        const want = arg(0)
        if (!(want instanceof RegExp)) return unported(`its CSS (${matcher})`)
        out.push({ assert: 'attribute', target, name: 'class', value: textOf(want) as Json, ...not })
        return
      }
      default:
        return unported(`an element's ${matcher}`)
    }
  }
  if (subject.k === 'position' && subject.follows !== undefined && (matcher === 'toBeTruthy' || matcher === 'toBeFalsy')) {
    // `a.compareDocumentPosition(b) & FOLLOWING` holds where a comes before b.
    const before = (subject.follows === (matcher === 'toBeTruthy')) !== negated
    out.push(
      before
        ? { assert: 'before', target: subject.t as Json, other: subject.other as Json }
        : { assert: 'before', target: subject.other as Json, other: subject.t as Json },
    )
    return
  }
  if (subject.k === 'static') {
    // A check of a value the translator knows (one of the kit's own functions, tried in a play): decided here, by the
    // play's own expect, and written as what it decided.
    const values = args.map((_, index) => arg(index))
    let holds = true
    try {
      const made = testing.expect(subject.v)
      ;(negated ? made.not : made)[matcher]!(...values)
    } catch {
      holds = false
    }
    const said = `expect(${subjectNode.getText()})${negated ? '.not' : ''}.${matcher}(${args.map((one) => one.getText()).join(', ')})`
    out.push({ known: said.replace(/\s*\n\s*/g, ' '), holds })
    return
  }
  return unported(`a check on something worked out from the page (${matcher})`)
}

/** A name, as the play has it: its own, its file's, an import, or a global. */
const resolveName = (name: string, env: Env, run: Run): V => {
  const bound = env.get(name)
  if (bound?.k === 'unknown') return unported(bound.why)
  if (bound) return bound
  const file = run.story.file
  const imported = file.imports.get(name)
  if (imported && TESTING.has(imported.from)) return { k: 'lib', name: imported.name }
  const declared = file.declarations.get(name)
  // A function of the file's is run step by step where it's called with what the page has (a whole call of it on known
  // values is worked out before it gets here).
  if (declared && ts.isFunctionDeclaration(declared)) return { k: 'fn', node: declared, env: file.scope }
  const initial = declared && ts.isVariableDeclaration(declared) && declared.initializer ? unwrap(declared.initializer) : undefined
  if (initial && (ts.isArrowFunction(initial) || ts.isFunctionExpression(initial))) return { k: 'fn', node: initial, env: file.scope }
  if (declared && !safeName(file, name)) {
    if (ts.isVariableDeclaration(declared) && declared.initializer && ts.isIdentifier(declared.name)) {
      const value = unwrap(declared.initializer)
      if (ts.isArrowFunction(value) || ts.isFunctionExpression(value)) return { k: 'fn', node: value, env: file.scope }
      // Made of the page, as the module loads (`const page = within(document.body)`): what it is, from the file's scope.
      const steps: Step[] = []
      const made = evaluate(value, file.scope, run, steps)
      return steps.length === 0 ? made : unported(`${name}, which acts on the page as the module loads`)
    }
    return unported(`${name}, which is worked out from the page`)
  }
  if (declared || imported || SAFE_GLOBALS.has(name)) return { k: 'static', v: (file.module[EVALUATE] as (code: string) => unknown)(name) }
  if (name === 'document') return { k: 'document' }
  if (name === 'window' || name === 'globalThis') return unported(`the page's ${name}`)
  return unported(`${name}, which the module doesn't have`)
}

/** Whether an expression of the stories file is this mock itself, by a name the module has for it. */
const isTheMock = (node: TS.Expression, mock: unknown, file: StoriesFile): boolean => {
  const at = unwrap(node)
  if (!ts.isIdentifier(at) || !(file.declarations.has(at.text) || file.imports.has(at.text))) return false
  try {
    return (file.module[EVALUATE] as (code: string) => unknown)(at.text) === mock
  } catch {
    return false
  }
}

/** Whether a function, as written, calls the mock with just what it is given, whenever it is called: `(id) => { opened(id); close() }`. */
const handsOn = (node: TS.Expression, mock: unknown, file: StoriesFile): boolean => {
  const at = unwrap(node)
  if (!ts.isArrowFunction(at) && !ts.isFunctionExpression(at)) return false
  const given: string[] = []
  for (const parameter of at.parameters) {
    if (!ts.isIdentifier(parameter.name) || parameter.dotDotDotToken || parameter.initializer) return false
    given.push(parameter.name.text)
  }
  const callsIt = (expression: TS.Expression): boolean => {
    let call = unwrap(expression)
    if (ts.isVoidExpression(call) || ts.isAwaitExpression(call)) call = unwrap(call.expression)
    if (!ts.isCallExpression(call) || !isTheMock(call.expression, mock, file) || call.arguments.length !== given.length) return false
    return call.arguments.every((argument, index) => {
      const passed = unwrap(argument)
      return ts.isIdentifier(passed) && passed.text === given[index]
    })
  }
  if (!ts.isBlock(at.body)) return callsIt(at.body)
  // Up to the call, nothing that could leave before it: only what is declared and done.
  for (const statement of at.body.statements) {
    if (ts.isExpressionStatement(statement) && callsIt(statement.expression)) return true
    if (!ts.isExpressionStatement(statement) && !ts.isVariableStatement(statement)) return false
  }
  return false
}

/**
 * Whether a node of a stories file is one the story's drawing doesn't read: a `play`, the `args` where they aren't on
 * the page, and the meta's `render` under a story with its own.
 */
const notDrawn = (node: TS.Node, story: StoryPlay) =>
  (ts.isPropertyAssignment(node) || ts.isMethodDeclaration(node) || ts.isShorthandPropertyAssignment(node)) &&
  (node.name.getText() === 'play' ||
    (!story.drawsArgs && node.name.getText() === 'args') ||
    (story.ownRender && node.name.getText() === 'render' && node.parent === story.file.meta))

/** What a story's drawing reads of its stories file: the story as written, its meta, and whatever of the file they name. */
const drawnBy = (story: StoryPlay): TS.Node[] => {
  const file = story.file
  const seen = new Set<TS.Node>()
  const walk = (node: TS.Node) => {
    if (notDrawn(node, story)) return
    const parent = node.parent as TS.Node | undefined
    const tag = parent && (ts.isJsxOpeningElement(parent) || ts.isJsxSelfClosingElement(parent)) && parent.tagName === node
    if (ts.isIdentifier(node) && (tag || !nameOnly(node))) {
      const declared = file.declarations.get(node.text)
      if (declared && !seen.has(declared)) {
        seen.add(declared)
        walk(declared)
      }
    }
    ts.forEachChild(node, walk)
  }
  const own = file.declarations.get(story.exportName)
  if (own) {
    seen.add(own)
    walk(own)
  }
  if (file.meta) {
    seen.add(file.meta)
    walk(file.meta)
  }
  return [...seen]
}

/**
 * The prop a story hands a mock of its own to a component as (`onStart={started}`), or as a function that calls it with
 * just what it is given, where that is the one function the story hands anything under that name: a runner that draws
 * the story from its render, as the gallery does, reads the mock's calls as that prop's.
 */
const handedAs = (mock: unknown, story: StoryPlay): string | undefined => {
  const file = story.file
  const as = new Set<string>()
  const others = new Set<string>()
  const walk = (node: TS.Node) => {
    if (notDrawn(node, story)) return
    const name =
      ts.isJsxAttribute(node) || ts.isPropertyAssignment(node) || ts.isShorthandPropertyAssignment(node) ? node.name.getText() : undefined
    const value = ts.isJsxAttribute(node)
      ? node.initializer && ts.isJsxExpression(node.initializer)
        ? node.initializer.expression
        : undefined
      : ts.isPropertyAssignment(node)
        ? node.initializer
        : ts.isShorthandPropertyAssignment(node)
          ? node.name
          : undefined
    // A component of the file's that hands on what it was given under the same name (`onStart={onStart}`) hands on
    // the same function, whichever it was.
    const passedOn = value && ts.isIdentifier(unwrap(value)) && unwrap(value).getText() === name && !file.declarations.has(name!)
    if (name !== undefined && value && !passedOn) (isTheMock(value, mock, file) || handsOn(value, mock, file) ? as : others).add(name)
    ts.forEachChild(node, walk)
  }
  for (const node of drawnBy(story)) walk(node)
  const [prop, ...more] = [...as]
  if (prop === undefined || more.length > 0 || others.has(prop)) return undefined
  // What the args hold that their source doesn't spell (a spread, a fixture's): by their values.
  const inArgs = (value: unknown, depth: number): boolean =>
    depth <= 4 &&
    value !== null &&
    typeof value === 'object' &&
    Object.entries(value).some(([key, item]) => (key === prop && typeof item === 'function') || inArgs(item, depth + 1))
  if (story.drawsArgs && inArgs(story.args, 0)) return undefined
  return prop
}

/** A mock handler, by the arg it is, else by the name the play reads it by, and the prop the story hands it on as. */
const spyOf = (mock: unknown, run: Run, name: string | undefined): V => {
  const arg = run.story.spies.get(mock)
  if (arg !== undefined) return run.story.shared.has(mock) ? { k: 'spy', name: arg, local: true } : { k: 'spy', name: arg }
  if (name === undefined) return unported('a mock with no name of its own')
  const prop = handedAs(mock, run.story)
  return { k: 'spy', name, local: true, ...(prop === undefined ? {} : { prop }) }
}

/** What `value.name` is. */
const member = (value: V, name: string, run: Run): V => {
  switch (value.k) {
    case 'static': {
      const got = (value.v as Record<string, unknown> | null | undefined)?.[name]
      if (isMock(got)) return spyOf(got, run, name)
      return { k: 'static', v: got }
    }
    case 'context':
      return contextMember(name, value.story)
    case 'object': {
      const got = value.props.get(name)
      if (got) return got()
      return value.base ? member(value.base, name, run) : { k: 'static', v: undefined }
    }
    case 'active':
      return member({ k: 'el', t: { focused: true } }, name, run)
    case 'root':
      if (name === 'ownerDocument') return { k: 'document' }
      return member({ k: 'el', t: { root: true } }, name, run)
    case 'document':
      if (name === 'body' || name === 'documentElement') return { k: 'body' }
      if (name === 'activeElement') return { k: 'active' }
      return unported(`the document's ${name}`)
    case 'body':
      if (name === 'ownerDocument') return { k: 'document' }
      return unported(`the body's ${name}`)
    case 'el':
      if (name === 'textContent' || name === 'innerText') return { k: 'prop', t: value.t, prop: 'text' }
      if (name === 'value') return { k: 'prop', t: value.t, prop: 'value' }
      if (name === 'checked' || name === 'disabled') return { k: 'prop', t: value.t, prop: name }
      if (name === 'ownerDocument') return { k: 'document' }
      if (name === 'tagName' || name === 'nodeName') return { k: 'prop', t: value.t, prop: 'tag' }
      if (name === 'parentElement' || name === 'parentNode') return { k: 'el', t: { walk: 'parent', of: value.t } }
      if (name === 'previousElementSibling') return { k: 'el', t: { walk: 'previous', of: value.t }, maybe: true }
      if (name === 'nextElementSibling') return { k: 'el', t: { walk: 'next', of: value.t }, maybe: true }
      if (name === 'children') return { k: 'els', t: { walk: 'children', of: value.t, all: true } }
      if (name === 'childElementCount') return { k: 'count', t: { walk: 'children', of: value.t, all: true } }
      if (name === 'title') return { k: 'prop', t: value.t, prop: 'attribute', attribute: 'title' }
      if (name === 'className') return { k: 'prop', t: value.t, prop: 'attribute', attribute: 'class' }
      if (name === 'style') return { k: 'style', t: value.t }
      if (ELEMENT_MEASURES[name]) return { k: 'measure', m: { ...(ELEMENT_MEASURES[name] as Record<string, Json>), of: value.t as Json } }
      return unported(`an element's ${name}`)
    case 'style':
      return { k: 'prop', t: value.t, prop: 'style', attribute: name.replace(/[A-Z]/g, (capital) => `-${capital.toLowerCase()}`) }
    case 'js':
      return { k: 'js', e: { get: [value.e, name] } }
    case 'els':
    case 'texts':
      if (name === 'length') return { k: 'count', t: value.t }
      return unported(`a list's ${name}`)
    case 'rect':
      if (!BOX.has(name)) return unported(`a box's ${name}`)
      return {
        k: 'measure',
        m: value.measured === undefined ? { box: name, of: value.t as Json } : { box: name, measured: value.measured },
      }
    case 'scope':
    case 'lib':
      return { k: 'method', of: value, name }
    default:
      return unported(`a ${value.k}'s ${name}`)
  }
}

/**
 * An object the play makes, each member worked out when it's read: a context passed on (`{ ...context, canvasElement }`),
 * a story a function makes. Working one out may not act on the page.
 */
const objectOf = (node: TS.ObjectLiteralExpression, env: Env, run: Run, out: Step[]): V => {
  const props = new Map<string, () => V>()
  let base: V | undefined
  const lazily = (expression: TS.Expression) => {
    let made: V | undefined
    return () => {
      if (made) return made
      const steps: Step[] = []
      made = evaluate(expression, env, run, steps)
      return steps.length === 0 ? made : unported('an object whose making acts on the page')
    }
  }
  for (const property of node.properties) {
    if (ts.isSpreadAssignment(property)) {
      const spread = evaluate(property.expression, env, run, out)
      if (spread.k === 'static') for (const key of Object.keys(spread.v ?? {})) props.set(key, () => member(spread, key, run))
      else if (spread.k === 'object') {
        for (const [key, get] of spread.props) props.set(key, get)
        if (spread.base) base = spread.base
      } else if (spread.k === 'context') base = spread
      else return unported('an object spread from what the page shows')
    } else if (ts.isPropertyAssignment(property) && (ts.isIdentifier(property.name) || ts.isStringLiteral(property.name)))
      props.set(property.name.text, lazily(property.initializer))
    else if (ts.isShorthandPropertyAssignment(property)) props.set(property.name.text, lazily(property.name))
    else return unported('an object with members of its own making')
  }
  return { k: 'object', props, ...(base ? { base } : {}) }
}

/**
 * `querySelector(All)` of a selector the play says outright, on the story's root, the document or an element: the
 * element (or elements) it matches, which the gallery finds among the elements the kit's CSS engine drew, by their
 * tags, module classes and attributes (crates/gallery/src/plays/selectors.rs). One selector may find none.
 */
const bySelector = (
  method: 'querySelector' | 'querySelectorAll',
  args: readonly TS.Expression[],
  scope: 'story' | 'document' | Target,
  env: Env,
  run: Run,
  out: Step[],
): V => {
  const selector = args[0] ? evaluate(args[0], env, run, out) : undefined
  if (selector?.k !== 'static' || typeof selector.v !== 'string')
    return unported(`a walk of the DOM by CSS (${method}) of a selector worked out from the page`)
  const target = withScope({ selector: selector.v }, scope)
  if (method === 'querySelectorAll') return { k: 'els', t: { ...target, all: true } }
  return { k: 'el', t: target, maybe: true }
}

/* ---- What only the page can work out ----------------------------------------------------------------------------- */

const GLOBALS = new Set(['Math', 'Number', 'Array', 'Object', 'String', 'JSON', 'Boolean'])
const GLOBAL_FUNCTIONS = new Set(['getComputedStyle', 'parseFloat', 'parseInt', 'String', 'Number', 'Boolean'])
/** What an element does to the page, which an expression mustn't. */
const DOES = new Set([
  'focus',
  'blur',
  'click',
  'dispatchEvent',
  'scrollTo',
  'scroll',
  'scrollBy',
  'scrollIntoView',
  'setSelectionRange',
  'select',
  'setAttribute',
  'removeAttribute',
  'remove',
  'append',
  'addRange',
  'removeAllRanges',
  'defineProperty',
  'play',
  'mockClear',
])
const OPERATORS: Partial<Record<TS.SyntaxKind, string>> = {
  [ts.SyntaxKind.PlusToken]: '+',
  [ts.SyntaxKind.MinusToken]: '-',
  [ts.SyntaxKind.AsteriskToken]: '*',
  [ts.SyntaxKind.SlashToken]: '/',
  [ts.SyntaxKind.PercentToken]: '%',
  [ts.SyntaxKind.EqualsEqualsEqualsToken]: '===',
  [ts.SyntaxKind.EqualsEqualsToken]: '==',
  [ts.SyntaxKind.ExclamationEqualsEqualsToken]: '!==',
  [ts.SyntaxKind.ExclamationEqualsToken]: '!=',
  [ts.SyntaxKind.LessThanToken]: '<',
  [ts.SyntaxKind.LessThanEqualsToken]: '<=',
  [ts.SyntaxKind.GreaterThanToken]: '>',
  [ts.SyntaxKind.GreaterThanEqualsToken]: '>=',
  [ts.SyntaxKind.AmpersandAmpersandToken]: '&&',
  [ts.SyntaxKind.BarBarToken]: '||',
  [ts.SyntaxKind.QuestionQuestionToken]: '??',
}

/** A value of the play's as an expression that comes to it. */
const saidAs = (value: V, run: Run): Json => {
  switch (value.k) {
    case 'js':
      return value.e
    case 'static':
      if (typeof value.v === 'function') return unported('a function worked out from the page')
      return { v: json(value.v, run.story) }
    case 'root':
      return { q: { root: true } }
    case 'body':
      return { q: { body: true } }
    case 'active':
      return { q: { focused: true } }
    case 'el':
      return { q: value.t as Json, ...(value.maybe ? { maybe: true } : {}) }
    case 'els':
      return { q: value.t as Json }
    case 'texts':
      return { do: [{ q: value.t as Json }, 'map', [{ fn: ['one'], is: { get: [{ n: 'one' }, 'textContent'] } }]] }
    case 'count':
      return { get: [{ q: value.t as Json }, 'length'] }
    case 'measure':
      return { m: value.m }
    case 'rect':
      return value.measured === undefined ? { do: [{ q: value.t as Json }, 'getBoundingClientRect', []] } : { rect: value.measured }
    case 'style':
      return { get: [{ q: value.t as Json }, 'style'] }
    case 'prop': {
      const of: Json = { q: value.t as Json }
      if (value.prop === 'text') return { get: [of, 'textContent'] }
      if (value.prop === 'attribute' && value.attribute === 'class') return { get: [of, 'className'] }
      if (value.prop === 'attribute' || value.prop === 'hasAttribute')
        return { do: [of, value.prop === 'attribute' ? 'getAttribute' : 'hasAttribute', [{ v: value.attribute }]] }
      if (value.prop === 'style') return { do: [{ get: [of, 'style'] }, 'getPropertyValue', [{ v: value.attribute }]] }
      if (value.prop === 'focused') return { op: ['===', of, { q: { focused: true } }] }
      if (value.prop === 'focusWithin') return { do: [of, 'contains', [{ q: { focused: true } }]] }
      return { get: [of, value.prop === 'tag' ? 'tagName' : value.prop] }
    }
    case 'fn':
      return functionOf(value.node, value.env, run)
    case 'object':
      if (value.base) return unported("the play's context in what the page works out")
      return { object: [...value.props].map(([key, get]) => [key, saidAs(get(), run)]) }
    case 'spy':
      return { spy: value.name, ...(value.local ? { local: true, ...(value.prop === undefined ? {} : { prop: value.prop }) } : {}) }
    default:
      return unported(`a ${value.k} in what the page works out`)
  }
}

/** The names a pattern binds, as the runner binds them: a name, or a list's or an object's parts by their places. */
const patternOf = (name: TS.BindingName, inner: Env): Json => {
  if (ts.isIdentifier(name)) {
    inner.set(name.text, { k: 'js', e: { n: name.text } })
    return name.text
  }
  if (name.elements.some((element) => !ts.isOmittedExpression(element) && (element.dotDotDotToken || element.initializer)))
    return unported('a pattern with a default or a rest')
  if (ts.isArrayBindingPattern(name))
    return { list: name.elements.map((element) => (ts.isOmittedExpression(element) ? null : patternOf(element.name, inner))) }
  return {
    parts: name.elements.map((element) => [
      ts.isIdentifier(element.propertyName ?? element.name)
        ? ((element.propertyName ?? element.name) as TS.Identifier).text
        : unported('a computed name in a pattern'),
      patternOf(element.name, inner),
    ]),
  }
}

/**
 * A function of the play's, as the runner calls it: its parameters, and what it comes to or its statements. A parameter
 * whose value is `known` has it written in, and isn't one the runner gives.
 */
const functionOf = (node: FunctionLike, env: Env, run: Run, known: readonly (V | undefined)[] = []): Json => {
  if (node.modifiers?.some((modifier) => modifier.kind === ts.SyntaxKind.AsyncKeyword)) return unported('a function that waits')
  if (run.depth > 12) return unported('a helper that calls itself too deep')
  run.depth += 1
  try {
    const inner = new Env(env)
    const fn = node.parameters.flatMap((parameter, index) => {
      const value = known[index]
      if (value && ts.isIdentifier(parameter.name)) {
        inner.set(parameter.name.text, value)
        return []
      }
      return value || parameter.dotDotDotToken || parameter.initializer
        ? unported('a parameter with a default or a rest')
        : [patternOf(parameter.name, inner)]
    })
    const body = node.body
    if (!body) return unported('a function with no body')
    if (ts.isBlock(body)) return { fn, does: blockOf(body.statements, new Env(inner), run) }
    return { fn, is: exprOf(body, inner, run) }
  } finally {
    run.depth -= 1
  }
}

/** The statements of a function that only reads the page. */
const blockOf = (list: readonly TS.Statement[], env: Env, run: Run): Json =>
  list.flatMap((statement): Json[] => {
    if (ts.isVariableStatement(statement))
      return statement.declarationList.declarations.map((declaration) => {
        const be: Json = declaration.initializer ? exprOf(declaration.initializer, env, run) : { v: { $undefined: true } }
        return { let: patternOf(declaration.name, env), be }
      })
    if (ts.isReturnStatement(statement))
      return [{ ret: statement.expression ? exprOf(statement.expression, env, run) : { v: { $undefined: true } } }]
    if (ts.isIfStatement(statement))
      return [
        {
          when: exprOf(statement.expression, env, run),
          yes: blockOf([statement.thenStatement], new Env(env), run),
          no: statement.elseStatement ? blockOf([statement.elseStatement], new Env(env), run) : [],
        },
      ]
    if (ts.isBlock(statement)) return blockOf(statement.statements, new Env(env), run) as Json[]
    if (ts.isForOfStatement(statement) && ts.isVariableDeclarationList(statement.initializer)) {
      const inner = new Env(env)
      const of = exprOf(statement.expression, env, run)
      return [{ for: patternOf(statement.initializer.declarations[0]!.name, inner), of, do: blockOf([statement.statement], inner, run) }]
    }
    if (ts.isThrowStatement(statement)) return [{ throw: sourceOf(statement.expression) }]
    if (ts.isExpressionStatement(statement)) {
      // A name of the function's own set again: `line += word`.
      const at = unwrap(statement.expression)
      const operator = ts.isBinaryExpression(at) ? at.operatorToken.kind : undefined
      if (ts.isBinaryExpression(at) && ts.isIdentifier(at.left) && env.get(at.left.text)?.k === 'js') {
        const value = exprOf(at.right, env, run)
        if (operator === ts.SyntaxKind.EqualsToken) return [{ set: at.left.text, be: value }]
        if (operator === ts.SyntaxKind.PlusEqualsToken) return [{ set: at.left.text, be: { op: ['+', { n: at.left.text }, value] } }]
      }
    }
    return unported(`a ${ts.SyntaxKind[statement.kind]} in what the page works out`)
  })

/**
 * An expression as the runner works it out, on the page as it is then (README, "Expressions"): what the play says, with
 * the names it knows without the page given as they are and its helpers written in. Only what reads the page: one that
 * does something to it, or waits, can't be said so.
 */
const exprOf = (node: TS.Expression, env: Env, run: Run): Json => {
  const at = unwrap(node)
  const file = run.story.file
  if (ts.isArrowFunction(at) || ts.isFunctionExpression(at)) return functionOf(at, env, run)
  if (isStatic(at, env, file)) {
    const value = staticValue(at, env, file)
    if (isMock(value)) return saidAs(spyOf(value, run, ts.isIdentifier(at) ? at.text : undefined), run)
    if (typeof value !== 'function') return { v: json(value, run.story) }
  }
  if (ts.isIdentifier(at)) {
    if (!env.has(at.text) && at.text === 'document') return { q: { body: true } }
    return saidAs(resolveName(at.text, env, run), run)
  }
  if (ts.isPropertyAccessExpression(at)) {
    const owner = unwrap(at.expression)
    if (ts.isIdentifier(owner) && owner.text === 'document' && !env.has('document'))
      return saidAs(member({ k: 'document' }, at.name.text, run), run)
    return { get: [exprOf(at.expression, env, run), at.name.text] }
  }
  if (ts.isElementAccessExpression(at)) return { get: [exprOf(at.expression, env, run), exprOf(at.argumentExpression, env, run)] }
  if (ts.isConditionalExpression(at))
    return { pick: [exprOf(at.condition, env, run), exprOf(at.whenTrue, env, run), exprOf(at.whenFalse, env, run)] }
  if (ts.isPrefixUnaryExpression(at)) {
    if (at.operator === ts.SyntaxKind.ExclamationToken) return { op: ['!', exprOf(at.operand, env, run)] }
    if (at.operator === ts.SyntaxKind.MinusToken) return { op: ['-', { v: 0 }, exprOf(at.operand, env, run)] }
    return unported('a value worked out from the page')
  }
  if (ts.isBinaryExpression(at)) {
    const operator = OPERATORS[at.operatorToken.kind]
    if (!operator) return unported(`${ts.SyntaxKind[at.operatorToken.kind]} in what the page works out`)
    return { op: [operator, exprOf(at.left, env, run), exprOf(at.right, env, run)] }
  }
  if (ts.isTemplateExpression(at))
    return at.templateSpans.reduce<Json>(
      (said, span) => ({ op: ['+', { op: ['+', said, exprOf(span.expression, env, run)] }, { v: span.literal.text }] }),
      { v: at.head.text },
    )
  if (ts.isArrayLiteralExpression(at))
    return {
      list: at.elements.map((one) => (ts.isSpreadElement(one) ? { spread: exprOf(one.expression, env, run) } : exprOf(one, env, run))),
    }
  if (ts.isObjectLiteralExpression(at))
    return {
      object: at.properties.map((one): Json => {
        if (ts.isSpreadAssignment(one)) return { spread: exprOf(one.expression, env, run) }
        if (ts.isPropertyAssignment(one) && (ts.isIdentifier(one.name) || ts.isStringLiteral(one.name)))
          return [one.name.text, exprOf(one.initializer, env, run)]
        if (ts.isShorthandPropertyAssignment(one)) return [one.name.text, exprOf(one.name, env, run)]
        return unported('an object with members of its own making')
      }),
    }
  if (ts.isCallExpression(at)) return callOf(at, env, run)
  return unported(`${ts.SyntaxKind[at.kind]} in what the page works out`)
}

/** A call that only reads the page: a query, a method of what it finds, a helper of the file's written in. */
const callOf = (at: TS.CallExpression, env: Env, run: Run): Json => {
  const callee = unwrap(at.expression)
  const args = () => at.arguments.map((arg) => (ts.isSpreadElement(arg) ? unported('spread arguments') : exprOf(arg, env, run)))
  if (ts.isIdentifier(callee)) {
    if (GLOBAL_FUNCTIONS.has(callee.text) && !env.has(callee.text)) return { call: [{ global: callee.text }, args()] }
    const fn = resolveName(callee.text, env, run)
    if (fn.k === 'fn') {
      // A helper given what the play knows, or where to look (`order(nav)`, nav a `within(…)`), has it written in; what
      // only the page works out it is given as it runs.
      const known = at.arguments.map((arg): V | undefined => {
        const bare = unwrap(arg)
        if (isStatic(bare, env, run.story.file)) return { k: 'static', v: staticValue(bare, env, run.story.file) }
        const value = ts.isIdentifier(bare) ? env.get(bare.text) : undefined
        return value?.k === 'scope' ? value : undefined
      })
      const worked = at.arguments.filter((_, index) => known[index] === undefined).map((arg) => exprOf(arg, env, run))
      return { call: [functionOf(fn.node, fn.env, run, known), worked] }
    }
    if (fn.k === 'js') return { call: [fn.e, args()] }
    if (fn.k !== 'static' || typeof fn.v !== 'function') return unported(`calling ${callee.text} in what the page works out`)
    // The kit's own helper, from its module: by its source, where it is a plain function of what it's given.
    return { call: [importedOf(callee.text, run), args()] }
  }
  if (!ts.isPropertyAccessExpression(callee)) return unported('calling what the page works out')
  const method = callee.name.text
  const owner = unwrap(callee.expression)
  if (ts.isIdentifier(owner) && !env.has(owner.text)) {
    if (libName(owner.text, run, 'expect') !== undefined) return { v: expected(at, env, run, []) }
    if (GLOBALS.has(owner.text) && !DOES.has(method)) return { do: [{ global: owner.text }, method, args()] }
  }
  // Testing Library's queries, of a scope: `within(card).getAllByRole('button')`.
  if (QUERY.test(method)) {
    const scope = scopeOf(callee.expression, env, run)
    const matcher = at.arguments[0] && unwrap(at.arguments[0])
    if (method.endsWith('ByText') && matcher && ts.isArrowFunction(matcher)) return byFunction(method, matcher, scope, env, run)
    const steps: Step[] = []
    const found = query(method, scope, at.arguments, env, run, steps)
    return steps.length === 0 ? saidAs(found, run) : unported('a query that acts on the page')
  }
  if (DOES.has(method)) return unported(`${method} in what the page works out`)
  const of = exprOf(callee.expression, env, run)
  if (method === 'querySelectorAll' || method === 'querySelector') {
    const selector = at.arguments[0] ? exprOf(at.arguments[0], env, run) : null
    return { do: [of, method, [selector]] }
  }
  return { do: [of, method, args()] }
}

/** Where a query looks: `within(…)`, `screen`, a scope kept under a name. */
const scopeOf = (node: TS.Expression, env: Env, run: Run): 'story' | 'document' | Target => {
  const at = unwrap(node)
  if (
    ts.isCallExpression(at) &&
    ts.isIdentifier(at.expression) &&
    libName(at.expression.text, run, 'within') !== undefined &&
    at.arguments[0]
  ) {
    const of = exprOf(at.arguments[0], env, run) as { q?: { root?: true; body?: true } }
    return of.q?.root ? 'story' : of.q?.body ? 'document' : ({ js: of as Json } as Target)
  }
  const steps: Step[] = []
  const scope = evaluateKnown(at, env, run, steps)
  if (steps.length > 0) return unported('a query within something that acts on the page')
  if (scope.k === 'lib' && scope.name === 'screen') return 'document'
  return scope.k === 'scope' ? scope.in : unported('a query of something that has none')
}

/** `getByText((_, element) => …)`: every element the function holds of, and the one there is for `getBy…`. */
const byFunction = (method: string, matcher: TS.ArrowFunction, scope: 'story' | 'document' | Target, env: Env, run: Run): Json => {
  const inner = new Env(env)
  const [words, element] = matcher.parameters
  if (!element || !ts.isIdentifier(element.name) || ts.isBlock(matcher.body)) return unported('a function matches the text')
  if (words && freeNames(matcher.body).has(words.name.getText())) return unported('a function matches the text')
  const fn = [patternOf(element.name, inner)]
  const of: Json = { q: scope === 'story' ? { root: true } : scope === 'document' ? { body: true } : (scope as Json) }
  const all: Json = { do: [{ do: [of, 'querySelectorAll', [{ v: '*' }]] }, 'filter', [{ fn, is: exprOf(matcher.body, inner, run) }]] }
  return method.includes('All') ? all : { one: all }
}

/** A function of a module the stories file imports, as its source declares it; nothing where it is no such function's name. */
const declaredIn = (name: string, run: Run): TS.FunctionDeclaration | undefined => {
  const imported = run.story.file.imports.get(name)
  if (!imported?.from.startsWith('.')) return undefined
  const path = [imported.from, `${imported.from}.tsx`, `${imported.from}.ts`, join(imported.from, 'index.ts')]
    .map((one) => join(kit, dirname(run.story.file.file), one))
    .find((one) => /\.tsx?$/.test(one) && existsSync(one))
  if (!path) return undefined
  const source = ts.createSourceFile(path, readFileSync(path, 'utf8'), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX)
  return source.statements.find((one): one is TS.FunctionDeclaration => ts.isFunctionDeclaration(one) && one.name?.text === imported.name)
}

/** One the page works out: what it reads must be its own. */
const importedOf = (name: string, run: Run): Json => {
  const declared = declaredIn(name, run)
  return declared ? functionOf(declared, new Env(null), run) : unported(`calling ${name}`)
}

/**
 * What an expression is, its steps (a press inside it, a helper it calls) appended to `out`. One only the page can work
 * out, and that does nothing to it, is said whole as the expression it is, for the runner to work out.
 */
const evaluate = (node: TS.Expression, env: Env, run: Run, out: Step[]): V => {
  const before = out.length
  let why: Unported | undefined
  try {
    const value = evaluateKnown(node, env, run, out)
    if (!out.slice(before).some((step) => countUnported([step]) > 0)) return value
  } catch (error) {
    if (!(error instanceof Unported)) throw error
    why = error
  }
  try {
    const e = exprOf(node, env, run)
    out.length = before
    return { k: 'js', e }
  } catch (error) {
    if (!(error instanceof Unported)) throw error
    if (why) throw why
    // Its steps as far as they could be said, with those that couldn't among them.
    out.length = before
    return evaluateKnown(node, env, run, out)
  }
}

const evaluateKnown = (node: TS.Expression, env: Env, run: Run, out: Step[]): V => {
  const at = unwrap(node)
  if (ts.isAwaitExpression(at) || ts.isVoidExpression(at)) return evaluate(at.expression, env, run, out)
  // A function is the play's to run, step by step, even where it could be worked out.
  if (ts.isArrowFunction(at) || ts.isFunctionExpression(at)) return { k: 'fn', node: at, env }
  if (isStatic(at, env, run.story.file)) {
    const value = staticValue(at, env, run.story.file)
    if (isMock(value))
      return spyOf(value, run, ts.isIdentifier(at) ? at.text : ts.isPropertyAccessExpression(at) ? at.name.text : undefined)
    return { k: 'static', v: value }
  }
  if (ts.isIdentifier(at)) return resolveName(at.text, env, run)
  if (ts.isPropertyAccessExpression(at)) {
    // The page's Node, for where one element is from another: `Node.DOCUMENT_POSITION_FOLLOWING`.
    const named = unwrap(at.expression)
    if (ts.isIdentifier(named) && named.text === 'Node' && !env.has('Node') && at.name.text in DOCUMENT_POSITION)
      return { k: 'static', v: DOCUMENT_POSITION[at.name.text] }
    const owner = evaluate(at.expression, env, run, out)
    return member(owner, at.name.text, run)
  }
  if (ts.isElementAccessExpression(at)) {
    const owner = evaluate(at.expression, env, run, out)
    const index = evaluate(at.argumentExpression, env, run, out)
    if (index.k !== 'static') return unported('an index worked out from the page')
    if (owner.k === 'els' && typeof index.v === 'number') return nth(owner, index.v)
    if (owner.k === 'texts' && typeof index.v === 'number')
      return { k: 'prop', t: elementOf(nth({ k: 'els', t: owner.t }, index.v), 'reading'), prop: 'text' }
    if (owner.k === 'static') return { k: 'static', v: (owner.v as Record<string, unknown>)[String(index.v)] }
    return member(owner, String(index.v), run)
  }
  if (ts.isArrowFunction(at) || ts.isFunctionExpression(at)) return { k: 'fn', node: at, env }
  if (ts.isCallExpression(at)) return call(at, env, run, out)
  if (ts.isNewExpression(at)) {
    const made = unwrap(at.expression)
    if (ts.isIdentifier(made) && made.text === 'Promise') {
      out.push(timerWait(at, env, run, out))
      return { k: 'static', v: undefined }
    }
    if (ts.isIdentifier(made) && made.text.endsWith('Event') && at.arguments?.[0]) {
      const type = evaluate(at.arguments[0], env, run, out)
      if (type.k !== 'static') return unported('an event of a type the page says')
      return { k: 'event', type: String(type.v), ...(at.arguments[1] ? { init: exprOf(at.arguments[1], env, run) } : {}) }
    }
    return unported(`a new ${made.getText()} made from the page`)
  }
  if (ts.isConditionalExpression(at)) {
    const test = evaluate(at.condition, env, run, out)
    if (test.k !== 'static') return unported('a choice on what the page shows')
    return evaluate(test.v ? at.whenTrue : at.whenFalse, env, run, out)
  }
  if (
    ts.isBinaryExpression(at) &&
    (at.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken || at.operatorToken.kind === ts.SyntaxKind.BarBarToken)
  ) {
    const left = evaluate(at.left, env, run, out)
    if (left.k !== 'static') return left
    const keepLeft =
      at.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken ? left.v !== null && left.v !== undefined : Boolean(left.v)
    return keepLeft ? left : evaluate(at.right, env, run, out)
  }
  if (
    ts.isBinaryExpression(at) &&
    (at.operatorToken.kind === ts.SyntaxKind.EqualsToken || at.operatorToken.kind === ts.SyntaxKind.PlusEqualsToken)
  )
    return assign(at, env, run, out)
  if (ts.isObjectLiteralExpression(at)) return objectOf(at, env, run, out)
  const arithmetic: Partial<Record<TS.SyntaxKind, string>> = {
    [ts.SyntaxKind.PlusToken]: '+',
    [ts.SyntaxKind.MinusToken]: '-',
    [ts.SyntaxKind.AsteriskToken]: '*',
    [ts.SyntaxKind.SlashToken]: '/',
  }
  if (ts.isBinaryExpression(at) && arithmetic[at.operatorToken.kind]) {
    // Sums of measures: `from.top + 10`, `edge.bottom - at.bottom`.
    const left = measureOf(evaluate(at.left, env, run, out))
    const right = measureOf(evaluate(at.right, env, run, out))
    if (left === undefined || right === undefined) return unported('a value worked out from the page')
    return { k: 'measure', m: { op: arithmetic[at.operatorToken.kind]!, of: [left, right] } }
  }
  if (ts.isPrefixUnaryExpression(at) && at.operator === ts.SyntaxKind.MinusToken) {
    const operand = measureOf(evaluate(at.operand, env, run, out))
    if (operand === undefined) return unported('a value worked out from the page')
    return { k: 'measure', m: { op: '-', of: [0, operand] } }
  }
  if (ts.isBinaryExpression(at) && at.operatorToken.kind === ts.SyntaxKind.AmpersandToken) {
    const left = evaluate(at.left, env, run, out)
    const right = evaluate(at.right, env, run, out)
    // Node.DOCUMENT_POSITION_FOLLOWING is 4, PRECEDING 2.
    if (left.k === 'position' && right.k === 'static' && (right.v === 4 || right.v === 2)) return { ...left, follows: right.v === 4 }
    return unported('a value worked out from the page')
  }
  if (ts.isBinaryExpression(at) || ts.isPrefixUnaryExpression(at) || ts.isTemplateExpression(at))
    return unported('a value worked out from the page')
  return unported(`${ts.SyntaxKind[at.kind]}`)
}

/** `x = …` or `element.scrollTop = …`. */
const assign = (node: TS.BinaryExpression, env: Env, run: Run, out: Step[]): V => {
  const left = unwrap(node.left)
  // `x += …` sets it to what it is and that more.
  const more = node.operatorToken.kind === ts.SyntaxKind.PlusEqualsToken
  const value: V = more
    ? { k: 'js', e: { op: ['+', exprOf(left, env, run), exprOf(node.right, env, run)] } }
    : evaluate(node.right, env, run, out)
  if (ts.isIdentifier(left)) {
    bind(left, value, env, run, out, true)
    return value
  }
  if (ts.isPropertyAccessExpression(left) && (left.name.text === 'scrollTop' || left.name.text === 'scrollLeft')) {
    const target = elementOf(evaluate(left.expression, env, run, out), 'scrolling')
    const to = measureOf(value)
    if (to === undefined) return unported('scrolling as far as the page says')
    out.push({ do: 'scroll', target: target as Json, [left.name.text === 'scrollTop' ? 'top' : 'left']: to })
    return { k: 'static', v: undefined }
  }
  return unported('setting something on the page')
}

const ELEMENT_ACTIONS = new Set(['focus', 'blur', 'click'])
/** The events a play dispatches itself, by fireEvent's names for them. */
const DOM_EVENTS: Record<string, string> = {
  load: 'load',
  error: 'error',
  scroll: 'scroll',
  pointerdown: 'pointerDown',
  pointermove: 'pointerMove',
  pointerup: 'pointerUp',
}

/** A call: a query, a press, a check, a helper, a wait. */
const call = (node: TS.CallExpression, env: Env, run: Run, out: Step[]): V => {
  const callee = unwrap(node.expression)
  const args = node.arguments
  // expect(…).matcher(…), expect(…).not.matcher(…)
  if (ts.isPropertyAccessExpression(callee)) {
    let owner = unwrap(callee.expression)
    let negated = false
    if (ts.isPropertyAccessExpression(owner) && owner.name.text === 'not') {
      negated = true
      owner = unwrap(owner.expression)
    }
    // expect(findBy…).resolves: the element it waits for, as expect(await findBy…).
    if (ts.isPropertyAccessExpression(owner) && owner.name.text === 'resolves') owner = unwrap(owner.expression)
    if (ts.isPropertyAccessExpression(owner) && owner.name.text === 'not') {
      negated = !negated
      owner = unwrap(owner.expression)
    }
    if (ts.isPropertyAccessExpression(owner) && owner.name.text === 'rejects') return unported('expect(…).rejects')
    if (ts.isCallExpression(owner)) {
      const expectCallee = unwrap(owner.expression)
      if (ts.isIdentifier(expectCallee) && libName(expectCallee.text, run, 'expect') !== undefined && !env.has(expectCallee.text)) {
        const subject = owner.arguments[0]
        if (!subject) return unported('expect of nothing')
        const before = out.length
        try {
          assertion(subject, negated, callee.name.text, args, env, run, out)
        } catch (error) {
          if (!(error instanceof Unported)) throw error
          out.length = before
          expectation(subject, negated, callee.name.text, args, env, run, out, error)
        }
        return { k: 'static', v: undefined }
      }
    }
  }
  if (ts.isPropertyAccessExpression(callee)) {
    const method = callee.name.text
    // A story's play run from another's: `await Other.play?.(context)`.
    if (method === 'play') {
      const owner = unwrap(callee.expression)
      if (!ts.isIdentifier(owner)) return unported('a play of something unnamed')
      const context = args[0] ? evaluate(args[0], env, run, out) : undefined
      if (context?.k !== 'context' && context?.k !== 'object') return unported('a play given a context of its own')
      const other = playOf(owner.text, run, false)
      if (!other) return unported(`${owner.text}'s play, which the translator can't find`)
      out.push(...playSteps(other, run, context))
      return { k: 'static', v: undefined }
    }
    const owner = evaluate(callee.expression, env, run, out)
    // `querySelector('img')?.click()`: done where there is one.
    if (callee.questionDotToken && owner.k === 'el' && owner.maybe && (ELEMENT_ACTIONS.has(method) || method === 'dispatchEvent')) {
      const steps: Step[] = []
      const value = callMethod(owner, method, args, env, run, steps)
      out.push({ if: { assert: 'present', target: owner.t as Json }, steps })
      return value
    }
    return callMethod(owner, method, args, env, run, out)
  }
  // A function of the file's by its name is run step by step, though it could be worked out as a value.
  const fn = ts.isIdentifier(callee) ? resolveName(callee.text, env, run) : evaluate(callee, env, run, out)
  if (fn.k === 'method') return callMethod(fn.of, fn.name, args, env, run, out)
  if (fn.k === 'lib') {
    switch (fn.name) {
      case 'within': {
        const element = args[0] ? evaluate(args[0], env, run, out) : undefined
        if (element?.k === 'root') return { k: 'scope', in: 'story' }
        if (element?.k === 'body' || element?.k === 'document') return { k: 'scope', in: 'document' }
        if (element?.k === 'el') return { k: 'scope', in: element.t }
        if (element?.k === 'js') return { k: 'scope', in: { js: element.e } }
        if (element?.k === 'active') return { k: 'scope', in: { focused: true } }
        return unported("within something it didn't find")
      }
      case 'waitFor': {
        const callback = args[0] ? evaluate(args[0], env, run, out) : undefined
        if (callback?.k !== 'fn') return unported("waitFor of something that isn't a function")
        const options = args[1] ? evaluate(args[1], env, run, out) : undefined
        if (options && options.k !== 'static') return unported("waitFor's options worked out from the page")
        const timeout = (options?.v as { timeout?: number } | undefined)?.timeout
        const steps: Step[] = []
        const result = callFunction(callback, [], run, steps)
        // waitFor(() => canvas.getByRole(…)) waits for the element and gives it.
        if (steps.length === 0 && result.k === 'el') return { k: 'el', t: { ...result.t, wait: timeout ?? true } }
        out.push({ waitFor: steps, ...(timeout !== undefined ? { timeout } : {}) })
        return { k: 'static', v: undefined }
      }
      case 'step': {
        const label = args[0] ? evaluate(args[0], env, run, out) : undefined
        const body = args[1] ? evaluate(args[1], env, run, out) : undefined
        if (label?.k !== 'static' || body?.k !== 'fn') return unported("a step of the play's own making")
        const steps: Step[] = []
        statementsOf(body, run, steps)
        out.push({ step: String(label.v), steps })
        return { k: 'static', v: undefined }
      }
      default:
        return unported(`storybook/test's ${fn.name}`)
    }
  }
  if (fn.k === 'fn') {
    const given = args.map((arg) => (ts.isSpreadElement(arg) ? unported('spread arguments') : evaluate(arg, env, run, out)))
    return callFunction(fn, given, run, out)
  }
  // A check several stories share, from a module of its own (`keepsIn`): said as if the play said it itself.
  const shared = ts.isIdentifier(callee) ? declaredIn(callee.text, run) : undefined
  if (shared) {
    const given = args.map((arg) => evaluate(arg, env, run, out))
    return callFunction({ k: 'fn', node: shared, env: new Env(null) }, given, run, out)
  }
  return unported(`calling ${callee.getText()}`)
}

/** Runs a play-like function's body into `out`, for `step` and `waitFor`. */
const statementsOf = (fn: Extract<V, { k: 'fn' }>, run: Run, out: Step[]) => {
  callFunction(fn, [], run, out)
}

const callMethod = (owner: V, method: string, args: readonly TS.Expression[], env: Env, run: Run, out: Step[]): V => {
  if (owner.k === 'lib' && owner.name === 'userEvent') return userEvent(method, args, env, run, out)
  if (owner.k === 'lib' && owner.name === 'fireEvent') return fireEvent(method, args, env, run, out)
  if (owner.k === 'lib' && owner.name === 'screen') return query(method, 'document', args, env, run, out)
  if (owner.k === 'scope') return query(method, owner.in, args, env, run, out)
  if (owner.k === 'spy') {
    if (method === 'mockClear' || method === 'mockReset') {
      out.push({
        do: 'clearCalls',
        spy: owner.name,
        ...(owner.local ? { local: true, ...(owner.prop === undefined ? {} : { prop: owner.prop }) } : {}),
      })
      return { k: 'static', v: undefined }
    }
    return unported(`a mock's ${method}`)
  }
  // What a play asks of an element's text: said as a check of the text, which both runners read with its whitespace
  // collapsed and its ends trimmed, so only what is the same either way.
  if ((owner.k === 'prop' && owner.prop === 'text') || owner.k === 'trimmed') {
    const ends = owner.k === 'trimmed' ? owner.ends : undefined
    if (method === 'trimStart' || method === 'trimEnd' || method === 'trim') {
      const now = method === 'trim' ? 'both' : method === 'trimStart' ? 'start' : 'end'
      return { k: 'trimmed', t: owner.t, ends: ends === undefined || ends === now ? now : 'both' }
    }
    const given = args[0] ? evaluate(args[0], env, run, out) : undefined
    if (method === 'match' && ends === undefined && given?.k === 'static' && given.v instanceof RegExp && given.v.global)
      return { k: 'found', t: owner.t, text: textOf(given.v) }
    if (given?.k === 'static' && typeof given.v === 'string' && given.v !== '' && !/\s/.test(given.v)) {
      const literal = given.v.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
      if (method === 'includes') return { k: 'says', t: owner.t, text: { regexp: literal } }
      if (method === 'startsWith' && (ends === 'start' || ends === 'both'))
        return { k: 'says', t: owner.t, text: { regexp: `^${literal}` } }
      if (method === 'endsWith' && (ends === 'end' || ends === 'both')) return { k: 'says', t: owner.t, text: { regexp: `${literal}$` } }
    }
    return unported(`a prop's ${method}`)
  }
  // The words of an element selected: a range made of them, and given to the document's selection.
  if (owner.k === 'document' && method === 'createRange') return { k: 'range' }
  if (owner.k === 'document' && method === 'getSelection') return { k: 'selection' }
  if (owner.k === 'range' && method === 'selectNodeContents') {
    owner.words = elementOf(args[0] ? evaluate(args[0], env, run, out) : { k: 'static', v: undefined }, 'selecting')
    return { k: 'static', v: undefined }
  }
  if (owner.k === 'selection') {
    if (method === 'removeAllRanges') return { k: 'static', v: undefined }
    const range = method === 'addRange' && args[0] ? evaluate(args[0], env, run, out) : undefined
    if (range?.k !== 'range' || !range.words) return unported(`the selection's ${method}`)
    out.push({ do: 'selectWords', target: range.words as Json })
    return { k: 'static', v: undefined }
  }
  if (owner.k === 'active' && ELEMENT_ACTIONS.has(method)) return callMethod({ k: 'el', t: { focused: true } }, method, args, env, run, out)
  if ((owner.k === 'el' || owner.k === 'js') && (ELEMENT_ACTIONS.has(method) || method === 'dispatchEvent')) {
    const target = elementOf(owner, method) as Json
    if (method === 'dispatchEvent') {
      const event = args[0] ? evaluate(args[0], env, run, out) : undefined
      if (event?.k !== 'event') return unported('an event of its own making')
      const named = DOM_EVENTS[event.type]
      if (!named) return unported(`an element's dispatchEvent of ${event.type}`)
      out.push({ do: 'fire', event: named, target, ...(event.init === undefined ? {} : { init: { js: event.init } }) })
      return { k: 'static', v: undefined }
    }
    out.push({ do: method === 'click' ? 'fire' : method, ...(method === 'click' ? { event: 'click' } : {}), target })
    return { k: 'static', v: undefined }
  }
  if ((owner.k === 'el' || owner.k === 'js') && (method === 'scrollTo' || method === 'scroll')) {
    const to = args[0] ? evaluate(args[0], env, run, out) : undefined
    const way = (name: string) => {
      const said = to?.k === 'static' || to?.k === 'object' || to?.k === 'js' ? member(to, name, run) : undefined
      return said === undefined
        ? unported('scrolling as far as the page says')
        : said.k === 'static' && said.v === undefined
          ? undefined
          : measureOf(said)
    }
    const [top, left] = [way('top'), way('left')]
    out.push({
      do: 'scroll',
      target: elementOf(owner, 'scrolling') as Json,
      ...(top === undefined ? {} : { top }),
      ...(left === undefined ? {} : { left }),
    })
    return { k: 'static', v: undefined }
  }
  if (owner.k === 'el') {
    if (method === 'getAttribute' || method === 'hasAttribute') {
      const name = args[0] ? evaluate(args[0], env, run, out) : undefined
      if (name?.k !== 'static' || typeof name.v !== 'string') return unported('an attribute worked out from the page')
      return { k: 'prop', t: owner.t, prop: method === 'getAttribute' ? 'attribute' : 'hasAttribute', attribute: name.v }
    }
    if (method === 'scrollIntoView') {
      const how = args[0] ? evaluate(args[0], env, run, out) : undefined
      const block = how?.k === 'static' ? (how.v as { block?: string } | undefined)?.block : undefined
      out.push({ do: 'scroll', target: owner.t as Json, into: true, ...(block === 'center' ? { centre: true } : {}) })
      return { k: 'static', v: undefined }
    }
    if (method === 'setSelectionRange') {
      // field.setSelectionRange(field.value.length, field.value.length): the caret at the end.
      const at = args.map((arg) => (unwrap(arg).getText().endsWith('.value.length') ? 'end' : evaluate(arg, env, run, out)))
      const said = at.map((one) =>
        one === 'end' ? 'end' : one.k === 'static' && typeof one.v === 'number' ? one.v : unported('a caret where the page says'),
      )
      out.push({ do: 'caret', target: owner.t as Json, start: said[0] ?? 'end', end: said[1] ?? said[0] ?? 'end' })
      return { k: 'static', v: undefined }
    }
    if (method === 'closest') {
      const selector = args[0] ? evaluate(args[0], env, run, out) : undefined
      if (selector?.k !== 'static' || typeof selector.v !== 'string')
        return unported('a walk of the DOM by CSS (closest) of a selector worked out from the page')
      // By the role a tag or `[role=…]` names, which a runner finds in the accessibility tree; else by the selector.
      return { k: 'el', t: { closest: roleOfSelector(selector.v) ?? { selector: selector.v }, of: owner.t }, maybe: true }
    }
    if (method === 'compareDocumentPosition') {
      const other = args[0] ? evaluate(args[0], env, run, out) : undefined
      if (other?.k === 'el') return { k: 'position', t: owner.t, other: other.t }
      return unported("where an element is from something it didn't find")
    }
    if (method === 'contains') {
      const inner = args[0] ? evaluate(args[0], env, run, out) : undefined
      if (inner?.k === 'active') return { k: 'prop', t: owner.t, prop: 'focusWithin' }
      return unported('whether an element holds another')
    }
    if (method === 'querySelector' || method === 'querySelectorAll') return bySelector(method, args, owner.t, env, run, out)
    if (method === 'matches') return unported(`a walk of the DOM by CSS (${method})`)
    if (method === 'getBoundingClientRect') return { k: 'rect', t: owner.t }
    if (method === 'getClientRects') return unported(`a measurement of each line (${method})`)
    return unported(`an element's ${method}`)
  }
  if (owner.k === 'style' && method === 'getPropertyValue') {
    const name = args[0] ? evaluate(args[0], env, run, out) : undefined
    if (name?.k !== 'static' || typeof name.v !== 'string') return unported('a style property worked out from the page')
    return { k: 'prop', t: owner.t, prop: 'style', attribute: name.v }
  }
  if (owner.k === 'texts' && method === 'at') {
    const index = args[0] ? evaluate(args[0], env, run, out) : undefined
    if (index?.k === 'static' && typeof index.v === 'number')
      return { k: 'prop', t: elementOf(nth({ k: 'els', t: owner.t }, index.v), 'reading'), prop: 'text' }
    return unported('a text worked out from the page')
  }
  if (owner.k === 'els') {
    if (method === 'at') {
      const index = args[0] ? evaluate(args[0], env, run, out) : undefined
      if (index?.k === 'static' && typeof index.v === 'number') return nth(owner, index.v)
      return unported('an item worked out from the page')
    }
    if (method === 'map') {
      const fn = args[0] ? evaluate(args[0], env, run, out) : undefined
      // items.map((item) => item.textContent)
      if (fn?.k === 'fn' && fn.node.parameters.length === 1 && !ts.isBlock(fn.node.body!)) {
        const probe: Step[] = []
        const each = callFunction(fn, [{ k: 'el', t: { ref: '$item' } }], run, probe)
        // The item's own text, not that of something found in it (`within(card).getAllByRole('button')[0]`).
        const own = each.k === 'prop' && each.t.ref === '$item' && Object.keys(each.t).length === 1
        if (probe.length === 0 && own && each.prop === 'text') return { k: 'texts', t: owner.t }
      }
      return unported('a list mapped to something worked out from the page')
    }
    if (method === 'forEach') return unported('a step for each of a list the page has')
    return unported(`a list's ${method}`)
  }
  if ((owner.k === 'root' || owner.k === 'body' || owner.k === 'document') && (method === 'querySelector' || method === 'querySelectorAll'))
    return bySelector(method, args, owner.k === 'root' ? 'story' : 'document', env, run, out)
  if (
    (owner.k === 'root' || owner.k === 'body' || owner.k === 'document') &&
    (method === 'getElementById' || method === 'getElementsByTagName')
  )
    return unported(`a walk of the DOM by CSS (${method})`)
  if (owner.k === 'static' && owner.v === Math && MEASURE_OPS.has(method)) {
    const of = args.map((one) => measureOf(evaluate(one, env, run, out)) ?? unported(`Math.${method} of something not measured`))
    return { k: 'measure', m: { op: method, of } }
  }
  if (owner.k === 'static' && Array.isArray(owner.v) && method === 'forEach') {
    const fn = args[0] ? evaluate(args[0], env, run, out) : undefined
    if (fn?.k !== 'fn') return unported("forEach of something that isn't a function")
    owner.v.forEach((item, index) =>
      callFunction(
        fn,
        [
          { k: 'static', v: item },
          { k: 'static', v: index },
        ],
        run,
        out,
      ),
    )
    return { k: 'static', v: undefined }
  }
  // A picture's own size, which a play gives one whose picture the web's test page never loads.
  if (owner.k === 'static' && owner.v === Object && method === 'defineProperty') {
    const [picture, name, given] = args.map((arg) => evaluate(arg, env, run, out))
    const side = name?.k === 'static' ? { naturalWidth: 'width', naturalHeight: 'height' }[String(name.v)] : undefined
    const size = given?.k === 'static' ? (given.v as { value?: unknown }).value : undefined
    if ((picture?.k === 'el' || picture?.k === 'js') && side !== undefined && typeof size === 'number') {
      out.push({ do: 'natural', target: elementOf(picture, method) as Json, [side]: size })
      return { k: 'static', v: undefined }
    }
  }
  // A function of a value the play has (`Array.from`), given what only the page has.
  if (owner.k === 'static') return unported(`${method}() of what the page has`)
  return unported(`a ${owner.k}'s ${method}`)
}

/**
 * A test of whether an element is there (`if (first)`, `if (!dialog)`, `x !== undefined`), as the check that decides it;
 * undefined for any other test.
 */
const presence = (node: TS.Expression, env: Env, run: Run, out: Step[]): Step | undefined => {
  let at = unwrap(node)
  let present = true
  while (ts.isPrefixUnaryExpression(at) && at.operator === ts.SyntaxKind.ExclamationToken) {
    present = !present
    at = unwrap(at.operand)
  }
  if (ts.isBinaryExpression(at)) {
    const operator = at.operatorToken.kind
    const nothing = (side: TS.Expression) => {
      const bare = unwrap(side)
      return bare.kind === ts.SyntaxKind.NullKeyword || (ts.isIdentifier(bare) && bare.text === 'undefined')
    }
    const equal = operator === ts.SyntaxKind.EqualsEqualsEqualsToken || operator === ts.SyntaxKind.EqualsEqualsToken
    const unequal = operator === ts.SyntaxKind.ExclamationEqualsEqualsToken || operator === ts.SyntaxKind.ExclamationEqualsToken
    const other = nothing(at.right) ? at.left : nothing(at.left) ? at.right : undefined
    if (!(equal || unequal) || !other) return undefined
    if (equal) present = !present
    at = unwrap(other)
  }
  if (isStatic(at, env, run.story.file)) return undefined
  const scratch: Step[] = []
  let value: V
  try {
    value = evaluate(at, env, run, scratch)
  } catch (error) {
    if (error instanceof Unported) return undefined
    throw error
  }
  if (scratch.length > 0 || value.k !== 'el') return undefined
  out.push(...scratch)
  return { assert: present ? 'present' : 'absent', target: value.t as Json }
}

/** What a play's `if` asks of the page: a check, or several that must all hold, or any of them. */
type Cond = { readonly check: Step } | { readonly all: readonly Cond[] } | { readonly any: readonly Cond[] }

const COMPARES = new Map<TS.SyntaxKind, readonly [is: string, not: boolean]>([
  [ts.SyntaxKind.EqualsEqualsEqualsToken, ['==', false]],
  [ts.SyntaxKind.EqualsEqualsToken, ['==', false]],
  [ts.SyntaxKind.ExclamationEqualsEqualsToken, ['==', true]],
  [ts.SyntaxKind.ExclamationEqualsToken, ['==', true]],
  [ts.SyntaxKind.LessThanToken, ['<', false]],
  [ts.SyntaxKind.LessThanEqualsToken, ['<=', false]],
  [ts.SyntaxKind.GreaterThanToken, ['>', false]],
  [ts.SyntaxKind.GreaterThanEqualsToken, ['>=', false]],
])

/**
 * A test of the page as checks: whether an element is there, a measure against another (`box.width === 0`), and those
 * joined by `&&`, `||` and `!`. Undefined for a test the play can answer itself, or one no check says.
 */
const conditionOf = (node: TS.Expression, env: Env, run: Run, negated = false): Cond | undefined => {
  const at = unwrap(node)
  if (ts.isPrefixUnaryExpression(at) && at.operator === ts.SyntaxKind.ExclamationToken) {
    const inner = unwrap(at.operand)
    // `!element` is whether it is there, which presence reads whole.
    if (ts.isBinaryExpression(inner) || ts.isPrefixUnaryExpression(inner)) return conditionOf(inner, env, run, !negated)
  }
  if (ts.isBinaryExpression(at)) {
    const operator = at.operatorToken.kind
    if (operator === ts.SyntaxKind.AmpersandAmpersandToken || operator === ts.SyntaxKind.BarBarToken) {
      const left = conditionOf(at.left, env, run, negated)
      const right = conditionOf(at.right, env, run, negated)
      if (!left || !right) return undefined
      return (operator === ts.SyntaxKind.AmpersandAmpersandToken) !== negated ? { all: [left, right] } : { any: [left, right] }
    }
  }
  const present = presence(at, env, run, [])
  if (present) return { check: negated ? { ...present, assert: present.assert === 'present' ? 'absent' : 'present' } : present }
  const compares = ts.isBinaryExpression(at) ? COMPARES.get(at.operatorToken.kind) : undefined
  if (!ts.isBinaryExpression(at) || !compares) return undefined
  const scratch: Step[] = []
  let sides: (Json | undefined)[]
  try {
    const [left, right] = [evaluate(at.left, env, run, scratch), evaluate(at.right, env, run, scratch)]
    if (left.k === 'static' && right.k === 'static') return undefined
    sides = [measureOf(left), measureOf(right)]
  } catch (error) {
    if (error instanceof Unported) return undefined
    throw error
  }
  const [left, right] = sides
  if (scratch.length > 0 || left === undefined || right === undefined) return undefined
  const [is, not] = compares
  return { check: { assert: 'measure', left, is, right, ...(not !== negated ? { not: true } : {}) } }
}

/** A test's checks as choices, one inside another, in the order the play asks them: `steps` where it holds, else `otherwise`. */
const choose = (cond: Cond, steps: Step[], otherwise: Step[]): Step[] => {
  if ('check' in cond) return [{ if: cond.check, steps, ...(otherwise.length > 0 ? { else: otherwise } : {}) }]
  const [first, ...rest] = 'all' in cond ? cond.all : cond.any
  if (!first) return 'all' in cond ? steps : otherwise
  if (rest.length === 0) return choose(first, steps, otherwise)
  return 'all' in cond
    ? choose(first, choose({ all: rest }, steps, otherwise), otherwise)
    : choose(first, steps, choose({ any: rest }, steps, otherwise))
}

const nothing = (value: V | undefined) => value === undefined || (value.k === 'static' && value.v === undefined)

/**
 * The steps of a list of statements; what one returns, if it does. `whole` says the list is a function's own, so a
 * `return` on what the page shows leaves the rest of the list as what runs when it doesn't return.
 */
const statements = (list: readonly TS.Statement[], env: Env, run: Run, out: Step[], whole = false): V | undefined => {
  for (const [index, statement] of list.entries()) {
    const before = out.length
    try {
      // A choice on what the page shows beyond whether an element is there, or one that returns: by its checks.
      const cond = ts.isIfStatement(statement) && !statement.elseStatement ? conditionOf(statement.expression, env, run) : undefined
      if (cond && ts.isIfStatement(statement)) {
        const steps: Step[] = []
        const ended = statements([statement.thenStatement], new Env(env), run, steps)
        if (ended && whole && nothing(ended)) {
          const otherwise: Step[] = []
          const after = statements(list.slice(index + 1), env, run, otherwise, true)
          if (!nothing(after)) unported('a return on what the page shows')
          out.push(...choose(cond, steps, otherwise))
          return undefined
        }
        // One on whether an element is there alone, with no return, is the choice said below, with its else.
        const presence = 'check' in cond && (cond.check.assert === 'present' || cond.check.assert === 'absent')
        if (!ended && !presence) {
          out.push(...choose(cond, steps, []))
          continue
        }
      }
      const ended = statementSteps(statement, env, run, out)
      if (ended) return ended
    } catch (error) {
      if (!(error instanceof Unported)) throw error
      // What the statement did before the part it couldn't say isn't kept: the statement is one unported step.
      out.length = before
      out.push({ unported: sourceOf(statement), why: error.message })
      // A name it declares is unknown from here on, so a later use of it is unported too.
      if (ts.isVariableStatement(statement))
        for (const declaration of statement.declarationList.declarations)
          for (const name of freeNamesOfBinding(declaration.name))
            env.set(name, { k: 'unknown', why: `${name}, which the play declared from what it couldn't say` })
      if (ts.isReturnStatement(statement)) throw error
    }
  }
  return undefined
}

const freeNamesOfBinding = (name: TS.BindingName): string[] =>
  ts.isIdentifier(name)
    ? [name.text]
    : name.elements.flatMap((element) => (ts.isOmittedExpression(element) ? [] : freeNamesOfBinding(element.name)))

/** One statement's steps; what it returns, for a `return`. */
const statementSteps = (statement: TS.Statement, env: Env, run: Run, out: Step[]): V | undefined => {
  if (ts.isExpressionStatement(statement)) {
    // An expression alone does something to the page, or nothing worth a step: one that would only be read isn't one.
    const value = evaluate(statement.expression, env, run, out)
    if (value.k === 'js') return unported('something done to what the page works out')
    // But a query that waits (`await c.findByRole(…)`): what comes after it does so once it is there.
    if (value.k === 'el' && value.t.wait !== undefined) out.push({ assert: 'present', target: value.t as Json })
    return undefined
  }
  if (ts.isVariableStatement(statement)) {
    for (const declaration of statement.declarationList.declarations) {
      const value = declaration.initializer ? evaluate(declaration.initializer, env, run, out) : ({ k: 'static', v: undefined } as V)
      bind(declaration.name, value, env, run, out)
    }
    return undefined
  }
  if (ts.isReturnStatement(statement))
    return statement.expression ? evaluate(statement.expression, env, run, out) : { k: 'static', v: undefined }
  if (ts.isBlock(statement)) return statements(statement.statements, new Env(env), run, out)
  if (ts.isIfStatement(statement)) {
    const present = presence(statement.expression, env, run, out)
    if (present) {
      // A choice on whether an element is there: both ways, the page decides which.
      const steps: Step[] = []
      const otherwise: Step[] = []
      if (statements([statement.thenStatement], new Env(env), run, steps)) return unported('a return on what the page shows')
      if (statement.elseStatement && statements([statement.elseStatement], new Env(env), run, otherwise))
        return unported('a return on what the page shows')
      out.push({ if: present, steps, ...(otherwise.length > 0 ? { else: otherwise } : {}) })
      return undefined
    }
    const test = evaluate(statement.expression, env, run, out)
    if (test.k === 'js') {
      const [steps, otherwise]: [Step[], Step[]] = [[], []]
      if (statements([statement.thenStatement], new Env(env), run, steps)) return unported('a return on what the page shows')
      if (statement.elseStatement && statements([statement.elseStatement], new Env(env), run, otherwise))
        return unported('a return on what the page shows')
      out.push({ if: { expect: test.e, to: 'toBeTruthy', args: [] }, steps, ...(otherwise.length > 0 ? { else: otherwise } : {}) })
      return undefined
    }
    if (test.k !== 'static') return unported('a choice on what the page shows')
    const branch = test.v ? statement.thenStatement : statement.elseStatement
    return branch ? statements([branch], new Env(env), run, out) : undefined
  }
  if (ts.isThrowStatement(statement)) {
    const thrown = unwrap(statement.expression)
    const said = ts.isNewExpression(thrown) && thrown.arguments?.[0] ? evaluate(thrown.arguments[0], env, run, out) : undefined
    out.push({ fail: said?.k === 'static' ? String(said.v) : sourceOf(statement.expression) })
    return undefined
  }
  if (ts.isForOfStatement(statement)) {
    const items = evaluate(statement.expression, env, run, out)
    const declaredName = ts.isVariableDeclarationList(statement.initializer) ? statement.initializer.declarations[0]?.name : undefined
    if (items.k === 'els' && declaredName && ts.isIdentifier(declaredName)) {
      // A step for each element a query finds, the loop's name kept for each in turn.
      const as = refName(run, declaredName.text)
      const inner = new Env(env)
      inner.set(declaredName.text, { k: 'el', t: { ref: as } })
      const steps: Step[] = []
      if (statements([statement.statement], inner, run, steps)) return unported('a return from a step for each element')
      out.push({ each: items.t as Json, as, steps })
      return undefined
    }
    if (items.k === 'js' && declaredName) {
      // The steps for each of a list the page works out, whatever it holds.
      const as = refName(run, ts.isIdentifier(declaredName) ? declaredName.text : 'each')
      const inner = new Env(env)
      const steps: Step[] = []
      if (ts.isIdentifier(declaredName)) inner.set(declaredName.text, { k: 'js', e: { n: as } })
      else bind(declaredName, { k: 'js', e: { n: as } }, inner, run, steps)
      if (statements([statement.statement], inner, run, steps)) return unported('a return from a step for each of a list')
      out.push({ loop: as, of: items.e, steps })
      return undefined
    }
    if (items.k !== 'static') return unported('a step for each of a list the page has')
    const list = [...(items.v as Iterable<unknown>)]
    const declared = ts.isVariableDeclarationList(statement.initializer) ? statement.initializer.declarations[0]?.name : undefined
    if (!declared) return unported('a loop over a name declared before it')
    for (const item of list) {
      const inner = new Env(env)
      bind(declared, { k: 'static', v: item }, inner, run, out)
      const ended = statements([statement.statement], inner, run, out)
      if (ended) return ended
    }
    return undefined
  }
  if (ts.isForStatement(statement)) {
    // for (let i = 0; i < n; i++): run as long as the test, which must be known, holds.
    const inner = new Env(env)
    if (statement.initializer && ts.isVariableDeclarationList(statement.initializer))
      for (const declaration of statement.initializer.declarations)
        bind(
          declaration.name,
          declaration.initializer ? evaluate(declaration.initializer, inner, run, out) : { k: 'static', v: undefined },
          inner,
          run,
          out,
        )
    for (let round = 0; round < 200; round += 1) {
      if (statement.condition) {
        const test = evaluate(statement.condition, inner, run, out)
        if (test.k !== 'static') return unported('a loop that runs while the page says')
        if (!test.v) return undefined
      }
      const ended = statements([statement.statement], new Env(inner), run, out)
      if (ended) return ended
      if (statement.incrementor) {
        const step = unwrap(statement.incrementor)
        if ((ts.isPostfixUnaryExpression(step) || ts.isPrefixUnaryExpression(step)) && ts.isIdentifier(step.operand)) {
          const was = inner.get(step.operand.text)
          if (was?.k !== 'static' || typeof was.v !== 'number') return unported('a loop counted by the page')
          inner.assign(step.operand.text, { k: 'static', v: was.v + (step.operator === ts.SyntaxKind.MinusMinusToken ? -1 : 1) })
        } else evaluate(step, inner, run, out)
      }
    }
    return unported("a loop that doesn't end")
  }
  if (ts.isFunctionDeclaration(statement) && statement.name) {
    env.set(statement.name.text, { k: 'fn', node: statement, env })
    return undefined
  }
  if (ts.isEmptyStatement(statement)) return undefined
  return unported(`a ${ts.SyntaxKind[statement.kind]}`)
}

/* ---- Finding each story's play ------------------------------------------------------------------------------- */

type Fn = Extract<V, { k: 'fn' }>

/** The `play` an object as written gives: undefined where it gives none, null where it takes one away (`play: false`). */
const playInObject = (object: TS.ObjectLiteralExpression, env: Env, run: Run, seen: Set<string>): Fn | null | undefined => {
  let found: Fn | null | undefined
  for (const property of object.properties) {
    if (ts.isSpreadAssignment(property)) {
      const inner = playInValue(property.expression, env, run, seen)
      if (inner !== undefined) found = inner
    } else if (ts.isPropertyAssignment(property) && property.name.getText() === 'play') {
      const value = unwrap(property.initializer)
      if (value.kind === ts.SyntaxKind.FalseKeyword || value.kind === ts.SyntaxKind.NullKeyword) found = null
      else if (ts.isIdentifier(value) && value.text === 'undefined') found = undefined
      else found = playFunction(value, env, run, seen)
    } else if (ts.isMethodDeclaration(property) && property.name.getText() === 'play') return unported('a play written as a method')
  }
  return found
}

/** The play of a story however it is written: an object, the name of one, a call of a function that makes one. */
const playInValue = (node: TS.Expression, env: Env, run: Run, seen: Set<string>): Fn | null | undefined => {
  const at = unwrap(node)
  const file = run.story.file
  if (ts.isObjectLiteralExpression(at)) return playInObject(at, env, run, seen)
  if (ts.isIdentifier(at)) {
    if (seen.has(at.text)) return undefined
    seen.add(at.text)
    const declared = file.declarations.get(at.text)
    return declared && ts.isVariableDeclaration(declared) && declared.initializer
      ? playInValue(declared.initializer, file.scope, run, seen)
      : undefined
  }
  if (ts.isCallExpression(at)) {
    // A story a function makes: run it, and read the play off what it gives.
    const made = evaluate(at, env, run, [])
    const play =
      made.k === 'object' ? made.props.get('play')?.() : made.k === 'static' ? undefined : unported('a story made of what the page shows')
    return play?.k === 'fn' ? play : undefined
  }
  return undefined
}

/** A play as written: a function, one of the file's by its name, another story's (`Other.play`), or what a function makes. */
const playFunction = (node: TS.Expression, env: Env, run: Run, seen: Set<string>): Fn | undefined => {
  const at = unwrap(node)
  if (ts.isPropertyAccessExpression(at) && at.name.text === 'play' && ts.isIdentifier(unwrap(at.expression)))
    return playInValue(unwrap(at.expression), run.story.file.scope, run, seen) ?? undefined
  const value = evaluate(at, env, run, [])
  return value.k === 'fn' ? value : undefined
}

/** A story's play: its own, through the stories it spreads and the functions that make it, else its meta's. */
const playOf = (exportName: string, run: Run, withMeta: boolean): Fn | undefined => {
  const file = run.story.file
  const own = playInValue(ts.factory.createIdentifier(exportName), file.scope, run, new Set())
  if (own !== undefined || !withMeta || !file.meta) return own ?? undefined
  return playInObject(file.meta, file.scope, run, new Set()) ?? undefined
}

/** A play's steps: its function run on the story's context. */
const playSteps = (fn: Fn, run: Run, context: V = { k: 'context', story: run.story }): Step[] => {
  const out: Step[] = []
  run.depth += 1
  try {
    const env = new Env(fn.env)
    const [parameter] = fn.node.parameters
    if (parameter) bind(parameter.name, context, env, run, out)
    const body = fn.node.body
    if (!body) return [{ unported: 'the play', why: 'a play with no body' }]
    if (ts.isBlock(body)) statements(body.statements, env, run, out, true)
    else statements([ts.factory.createExpressionStatement(body)], env, run, out)
  } catch (error) {
    if (!(error instanceof Unported)) throw error
    out.push({ unported: sourceOf(fn.node), why: error.message })
  } finally {
    run.depth -= 1
  }
  return out
}

/* ---- The run ------------------------------------------------------------------------------------------------------ */

const glob = (pattern: string) =>
  new RegExp(
    `^${pattern
      .replace(/[.+^${}()|[\]\\]/g, '\\$&')
      .replace(/\*/g, '.*')
      .replace(/\?/g, '.')}$`,
  )
const wanted = storiesPattern === undefined ? undefined : storiesPattern.split(',').map(glob)

const storyFiles = [...new Bun.Glob('src/**/*.stories.tsx').scanSync(kit), ...new Bun.Glob('workbench/**/*.stories.tsx').scanSync(kit)]
  .map(posix)
  .sort(byCode)

interface Written {
  readonly file: string
  readonly export: string
  readonly steps: Step[]
}
const plays = new Map<string, Written>()

/**
 * Each mock handler among a story's args, by its path there (`onOpen`, `question.onAnswer`, `needs.1.onOpen`,
 * `run.props.onRun`), and those of them that share their key with another function of the args, which the stories
 * data names alike (`$fn`, by its key).
 */
const spiesIn = (args: Readonly<Record<string, unknown>>) => {
  const spies = new Map<unknown, string>()
  const named = new Map<string, Set<unknown>>()
  const walk = (value: unknown, path: string, key: string, depth: number, listed: boolean) => {
    if (typeof value === 'function') {
      const under = named.get(key) ?? new Set()
      named.set(key, under.add(value))
      // One straight in a list has no key of its own to be read by.
      if (isMock(value) && !spies.has(value) && !/^\d+$/.test(key)) spies.set(value, path)
      return
    }
    if (depth > 3 || value === null || typeof value !== 'object') return
    if (Array.isArray(value)) {
      // A list's items are one level, with the list: `needs.1.onOpen` is as deep as `question.onAnswer`.
      if (!listed) value.forEach((item, index) => walk(item, `${path}.${index}`, String(index), depth, true))
      return
    }
    if (Object.getPrototypeOf(value) !== Object.prototype) return
    for (const [name, item] of Object.entries(value)) walk(item, path === '' ? name : `${path}.${name}`, name, depth + 1, false)
  }
  walk(args, '', '', 0, false)
  const shared = new Set<unknown>()
  for (const [mock, path] of spies) if ((named.get(path.split('.').at(-1)!)?.size ?? 0) > 1) shared.add(mock)
  return { spies, shared }
}
const unread: string[] = []

/** The steps inside a step: a labelled step's, a wait's, a choice's. */
const inside = (step: Step): Step[] =>
  ['steps', 'waitFor', 'else'].flatMap((key) => (Array.isArray(step[key]) ? (step[key] as Step[]) : []))

const countUnported = (steps: readonly Step[]): number =>
  steps.reduce((sum, step) => sum + ('unported' in step ? 1 : 0) + countUnported(inside(step)), 0)

for (const file of storyFiles) {
  let module: Readonly<Record<string, unknown>>
  try {
    module = (await import(join(kit, file))) as Record<string, unknown>
  } catch (error) {
    unread.push(`${file}: it doesn't import: ${messageOf(error)}`)
    continue
  }
  let inputs: CsfInput[]
  try {
    inputs = loadCsf(readFileSync(join(kit, file), 'utf8'), {
      fileName: file,
      makeTitle: (title) => title ?? fail(`${file} has no title`),
    }).parse().indexInputs
  } catch (error) {
    unread.push(`${file}: Storybook's CSF tools can't read it: ${messageOf(error)}`)
    continue
  }
  const stories = readFile(file, module)
  const meta = (module.default ?? {}) as Annotations
  // Two exports can make one id; the preview renders the one last in code-point order, as stories.ts says.
  const byId = new Map<string, CsfInput>()
  for (const input of inputs) {
    const id = input.__id ?? toId(input.title, input.name ?? storyNameFromExport(input.exportName))
    const other = byId.get(id)
    if (!other || byCode(other.exportName, input.exportName) < 0) byId.set(id, input)
  }
  for (const [id, input] of byId) {
    if (wanted && !wanted.some((pattern) => pattern.test(id))) continue
    const exported = module[input.exportName]
    const story = (typeof exported === 'function' ? { play: (exported as Annotations).play } : (exported ?? {})) as Annotations
    const runtimePlay = story.play ?? meta.play
    if (typeof runtimePlay !== 'function') continue
    const args = { ...preview.args, ...meta.args, ...story.args }
    const render = story.render ?? meta.render
    // A render that takes nothing draws nothing of the args.
    const drawsArgs = typeof render !== 'function' || render.length > 0
    const ownRender = typeof story.render === 'function'
    const storyPlay: StoryPlay = { id, exportName: input.exportName, file: stories, args, ...spiesIn(args), ownRender, drawsArgs }
    const run: Run = { story: storyPlay, refs: new Map(), depth: 0 }
    let steps: Step[]
    try {
      const fn = playOf(input.exportName, run, true)
      steps = fn ? playSteps(fn, run) : [{ unported: 'the play', why: "the translator can't find where the play is written" }]
    } catch (error) {
      if (!(error instanceof Unported)) throw error
      steps = [{ unported: 'the play', why: error.message }]
    }
    plays.set(id, { file, export: input.exportName, steps })
  }
}

/* ---- The report ----------------------------------------------------------------------------------------------- */

const areaOf = (file: string) => (file.startsWith('src/') ? file.split('/')[1]! : file.split('/')[0]!)
const areas = new Map<string, { plays: number; whole: number; steps: number; unported: number }>()
const whys = new Map<string, { count: number; plays: Set<string>; example: string }>()
const gather = (id: string, steps: readonly Step[]) => {
  for (const step of steps) {
    if ('unported' in step) {
      const why = (step.why as string | undefined) ?? ''
      const entry = whys.get(why) ?? { count: 0, plays: new Set<string>(), example: step.unported as string }
      entry.count += 1
      entry.plays.add(id)
      whys.set(why, entry)
    }
    gather(id, inside(step))
  }
}
for (const [id, play] of plays) {
  const area = areaOf(play.file)
  const entry = areas.get(area) ?? { plays: 0, whole: 0, steps: 0, unported: 0 }
  const missing = countUnported(play.steps)
  entry.plays += 1
  entry.whole += missing === 0 ? 1 : 0
  entry.unported += missing
  areas.set(area, entry)
  gather(id, play.steps)
}
const total = [...areas.values()].reduce((sum, area) => ({ plays: sum.plays + area.plays, whole: sum.whole + area.whole }), {
  plays: 0,
  whole: 0,
})
const percent = (part: number, whole: number) => (whole === 0 ? '–' : `${((100 * part) / whole).toFixed(1)}%`)
say(
  `${total.plays} plays: ${total.whole} with every step (${percent(total.whole, total.plays)}), ${total.plays - total.whole} with steps it can't say`,
)
for (const [area, entry] of [...areas].sort(([a], [b]) => byCode(a, b)))
  say(
    `  ${area.padEnd(12)} ${String(entry.plays).padStart(4)} plays, ${String(entry.whole).padStart(4)} whole (${percent(entry.whole, entry.plays)}), ${entry.unported} unported steps`,
  )
const ranked = [...whys].sort(([, a], [, b]) => b.plays.size - a.plays.size || b.count - a.count)
say(`what it can't say, by the plays it is in:`)
for (const [why, entry] of ranked.slice(0, listUnported ? ranked.length : 25))
  say(
    `  ${String(entry.plays.size).padStart(4)} plays, ${String(entry.count).padStart(4)} steps: ${why}  (e.g. ${entry.example.slice(0, 140)})`,
  )
for (const line of unread) say(`  unread: ${line}`)
const each = (steps: readonly Step[]): Step[] => steps.flatMap((step) => [step, ...each(inside(step))])
if (listUnported)
  for (const [id, play] of plays)
    for (const step of each(play.steps))
      if ('unported' in step) say(`  ${id}: ${(step.unported as string).slice(0, 200)} — ${step.why as string}`)

/* ---- Writing or checking ---------------------------------------------------------------------------------------- */

if (wanted === undefined) {
  const files = new Map<string, string>()
  for (const area of [...new Set([...plays.values()].map((play) => areaOf(play.file)))].sort(byCode)) {
    const entries = [...plays].filter(([, play]) => areaOf(play.file) === area)
    const written = {
      format: 1,
      plays: Object.fromEntries(
        entries.map(([id, play]) => {
          const missing = countUnported(play.steps)
          return [id, { file: play.file, export: play.export, ...(missing > 0 ? { unported: missing } : {}), steps: play.steps }]
        }),
      ),
    }
    files.set(`${area}.json`, `${JSON.stringify(written, null, 1)}\n`)
  }
  const existing = existsSync(output) ? readdirSync(output).filter((file) => file.endsWith('.json')) : []
  const stale = existing.filter((file) => !files.has(file))
  const changed = [...files].filter(([file, text]) => !existsSync(join(output, file)) || readFileSync(join(output, file), 'utf8') !== text)
  const shown = relative(root, output)
  if (check) {
    if (changed.length > 0 || stale.length > 0) {
      for (const [file] of changed) console.error(`  ${file} is stale`)
      for (const file of stale) console.error(`  ${file} is written by nothing`)
      fail(`${shown} is stale: run bun apps/native/scripts/plays.ts`)
    }
    say(`${shown} is up to date`)
  } else {
    mkdirSync(output, { recursive: true })
    for (const [file, text] of changed) writeFileSync(join(output, file), text)
    for (const file of stale) rmSync(join(output, file))
    say(`${changed.length === 0 && stale.length === 0 ? 'unchanged' : `wrote ${changed.length}, removed ${stale.length}`}: ${shown}`)
  }
}
// What the kit's modules left running (jsdom's timers) would keep Bun from ending.
// A story file left out is a story nobody compares.
process.exit(unread.length > 0 ? 1 : 0)
