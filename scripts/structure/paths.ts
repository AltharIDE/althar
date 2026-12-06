/*
 * Paths for the mover (mover.ts): every path is from the repository's root, with forward slashes, and the root is ''.
 * A tree is the files git tracks and the folders they are in; the moves say where each moved file and folder goes, so
 * a reference read against the tree as it was can be written against the tree as it will be.
 */
import { posix } from 'node:path'

/** `a/./b/../c/` as `a/c`, and the root as ''. */
export const clean = (path: string): string => {
  const normal = posix.normalize(path)
  return normal === '.' || normal === './' ? '' : normal.replace(/\/$/, '')
}

/** `path` from the folder `dir`, as a path from the root. */
export const under = (dir: string, path: string): string => clean(posix.join(dir === '' ? '.' : dir, path))

/** The folder a file is in, '' at the root. */
export const folderOf = (path: string): string => {
  const folder = posix.dirname(path)
  return folder === '.' ? '' : folder
}

/** `to` as a path from the folder `from`: '.' for the folder itself. */
export const from = (folder: string, to: string): string => posix.relative(`/${folder}`, `/${to}`) || '.'

/** A file and the folders it is in, and how to read one. */
export interface Tree {
  readonly files: ReadonlySet<string>
  readonly folders: ReadonlySet<string>
  /** The files whose path is `tail` or ends in `/tail`, as a mention in prose names one. */
  readonly endingIn: (tail: string) => ReadonlyArray<string>
}

export const treeOf = (files: Iterable<string>): Tree => {
  const all = new Set(files)
  const folders = new Set([''])
  const tails = new Map<string, Array<string>>()
  for (const file of all) {
    const parts = file.split('/')
    for (let at = 1; at < parts.length; at++) folders.add(parts.slice(0, at).join('/'))
    for (let at = 0; at < parts.length; at++) {
      const tail = parts.slice(at).join('/')
      const found = tails.get(tail)
      if (found === undefined) tails.set(tail, [file])
      else found.push(file)
    }
  }
  return { files: all, folders, endingIn: (tail) => tails.get(tail) ?? [] }
}

/** The moves made in one run: each file's, and each folder's moved whole, longest first. */
export interface Moves {
  readonly files: ReadonlyMap<string, string>
  readonly folders: ReadonlyArray<readonly [string, string]>
  readonly before: Tree
  readonly after: Tree
}

/** Where a file of the tree as it was is now. */
export const fileAfter = (moves: Moves, path: string): string => moves.files.get(path) ?? path

/** Where a folder of the tree as it was is now: under the folder moved whole that held it, or where it was. */
export const folderAfter = (moves: Moves, folder: string): string => {
  for (const [old, now] of moves.folders) if (folder === old || folder.startsWith(`${old}/`)) return now + folder.slice(old.length)
  return folder
}

/** Whether a path has a glob's own characters: `*`, `?`, `[` or `{`. */
export const isGlob = (path: string): boolean => /[*?[{]/.test(path)

/** `a/{b,c}/d.ts` as `a/b/d.ts` and `a/c/d.ts`, every group of braces, nested too. */
export const expandBraces = (pattern: string): ReadonlyArray<string> => {
  let depth = 0
  let open = -1
  const commas: Array<number> = []
  for (let at = 0; at < pattern.length; at++) {
    const character = pattern[at]
    if (character === '{') {
      if (depth === 0) open = at
      depth++
    } else if (character === '}' && depth > 0) {
      depth--
      if (depth === 0) {
        const cuts = [open, ...commas, at]
        const alternatives = cuts.slice(1).map((cut, index) => pattern.slice(cuts[index]! + 1, cut))
        const before = pattern.slice(0, open)
        const after = pattern.slice(at + 1)
        return alternatives.flatMap((alternative) => expandBraces(`${before}${alternative}${after}`))
      }
    } else if (character === ',' && depth === 1) commas.push(at)
  }
  return [pattern]
}

/** The alternatives as one pattern again: what they share before and after, and braces around what differs. */
export const joinBraces = (alternatives: ReadonlyArray<string>): string => {
  const unique = [...new Set(alternatives)]
  if (unique.length === 1) return unique[0]!
  const [first] = unique as [string, ...Array<string>]
  let head = 0
  const shortest = Math.min(...unique.map((one) => one.length))
  while (head < shortest && unique.every((one) => one[head] === first[head])) head++
  let tail = 0
  while (tail < shortest - head && unique.every((one) => one[one.length - 1 - tail] === first[first.length - 1 - tail])) tail++
  // What they share, cut where a name starts and where an extension does: `a/{one,two}.ts`, not `a/{on,tw}e.ts`.
  head = first.lastIndexOf('/', head - 1) + 1
  const shared = tail === 0 ? '' : first.slice(-tail)
  const end = shared.search(/[./]/) < 0 ? '' : shared.slice(shared.search(/[./]/))
  return `${first.slice(0, head)}{${unique.map((one) => one.slice(head, one.length - end.length)).join(',')}}${end}`
}

/** A glob as a test of a path: `**` any folders, `*` and `?` within a name, `[…]` and `{a,b}` as a shell has them. */
export const globTest = (glob: string): RegExp => {
  let out = ''
  let depth = 0
  const braces = balanced(glob)
  for (let at = 0; at < glob.length; at++) {
    const character = glob[at]!
    if (character === '*' && glob[at + 1] === '*') {
      const slash = glob[at + 2] === '/'
      out += slash ? '(?:.*/)?' : '.*'
      at += slash ? 2 : 1
    } else if (character === '*') out += '[^/]*'
    else if (character === '?') out += '[^/]'
    else if (character === '[' && glob.indexOf(']', at) > at) {
      const end = glob.indexOf(']', at)
      out += glob.slice(at, end + 1).replace(/^\[!/, '[^')
      at = end
    } else if (character === '{' && braces) {
      depth++
      out += '(?:'
    } else if (character === '}' && depth > 0) {
      depth--
      out += ')'
    } else if (character === ',' && depth > 0) out += '|'
    else out += character.replace(/[.+^$()|\\{}[\]]/g, '\\$&')
  }
  try {
    return new RegExp(`^${out}$`)
  } catch {
    // A string with brackets that aren't a glob's (`[z-a]`) matches no file.
    return /(?!)/
  }
}

/** Whether every brace in a pattern closes, in order. */
export const balanced = (pattern: string): boolean => {
  let depth = 0
  for (const character of pattern) {
    depth += character === '{' ? 1 : character === '}' ? -1 : 0
    if (depth < 0) return false
  }
  return depth === 0
}

/** The folder a glob starts from: its path up to the name that holds its first wildcard. */
export const globFolder = (glob: string): string => {
  const first = glob.search(/[*?[{]/)
  const cut = glob.lastIndexOf('/', first)
  return cut < 0 ? '' : glob.slice(0, cut)
}

const matched = new WeakMap<Tree, Map<string, ReadonlyArray<string>>>()

/** The files of a tree a glob from the root matches. */
export const matching = (tree: Tree, glob: string): ReadonlyArray<string> => {
  const known = matched.get(tree) ?? new Map<string, ReadonlyArray<string>>()
  matched.set(tree, known)
  const found = known.get(glob)
  if (found !== undefined) return found
  const test = globTest(glob)
  const files = [...tree.files].filter((file) => test.test(file))
  known.set(glob, files)
  return files
}

/** What a module's specifier led to, and how: as written, with an extension added, a script's for a source's, a folder's index, or a folder. */
export interface Resolved {
  readonly target: string
  readonly how: 'exact' | 'extension' | 'script' | 'index' | 'folder'
}

const EXTENSIONS = ['.ts', '.tsx', '.d.ts', '.mts', '.cts', '.js', '.jsx', '.mjs', '.cjs', '.json', '.css']
const SCRIPTS: Readonly<Record<string, ReadonlyArray<string>>> = {
  '.js': ['.ts', '.tsx'],
  '.jsx': ['.tsx'],
  '.mjs': ['.mts'],
  '.cjs': ['.cts'],
}
const INDEXES = ['index.ts', 'index.tsx', 'index.js', 'index.jsx', 'index.mjs']

/** The file or folder a path from the root leads to, as a bundler resolves a relative import. */
export const resolve = (tree: Tree, path: string): Resolved | undefined => {
  if (tree.files.has(path)) return { target: path, how: 'exact' }
  for (const extension of EXTENSIONS) if (tree.files.has(`${path}${extension}`)) return { target: `${path}${extension}`, how: 'extension' }
  const script = /\.(?:[cm]?js|jsx)$/.exec(path)?.[0]
  for (const source of script === undefined ? [] : (SCRIPTS[script] ?? []))
    if (tree.files.has(`${path.slice(0, -script!.length)}${source}`))
      return { target: `${path.slice(0, -script!.length)}${source}`, how: 'script' }
  for (const index of INDEXES) if (tree.files.has(`${path}/${index}`)) return { target: `${path}/${index}`, how: 'index' }
  return tree.folders.has(path) ? { target: path, how: 'folder' } : undefined
}

/** A file's extension, as an import leaves it off: `.d.ts` and `.module.css` whole. */
export const extensionOf = (path: string): string => /(?:\.d\.ts|\.module\.css|\.[^./]+)$/.exec(path)?.[0] ?? ''

/**
 * The specifier that leads from the folder `folder` to `target`, written as `written` was: with its extension or
 * without, a script's for a source's, a folder's for its index, and `./` where it starts beside.
 */
export const specifier = (folder: string, how: Resolved['how'], target: string, written: string): string => {
  const slash = written.endsWith('/') ? '/' : ''
  const index = how === 'index' && /^index\.[^/]+$/.test(target.split('/').at(-1) ?? '')
  const path =
    how === 'folder' || index
      ? from(folder, how === 'folder' ? target : folderOf(target)) + slash
      : how === 'exact'
        ? from(folder, target)
        : how === 'script'
          ? from(folder, target).replace(/\.([cm]?)ts(x?)$/, (_, kind: string, jsx: string) => `.${kind}js${jsx}`)
          : from(folder, target).slice(0, -extensionOf(target).length || undefined)
  return path === '.' || path === './' ? written : path.startsWith('../') || path === '..' ? path : `./${path}`
}
