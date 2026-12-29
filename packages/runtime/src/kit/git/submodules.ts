import { existsSync, lstatSync, readdirSync, type Stats } from 'node:fs'
import { join, relative, sep } from 'node:path'

import { Effect } from 'effect'

import { GitFailed } from '../errors/errors'
import { git, gitExactly, untrackedFiles } from './git'

/*
 * What a checkout and its submodules hold that is nowhere else, asked before
 * the folder goes. Git's own answers leave a submodule's out in more ways
 * than one: a diff says nothing of new files in one, `.gitmodules` or a
 * config can have it ignored whole, and files put where one isn't checked
 * out are named by nothing. So each is asked for itself, those inside it too,
 * each a repository like any other.
 */

/** A submodule, as an index or a commit names it: the commit recorded for it, and where it is in its repository. */
interface Submodule {
  readonly commit: string
  readonly path: string
}

/** The submodules in what `ls-files -s -z` and `ls-tree -r -z` list: `<mode> …<commit>…\t<path>`; one a merge left in conflict once. */
const submodulesIn = (listed: string): ReadonlyArray<Submodule> => {
  const found = new Map<string, Submodule>()
  for (const line of listed.split('\0')) {
    const [, commit, path] = /^160000 (?:commit )?([0-9a-f]{40,64})[^\t]*\t([\s\S]+)$/.exec(line) ?? []
    if (commit !== undefined && path !== undefined && !found.has(path)) found.set(path, { commit, path })
  }
  return [...found.values()]
}

const submodulesOf = (cwd: string) => Effect.map(gitExactly(cwd, 'ls-files', '-s', '-z'), submodulesIn)

/** What is at a path, a link as itself; null where nothing is. What can't be looked at throws. */
const at = (path: string): Stats | null => {
  try {
    return lstatSync(path)
  } catch (error) {
    const { code } = error as NodeJS.ErrnoException
    if (code === 'ENOENT' || code === 'ENOTDIR') return null
    throw error
  }
}

/** Every file under a folder, by its path in it. */
const filesUnder = (folder: string): ReadonlyArray<string> => {
  const files: Array<string> = []
  const left = [folder]
  for (let next = left.pop(); next !== undefined; next = left.pop())
    for (const entry of readdirSync(next, { withFileTypes: true })) {
      const path = join(next, entry.name)
      if (entry.isDirectory()) left.push(path)
      else files.push(relative(folder, path).split(sep).join('/'))
    }
  return files
}

/** The repositories of its submodules a checkout's git folder keeps, those inside them too, checked out now or not. */
const keptIn = (gitFolder: string): ReadonlyArray<string> => {
  const found: Array<string> = []
  const left = [join(gitFolder, 'modules')]
  for (let next = left.pop(); next !== undefined; next = left.pop()) {
    if (at(next) === null) continue
    if (existsSync(join(next, 'HEAD'))) {
      found.push(next)
      left.push(join(next, 'modules'))
      continue
    }
    for (const entry of readdirSync(next, { withFileTypes: true })) if (entry.isDirectory()) left.push(join(next, entry.name))
  }
  return found
}

const looked = <A>(cwd: string, look: () => A) =>
  Effect.try({ try: look, catch: (error) => new GitFailed({ args: ['submodule'], cwd, stderr: String(error) }) })

/** Fails unless git answers for a folder as a repository of its own, not for one it is in. */
const atATop = (cwd: string) =>
  Effect.flatMap(git(cwd, 'rev-parse', '--show-cdup'), (up) =>
    up === ''
      ? Effect.void
      : Effect.fail(new GitFailed({ args: ['rev-parse', '--show-cdup'], cwd, stderr: 'fatal: not a repository of its own' })),
  )

/** What isn't committed in a checkout, its own files and those in its submodules. */
const uncommittedIn = (cwd: string) =>
  Effect.gen(function* () {
    const own = new Set<string>()
    const inSubmodules = new Set<string>()
    const left = [{ at: cwd, inside: '' }]
    for (let next = left.pop(); next !== undefined; next = left.pop()) {
      const { at: folder, inside } = next
      const all = inside === '' ? own : inSubmodules
      yield* atATop(folder)
      // A submodule's own files are asked of it; here, only whether it is where its repository says.
      const changed = yield* gitExactly(folder, 'diff', '--name-only', '-z', '--ignore-submodules=dirty', 'HEAD')
      for (const file of changed.split('\0')) if (file !== '') all.add(`${inside}${file}`)
      for (const file of yield* untrackedFiles(folder)) all.add(`${inside}${file}`)
      for (const { path } of yield* submodulesOf(folder)) {
        const there = join(folder, path)
        const within = `${inside}${path}/`
        if ((yield* looked(folder, () => at(join(there, '.git')))) !== null) left.push({ at: there, inside: within })
        else
          for (const file of yield* looked(folder, () => (at(there)?.isDirectory() === true ? filesUnder(there) : [])))
            inSubmodules.add(`${within}${file}`)
      }
    }
    return { own, inSubmodules }
  })

/**
 * The files a checkout and its submodules haven't committed, changed, new or deleted, ignored files aside, whatever its
 * config leaves out: by path from its root, sorted. A submodule at another commit than the one recorded is one of them. So
 * is every file where one isn't checked out, ignored or not.
 */
export const uncommittedWhole = (cwd: string): Effect.Effect<ReadonlyArray<string>, GitFailed> =>
  Effect.map(uncommittedIn(cwd), ({ own, inSubmodules }) => [...own, ...inSubmodules].toSorted())

/** Those of them in its submodules, which a commit in it doesn't take. */
export const uncommittedInSubmodules = (cwd: string): Effect.Effect<ReadonlyArray<string>, GitFailed> =>
  Effect.map(uncommittedIn(cwd), ({ inSubmodules }) => [...inSubmodules].toSorted())

/**
 * How many commits in a checkout's submodules, those inside them too, no remote is known to have: a worktree keeps their
 * repositories for itself, so they go with it. Those its repository recorded at `from`, where its work started, came from
 * elsewhere, as one fetched alone does, which no branch of the remote's names. A tag says nothing: a clone brings those of
 * commits on no branch.
 */
export const commitsInSubmodules = (cwd: string, from: string | null): Effect.Effect<number, GitFailed> =>
  Effect.gen(function* () {
    const gitFolder = yield* git(cwd, 'rev-parse', '--absolute-git-dir')
    const repositories = [...(yield* looked(cwd, () => keptIn(gitFolder)))]
    const came = new Set<string>()
    const left = [{ at: cwd, from }]
    for (let next = left.pop(); next !== undefined; next = left.pop()) {
      const { at: folder, from: start } = next
      // Not known there, nothing is said of where it came from.
      const was =
        start === null
          ? []
          : submodulesIn(yield* gitExactly(folder, 'ls-tree', '-r', '-z', start).pipe(Effect.orElseSucceed(() => '')))
      for (const { commit } of was) came.add(commit)
      for (const { path } of yield* submodulesOf(folder)) {
        const there = join(folder, path)
        const dotGit = yield* looked(folder, () => at(join(there, '.git')))
        if (dotGit === null) continue
        // One that keeps its repository in it, as one made there before it was added.
        if (dotGit.isDirectory()) repositories.push(join(there, '.git'), ...(yield* looked(folder, () => keptIn(join(there, '.git')))))
        left.push({ at: there, from: was.find((one) => one.path === path)?.commit ?? null })
      }
    }
    let commits = 0
    for (const repository of repositories) {
      // Said where its files are, as those of one not checked out now are at no place git can go to.
      const here = ['--git-dir=.', `--work-tree=${repository}`]
      const own = ['HEAD', '--exclude=refs/tags/*', '--all', '--not', '--remotes', '--ignore-missing', ...came, '--']
      commits += Number(yield* git(repository, ...here, 'rev-list', '--count', ...own))
    }
    return commits
  })
