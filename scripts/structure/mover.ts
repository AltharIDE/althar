/*
 * The reorganization's moves (docs/decisions/foundations.md, "How the code is laid out"): the files the mappings name,
 * moved with git, and everything that names them rewritten (references.ts). move.ts runs it from the command line.
 *
 * A mapping is one JSON file per package or group, in scripts/structure/moves: `{ "moves": { "<old>": "<new>" } }`,
 * each path from the repository's root, a key ending in `/` a folder moved whole (its value ends in `/` too), and a
 * file named in a mapping goes where it says even inside a folder another entry moves. Before anything moves, the run
 * is refused where a mapping can't be read, two entries send one file to different places or two files to one, or a
 * file would go onto a file or folder that is there, or beside one whose name differs only in case, which a Mac or
 * Windows checkout can't hold, or a folder's name would change in case alone, which such a checkout doesn't follow (a
 * file's may, in two steps). A move whose file is gone is skipped and said; one already made is counted as done; so
 * a second run changes nothing, and a run on a newer main moves what is still to move.
 *
 * Each move is a `git mv`, and a rename only in case, or onto a file another move takes away, is two: through a name
 * of its own first, so a checkout on a Mac or on Windows follows it. Every file references.ts reads is rewritten from
 * the tree as it was, and written where it is now.
 */
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readdirSync, readFileSync, rmdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import { folderOf, type Moves, treeOf } from './paths'
import { type Ambiguous, reads, rewrite } from './references'

/** Where the mappings are, from the repository's root. */
export const MAPPINGS = 'scripts/structure/moves'

export interface Options {
  readonly root: string
  /** Mapping files, from `root` or absolute; none reads every file in MAPPINGS. */
  readonly mappings?: ReadonlyArray<string>
  readonly dryRun?: boolean
}

export interface Summary {
  readonly dryRun: boolean
  /** Why the run was refused, before anything moved; empty where it wasn't. */
  readonly refused: ReadonlyArray<string>
  /** Each move made, or to make in a dry run, old path first. */
  readonly moved: ReadonlyArray<readonly [string, string]>
  readonly caseOnly: number
  /** Moves already made. */
  readonly done: number
  /** Moves whose file is gone. */
  readonly gone: ReadonlyArray<string>
  readonly imports: number
  readonly references: number
  /** The files whose text changed, where they are now. */
  readonly rewritten: ReadonlyArray<string>
  /** What couldn't be rewritten, a line each: `path:line: what`. */
  readonly unresolved: ReadonlyArray<string>
  readonly ambiguous: ReadonlyArray<Ambiguous>
}

const git = (root: string, ...args: Array<string>) =>
  execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024, stdio: ['ignore', 'pipe', 'pipe'] })

/** A path a mapping may name: from the root, forward slashes, nothing above it. */
const PATH = /^(?!\/|\.\.?\/)(?!.*(?:^|\/)\.\.?(?:\/|$))[^\\]+$/

/** Each mapping's moves, checked; or why one can't be read. */
const mappingsOf = (root: string, files: ReadonlyArray<string>) => {
  const entries = new Map<string, { readonly to: string; readonly file: string }>()
  const refused: Array<string> = []
  for (const file of files) {
    let moves: unknown
    try {
      moves = (JSON.parse(readFileSync(resolve(root, file), 'utf8')) as { readonly moves?: unknown }).moves
    } catch (error) {
      refused.push(`${file} can't be read: ${error instanceof Error ? error.message : String(error)}`)
      continue
    }
    if (typeof moves !== 'object' || moves === null || Array.isArray(moves)) {
      refused.push(`${file} has no "moves" object`)
      continue
    }
    for (const [key, to] of Object.entries(moves)) {
      if (typeof to !== 'string' || !PATH.test(key) || !PATH.test(to))
        refused.push(`${file}: ${key} → ${String(to)} isn't a move from the root to the root, with forward slashes`)
      else if (key.endsWith('/') !== to.endsWith('/'))
        refused.push(`${file}: ${key} → ${to} moves a folder to a file, or a file to a folder`)
      else if (entries.has(key) && entries.get(key)!.to !== to)
        refused.push(`${key} goes to ${entries.get(key)!.to} in ${entries.get(key)!.file}, and to ${to} in ${file}`)
      else if (key !== to) entries.set(key, { to, file })
    }
  }
  return { entries, refused }
}

/** The moves the mappings ask for of this tree: each file's, the folders moved whole, those done and those gone. */
const planOf = (tracked: ReadonlyArray<string>, entries: ReadonlyMap<string, { readonly to: string }>) => {
  const before = treeOf(tracked)
  const files = new Map<string, string>()
  const folders: Array<readonly [string, string]> = []
  const gone: Array<string> = []
  let done = 0
  for (const [key, { to }] of entries) {
    if (!key.endsWith('/')) continue
    const [old, now] = [key.slice(0, -1), to.slice(0, -1)]
    const inside = tracked.filter((file) => file.startsWith(key))
    if (inside.length === 0 && before.folders.has(now)) done++
    else if (inside.length === 0) gone.push(key)
    for (const file of inside) files.set(file, `${now}${file.slice(old.length)}`)
    if (inside.length > 0) folders.push([old, now])
  }
  for (const [key, { to }] of entries) {
    if (key.endsWith('/')) continue
    if (before.files.has(key)) files.set(key, to)
    else if (before.files.has(to)) done++
    else gone.push(key)
  }
  const after = treeOf([...tracked.filter((file) => !files.has(file)), ...files.values()])
  const moves: Moves = { files, folders: folders.sort(([one], [other]) => other.length - one.length), before, after }
  return { moves, done, gone }
}

/** Why the moves can't be made as they are: two files to one place, a file onto one that is there, names only case tells apart. */
const conflictsOf = (root: string, moves: Moves): ReadonlyArray<string> => {
  const refused: Array<string> = []
  const targets = new Map<string, string>()
  for (const [old, now] of moves.files) {
    const other = targets.get(now)
    if (other !== undefined) refused.push(`${other} and ${old} both go to ${now}`)
    targets.set(now, old)
    const caseOnly = old.toLowerCase() === now.toLowerCase()
    if (caseOnly || moves.files.has(now)) continue
    if (moves.before.folders.has(now)) refused.push(`${old} would go onto ${now}, which is a folder`)
    else if (moves.before.files.has(now) || existsSync(join(root, now))) refused.push(`${old} would go onto ${now}, which is there`)
  }
  const named = new Map<string, Set<string>>()
  for (const path of [...moves.after.files, ...moves.after.folders]) {
    const key = path.toLowerCase()
    named.set(key, (named.get(key) ?? new Set()).add(path))
  }
  for (const paths of named.values()) {
    const all = [...paths]
    if (all.length > 1 && all.some((path) => !moves.before.files.has(path) && !moves.before.folders.has(path)))
      refused.push(`${all.join(' and ')} differ only in case, which a Mac or Windows checkout can't hold apart`)
  }
  // A folder renamed in case alone, the shallowest of each: a file's case can change, in two steps, but a folder's can't.
  const was = new Map([...moves.before.folders].map((folder) => [folder.toLowerCase(), folder]))
  const renamed: Array<string> = []
  for (const folder of [...moves.after.folders]
    .filter((one) => !moves.before.folders.has(one))
    .sort((one, other) => one.length - other.length)) {
    const old = was.get(folder.toLowerCase())
    if (old === undefined || renamed.some((above) => folder.startsWith(`${above}/`))) continue
    renamed.push(folder)
    refused.push(
      `${old}/ would become ${folder}/, a change of case alone: a checkout on a Mac or on Windows keeps the folder as it was, so its paths would no longer be git's. Keep the folder's name (a component's folder may keep its PascalCase), or give it another`,
    )
  }
  return refused
}

/** Moves the files with git: through a name of their own first where only case changes, or another move takes the place. */
const apply = (root: string, moves: Moves) => {
  const through = new Map<string, string>()
  for (const [old, now] of moves.files)
    if (old.toLowerCase() === now.toLowerCase() || moves.files.has(now)) {
      let passing = `${old}.moving`
      for (let count = 2; moves.before.files.has(passing) || existsSync(join(root, passing)); count++) passing = `${old}.moving${count}`
      git(root, 'mv', '--', old, passing)
      through.set(old, passing)
    }
  for (const [old, now] of moves.files) {
    mkdirSync(join(root, folderOf(now)), { recursive: true })
    git(root, 'mv', '--', through.get(old) ?? old, now)
  }
  // The folders the moves left empty go too.
  const emptied = new Set([...moves.files.keys()].map(folderOf))
  for (const folder of [...emptied].sort((one, other) => other.length - one.length))
    for (let at = folder; at !== '' && existsSync(join(root, at)) && readdirSync(join(root, at)).length === 0; at = folderOf(at))
      rmdirSync(join(root, at))
}

/** Reads the mappings, moves what they say and rewrites what names it, or with `dryRun`, says what it would. */
export const move = ({ root, mappings, dryRun = false }: Options): Summary => {
  const files =
    mappings !== undefined && mappings.length > 0
      ? mappings
      : existsSync(join(root, MAPPINGS))
        ? readdirSync(join(root, MAPPINGS))
            .filter((file) => file.endsWith('.json'))
            .sort()
            .map((file) => `${MAPPINGS}/${file}`)
        : []
  const tracked = git(root, 'ls-files', '-z')
    .split('\0')
    .filter((file) => file !== '')
  const { entries, refused: unread } = mappingsOf(root, files)
  const { moves, done, gone } = planOf(tracked, entries)
  const refused = [...unread, ...conflictsOf(root, moves)]
  const empty = { imports: 0, references: 0, rewritten: [], unresolved: [], ambiguous: [] }
  const moved = [...moves.files]
  const caseOnly = moved.filter(([old, now]) => old.toLowerCase() === now.toLowerCase()).length
  if (refused.length > 0 || moved.length === 0)
    return { dryRun, refused, moved: refused.length > 0 ? [] : moved, caseOnly, done, gone, ...empty }

  const packages = tracked
    .filter((file) => file === 'package.json' || file.endsWith('/package.json'))
    .map(folderOf)
    .sort((one, other) => other.length - one.length)
  const changed = new Map<string, string>()
  let imports = 0
  let references = 0
  const unresolved: Array<string> = []
  const ambiguous: Array<Ambiguous> = []
  for (const path of tracked.filter(reads)) {
    const text = readFileSync(join(root, path), 'utf8')
    const result = rewrite(path, text, { moves, packages })
    imports += result.imports
    references += result.references
    unresolved.push(...result.unresolved)
    ambiguous.push(...result.ambiguous)
    if (result.text !== text) changed.set(moves.files.get(path) ?? path, result.text)
  }
  if (!dryRun) {
    apply(root, moves)
    for (const [path, text] of changed) writeFileSync(join(root, path), text)
  }
  return { dryRun, refused, moved, caseOnly, done, gone, imports, references, rewritten: [...changed.keys()], unresolved, ambiguous }
}

const plural = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`

/** The summary in words, for the terminal. */
export const report = (summary: Summary): string => {
  if (summary.refused.length > 0) return ['Refused, and nothing moved:', ...summary.refused.map((why) => `  - ${why}`)].join('\n')
  const lines: Array<string> = []
  const verb = summary.dryRun ? 'Would move' : 'Moved'
  lines.push(
    summary.moved.length === 0
      ? 'Nothing to move.'
      : `${verb} ${plural(summary.moved.length, 'file')}${summary.caseOnly > 0 ? `, ${summary.caseOnly} of them only in case` : ''}.`,
  )
  if (summary.done > 0) lines.push(`${plural(summary.done, 'move was', 'moves were')} made already.`)
  if (summary.gone.length > 0)
    lines.push(`Skipped ${plural(summary.gone.length, 'move')} whose file is gone:`, ...summary.gone.map((path) => `  - ${path}`))
  if (summary.moved.length > 0)
    lines.push(
      `${summary.dryRun ? 'Would rewrite' : 'Rewrote'} ${plural(summary.imports, 'import')} and ${plural(summary.references, 'other reference')}, in ${plural(summary.rewritten.length, 'file')}.`,
    )
  if (summary.unresolved.length > 0)
    lines.push(
      `Couldn't rewrite ${plural(summary.unresolved.length, 'reference')}; look at each by hand:`,
      ...summary.unresolved.map((line) => `  ${line}`),
    )
  const names = new Map<string, Array<Ambiguous>>()
  for (const one of summary.ambiguous) names.set(one.name, [...(names.get(one.name) ?? []), one])
  if (names.size > 0) {
    lines.push(`${plural(names.size, 'name')} in prose could be more than one file, so they were left as they were:`)
    for (const [name, places] of names) {
      const where = places.map((place) => place.at)
      lines.push(
        `  ${name}, at ${where.slice(0, 3).join(', ')}${where.length > 3 ? ` and ${where.length - 3} more` : ''}: ${places[0]!.could.join(', ')}`,
      )
    }
  }
  return lines.join('\n')
}

/** An open flaky issue, as `gh` reads it. */
export interface Issue {
  readonly number: number
  readonly title: string
}

/** The flaky issues a move renames the test of, with the title each should take so its quarantine still finds it (packages/testing/src/quarantine/flaky.ts). */
export const retitled = (issues: ReadonlyArray<Issue>, moved: ReadonlyArray<readonly [string, string]>): ReadonlyArray<Issue> => {
  const to = new Map(moved)
  return issues.flatMap(({ number, title }) => {
    const file = /^Flaky: (.+?)(?: › |$)/.exec(title)?.[1]
    const now = file === undefined ? undefined : to.get(file)
    return now === undefined ? [] : [{ number, title: `Flaky: ${now}${title.slice(`Flaky: ${file}`.length)}`.slice(0, 250) }]
  })
}

/** The open flaky issues, read with `gh` from the repository at `root`. */
const flakyIssues = (root: string): ReadonlyArray<Issue> =>
  JSON.parse(
    execFileSync(
      'gh',
      ['api', '-X', 'GET', 'repos/{owner}/{repo}/issues', '-f', 'labels=flaky', '-f', 'state=open', '-f', 'per_page=100'],
      { cwd: root, encoding: 'utf8' },
    ),
  ) as ReadonlyArray<Issue>

/**
 * What `bun move.ts` does with its arguments, as its comment says, in the repository at `root`, reading the flaky
 * issues with `issues`: whether the run went, refusing nothing.
 */
export const command = (
  args: ReadonlyArray<string>,
  root = git('.', 'rev-parse', '--show-toplevel').trim(),
  issues: (root: string) => ReadonlyArray<Issue> = flakyIssues,
): boolean => {
  const summary = move({
    root,
    mappings: args.filter((arg) => !arg.startsWith('--')).map((file) => resolve(file)),
    dryRun: args.includes('--dry-run'),
  })
  process.stdout.write(`${report(summary)}\n`)
  if (args.includes('--issues') && summary.moved.length > 0)
    try {
      const renamed = retitled(issues(root), summary.moved)
      process.stdout.write(
        `${
          renamed.length === 0
            ? 'No open flaky issue names a moved test.'
            : [
                'Retitle these flaky issues, so their quarantines find their tests:',
                ...renamed.map(({ number, title }) => `  gh issue edit ${number} --title ${JSON.stringify(title)}`),
              ].join('\n')
        }\n`,
      )
    } catch (error) {
      console.error(`The flaky issues couldn't be read with gh: ${error instanceof Error ? error.message : String(error)}`)
    }
  return summary.refused.length === 0
}
