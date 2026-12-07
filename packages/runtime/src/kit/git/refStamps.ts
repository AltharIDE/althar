import { readFile, stat } from 'node:fs/promises'
import { isAbsolute, join, resolve } from 'node:path'

/*
 * What names a set of revisions in a repository stand on, as a stamp: the
 * files git reads them from, each by its inode, size and time, and what
 * HEAD and any symbolic ref says. Git writes a ref, HEAD and packed-refs by
 * renaming a new file over the old, so any change gives a new stamp, and an
 * answer kept under a stamp holds until it changes (git.ts `commitsOf`, which
 * the board, the home and a task's view ask for each of their worktrees on
 * every read). A commit named by its id stands on the objects it could be
 * among. Where Althar can't tell what a name stands on, as for an expression
 * (`HEAD~1`), a reftable, or objects borrowed from another repository, there
 * is no stamp, and git is asked each time.
 */

/** A plain ref's name as git reads it from a file: no expression, no `..`, nothing outside the ref folders. */
const NAME = /^(?!.*\.\.)(?!\/)[A-Za-z0-9._/-]+$/

/** A commit's id, which the objects alone answer for. */
const ID = /^[0-9a-f]{40}(?:[0-9a-f]{24})?$/

/** Where git keeps a repository's own files and those its worktrees share: the same folder for the main worktree. */
interface Dirs {
  readonly git: string
  readonly common: string
}

const statOf = async (path: string) => {
  try {
    const found = await stat(path, { bigint: true })
    return `${found.ino}:${found.size}:${found.mtimeNs}`
  } catch {
    return '-'
  }
}

const textOf = async (path: string) => {
  try {
    return await readFile(path, 'utf8')
  } catch {
    return undefined
  }
}

/** The folders git reads a worktree's refs from, from its `.git`; none where it isn't a repository Althar can read so. */
const dirsOf = async (cwd: string): Promise<Dirs | undefined> => {
  const dotGit = join(cwd, '.git')
  const pointer = await textOf(dotGit)
  const git =
    pointer === undefined
      ? (await statOf(join(dotGit, 'HEAD'))) === '-'
        ? undefined
        : dotGit
      : /^gitdir: (.+)$/m.exec(pointer)?.[1]?.trim()
  if (git === undefined) return undefined
  const gitDir = isAbsolute(git) ? git : resolve(cwd, git)
  const commonFile = await textOf(join(gitDir, 'commondir'))
  const common = commonFile === undefined ? gitDir : resolve(gitDir, commonFile.trim())
  return { git: gitDir, common }
}

/**
 * Whether `cwd`'s repository has all of its history: not shallow, so what git says of two commits it has (which is under
 * which, what one has that the other doesn't) never changes. A shallow one's answers change as a fetch deepens it; no
 * repository Althar can read so, no.
 */
export const historyWhole = async (cwd: string): Promise<boolean> => {
  const dirs = await dirsOf(cwd)
  return dirs !== undefined && (await statOf(join(dirs.common, 'shallow'))) === '-'
}

/** Every file a ref's name could be read from, as git looks for it, in the worktree's folder and the shared one. */
const candidates = (dirs: Dirs, name: string) => {
  const forms = [name, `refs/${name}`, `refs/tags/${name}`, `refs/heads/${name}`, `refs/remotes/${name}`, `refs/remotes/${name}/HEAD`]
  return [...new Set([dirs.git, dirs.common])].flatMap((dir) => forms.map((form) => join(dir, form)))
}

/**
 * The stamp the revisions stand on in `cwd`, or none where Althar can't tell: the same stamp later means git would answer
 * the same.
 */
export const refStamp = async (cwd: string, revisions: ReadonlyArray<string>): Promise<string | undefined> => {
  const dirs = await dirsOf(cwd)
  if (dirs === undefined) return undefined
  // Each step's files are looked at all at once, not one after another: each look waits on the disk, and a read asks
  // for several worktrees' stamps on every read. The stamp lists them in the same order whatever answers first.
  // Refs kept in a reftable, or objects borrowed from elsewhere, aren't read from files Althar can stamp.
  const [reftable, alternates, packed] = await Promise.all([
    statOf(join(dirs.common, 'reftable')),
    statOf(join(dirs.common, 'objects/info/alternates')),
    statOf(join(dirs.common, 'packed-refs')),
  ])
  if (reftable !== '-' || alternates !== '-') return undefined
  const parts: Array<string> = [`git ${dirs.git} ${dirs.common}`, `packed ${packed}`]
  const seen = new Set<string>()
  const named: Array<string> = []
  const ids: Array<string> = []
  for (const revision of revisions) {
    if (revision === '') continue
    if (ID.test(revision)) ids.push(revision)
    else if (NAME.test(revision)) named.push(revision)
    else return undefined
  }
  // A commit by its id is there or not by the objects: a fetch brings a pack or loose objects, and changes these.
  const pack = ids.length === 0 ? '' : await statOf(join(dirs.common, 'objects/pack'))
  const loose = await Promise.all(ids.map((id) => statOf(join(dirs.common, 'objects', id.slice(0, 2)))))
  ids.forEach((id, at) => parts.push(`id ${id} ${pack} ${loose[at]}`))
  // Each name's files, and where a symbolic ref among them points, followed a few steps.
  for (let depth = 0; named.length > 0 && depth < 5; depth += 1) {
    const now = [...new Set(named.splice(0))].filter((name) => !seen.has(name))
    now.forEach((name) => seen.add(name))
    const files = await Promise.all(
      now
        .flatMap((name) => candidates(dirs, name))
        .map(async (path) => {
          const found = await statOf(path)
          return { path, found, text: found === '-' ? undefined : await textOf(path) }
        }),
    )
    for (const { path, found, text } of files) {
      parts.push(`${path} ${found}`)
      if (text === undefined) continue
      parts.push(`= ${text.trim()}`)
      const target = /^ref: (.+)$/.exec(text.trim())?.[1]
      if (target !== undefined && NAME.test(target)) named.push(target)
    }
  }
  return named.length > 0 ? undefined : parts.join('\n')
}
