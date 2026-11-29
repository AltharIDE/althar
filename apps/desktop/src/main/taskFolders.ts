import { constants } from 'node:fs'
import { access, mkdir, readdir, stat, statfs, writeFile } from 'node:fs/promises'
import { basename, dirname, join, posix, resolve, win32 } from 'node:path'

import { TOOLCHAINS } from '@althar/runtime/locations'

import type { TaskFolders, TaskFoldersRefusal } from './appPreferences'

/*
 * Where new tasks' folders go, chosen in Settings › Work on this computer
 * (DEV-145), on macOS, Windows and Linux alike. In order: ALTHAR_WORKTREES
 * where the environment sets it, the folder the person chose where it can be
 * used now, else the platform's default. A chosen folder that can't be used
 * now, as on a drive not connected, is never made: new tasks' folders go to
 * the default meanwhile, and back to the chosen one once it can be again.
 * Folders already made stay where they are: the store holds their paths, and
 * the row says how many are left in each earlier place.
 *
 * Althar makes a folder named Althar in the one the person picks, so a folder
 * of their own (their code, their Documents, a drive's top) is never taken as
 * Althar's: only a pick named Althar that is empty, or holds Althar's mark, is
 * used as it is. Nothing here blocks the main process's thread: every look at
 * the disk is asynchronous.
 */

/** The file Althar leaves in a folder it chose for task folders, so a pick of it later is known as Althar's. */
export const MARK = '.althar-task-folders'

/** The folder's own name Althar makes in a pick. */
const NAME = 'Althar'

/** On macOS's and Windows's usual disks, a path's case doesn't tell two folders apart. */
const foldCase = (platform: NodeJS.Platform) => platform === 'darwin' || platform === 'win32'

/** A platform's own path rules: Windows's drives and backslashes, or a single root. */
const pathsOf = (platform: NodeJS.Platform) => (platform === 'win32' ? win32 : posix)

/** Whether `path` is `folder` or inside it, on any platform. */
export const inside = (path: string, folder: string, platform: NodeJS.Platform = process.platform) => {
  const paths = pathsOf(platform)
  const [a, b] = foldCase(platform) ? [path.toLowerCase(), folder.toLowerCase()] : [path, folder]
  const rel = paths.relative(b, a)
  return rel === '' || (!rel.startsWith('..') && !paths.isAbsolute(rel))
}

const same = (a: string, b: string, platform: NodeJS.Platform = process.platform) => inside(a, b, platform) && inside(b, a, platform)

const exists = (path: string) =>
  stat(path).then(
    () => true,
    () => false,
  )

const isFolder = (path: string) =>
  stat(path).then(
    (found) => found.isDirectory(),
    () => false,
  )

const writable = (path: string) =>
  access(path, constants.W_OK).then(
    () => true,
    () => false,
  )

/** Whether a folder is in a git repository: a .git beside it or above it, as git itself looks. */
const inRepository = async (path: string) => {
  for (let at = path; ; at = dirname(at)) {
    if (await exists(join(at, '.git'))) return true
    if (dirname(at) === at) return false
  }
}

/** Where a pick puts task folders: the pick itself where it is Althar's (named Althar, and empty or marked), else a folder named Althar in it. */
export const folderIn = async (pick: string) => {
  if (basename(pick) === NAME) {
    const held = await readdir(pick).catch(() => null)
    if (held !== null && (held.length === 0 || held.includes(MARK))) return pick
  }
  return join(pick, NAME)
}

export interface Places {
  readonly home: string
  /** Althar's profile, never a place for task folders. */
  readonly profile: string
  /** Where task folders have gone before, the default among them: a pick there is Althar's own. */
  readonly known: ReadonlyArray<string>
  readonly platform: NodeJS.Platform
}

/**
 * Why a picked folder can't take task folders, in a line the person reads, or the folder they would go in. Refused: a folder Althar
 * can't write to, one in a git repository, one in Althar's profile or a toolchain's folder its coordinator may read (ADR-058), and
 * one that already holds what isn't Althar's.
 */
export const checkPick = async (picked: string, places: Places): Promise<{ readonly folder: string } | TaskFoldersRefusal> => {
  const pick = resolve(picked)
  if (!(await isFolder(pick))) return { refused: 'That folder isn’t there any more.' }
  const folder = await folderIn(pick)
  if (places.known.some((one) => same(one, folder, places.platform))) return { folder }
  if (!(await writable(pick))) return { refused: 'Althar can’t write in that folder. Choose another.' }
  if (inside(folder, places.profile, places.platform) || inside(places.profile, folder, places.platform))
    return { refused: 'That’s where Althar keeps its own data. Choose another folder.' }
  if (TOOLCHAINS.some((toolchain) => inside(folder, join(places.home, toolchain), places.platform)))
    return { refused: 'That folder holds tools agents run. Choose another.' }
  if (await inRepository(pick)) return { refused: 'That folder is in a git repository. Choose one outside it.' }
  const held = await readdir(folder).catch(() => null)
  if (held !== null && held.length > 0 && !held.includes(MARK))
    return { refused: `${folder} already holds files that aren’t Althar’s. Choose another folder.` }
  return { folder }
}

/** Makes the folder, with Althar's mark in it, so it is known as Althar's if it's picked again. */
export const makeFolder = async (folder: string) => {
  await mkdir(folder, { recursive: true })
  await writeFile(join(folder, MARK), 'Task folders Althar made. Althar puts each task’s copy of its repositories here.\n', { flag: 'a' })
}

/** Whether a folder can take new tasks' folders now: it is there, and Althar can write in it. A drive not connected can't. */
export const usable = async (folder: string): Promise<'missing' | 'unwritable' | null> => {
  if (!(await isFolder(folder))) return 'missing'
  return (await writable(folder)) ? null : 'unwritable'
}

/** The free space and size of the disk a folder is on, measured where it is or, not made yet, at the nearest folder above it that is. */
export const diskOf = async (folder: string): Promise<{ readonly free: number; readonly total: number } | null> => {
  for (let at = folder; ; at = dirname(at)) {
    const found = await statfs(at).catch(() => null)
    if (found !== null) return { free: found.bavail * found.bsize, total: found.blocks * found.bsize }
    if (dirname(at) === at) return null
  }
}

/** How many tasks' folders a place holds: `<place>/<project>/<task>`, leaving out what Althar keeps beside them (dot folders). */
export const tasksIn = async (folder: string): Promise<number> => {
  const projects = await readdir(folder, { withFileTypes: true }).catch(() => [])
  const counts = await Promise.all(
    projects
      .filter((one) => one.isDirectory() && !one.name.startsWith('.'))
      .map(async (project) => {
        const tasks = await readdir(join(folder, project.name), { withFileTypes: true }).catch(() => [])
        return tasks.filter((one) => one.isDirectory() && !one.name.startsWith('.')).length
      }),
  )
  return counts.reduce((sum, one) => sum + one, 0)
}

/** The earlier places Althar remembers, newest first, with the one just left added: each once, never the one in use, at most five. */
export const earlierWith = (earlier: ReadonlyArray<string>, left: string, now: string, platform: NodeJS.Platform = process.platform) =>
  [left, ...earlier]
    .filter((one, i, all) => !same(one, now, platform) && all.findIndex((other) => same(other, one, platform)) === i)
    .slice(0, 5)

/** A folder's place as the person knows it: from ~ under their home on macOS and Linux, as it is on Windows. */
export const shownAt = (path: string, home: string, platform: NodeJS.Platform = process.platform) =>
  platform !== 'win32' && inside(path, home, platform) ? posix.join('~', posix.relative(home, path)) : path

/** What the row's control says of a folder: the folder above it, then its own name; Home for the home folder, a drive's letter for its top. */
export const crumbsOf = (path: string, home: string, platform: NodeJS.Platform = process.platform): readonly [string, string] => {
  const paths = pathsOf(platform)
  const parent = paths.dirname(path)
  const name = paths.basename(path) || path
  if (same(parent, home, platform)) return ['Home', name]
  const top = paths.parse(parent)
  if (top.root === parent) return [platform === 'win32' ? top.root.replace(/[\\/]+$/, '') : top.root, name]
  return [paths.basename(parent), name]
}

/** The state the window shows, as main works it out. */
export const stateOf = async (place: {
  readonly chosen: string | null
  readonly env: string | undefined
  readonly fallback: string
  readonly earlier: ReadonlyArray<string>
  readonly sandboxed: boolean
  readonly home: string
  readonly platform: NodeJS.Platform
}): Promise<TaskFolders> => {
  const problem = place.env === undefined && place.chosen !== null ? await usable(place.chosen) : null
  const folder = place.env ?? (place.chosen !== null && problem === null ? place.chosen : place.fallback)
  const shown = place.chosen !== null && place.env === undefined ? place.chosen : folder
  const [disk, left] = await Promise.all([
    problem === 'missing' ? Promise.resolve(null) : diskOf(shown),
    Promise.all(
      place.earlier
        .filter((one) => !same(one, folder, place.platform) && !same(one, shown, place.platform))
        .map(async (one) => ({ folder: shownAt(one, place.home, place.platform), count: await tasksIn(one) })),
    ),
  ])
  return {
    folder: shown,
    shown: shownAt(shown, place.home, place.platform),
    crumbs: crumbsOf(shown, place.home, place.platform),
    inUse: shownAt(folder, place.home, place.platform),
    defaultFolder: shownAt(place.fallback, place.home, place.platform),
    defaultCrumbs: crumbsOf(place.fallback, place.home, place.platform),
    from: place.env !== undefined ? 'environment' : place.sandboxed ? 'sandboxed' : place.chosen === null ? 'default' : 'setting',
    problem,
    disk,
    earlier: left.filter((one) => one.count > 0),
  }
}
