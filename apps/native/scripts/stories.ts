/*
 * The kit's stories and its demo world as data, for the native gallery (docs/plans/native.md, "The kit": stories are
 * data first). For every story of packages/ui's *.stories.tsx: its id, title and name as Storybook's index names them,
 * the component it shows, its args and the defaults of the props they leave out, what it renders when that isn't its
 * component from its args, its decorators, how it is drawn (layout, theme, background, viewport and the other
 * parameters a drawing reads) and whether it has a play. For every module of src/fixtures, each of its exports. It
 * writes apps/native/crates/gallery/data, a file per area of the kit and per fixture, whose README.md says the format,
 * and with `--check` writes nothing and fails where a file there isn't what it would write.
 *
 *   bun apps/native/scripts/stories.ts [--check] [--index <a Storybook build's index.json>]
 *
 * With --index it also holds its ids to a build's, and says which differ.
 *
 * Each stories module is imported here, under Bun, as the kit's story tests import it under Vitest: on jsdom, with a
 * CSS module read as its class names and an asset imported by URL as its path. Storybook's own CSF tools read each
 * file for its stories' ids, names and order, as its indexer does, and the module's exports give their values. A
 * render or a decorator is called once, outside React, with hooks that answer with their first values, and what it
 * returns is written as the elements it makes: a component a module of the kit exports by that export, with the display
 * its root has (followed through its first render to the first HTML element and that element's CSS), and one none
 * does, the story's own, with what it renders too.
 *
 * What isn't JSON is written as a placeholder that says what it is, and an object of the demo world as a reference to
 * where its fixture's file has it (README.md). The clock reads one fixed instant, in UTC, and Math.random is seeded by
 * the story, so what a story makes of the time or of chance is the same on every run.
 */

import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, sep } from 'node:path'

// Before anything makes a Date: the kit's local dates (`new Date(2026, 11, 10)`) are the same instant everywhere.
process.env.TZ = 'UTC'

const root = join(import.meta.dir, '../../..')
const kit = join(root, 'packages/ui')
const output = join(root, 'apps/native/crates/gallery/data')
const check = process.argv.includes('--check')
const indexArgument = process.argv.indexOf('--index')
const indexFile = indexArgument === -1 ? undefined : process.argv[indexArgument + 1]

/** Stops, saying why. */
const fail = (why: string): never => {
  console.error(`stories: ${why}`)
  process.exit(1)
}
/** Says a line on standard output: what the script made, for the person who ran it. */
const say = (line: string) => process.stdout.write(`${line}\n`)
const byCode = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0)
const posix = (path: string) => path.split(sep).join('/')
const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error)).split('\n')[0]!.slice(0, 300)
const fromKit = (name: string) => Bun.resolveSync(name, kit)
const modulesOf = (pattern: string) => [...new Bun.Glob(pattern).scanSync(kit)].map(posix)

/* ---- The page: a clock, chance, a DOM and the kit's assets ------------------------------------------------------- */

/** The instant the clock reads while stories are made: what a story makes of `Date.now()` is relative to it. */
const NOW = Date.UTC(2026, 11, 10, 12)
const RealDate = Date
class FixedDate extends RealDate {
  constructor(...given: Array<string | number | Date>) {
    // `new Date()` is the fixed instant; any other date is the one it names.
    super(...((given.length === 0 ? [NOW] : given) as [number]))
  }
  static override now() {
    return NOW
  }
}
globalThis.Date = FixedDate as DateConstructor

/** Mulberry32, seeded by each story's id before it is made. */
let chance = 0
Math.random = () => {
  chance = (chance + 0x6d2b79f5) | 0
  let t = Math.imul(chance ^ (chance >>> 15), chance | 1)
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
const seed = (text: string) => {
  let hash = 2166136261
  for (let at = 0; at < text.length; at++) hash = Math.imul(hash ^ text.charCodeAt(at), 16777619)
  chance = hash | 0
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
// jsdom has no media queries: as the kit's tests do, one that matches nothing.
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
// Nor a 2D context: as in the tests, one that draws nothing, which the kit's measures read as no measure.
;(page.window.HTMLCanvasElement as typeof HTMLCanvasElement).prototype.getContext = () => null

/** A CSS module's classes, each read as `<its file from the kit>#<class>`: where its rules are, for a port to read. */
const classes = (path: string) => {
  const file = posix(relative(kit, path))
  return new Proxy({}, { get: (_, name) => (typeof name === 'string' ? `${file}#${name}` : undefined) })
}
Bun.plugin({
  name: 'the kit as Vite reads it',
  setup(build) {
    build.onLoad({ filter: /\.module\.css$/ }, ({ path }) => ({ loader: 'object', exports: { default: classes(path) } }))
    build.onLoad({ filter: /\.css$/ }, () => ({ loader: 'object', exports: {} }))
    // `?url`: the asset's path from the repository's root, where a port finds the file.
    build.onResolve({ filter: /\?url$/ }, ({ path, importer }) => ({ path: join(dirname(importer), path.slice(0, -'?url'.length)) }))
    build.onLoad({ filter: /\.(gif|png|jpg|webp|svg|webm|mp4)$/ }, ({ path }) => ({
      loader: 'object',
      exports: { default: posix(relative(root, path)) },
    }))
  },
})

/* ---- What Storybook and React give ------------------------------------------------------------------------------ */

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
const { combineParameters } = (await import(fromKit('storybook/preview-api'))) as {
  combineParameters: (...parameters: Array<Readonly<Record<string, unknown>> | undefined>) => Record<string, unknown>
}
interface Viewport {
  readonly name?: string
  readonly styles?: { readonly width?: string; readonly height?: string }
}
const { MINIMAL_VIEWPORTS, INITIAL_VIEWPORTS } = (await import(fromKit('storybook/viewport'))) as {
  MINIMAL_VIEWPORTS: Record<string, Viewport>
  INITIAL_VIEWPORTS: Record<string, Viewport>
}
/** react-docgen, which the kit's Storybook reads its components' props with (`reactDocgen: 'react-docgen'`). */
interface Documented {
  readonly displayName?: string
  readonly props?: Record<string, { readonly defaultValue?: { readonly value: string; readonly computed: boolean } }>
}
const docgen = (await import(Bun.resolveSync('react-docgen', dirname(fromKit('@storybook/react-vite'))))) as {
  parse: (code: string, options: { filename: string; resolver: unknown; importer: unknown }) => Documented[]
  builtinResolvers: { FindExportedDefinitionsResolver: new () => unknown }
  builtinImporters: { ignoreImporter: unknown }
}

interface Context {
  readonly $$typeof: symbol
  readonly _currentValue: unknown
  readonly displayName?: string
}
interface Element {
  readonly $$typeof: symbol
  readonly type: unknown
  readonly props: Readonly<Record<string, unknown>>
}
const React = (await import(fromKit('react'))) as {
  readonly __CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE: { H: unknown }
}
const internals = React.__CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE

type Render = (args: Readonly<Record<string, unknown>>, context: object) => unknown
type Decorator = (story: (update?: object) => unknown, context: object) => unknown
/** A story, its file's meta or the kit's preview: what of them this reads. */
interface Annotations {
  readonly title?: string
  readonly component?: unknown
  readonly args?: Readonly<Record<string, unknown>>
  readonly argTypes?: Readonly<Record<string, unknown>>
  readonly parameters?: Readonly<Record<string, unknown>>
  readonly globals?: Readonly<Record<string, unknown>>
  readonly initialGlobals?: Readonly<Record<string, unknown>>
  readonly decorators?: Decorator | readonly Decorator[]
  readonly render?: Render
  readonly play?: unknown
}

/* ---- First renders, outside React ------------------------------------------------------------------------------- */

const symbol = (name: string) => Symbol.for(`react.${name}`)
const ELEMENTS = new Set([symbol('transitional.element'), symbol('element')])
const isElement = (value: object): value is Element => ELEMENTS.has((value as Element).$$typeof)
const isContext = (value: unknown): value is Context =>
  typeof value === 'object' && value !== null && (value as Context).$$typeof === symbol('context')

let ids = 0
const nothing = () => {}
/** Each hook as a component's first render has it: its initial value, and a setter that does nothing. */
const hooks: Record<string, (...given: never[]) => unknown> = {
  readContext: (context: Context) => context._currentValue,
  useContext: (context: Context) => context._currentValue,
  use: (usable: unknown) => {
    if (isContext(usable)) return usable._currentValue
    throw new Error('it waits on a promise as it renders')
  },
  useState: (initial: unknown) => [typeof initial === 'function' ? (initial as () => unknown)() : initial, nothing],
  useReducer: (_: unknown, initial: unknown, init?: (initial: unknown) => unknown) => [init ? init(initial) : initial, nothing],
  useRef: (initial: unknown) => ({ current: initial }),
  useMemo: (make: () => unknown) => make(),
  useCallback: (callback: unknown) => callback,
  useEffectEvent: (callback: unknown) => callback,
  useEffect: nothing,
  useLayoutEffect: nothing,
  useInsertionEffect: nothing,
  useImperativeHandle: nothing,
  useDebugValue: nothing,
  useId: () => `«r${(ids++).toString(32)}»`,
  useDeferredValue: (value: unknown) => value,
  useTransition: () => [false, nothing],
  useSyncExternalStore: (_: unknown, snapshot: () => unknown) => snapshot(),
  useOptimistic: (state: unknown) => [state, nothing],
  useActionState: (_: unknown, initial: unknown) => [initial, nothing, false],
  useFormState: (_: unknown, initial: unknown) => [initial, nothing, false],
  useHostTransitionStatus: () => ({ pending: false, data: null, method: null, action: null }),
  useMemoCache: (size: number) => Array.from({ length: size }, () => symbol('memo_cache_sentinel')),
  useCacheRefresh: () => nothing,
}
const dispatcher = new Proxy(hooks, {
  get: (known, name) =>
    known[name as string] ??
    (() => {
      throw new Error(`it calls ${String(name)}, which a first render here doesn't answer`)
    }),
})

/** What `make` returns when called as React would call it for its first render, or why it threw. */
const firstRender = (make: () => unknown): { readonly made: unknown } | { readonly thrown: string } => {
  const before = internals.H
  internals.H = dispatcher
  try {
    return { made: make() }
  } catch (error) {
    return { thrown: messageOf(error) }
  } finally {
    internals.H = before
  }
}

/** Where a story goes in a decorator: written as `{"$story": true}`. */
const STORY = { story: true }
const storyStandIn: (update?: object) => unknown = () => STORY

/* ---- Loading the kit -------------------------------------------------------------------------------------------- */

const preview = ((await import(join(kit, '.storybook/preview.tsx'))) as { default: Annotations }).default
const unread: Array<{ readonly file: string; readonly why: string }> = []

/** A module of the kit, by its path from packages/ui, or why it doesn't import. */
const load = async (file: string): Promise<Readonly<Record<string, unknown>> | undefined> => {
  try {
    return (await import(join(kit, file))) as Record<string, unknown>
  } catch (error) {
    unread.push({ file, why: messageOf(error) })
    return undefined
  }
}

const fixtureFiles = modulesOf('src/fixtures/**/*.{ts,tsx}').sort(byCode)
const fixtureName = (file: string) => file.replace(/^src\/fixtures\//, '').replace(/\.tsx?$/, '')
const fixtures = new Map<string, Readonly<Record<string, unknown>>>()
for (const file of fixtureFiles) {
  const module = await load(file)
  if (module) fixtures.set(file, module)
}

const storyFiles = [...modulesOf('src/**/*.stories.tsx'), ...modulesOf('workbench/**/*.stories.tsx')].sort(byCode)
const storyModules = new Map<string, Readonly<Record<string, unknown>>>()
for (const file of storyFiles) {
  const module = await load(file)
  if (module) storyModules.set(file, module)
}

/** Where each component and function the kit exports is defined: its module and its export there. */
interface Origin {
  readonly module: string
  readonly name: string
}
const origins = new Map<unknown, Origin>()
// A module defines what it exports; an area's index.ts only passes its parts on, so it names what no other module does.
const kitFiles = modulesOf('src/**/*.{ts,tsx}')
  .filter((file) => !file.endsWith('.stories.tsx') && !file.endsWith('.d.ts'))
  .sort((a, b) => Number(a.endsWith('/index.ts')) - Number(b.endsWith('/index.ts')) || byCode(a, b))
for (const file of kitFiles) {
  const module = fixtures.get(file) ?? (await load(file))
  for (const [name, value] of Object.entries(module ?? {}).sort(([a], [b]) => byCode(a, b)))
    if ((typeof value === 'function' || (typeof value === 'object' && value !== null)) && !origins.has(value))
      origins.set(value, { module: file, name })
}
/** The kit's entries (`@althar/ui/primitives`), by what each exports. */
const entries = new Map<unknown, string>()
const kitPackage = JSON.parse(readFileSync(join(kit, 'package.json'), 'utf8')) as { name: string; exports: Record<string, string> }
for (const [entry, file] of Object.entries(kitPackage.exports).sort(([a], [b]) => byCode(a, b))) {
  if (!/\.tsx?$/.test(file)) continue
  for (const value of Object.values((await load(file.replace(/^\.\//, ''))) ?? {}))
    if (!entries.has(value)) entries.set(value, `${kitPackage.name}${entry.slice(1)}`)
}

/* ---- Writing a value -------------------------------------------------------------------------------------------- */

type Json = null | boolean | number | string | Json[] | { [key: string]: Json }

/** Every object of the demo world, by where its fixture's file has it: `world/models#/MODEL_LIST/0`. */
const owners = new Map<object, string>()

interface Scope {
  /** The fixture being written, whose file an object of the demo world met for the first time is written in. */
  readonly fixture?: string
  /** In a story's render and decorators: the objects of its args, written as the arg each is. */
  readonly args?: ReadonlyMap<object, string>
  /** How many of the story's own components this is inside. */
  readonly depth: number
  /** Where a render or a decorator threw, for the summary. */
  readonly thrown: string[]
}
/** As deep as a story's own components are followed, each with what it renders. */
const DEPTH = 4

const pointer = (path: string, key: string | number) => `${path}/${String(key).replaceAll('~', '~0').replaceAll('/', '~1')}`
const sortedEntries = (object: object) => Object.entries(object).sort(([a], [b]) => byCode(a, b))

/** What a function is: an export of the kit by its name and module, a mock by what it stands for, else by its name. */
const writeFunction = (value: (...given: never[]) => unknown, key: string): Json => {
  const origin = origins.get(value)
  if (origin) return { $fn: origin.name, module: origin.module }
  if ((value as { _isMockFunction?: boolean })._isMockFunction === true) return { $fn: key, mock: true }
  return { $fn: value.name === '' ? key : value.name }
}

/** A component, as an element names it: its export and module where the kit exports it, `local` where none does. */
const describe = (type: unknown): { readonly name: string; readonly module?: string; readonly call?: (props: object) => unknown } => {
  if (typeof type === 'string') return { name: type }
  if (typeof type === 'symbol') {
    const name = (type.description ?? '').replace(/^react\./, '').replace(/(?:^|_)(\w)/g, (_, letter: string) => letter.toUpperCase())
    return { name: name || 'Symbol' }
  }
  const origin = origins.get(type)
  if (typeof type === 'function') {
    const component = type as ((props: object) => unknown) & { displayName?: string; prototype?: { isReactComponent?: object } }
    if (origin) return { name: origin.name, module: origin.module }
    const name = component.displayName ?? (component.name || 'Anonymous')
    return component.prototype?.isReactComponent ? { name } : { name, call: component }
  }
  if (typeof type === 'object' && type !== null) {
    const exotic = type as { $$typeof?: symbol; type?: unknown; render?: (props: object, ref: unknown) => unknown; displayName?: string }
    if (origin) return { name: origin.name, module: origin.module }
    if (exotic.$$typeof === symbol('memo')) {
      const inner = describe(exotic.type)
      return { ...inner, name: exotic.displayName ?? inner.name }
    }
    if (exotic.$$typeof === symbol('forward_ref')) {
      const render = exotic.render
      return {
        name: exotic.displayName ?? (render?.name || 'ForwardRef'),
        ...(render && { call: (props: object) => render(props, (props as { ref?: unknown }).ref ?? null) }),
      }
    }
    if (exotic.$$typeof === symbol('context')) return { name: exotic.displayName ?? 'Context' }
    if (exotic.$$typeof === symbol('consumer')) return { name: 'Context.Consumer' }
    if (exotic.$$typeof === symbol('lazy')) return { name: 'Lazy' }
  }
  return { name: 'Unknown' }
}

/* ---- How a component of the kit sits where it's put ------------------------------------------------------------- */

/** Chromium's `display` for an element of each tag, where it isn't `inline`. */
const TAG_DISPLAYS: Readonly<Record<string, string>> = {
  ...Object.fromEntries(['button', 'input', 'select', 'textarea', 'meter', 'progress'].map((tag) => [tag, 'inline-block'])),
  ...Object.fromEntries(
    [
      'div',
      'p',
      'ul',
      'ol',
      'section',
      'article',
      'nav',
      'header',
      'footer',
      'main',
      'aside',
      'figure',
      'figcaption',
      'form',
      'fieldset',
      'h1',
      'h2',
      'h3',
      'h4',
      'h5',
      'h6',
      'pre',
      'blockquote',
      'dl',
      'dt',
      'dd',
      'hr',
      'details',
      'summary',
      'dialog',
      'menu',
      'address',
      'search',
    ].map((tag) => [tag, 'block']),
  ),
  li: 'list-item',
  table: 'table',
}

/** What of a root's CSS places it among its parent's children, besides its `display`: how it grows and aligns in a
 * flex or grid parent, how wide it is, and where it sits in a line. */
const PLACING = ['flex', 'flex-grow', 'flex-shrink', 'flex-basis', 'align-self', 'width', 'min-width', 'max-width', 'vertical-align']

/** Each CSS module's classes' `display` and placing declarations, by the class's name: as a rule of the class alone
 * sets them, last wins. */
const moduleRules = new Map<string, ReadonlyMap<string, ReadonlyMap<string, string>>>()
const rulesOf = (file: string): ReadonlyMap<string, ReadonlyMap<string, string>> => {
  const known = moduleRules.get(file)
  if (known) return known
  const rules = new Map<string, Map<string, string>>()
  moduleRules.set(file, rules)
  let css = ''
  try {
    css = readFileSync(join(kit, file), 'utf8')
  } catch {
    return rules
  }
  // Comments, then every at-rule's block (a query's rules hold only where it matches): what's left is the plain rules.
  css = css.replace(/\/\*[\s\S]*?\*\//g, '')
  for (let at = css.search(/@[\w-]+[^{;]*\{/); at !== -1; at = css.search(/@[\w-]+[^{;]*\{/)) {
    let depth = 0
    let end = css.indexOf('{', at)
    for (; end < css.length; end++) {
      if (css[end] === '{') depth++
      else if (css[end] === '}' && --depth === 0) break
    }
    css = css.slice(0, at) + css.slice(end + 1)
  }
  for (const [, selectors = '', body = ''] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const names = selectors
      .split(',')
      .map((selector) => /^\s*\.([\w-]+)\s*$/.exec(selector)?.[1])
      .filter((name): name is string => name !== undefined)
    if (names.length === 0) continue
    const declared = new Map<string, string>()
    // `composes: other`: the class has the other's rules first; `from` another file isn't followed here.
    for (const other of /composes:\s*([\w\s-]+?)\s*(?:;|$)/.exec(body)?.[1]?.split(/\s+/) ?? [])
      for (const [property, value] of rules.get(other) ?? []) declared.set(property, value)
    for (const [, property = '', value = ''] of body.matchAll(/(?:^|;)\s*([\w-]+)\s*:\s*([^;]+?)\s*(?=;|$)/g))
      if (property === 'display' || PLACING.includes(property)) declared.set(property, value)
    for (const name of names) rules.set(name, new Map([...(rules.get(name) ?? []), ...declared]))
  }
  return rules
}

/** An HTML element's `display` and placing declarations: its inline style's, over its classes' (the last that sets
 * each), over its tag's `display`. */
const hostRules = (tag: string, props: Readonly<Record<string, unknown>>): Map<string, string> => {
  const rules = new Map<string, string>()
  for (const name of typeof props.className === 'string' ? props.className.split(/\s+/) : []) {
    const [file, className] = name.split('#')
    for (const [property, value] of (file && className ? rulesOf(file).get(className) : undefined) ?? []) rules.set(property, value)
  }
  const style = (props.style ?? {}) as Readonly<Record<string, unknown>>
  for (const [key, value] of Object.entries(style)) {
    const property = key.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)
    if ((property === 'display' || PLACING.includes(property)) && (typeof value === 'string' || typeof value === 'number'))
      rules.set(property, typeof value === 'number' && !['flex', 'flex-grow', 'flex-shrink'].includes(property) ? `${value}px` : `${value}`)
  }
  if (!rules.has('display')) rules.set('display', TAG_DISPLAYS[tag] ?? 'inline')
  return rules
}

/**
 * The `display` a component's root has on the web, and what of its CSS places it, where the gallery lays it out among
 * what is around it (an inline-level root lies in a line, as wide as it is; a block's fills its block): it is called as
 * its first render calls it, through the components it makes (a Radix trigger's `asChild` child, a provider's
 * children), to the first HTML element it renders. `contents` where it renders nothing of its own (only what floats in
 * a portal), and undefined where it couldn't be followed.
 */
type Provided = Array<readonly [{ _currentValue: unknown }, unknown]>

const only = (display: string) => new Map([['display', display]])

const rootOf = (element: Element, depth = 0, provided: Provided = []): Map<string, string> | undefined => {
  // Radix nests a trigger some twenty components deep.
  if (depth > 64) return undefined
  const { type, props } = element
  if (typeof type === 'string') return hostRules(type, props)
  const first = (made: unknown): Map<string, string> | undefined => {
    if (made === null || made === undefined || typeof made === 'boolean') return only('contents')
    if (typeof made === 'string' || typeof made === 'number') return only('inline')
    if (Array.isArray(made)) {
      for (const one of made) {
        const root = first(one)
        if (root?.get('display') !== 'contents') return root
      }
      return only('contents')
    }
    if (typeof made !== 'object') return undefined
    if ((made as { $$typeof?: symbol }).$$typeof === symbol('portal')) return only('contents')
    return isElement(made) ? rootOf(made, depth + 1, provided) : undefined
  }
  if (typeof type === 'symbol') return first(props.children)
  const exotic = type as { $$typeof?: symbol; type?: unknown; render?: (props: object, ref: unknown) => unknown; _context?: Context }
  let call: (() => unknown) | undefined
  if (typeof type === 'function') {
    if ((type as { prototype?: { isReactComponent?: object } }).prototype?.isReactComponent) return undefined
    call = () => (type as (props: object) => unknown)(props)
  } else if (exotic.$$typeof === symbol('memo')) {
    return rootOf({ ...element, type: exotic.type }, depth + 1, provided)
  } else if (exotic.$$typeof === symbol('forward_ref') && exotic.render) {
    const render = exotic.render
    call = () => render(props, (props as { ref?: unknown }).ref ?? null)
  } else if (exotic.$$typeof === symbol('context')) {
    // A provider: what's inside it reads its value, as it would rendered.
    const context = type as { _currentValue: unknown }
    const outer = context._currentValue
    context._currentValue = props.value
    provided.push([context, props.value])
    try {
      return first(props.children)
    } finally {
      context._currentValue = outer
    }
  } else if (exotic.$$typeof === symbol('consumer')) {
    const children = props.children
    return typeof children === 'function' ? first((children as (value: unknown) => unknown)(exotic._context?._currentValue)) : undefined
  }
  if (!call) return undefined
  // Rendered aside: what a story is written as doesn't change because its components were followed.
  const [idsBefore, chanceBefore] = [ids, chance]
  const rendered = firstRender(call)
  ;[ids, chance] = [idsBefore, chanceBefore]
  return 'made' in rendered ? first(rendered.made) : undefined
}

/** `{ display, placing }` where they were found, for a component's element or a story's component: `placing` the
 * declarations of its root's CSS that place it among its parent's children (`flex: 1; min-width: 0`), where it has
 * any. `provided`, the contexts its first render provides on the way to its root, which what it is given is made
 * inside. */
const displayed = (element: Element, provided: Provided = []): { display?: string; placing?: string } => {
  const root = rootOf(element, 0, provided)
  const display = root?.get('display')
  if (root === undefined || display === undefined) return {}
  const placing = [...root]
    .filter(([property]) => property !== 'display')
    .map(([property, value]) => `${property}: ${value}`)
    .join('; ')
  return placing === '' ? { display } : { display, placing }
}

/** `write`, with each of `provided`'s contexts reading its value, as what a component is given reads them rendered. */
const within = <T>(provided: Provided, make: () => T): T => {
  const outer = provided.map(([context]) => context._currentValue)
  for (const [context, value] of provided) context._currentValue = value
  try {
    return make()
  } finally {
    provided.forEach(([context], at) => (context._currentValue = outer[at]))
  }
}

const writeElement = (element: Element, path: string, scope: Scope, ancestors: Set<object>): Json => {
  const { name, module, call } = describe(element.type)
  // A kit component's display, and the contexts it provides what it is given (a disclosure its trigger).
  const provided: Provided = []
  const display = module && element.type !== storyStandIn ? displayed(element, provided) : {}
  const props: Record<string, Json> = {}
  within(provided, () => {
    for (const [key, value] of sortedEntries(element.props))
      if (value !== undefined) props[key] = write(value, pointer(`${path}/props`, key), key, scope, ancestors)
  })
  if (element.type === storyStandIn) return Object.keys(props).length === 0 ? { $story: true } : { $story: true, props }
  const written: Record<string, Json> = { $element: name }
  if (module) written.module = module
  Object.assign(written, display)
  if (call) written.local = true
  written.props = props
  if (call && scope.depth < DEPTH) {
    const rendered = firstRender(() => call(element.props))
    if ('thrown' in rendered) scope.thrown.push(`${name}: ${rendered.thrown}`)
    written.renders =
      'thrown' in rendered
        ? { $thrown: rendered.thrown }
        : write(rendered.made, `${path}/renders`, 'renders', { ...scope, depth: scope.depth + 1 }, ancestors)
  }
  return written
}

/** An object that isn't plain data: what it is, and what of it can be said. */
const writeInstance = (object: object, path: string, key: string, scope: Scope, ancestors: Set<object>): Json => {
  const within = (value: unknown, at: string) => write(value, `${path}/${at}`, key, scope, ancestors)
  if (object instanceof RealDate) return { $date: Number.isNaN(object.getTime()) ? null : object.toISOString() }
  if (object instanceof Map)
    return { $map: [...object].map(([name, value], at) => [within(name, `$map/${at}/0`), within(value, `$map/${at}/1`)]) }
  if (object instanceof Set) return { $set: [...object].map((value, at) => within(value, `$set/${at}`)) }
  if (object instanceof RegExp) return { $regexp: object.source, flags: object.flags }
  if (object instanceof Error) return { $error: object.name, message: object.message }
  if (object instanceof URL) return { $url: object.href }
  if (object instanceof Promise) return { $promise: true }
  if (ArrayBuffer.isView(object) || object instanceof ArrayBuffer) return { $bytes: object.byteLength }
  const constructor = (Object.getPrototypeOf(object) as { constructor?: { name?: string } } | null)?.constructor?.name ?? 'Object'
  if (constructor === 'Blob' || constructor === 'File') return { $blob: (object as Blob).type, size: (object as Blob).size }
  if (typeof (object as Node).nodeType === 'number' && typeof (object as Node).nodeName === 'string')
    return { $node: (object as Node).nodeName.toLowerCase() }
  // An instance's state is its class's business (a terminal's buffers, a store's listeners): its fields are written only
  // where they are plain values, as a record kept in a class is.
  const own = Object.entries(object).filter(([, value]) => value !== undefined)
  if (!own.every(([, value]) => value === null || ['string', 'number', 'boolean'].includes(typeof value))) return { $instance: constructor }
  const fields: Record<string, Json> = {}
  for (const [name, value] of own) fields[name] = write(value, pointer(`${path}/fields`, name), name, scope, ancestors)
  return { $instance: constructor, fields }
}

/**
 * A value as JSON. An object of the demo world is written once, in its fixture's file, where it is first met, and as
 * a reference to it everywhere else; in a story's render and decorators, an object of its args as that arg.
 */
const write = (value: unknown, path: string, key: string, scope: Scope, ancestors: Set<object>): Json => {
  switch (typeof value) {
    case 'string':
    case 'boolean':
      return value
    case 'number':
      return Number.isFinite(value) ? value + 0 : { $number: String(value) }
    case 'bigint':
      return { $bigint: value.toString() }
    case 'symbol':
      return { $symbol: value.description ?? '' }
    case 'undefined':
      return { $undefined: true }
    case 'function':
      return writeFunction(value as (...given: never[]) => unknown, key)
  }
  if (value === null) return null
  const object = value as object
  if (object === STORY) return { $story: true }
  const arg = scope.args?.get(object)
  if (arg !== undefined) return { $arg: arg }
  const owner = owners.get(object)
  if (owner !== undefined) return { $fixture: owner }
  if (ancestors.has(object)) return { $cycle: true }
  if (scope.fixture !== undefined) owners.set(object, `${scope.fixture}#${path}`)
  ancestors.add(object)
  try {
    if (Array.isArray(object)) return object.map((item, at) => write(item, pointer(path, at), key, scope, ancestors))
    if (isElement(object)) return writeElement(object, path, scope, ancestors)
    if (isContext(object)) return { $context: object.displayName ?? 'Context' }
    const prototype = Object.getPrototypeOf(object) as unknown
    if (prototype !== Object.prototype && prototype !== null) return writeInstance(object, path, key, scope, ancestors)
    const written: Record<string, Json> = {}
    for (const [name, field] of Object.entries(object))
      if (field !== undefined) written[name] = write(field, pointer(path, name), name, scope, ancestors)
    // A plain object whose keys could be read as a placeholder's says so.
    return Object.keys(written).some((name) => name.startsWith('$')) ? { $object: written } : written
  } finally {
    ancestors.delete(object)
  }
}

/** An object of one level, by sorted key: args, parameters, globals, where the order says nothing. */
const writeSorted = (object: Readonly<Record<string, unknown>>, path: string, scope: Scope): Record<string, Json> => {
  const written: Record<string, Json> = {}
  for (const [key, value] of sortedEntries(object))
    if (value !== undefined) written[key] = write(value, pointer(path, key), key, scope, new Set())
  return written
}

/* ---- The demo world --------------------------------------------------------------------------------------------- */

// Each fixture's file is written after those it imports, so an object it has from one of them is a reference there.
const transpiler = new Bun.Transpiler({ loader: 'tsx' })
const ordered: string[] = []
const visiting = new Set<string>()
const visit = (file: string) => {
  if (visiting.has(file) || ordered.includes(file)) return
  visiting.add(file)
  for (const { path } of transpiler.scanImports(readFileSync(join(kit, file), 'utf8'))) {
    if (!path.startsWith('.')) continue
    const imported = posix(relative(kit, Bun.resolveSync(path, dirname(join(kit, file)))))
    if (fixtures.has(imported)) visit(imported)
  }
  ordered.push(file)
}
for (const file of fixtures.keys()) visit(file)

const files = new Map<string, Json>()
let fixtureExports = 0
for (const file of ordered) {
  const name = fixtureName(file)
  const scope: Scope = { fixture: name, depth: DEPTH, thrown: [] }
  const written: Record<string, Json> = {}
  for (const [key, value] of sortedEntries(fixtures.get(file)!)) {
    written[key] = write(value, pointer('', key), key, scope, new Set())
    fixtureExports++
  }
  files.set(`fixtures/${name}.json`, written)
}

/* ---- The stories ------------------------------------------------------------------------------------------------ */

/** A default as react-docgen gives its source: a literal as its value, anything else as `{"$code": its source}`. */
const literal = (source: string, computed: boolean): Json => {
  const text = source.trim()
  if (!computed) {
    if (text === 'undefined') return { $undefined: true }
    if (/^-?\d[\d_]*(?:\.\d+)?$/.test(text)) return Number(text.replaceAll('_', ''))
    const quoted = /^'((?:[^'\\]|\\.)*)'$/.exec(text)
    try {
      return JSON.parse(quoted ? `"${quoted[1]!.replaceAll("\\'", "'").replaceAll('"', '\\"')}"` : text) as Json
    } catch {
      // Not JSON: an array or object of more than literals, a template, an expression.
    }
  }
  return { $code: text }
}

/** Each component's props' defaults, as Storybook's Controls show them, by its module and name. */
const documented = new Map<string, readonly Documented[]>()
const undocumented: string[] = []
const defaultsOf = (module: string, name: string): Record<string, Json> => {
  if (!documented.has(module)) {
    try {
      documented.set(
        module,
        docgen.parse(readFileSync(join(kit, module), 'utf8'), {
          filename: join(kit, module),
          resolver: new docgen.builtinResolvers.FindExportedDefinitionsResolver(),
          // A default is written where the component takes its props, so nothing imported is needed to read it.
          importer: docgen.builtinImporters.ignoreImporter,
        }),
      )
    } catch (error) {
      undocumented.push(`${module}: ${messageOf(error)}`)
      documented.set(module, [])
    }
  }
  const props = documented.get(module)!.find((one) => one.displayName === name)?.props ?? {}
  const defaults: Record<string, Json> = {}
  for (const [prop, { defaultValue }] of sortedEntries(props))
    if (defaultValue) defaults[prop] = literal(defaultValue.value, defaultValue.computed)
  return defaults
}

const list = <T>(value: T | readonly T[] | undefined): readonly T[] =>
  value === undefined ? [] : Array.isArray(value) ? value : [value as T]

/** Parameters a drawing doesn't read, or that are said on their own here: Storybook's own and the preview's tools'. */
const UNDRAWN = new Set([
  'layout',
  'backgrounds',
  'viewport',
  'docs',
  'a11y',
  'controls',
  'options',
  'actions',
  '__isArgsStory',
  '__id',
  'fileName',
])
/** Globals said on their own here. */
const SAID = new Set(['theme', 'backgrounds', 'viewport'])

const viewportOf = (globals: Readonly<Record<string, unknown>>, parameters: Readonly<Record<string, unknown>>): Json => {
  const value = (globals.viewport as { value?: string } | undefined)?.value
  if (value === undefined || value === '') return null
  const own = (parameters.viewport as { options?: Record<string, Viewport> } | undefined)?.options
  const viewport = own?.[value] ?? MINIMAL_VIEWPORTS[value] ?? INITIAL_VIEWPORTS[value]
  if (!viewport) return { name: value }
  const pixels = (length?: string): Json => (length?.endsWith('px') ? Number(length.slice(0, -2)) : (length ?? null))
  return { name: value, width: pixels(viewport.styles?.width), height: pixels(viewport.styles?.height) }
}

const backgroundOf = (globals: Readonly<Record<string, unknown>>, parameters: Readonly<Record<string, unknown>>): Json => {
  const value = (globals.backgrounds as { value?: string } | undefined)?.value
  if (value === undefined) return null
  const option = (parameters.backgrounds as { options?: Record<string, { value?: string }> } | undefined)?.options?.[value]
  return { name: value, value: option?.value ?? null }
}

const stories: Json[] = []
const thrown: string[] = []
const collided: string[] = []
const counts = { args: 0, rendered: 0, decorated: 0, plays: 0 }
const seen = new Set<string>()
for (const file of storyFiles) {
  const module = storyModules.get(file)
  if (!module) continue
  let inputs: CsfInput[]
  try {
    inputs = loadCsf(readFileSync(join(kit, file), 'utf8'), {
      fileName: file,
      makeTitle: (title) => title ?? fail(`${file} has no title, and this doesn't make one from its path`),
    }).parse().indexInputs
  } catch (error) {
    unread.push({ file, why: `Storybook's CSF tools can't read it: ${messageOf(error)}` })
    continue
  }
  const meta = (module.default ?? {}) as Annotations
  // Two exports of a file can make one id (`BLOCKED` and `Blocked`). The index keeps the first's place and name; the
  // preview renders the one it meets last in the module's keys, which run in code-point order: that one is written.
  const byId = new Map<string, CsfInput>()
  for (const input of inputs) {
    const id = input.__id ?? toId(input.title, input.name ?? storyNameFromExport(input.exportName))
    const other = byId.get(id)
    if (other)
      collided.push(
        `${id}: ${other.exportName} and ${input.exportName}; the preview renders ${byCode(other.exportName, input.exportName) < 0 ? input.exportName : other.exportName}`,
      )
    if (!other || byCode(other.exportName, input.exportName) < 0) byId.set(id, input)
  }
  for (const input of new Set(byId.values())) {
    const exported = module[input.exportName]
    // A story written as a function is its own render (CSF 2).
    const story = (
      typeof exported === 'function' ? { ...(exported as Annotations), render: exported as Render } : (exported ?? {})
    ) as Annotations
    const name = input.name ?? storyNameFromExport(input.exportName)
    const id = input.__id ?? toId(input.title, name)
    if (seen.has(id)) fail(`two stories are ${id}`)
    seen.add(id)
    seed(id)
    ids = 0

    const args = { ...preview.args, ...meta.args, ...story.args }
    const argTypes = combineParameters(preview.argTypes, meta.argTypes, story.argTypes)
    const parameters = combineParameters(preview.parameters, meta.parameters, story.parameters)
    const globals = { ...preview.initialGlobals, ...meta.globals, ...story.globals }
    const context = {
      id,
      title: input.title,
      kind: input.title,
      name,
      story: name,
      componentId: id.split('--')[0],
      component: meta.component,
      args,
      initialArgs: args,
      allArgs: args,
      argTypes,
      globals,
      parameters,
      viewMode: 'story',
      loaded: {},
      abortSignal: new AbortController().signal,
      canvasElement: document.createElement('div'),
      step: async () => {},
    }

    const scope: Scope = { depth: 0, thrown: [] }
    const argsOf = new Map<object, string>()
    for (const [key, value] of sortedEntries(args))
      if (typeof value === 'object' && value !== null && !argsOf.has(value)) argsOf.set(value, key)
    const drawing: Scope = { ...scope, args: argsOf }
    const render = story.render ?? meta.render ?? preview.render
    let rendered: Json = null
    if (render) {
      const made = firstRender(() => render(args, context))
      if ('thrown' in made) scope.thrown.push(`render: ${made.thrown}`)
      rendered = 'thrown' in made ? { $thrown: made.thrown } : write(made.made, '/render', 'render', drawing, new Set())
    }
    const decorators = [...list(story.decorators), ...list(meta.decorators)].map((decorator, at): Json => {
      const made = firstRender(() => decorator(storyStandIn, context))
      if ('thrown' in made) scope.thrown.push(`decorator ${at}: ${made.thrown}`)
      return 'thrown' in made ? { $thrown: made.thrown } : write(made.made, pointer('/decorators', at), 'decorator', drawing, new Set())
    })
    const play = (story.play ?? meta.play) !== undefined
    const component = meta.component
    const origin = component === undefined ? undefined : describe(component)
    // One the stories file has of its own is followed, as a story's own component in a render is.
    let renders: Json = null
    if (!render && origin && origin.module === undefined && typeof component === 'function') {
      const made = firstRender(() => (component as (props: unknown) => unknown)(args))
      if ('thrown' in made) scope.thrown.push(`${origin.name}: ${made.thrown}`)
      else renders = write(made.made, '/renders', 'renders', { ...drawing, depth: 1 }, new Set())
    }
    // The defaults of the props its args leave out: args over defaults are every prop the component is given.
    const defaults = Object.fromEntries(
      Object.entries(origin?.module === undefined ? {} : defaultsOf(origin.module, origin.name)).filter(([key]) => args[key] === undefined),
    )

    // One set to `undefined` is written, as what the story takes away: a component that spreads its props over what it has of
    // its own (`{...BASE, ...props}`) is given none of it.
    const writtenArgs: Record<string, Json> = {}
    for (const [key, value] of sortedEntries(args)) writtenArgs[key] = write(value, pointer('/args', key), key, scope, new Set())
    if (Object.keys(writtenArgs).length > 0) counts.args++
    if (render) counts.rendered++
    if (decorators.length > 0) counts.decorated++
    if (play) counts.plays++
    for (const why of scope.thrown) thrown.push(`${id}: ${why}`)
    stories.push({
      id,
      title: input.title,
      name,
      file,
      export: input.exportName,
      component: origin
        ? {
            name: origin.name,
            module: origin.module ?? null,
            entry: entries.get(component) ?? null,
            ...displayed({ $$typeof: symbol('transitional.element'), type: component, props: args }),
          }
        : null,
      args: writtenArgs,
      defaults,
      argTypes: writeSorted(argTypes, '/argTypes', scope),
      render: rendered,
      ...(renders === null ? {} : { renders }),
      decorators,
      layout: typeof parameters.layout === 'string' ? parameters.layout : 'padded',
      theme: globals.theme === 'dark' ? 'dark' : 'light',
      background: backgroundOf(globals, parameters),
      viewport: viewportOf(globals, parameters),
      parameters: writeSorted(Object.fromEntries(Object.entries(parameters).filter(([key]) => !UNDRAWN.has(key))), '/parameters', scope),
      globals: writeSorted(Object.fromEntries(Object.entries(globals).filter(([key]) => !SAID.has(key))), '/globals', scope),
      play,
    })
  }
}

// A file per area of the kit, as the gallery's modules are: src/thread's stories in stories/thread.json.
const areaOf = (file: string) => (file.startsWith('src/') ? file.split('/')[1]! : file.split('/')[0]!)
for (const area of [...new Set(storyFiles.map(areaOf))].sort(byCode))
  files.set(`stories/${area}.json`, {
    format: 1,
    now: new RealDate(NOW).toISOString(),
    unread: unread.filter(({ file }) => file.endsWith('.stories.tsx') && areaOf(file) === area).map(({ file, why }) => ({ file, why })),
    stories: stories.filter((story) => areaOf((story as { file: string }).file) === area),
  })

/* ---- Held to a Storybook build's index, when given one ---------------------------------------------------------- */

if (indexFile !== undefined) {
  const index = JSON.parse(readFileSync(indexFile, 'utf8')) as { entries: Record<string, { type: string; title: string; name: string }> }
  const built = new Map(Object.entries(index.entries).filter(([, entry]) => entry.type === 'story'))
  const ours = new Map(stories.map((story) => [(story as { id: string }).id, story as { title: string; name: string }]))
  const missing = [...built.keys()].filter((id) => !ours.has(id))
  const added = [...ours.keys()].filter((id) => !built.has(id))
  const renamed = [...ours].filter(([id, story]) => {
    const entry = built.get(id)
    return entry !== undefined && (entry.title !== story.title || entry.name !== story.name)
  })
  say(
    `against ${indexFile}: ${built.size} there, ${ours.size} here; ${missing.length} only there, ${added.length} only here, ${renamed.length} named otherwise`,
  )
  for (const id of missing) say(`  only there: ${id}`)
  for (const id of added) say(`  only here: ${id}`)
  for (const [id] of renamed) say(`  named otherwise: ${id}`)
}

/* ---- The summary, and writing or checking ----------------------------------------------------------------------- */

const texts = new Map([...files].map(([file, json]) => [file, `${JSON.stringify(json, null, 1)}\n`]))
const bytes = [...texts.values()].reduce((sum, text) => sum + Buffer.byteLength(text), 0)
const size = (count: number) => (count >= 1 << 20 ? `${(count / (1 << 20)).toFixed(1)} MB` : `${Math.round(count / 1024)} KB`)
say(
  `${stories.length} stories from ${storyModules.size} of ${storyFiles.length} files: ${counts.args} with args, ${counts.rendered} with a render of their own, ${counts.decorated} decorated, ${counts.plays} with a play`,
)
say(`${fixtures.size} fixture modules, ${fixtureExports} exports; ${texts.size} files, ${size(bytes)}`)
for (const { file, why } of unread) say(`  unread: ${file}: ${why}`)
for (const line of collided) say(`  one id for two exports: ${line}`)
for (const line of undocumented) say(`  react-docgen can't read ${line}`)
if (thrown.length > 0) say(`${thrown.length} renders threw:`)
for (const line of thrown) say(`  ${line}`)

const written = (directory: string): string[] =>
  existsSync(directory)
    ? readdirSync(directory, { recursive: true, encoding: 'utf8' })
        .map(posix)
        .filter((file) => file.endsWith('.json'))
    : []
// plays/ beside them is the plays' own (scripts/plays.ts).
const stale = written(output).filter((file) => /^(stories|fixtures)\//.test(file) && !texts.has(file))
const changed = [...texts].filter(([file, text]) => !existsSync(join(output, file)) || readFileSync(join(output, file), 'utf8') !== text)
if (check) {
  if (changed.length > 0 || stale.length > 0) {
    for (const [file] of changed) console.error(`  ${file} is stale`)
    for (const file of stale) console.error(`  ${file} is written by nothing`)
    fail(`${relative(root, output)} is stale: run bun apps/native/scripts/stories.ts`)
  }
  say(`${relative(root, output)} is up to date`)
} else {
  for (const [file, text] of changed) {
    mkdirSync(dirname(join(output, file)), { recursive: true })
    writeFileSync(join(output, file), text)
  }
  for (const file of stale) rmSync(join(output, file))
  say(
    `${changed.length === 0 && stale.length === 0 ? 'unchanged' : `wrote ${changed.length}, removed ${stale.length}`}: ${relative(root, output)}`,
  )
}
// What the kit's modules left running (jsdom's timers, an animation's frame) would keep Bun from ending.
// A story file left out is a story nobody compares.
process.exit(unread.length > 0 ? 1 : 0)
