import { constants } from 'node:fs'
import { access, lstat, mkdir, readdir, realpath, stat, statfs, writeFile } from 'node:fs/promises'
import { basename, dirname, join, posix, resolve, win32 } from 'node:path'

import { TASK_FOLDERS_MARK, TOOLCHAINS } from '@althar/runtime/locations'

import type { TaskFolders, TaskFoldersRefusal } from '../preferences/appPreferences'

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

/** The file Althar leaves in a folder it made for task folders: a pick of it later is known as Althar's, and the runtime uses it only with it. */
export const MARK = TASK_FOLDERS_MARK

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

/** A path with every link along it followed, as the disk has it; as given where it isn't there (yet). */
const real = (path: string) => realpath(path).catch(() => path)

/** Whether a folder carries Althar's mark as a file of its own: a link named like it, leading to one elsewhere, isn't Althar's. */
const marked = (folder: string) =>
  lstat(join(folder, MARK)).then(
    (found) => found.isFile(),
    () => false,
  )

/** Whether a folder is where the disk has it: neither it nor any folder above it a link, as a folder Althar approved must stay. */
const itself = async (folder: string, platform: NodeJS.Platform) => {
  const found = await realpath(folder).catch(() => null)
  return (
    found !== null &&
    same(found, folder, platform) &&
    (foldCase(platform) ? found.toLowerCase() === folder.toLowerCase() : found === folder)
  )
}

/**
 * Why a picked folder can't take task folders, in a line the person reads, or the folder they would go in. Refused: a folder Althar
 * can't write to, one in a git repository, one in Althar's profile or a toolchain's folder its coordinator may read (ADR-058), one
 * that already holds what isn't Althar's, and an Althar folder in it that is a link, which could lead anywhere. Every check is on the
 * folder as the disk has it, links followed, the pick's and the places' alike, so a link that looks unrelated leads nowhere it
 * shouldn't; and the folder given back is that one. A place task folders went before is spared only the check for what isn't
 * Althar's, which its tasks' folders would fail, and only where it is still itself: a path approved once that a link has since taken
 * the place of passes on nothing to wherever the link leads.
 */
export const checkPick = async (picked: string, places: Places): Promise<{ readonly folder: string } | TaskFoldersRefusal> => {
  if (!(await isFolder(picked))) return { refused: 'That folder isn’t there any more.' }
  const pick = await real(resolve(picked))
  const named = await folderIn(pick)
  const link = await lstat(named).then(
    (found) => found.isSymbolicLink(),
    () => false,
  )
  if (link) return { refused: `${named} is a link to another folder. Choose another.` }
  const folder = await real(named)
  const [profile, home] = await Promise.all([real(places.profile), real(places.home)])
  if (!(await writable(pick))) return { refused: 'Althar can’t write in that folder. Choose another.' }
  if (inside(folder, profile, places.platform) || inside(profile, folder, places.platform))
    return { refused: 'That’s where Althar keeps its own data. Choose another folder.' }
  const toolchains = await Promise.all(TOOLCHAINS.map((toolchain) => real(join(home, toolchain))))
  if (toolchains.some((toolchain) => inside(folder, toolchain, places.platform)))
    return { refused: 'That folder holds tools agents run. Choose another.' }
  // From the folder itself where it is there already, else from the pick it will be made in.
  if (await inRepository((await exists(folder)) ? folder : pick))
    return { refused: 'That folder is in a git repository. Choose one outside it.' }
  const held = await readdir(folder).catch(() => null)
  if (held !== null && held.length > 0 && !(await marked(folder))) {
    const before = places.known.filter((one) => same(one, folder, places.platform))
    const still = await Promise.all(before.map((one) => itself(one, places.platform)))
    if (!still.some(Boolean)) return { refused: `${folder} already holds files that aren’t Althar’s. Choose another folder.` }
  }
  return { folder }
}

/** Makes the folder, with Althar's mark in it, so it is known as Althar's if it's picked again. */
export const makeFolder = async (folder: string) => {
  await mkdir(folder, { recursive: true })
  await writeFile(join(folder, MARK), 'Task folders Althar made. Althar puts each task’s copy of its repositories here.\n', { flag: 'a' })
}

/**
 * Whether a chosen folder can take new tasks' folders now, as the runtime decides it (`usableRoot`): there, with Althar's mark, and
 * written in. A drive not connected can't, and neither can its mount point's empty folder, which has no mark.
 */
export const usable = async (folder: string, platform: NodeJS.Platform = process.platform): Promise<'missing' | 'unwritable' | null> => {
  const self = await lstat(folder).catch(() => null)
  if (self === null || !self.isDirectory() || self.isSymbolicLink()) return 'missing'
  if (!(await itself(folder, platform)) || !(await marked(folder))) return 'missing'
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
  // Home as given and as the disk has it, links followed (a Mac's /var is /private/var): a folder under either is shown from ~.
  const realHome = await real(place.home)
  const workspaceOf = (path: string) => (inside(path, realHome, place.platform) ? realHome : place.home)
  const show = (path: string) => shownAt(path, workspaceOf(path), place.platform)
  const crumbs = (path: string) => crumbsOf(path, workspaceOf(path), place.platform)
  const problem = place.env === undefined && place.chosen !== null ? await usable(place.chosen, place.platform) : null
  const folder = place.env ?? (place.chosen !== null && problem === null ? place.chosen : place.fallback)
  const shown = place.chosen !== null && place.env === undefined ? place.chosen : folder
  const [disk, left] = await Promise.all([
    problem === 'missing' ? Promise.resolve(null) : diskOf(shown),
    Promise.all(
      place.earlier
        .filter((one) => !same(one, folder, place.platform) && !same(one, shown, place.platform))
        .map(async (one) => ({ folder: show(one), count: await tasksIn(one) })),
    ),
  ])
  return {
    folder: shown,
    shown: show(shown),
    crumbs: crumbs(shown),
    inUse: show(folder),
    defaultFolder: show(place.fallback),
    defaultCrumbs: crumbs(place.fallback),
    from: place.env !== undefined ? 'environment' : place.sandboxed ? 'sandboxed' : place.chosen === null ? 'default' : 'setting',
    problem,
    disk,
    earlier: left.filter((one) => one.count > 0),
  }
}
