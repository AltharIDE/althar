/*
 * What names a moved file, in each kind of file the repository has, rewritten for where it went (mover.ts). Each is
 * read against the tree as it was and written against the tree as it will be:
 *
 * - Code (.ts, .tsx, .js, .mjs and the rest) is parsed. A module it names is rewritten as it was written, with its
 *   extension or without, by a folder's index or not: an import or export, `import()` and `import('…')` in a type,
 *   `require`, Vitest's mocks, `import.meta.glob` (whose patterns are compared, before and after, for what they
 *   match), `import.meta.resolve`, and a path from the file's own folder (`new URL('…', import.meta.url)`, or joined
 *   to `import.meta.dirname`). Any other string names a path from its package's folder or the repository's root, or
 *   from the folder a table of paths names as its `root` (a package's layers.js and structure.js); in a test, a story
 *   or a fixture such a string is data, so it is listed rather than rewritten. A comment is prose.
 * - CSS: `@import`, `url()` and `composes … from`, and its comments as prose.
 * - JSON: each string, as a path from its file's folder, its package's or the root (package.json's `exports`, `main`,
 *   `bin`, `files` and scripts, a tsconfig's `include`, the test durations' keys), and as prose where it has spaces.
 * - Markdown, YAML, Python and shell scripts are prose: a path from the file's folder, its package's `src/`, its
 *   package's folder or the root is rewritten wherever it is; so is a file's bare name or the end of its path
 *   (`Sessions.ts`, `queries/kit.ts`) where it is the end of exactly one file's path. Where it could be more than one,
 *   it is listed instead.
 * - HTML: `src` and `href`, from the file's folder, or from its package's folder where they start with `/`.
 *
 * A glob is rewritten by the folder it starts from, and its braces by what each alternative becomes. A regular
 * expression, a path a template literal builds, or a glob that matches other files after the moves is listed, never
 * guessed at.
 */
import { posix } from 'node:path'

import { parseSync } from 'vite-plus'

import {
  balanced,
  expandBraces,
  fileAfter,
  folderAfter,
  folderOf,
  from,
  globFolder,
  isGlob,
  joinBraces,
  matching,
  type Moves,
  resolve,
  specifier,
  under,
} from './paths'

/** What a file is read with: its package folders, longest first ('' is the root's), and the moves. */
export interface Context {
  readonly moves: Moves
  readonly packages: ReadonlyArray<string>
}

/** A file's own name in prose that could be the end of more than one file's path. */
export interface Ambiguous {
  readonly name: string
  readonly at: string
  readonly could: ReadonlyArray<string>
}

/** A file rewritten: its text, how many module specifiers and other references changed, and what it couldn't. */
export interface Rewritten {
  readonly text: string
  readonly imports: number
  readonly references: number
  /** A line each, `path:line: what`. */
  readonly unresolved: ReadonlyArray<string>
  readonly ambiguous: ReadonlyArray<Ambiguous>
}

/**
 * A folder references are read from, as it was and as it is. A `loose` one is prose's: a path that would leave it is
 * better said from the package's `src/` (`src`), or from the root.
 */
interface Base {
  readonly old: string
  readonly now: string
  readonly loose: boolean
  readonly src: string
}

/** What a reference becomes, what is wrong with it, or the files a bare name could be. */
interface Change {
  readonly text?: string
  readonly problem?: string
  readonly could?: ReadonlyArray<string>
}

/** One file's pass: its edits, counts and what it lists. */
interface Pass {
  readonly path: string
  readonly now: string
  readonly text: string
  readonly context: Context
  readonly edit: (start: number, end: number, text: string, kind: 'import' | 'reference') => void
  readonly problem: (at: number, what: string) => void
  readonly ambiguous: (at: number, name: string, could: ReadonlyArray<string>) => void
}

/** A test, a story, a fixture, a benchmark or a spec, in TypeScript or Python: its strings are data. */
const DATA =
  /(?:^|\/)(?:tests|e2e|fixtures|__fixtures__|__mocks__)\/|\.(?:test|spec|stories|fixture|bench)\.[cm]?[jt]sx?$|(?:^|\/)test_[^/]*\.py$/

/** What a release said, as it said it, and the mappings, which name where files were: history, not references. */
const HISTORY = /(?:^|\/)(?:release-notes\/[^/]*|RELEASES\.md|CHANGELOG\.md)$|^scripts\/structure\/moves\//

const packageOf = (context: Context, path: string): string =>
  context.packages.find((folder) => folder !== '' && path.startsWith(`${folder}/`)) ?? ''

/** The folders a file's references may be read from, as `which` lists them. */
const basesOf = (pass: Pass, which: ReadonlyArray<'file' | 'src' | 'package' | 'root'>): ReadonlyArray<Base> => {
  const old = packageOf(pass.context, pass.path)
  const now = packageOf(pass.context, pass.now)
  const src = under(now, 'src')
  const all = {
    file: { old: folderOf(pass.path), now: folderOf(pass.now), loose: true, src },
    src: { old: under(old, 'src'), now: src, loose: true, src },
    package: { old, now, loose: true, src },
    root: { old: '', now: '', loose: false, src },
  }
  const bases = which.map((one) => all[one])
  return bases.filter((base, at) => bases.findIndex((other) => other.old === base.old) === at)
}

/** Bases that are never loose: where a path is read from by a tool, not a person. */
const strict = (bases: ReadonlyArray<Base>): ReadonlyArray<Base> => bases.map((base) => ({ ...base, loose: false }))

/** `now` from `base`, written as `written` was: with `./` and a closing slash where it had them. */
const said = (written: string, base: Base, now: string): string => {
  let path = from(base.now, now)
  if (base.loose && path.startsWith('../') && !written.startsWith('../')) path = now.startsWith(`${base.src}/`) ? from(base.src, now) : now
  if (path === '.') return written
  if (written.startsWith('./') && !path.startsWith('../')) path = `./${path}`
  if (written.endsWith('/') && !path.endsWith('/')) path = `${path}/`
  return path
}

const sameFiles = (one: ReadonlyArray<string>, other: ReadonlyArray<string>) =>
  one.length === other.length && [...one].sort().join('\n') === [...other].sort().join('\n')

/** A glob, by the folder each of its alternatives starts from, and whether it matches the same files after. */
const globChange = (token: string, bases: ReadonlyArray<Base>, moves: Moves, matches = true): Change | undefined => {
  if (!balanced(token) || token.includes('${')) return undefined
  const negated = token.startsWith('!') ? '!' : ''
  const alternatives = expandBraces(token.slice(negated.length))
  const names = (base: Base, alternative: string) => {
    const path = under(base.old, isGlob(alternative) ? globFolder(alternative) : alternative)
    return (path !== base.old || !isGlob(alternative)) && (moves.before.files.has(path) || moves.before.folders.has(path))
  }
  const base =
    bases.find((one) => alternatives.some((alternative) => names(one, alternative))) ??
    (alternatives.some((alternative) => isGlob(alternative) && globFolder(alternative) === '') ? bases[0] : undefined)
  if (base === undefined) return undefined
  const problems: Array<string> = []
  const written = alternatives.map((alternative) => {
    if (!isGlob(alternative)) {
      const path = under(base.old, alternative)
      const now = moves.before.files.has(path) ? fileAfter(moves, path) : moves.before.folders.has(path) ? folderAfter(moves, path) : path
      return now === path && base.now === base.old ? alternative : said(alternative, base, now)
    }
    const folder = globFolder(alternative)
    const path = under(base.old, folder)
    if (!moves.before.folders.has(path)) return alternative
    const now = folderAfter(moves, path)
    const place = from(base.now, now)
    const rewritten =
      now === path && base.now === base.old
        ? alternative
        : folder === ''
          ? place === '.'
            ? alternative
            : `${place}/${alternative}`
          : `${said(folder, base, now)}${alternative.slice(folder.length)}`
    const was = matching(moves.before, under(base.old, alternative)).map((file) => fileAfter(moves, file))
    const is = matching(moves.after, under(base.now, rewritten))
    if (matches && !sameFiles(was, is)) {
      const lost = was.filter((file) => !is.includes(file))
      const gained = is.filter((file) => !was.includes(file))
      problems.push(
        `${token} matches other files after the moves: ${[...lost.map((file) => `not ${file}`), ...gained.map((file) => `${file} too`)].slice(0, 4).join(', ')}${lost.length + gained.length > 4 ? ', …' : ''}`,
      )
    }
    return rewritten
  })
  const changed = written.some((one, at) => one !== alternatives[at])
  const text = changed ? `${negated}${alternatives.length === 1 ? written[0]! : joinBraces(written)}` : undefined
  return text === undefined && problems.length === 0
    ? undefined
    : { ...(text === undefined ? {} : { text }), ...(problems.length === 0 ? {} : { problem: problems.join('; ') }) }
}

/** A file's own name, or the end of its path, in prose: rewritten where it ends exactly one file's path. */
const mention = (token: string, moves: Moves): Change | undefined => {
  const tail = token.replace(/^\.\//, '')
  if (tail.startsWith('.') || tail.startsWith('/') || !/\.[A-Za-z][A-Za-z0-9]*$/.test(tail)) return undefined
  const ends = (path: string) => path === tail || path.endsWith(`/${tail}`)
  const could = moves.before.endingIn(tail)
  if (could.every((file) => ends(fileAfter(moves, file)))) return undefined
  if (could.length > 1) return { could }
  const parts = fileAfter(moves, could[0]!).split('/')
  for (let count = tail.split('/').length; count < parts.length; count++) {
    const name = parts.slice(-count).join('/')
    if (moves.after.endingIn(name).length === 1) return { text: name }
  }
  return { text: parts.join('/') }
}

/**
 * A path as written, from the first of `bases` it is there from: a file, a folder, or a glob. Prose adds bare names,
 * and `matches` says whether a glob that matches other files after is listed: in words it is often an example.
 */
const pathChange = (token: string, bases: ReadonlyArray<Base>, moves: Moves, prose: boolean, matches = true): Change | undefined => {
  if (token.startsWith('/')) return undefined
  if (isGlob(token) || token.startsWith('!')) return globChange(token, bases, moves, matches)
  const bare = token.replace(/\/$/, '')
  if (bare === '' || bare === '.' || bare === '..') return undefined
  for (const base of bases) {
    const path = under(base.old, bare)
    if (moves.before.files.has(path)) {
      const now = fileAfter(moves, path)
      const text = said(token, base, now)
      return text === token || (now === path && base.now === base.old) ? undefined : { text }
    }
    if (path !== '' && path !== base.old && bare.includes('/') && moves.before.folders.has(path)) {
      const now = folderAfter(moves, path)
      if (now === path && !moves.after.folders.has(path)) return { problem: `${token} names ${path}/, whose files have all moved` }
      const text = said(token, base, now)
      return text === token || (now === path && base.now === base.old) ? undefined : { text }
    }
  }
  return prose ? mention(token, moves) : undefined
}

/** Runs of what a path is made of: a `!` may start one, as a glob that leaves files out. */
const RUN = /!?[A-Za-z0-9_@.\-~+*?{},/]+/g
const URL_BEFORE = /[A-Za-z][A-Za-z0-9+.-]*:\/\/\S*$/

/** The paths in prose: runs cut at commas outside braces, without the punctuation that ends a sentence, and not in a URL. */
export const tokensOf = (text: string): ReadonlyArray<{ readonly token: string; readonly at: number }> => {
  const found: Array<{ token: string; at: number }> = []
  for (const match of text.matchAll(RUN)) {
    const run = match[0]
    const cuts = [-1]
    let depth = 0
    for (let at = 0; at < run.length; at++) {
      if (run[at] === '{') depth++
      else if (run[at] === '}') depth = Math.max(0, depth - 1)
      else if (run[at] === ',' && depth === 0) cuts.push(at)
    }
    cuts.push(run.length)
    for (let index = 1; index < cuts.length; index++) {
      const start = cuts[index - 1]! + 1
      const token = run.slice(start, cuts[index]).replace(/[.,;:!?]+$/, '')
      // A path has a name in it, isn't from the disk's root, and has a folder or an extension.
      const named = /[A-Za-z0-9]/.test(token) && !token.startsWith('/') && !token.startsWith('!/')
      if (!named || !balanced(token) || (!token.includes('/') && !/\.[A-Za-z][A-Za-z0-9]*$/.test(token))) continue
      const at = (match.index ?? 0) + start
      if (URL_BEFORE.test(text.slice(Math.max(0, at - 300), at))) continue
      found.push({ token, at })
    }
  }
  return found
}

/** The paths in a stretch of text, rewritten from `bases`; prose adds bare names, and data lists rather than rewrites. */
const paths = (pass: Pass, start: number, region: string, bases: ReadonlyArray<Base>, mode: 'prose' | 'value' | 'data') => {
  const whole = region.trim()
  const tokens = mode !== 'prose' && whole !== '' && !/\s/.test(whole) ? [{ token: whole, at: region.indexOf(whole) }] : tokensOf(region)
  // A Markdown link's target is always from the file's own folder.
  const link = strict(basesOf(pass, ['file']))
  // A glob in a doc or a comment is often an example; in a workflow or a script, it is what runs.
  const matches = mode !== 'prose' || !/\.(?:mdx?|[cm]?[jt]sx?|css)$/.test(pass.path)
  const src = basesOf(pass, ['src'])[0]!
  for (const { token, at } of tokens) {
    const linked = mode === 'prose' && region.slice(Math.max(0, at - 2), at) === ']('
    const change = pathChange(token, linked ? link : bases, pass.context.moves, mode === 'prose' && !linked, matches)
    if (change === undefined && mode === 'data' && (token.startsWith('./') || token.startsWith('../') || /\.[cm]?[jt]sx?$/.test(token))) {
      // A test's sample of the package's code names its modules from src/, as `./Sessions` or `Sessions.ts`.
      const found = resolve(pass.context.moves.before, under(src.old, token))
      const now = found === undefined || found.how === 'folder' ? undefined : fileAfter(pass.context.moves, found.target)
      if (found !== undefined && now !== undefined && now !== found.target)
        pass.problem(start + at, `${token} is data in a test, a story or a fixture that names ${found.target}: left as written, now ${now}`)
    }
    if (change === undefined) continue
    if (mode === 'data') {
      if (change.text !== undefined)
        pass.problem(start + at, `${token} is data in a test, a story or a fixture: left as written, now ${change.text}`)
      continue
    }
    if (change.text !== undefined) pass.edit(start + at, start + at + token.length, change.text, 'reference')
    if (change.problem !== undefined) pass.problem(start + at, change.problem)
    if (change.could !== undefined) pass.ambiguous(start + at, token, change.could)
  }
}

type Node = { readonly type: string; readonly start: number; readonly end: number } & Readonly<Record<string, unknown>>

const isNode = (value: unknown): value is Node =>
  typeof value === 'object' && value !== null && typeof (value as { type?: unknown }).type === 'string'

const walk = (value: unknown, visit: (node: Node) => void): void => {
  if (Array.isArray(value)) for (const one of value) walk(one, visit)
  else if (isNode(value)) {
    visit(value)
    for (const key of Object.keys(value)) if (key !== 'type' && typeof value[key] === 'object') walk(value[key], visit)
  }
}

const isString = (node: unknown): node is Node & { readonly value: string; readonly raw: string } =>
  isNode(node) && node.type === 'Literal' && typeof node.value === 'string'

/** `a.b.c` for a chain of names, `import.meta.url` too. */
const named = (node: unknown): string | undefined => {
  if (!isNode(node)) return undefined
  if (node.type === 'Identifier') return node.name as string
  if (node.type === 'MetaProperty') return `${named(node.meta)}.${named(node.property)}`
  if (node.type === 'MemberExpression' && node.computed !== true) return `${named(node.object)}.${named(node.property)}`
  return undefined
}

const MODULE_CALLS = new Set([
  'require',
  'require.resolve',
  'import.meta.resolve',
  'vi.mock',
  'vi.doMock',
  'vi.unmock',
  'vi.doUnmock',
  'vi.importActual',
  'vi.importMock',
  'vitest.mock',
  'vitest.doMock',
  'vitest.importActual',
  'vitest.importMock',
])
const GLOB_CALLS = new Set(['import.meta.glob', 'import.meta.globEager'])
const HERE = new Set(['import.meta.dirname', 'import.meta.dir', '__dirname'])

/** A module a code file names, as a bundler would find it, written for where it and the file went. */
const moduleAt = (pass: Pass, start: number, end: number, value: string) => {
  if (!value.startsWith('.')) return
  const query = value.search(/[?#]/)
  const written = query < 0 ? value : value.slice(0, query)
  const { moves } = pass.context
  const found = resolve(moves.before, under(folderOf(pass.path), written))
  if (found === undefined) return
  const target = found.how === 'folder' ? folderAfter(moves, found.target) : fileAfter(moves, found.target)
  const folder = folderOf(pass.now)
  const now = specifier(folder, found.how, target, written)
  if (resolve(moves.after, under(folder, now))?.target !== target)
    pass.problem(start, `${value} leads to ${found.target}, now ${target}, which ${now} doesn't reach`)
  else if (now !== written) pass.edit(start, end, `${now}${query < 0 ? '' : value.slice(query)}`, 'import')
}

const code = (pass: Pass) => {
  const { program, comments, errors } = parseSync(pass.path, pass.text)
  if (errors.length > 0)
    pass.problem(0, `couldn't be read as code (${errors[0]?.message ?? 'a syntax error'}): its imports weren't followed`)
  const { moves } = pass.context
  const file = strict(basesOf(pass, ['file']))
  const table = /(?:^|\/)(?:layers|structure)\.js$/.test(pass.path) ? /\broot:\s*'([^']*)'/.exec(pass.text)?.[1] : undefined
  const values = strict([
    ...(table === undefined ? [] : [{ old: table, now: table, loose: false, src: table }]),
    ...basesOf(pass, ['package', 'root']),
  ])
  const claimed = new Set<Node>()
  const strings: Array<Node & { readonly value: string; readonly raw: string }> = []
  const quasis: Array<Node> = []
  const expressions: Array<{ readonly pattern: string; readonly at: number }> = []

  const module = (node: unknown) => {
    if (isString(node)) {
      claimed.add(node)
      moduleAt(pass, node.start + 1, node.end - 1, node.value)
    } else if (isNode(node) && node.type === 'TemplateLiteral') {
      // A template has a piece more than it has expressions, so one at least.
      const quasis = node.quasis as ReadonlyArray<Node & { readonly value: { readonly raw: string } }>
      for (const quasi of quasis) claimed.add(quasi)
      const head = quasis[0]!
      if (quasis.length === 1) moduleAt(pass, head.start + 1, head.start + 1 + head.value.raw.length, head.value.raw)
      else if (head.value.raw.startsWith('.')) built(node.start, head.value.raw)
    }
  }
  /** A path a template builds from where the file is: listed where what it starts from moved, or the file did. */
  const built = (at: number, head: string) => {
    const folder = under(folderOf(pass.path), head.slice(0, head.lastIndexOf('/') + 1) || '.')
    const touched = pass.path !== pass.now || [...moves.files.keys()].some((path) => path.startsWith(`${folder}/`))
    if (touched) pass.problem(at, `builds a path from ${head}…, which a move reaches: check it by hand`)
  }
  const here = (nodes: ReadonlyArray<Node & { readonly value: string; readonly raw: string }>) => {
    for (const node of nodes) claimed.add(node)
    const [first, last] = [nodes[0], nodes.at(-1)]
    if (first === undefined || last === undefined) return
    const written = posix.join(...nodes.map((node) => node.value))
    const path = under(folderOf(pass.path), written)
    const isFile = moves.before.files.has(path)
    if (!isFile && !moves.before.folders.has(path)) return
    const now = isFile ? fileAfter(moves, path) : folderAfter(moves, path)
    if (!isFile && now === path && !moves.after.folders.has(path))
      pass.problem(first.start, `${written} names ${path}/, whose files have all moved`)
    const text = said(nodes.length === 1 ? first.value : written, file[0]!, now)
    if (nodes.length === 1 ? text !== first.value : posix.normalize(text) !== posix.normalize(written))
      pass.edit(first.start + 1, last.end - 1, text, 'import')
  }
  const glob = (node: unknown) => {
    const patterns = isString(node)
      ? [node]
      : isNode(node) && node.type === 'ArrayExpression'
        ? (node.elements as ReadonlyArray<unknown>).filter(isString)
        : []
    for (const pattern of patterns) {
      claimed.add(pattern)
      const change = globChange(pattern.value, file, moves)
      if (change?.text !== undefined) pass.edit(pattern.start + 1, pattern.end - 1, change.text, 'import')
      if (change?.problem !== undefined) pass.problem(pattern.start, change.problem)
    }
  }

  walk(program, (node) => {
    const type = node.type
    if (type === 'ImportDeclaration' || type === 'ExportNamedDeclaration' || type === 'ExportAllDeclaration' || type === 'ImportExpression')
      module(node.source)
    else if (type === 'TSImportType') module(node.source ?? (node.argument as Node | undefined)?.literal)
    else if (type === 'TSExternalModuleReference') module(node.expression)
    else if (type === 'CallExpression') {
      const callee = named(node.callee)
      const args = node.arguments as ReadonlyArray<Node>
      if (callee !== undefined && MODULE_CALLS.has(callee)) module(args[0])
      else if (callee !== undefined && GLOB_CALLS.has(callee)) glob(args[0])
      else if (callee !== undefined && /(?:^|\.)(?:join|resolve)$/.test(callee) && HERE.has(named(args[0]) ?? '')) {
        const literals = []
        for (const arg of args.slice(1)) {
          if (!isString(arg)) break
          literals.push(arg)
        }
        here(literals)
      }
    } else if (type === 'NewExpression' && named(node.callee) === 'URL') {
      const [path, base] = node.arguments as ReadonlyArray<Node>
      if (named(base) === 'import.meta.url' && isString(path)) here([path])
      else if (named(base) === 'import.meta.url' && isNode(path) && path.type === 'TemplateLiteral') module(path)
    } else if (isString(node)) strings.push(node)
    else if (type === 'TemplateElement') quasis.push(node)
    else if (type === 'Literal' && typeof node.regex === 'object' && node.regex !== null)
      expressions.push({ pattern: (node.regex as { readonly pattern: string }).pattern, at: node.start })
  })

  const mode = DATA.test(pass.path) ? 'data' : 'value'
  for (const node of strings)
    if (!claimed.has(node) && node.raw.slice(1, -1) === node.value) paths(pass, node.start + 1, node.value, values, mode)
  for (const node of quasis) {
    const raw = (node.value as { readonly raw: string }).raw
    if (!claimed.has(node) && !raw.includes('\\')) paths(pass, node.start + 1, raw, values, mode)
  }
  for (const { pattern, at } of expressions)
    for (const { token } of tokensOf(pattern.replaceAll('\\/', '/').replaceAll('\\.', '.'))) {
      const change = pathChange(token, values, moves, false)
      if (change?.text !== undefined || change?.problem !== undefined)
        pass.problem(at, `a regular expression names ${token}, which moved: check it by hand`)
    }
  const prose = basesOf(pass, ['file', 'src', 'package', 'root'])
  // A comment's words, inside its `//`, `/*` and `*/`.
  for (const comment of comments)
    paths(
      pass,
      comment.start + 2,
      pass.text.slice(comment.start + 2, comment.type === 'Block' ? comment.end - 2 : comment.end),
      prose,
      'prose',
    )
}

const css = (pass: Pass) => {
  const file = strict(basesOf(pass, ['file']))
  const REFERENCE =
    /@import\s+(?:url\(\s*)?(['"]?)([^'")\s;]+)\1|\burl\(\s*(['"]?)([^'")\s]+)\3\s*\)|\bcomposes\s*:[^;]*?\bfrom\s+(['"])([^'"]+)\5/g
  for (const match of pass.text.matchAll(REFERENCE)) {
    const value = match[2] ?? match[4] ?? match[6] ?? ''
    if (/^(?:[a-z]+:|\/|#|data:)/i.test(value)) continue
    const at = (match.index ?? 0) + match[0].indexOf(value, match[0].search(/['"(]|\s/))
    const change = pathChange(value, file, pass.context.moves, false)
    if (change?.text !== undefined) pass.edit(at, at + value.length, change.text, 'import')
    if (change?.problem !== undefined) pass.problem(at, change.problem)
  }
  const prose = basesOf(pass, ['file', 'src', 'package', 'root'])
  for (const comment of pass.text.matchAll(/\/\*([\s\S]*?)\*\//g)) paths(pass, (comment.index ?? 0) + 2, comment[1] ?? '', prose, 'prose')
}

const json = (pass: Pass) => {
  const bases = basesOf(pass, ['file', 'package', 'root'])
  const data = DATA.test(pass.path)
  for (const match of pass.text.matchAll(/"((?:[^"\\\n]|\\.)*)"/g)) {
    const value = match[1] ?? ''
    if (value.includes('\\')) continue
    const spoken = /\s/.test(value.trim())
    paths(pass, (match.index ?? 0) + 1, value, spoken ? bases : strict(bases), data ? 'data' : spoken ? 'prose' : 'value')
  }
}

const prose = (pass: Pass) =>
  paths(pass, 0, pass.text, basesOf(pass, ['file', 'src', 'package', 'root']), DATA.test(pass.path) ? 'data' : 'prose')

const html = (pass: Pass) => {
  for (const match of pass.text.matchAll(/\b(?:src|href)\s*=\s*(["'])([^"']+)\1/g)) {
    const value = match[2] ?? ''
    if (/^(?:[a-z]+:|#|%|\/\/)/i.test(value)) continue
    const at = (match.index ?? 0) + match[0].lastIndexOf(value)
    const rooted = value.startsWith('/')
    const bases = strict(basesOf(pass, rooted ? ['package'] : ['file']))
    const change = pathChange(rooted ? value.slice(1) : value, bases, pass.context.moves, false)
    if (change?.text !== undefined) pass.edit(at, at + value.length, `${rooted ? '/' : ''}${change.text}`, 'reference')
    if (change?.problem !== undefined) pass.problem(at, change.problem)
  }
}

const KINDS: ReadonlyArray<readonly [RegExp, (pass: Pass) => void]> = [
  [/\.[cm]?[jt]sx?$/, code],
  [/\.css$/, css],
  [/\.json$/, json],
  [/\.(?:mdx?|ya?ml|py|sh)$/, prose],
  [/\.html$/, html],
]

/** Whether the mover reads a file of this name. */
export const reads = (path: string): boolean => !HISTORY.test(path) && KINDS.some(([kind]) => kind.test(path))

/** A file's text with what names a moved file rewritten, read from where it was (`path`) for where it is now. */
export const rewrite = (path: string, text: string, context: Context): Rewritten => {
  const now = fileAfter(context.moves, path)
  const edits: Array<{ readonly start: number; readonly end: number; readonly text: string; readonly kind: 'import' | 'reference' }> = []
  const unresolved: Array<string> = []
  const ambiguous: Array<Ambiguous> = []
  const line = (at: number) => text.slice(0, at).split('\n').length
  const pass: Pass = {
    path,
    now,
    text,
    context,
    edit: (start, end, replacement, kind) => {
      if (text.slice(start, end) !== replacement) edits.push({ start, end, text: replacement, kind })
    },
    problem: (at, what) => unresolved.push(`${now}:${line(at)}: ${what}`),
    ambiguous: (at, name, could) => ambiguous.push({ name, at: `${now}:${line(at)}`, could }),
  }
  KINDS.find(([kind]) => kind.test(path))?.[1](pass)
  let out = text
  let end = Number.POSITIVE_INFINITY
  const kept = [...edits].sort((one, other) => other.start - one.start).filter((edit) => edit.end <= end && ((end = edit.start), true))
  for (const edit of kept) out = `${out.slice(0, edit.start)}${edit.text}${out.slice(edit.end)}`
  return {
    text: out,
    imports: kept.filter((edit) => edit.kind === 'import').length,
    references: kept.filter((edit) => edit.kind === 'reference').length,
    unresolved,
    ambiguous,
  }
}
