import { accessSync, constants, existsSync, readFileSync, statSync } from 'node:fs'
import { homedir } from 'node:os'
import { isAbsolute, join } from 'node:path'

/*
 * Where Althar keeps a person's profile and their tasks' worktrees, unless
 * told otherwise, and the database in a profile. Until October 2026 Althar
 * was called Charrette. Where Charrette's folders are on this machine and
 * Althar's aren't, Charrette's are used as they are: the profile holds paths
 * inside both, such as accounts' homes and worktrees, so moving them would
 * break what it holds.
 */

type Exists = (path: string) => boolean

/** What the environment says, where it says anything. */
const given = (env: NodeJS.ProcessEnv, name: string) => (env[name] === '' ? undefined : env[name])

/** Althar's folder, or the one Charrette left where only that one is there. */
const either = (path: string, former: string, exists: Exists) => (!exists(path) && exists(former) ? former : path)

/** Where the profile is on this platform, unless told otherwise. */
export const defaultProfile = (env: NodeJS.ProcessEnv, platform: NodeJS.Platform, home = homedir(), exists: Exists = existsSync) => {
  const told = given(env, 'ALTHAR_PROFILE')
  if (told !== undefined) return told
  if (platform === 'darwin') {
    const data = join(home, 'Library', 'Application Support')
    return either(join(data, 'Althar'), join(data, 'Charrette'), exists)
  }
  const data = given(env, 'XDG_DATA_HOME') ?? join(home, '.local', 'share')
  return either(join(data, 'althar'), join(data, 'charrette'), exists)
}

/** Where task worktrees go (ADR-006), unless told otherwise. */
export const defaultWorktrees = (env: NodeJS.ProcessEnv, home = homedir(), exists: Exists = existsSync) =>
  given(env, 'ALTHAR_WORKTREES') ?? either(join(home, 'Althar'), join(home, 'Charrette'), exists)

/** The key the app keeps the person's choice of where task folders go under, in the profile's desktop.json beside its other preferences. */
export const TASK_FOLDERS_KEY = 'taskFolders'

/**
 * Where the person chose for new tasks' folders in the app's Settings, as the app keeps it; null where none is chosen, or the file
 * can't be read. The command line shares the profile, so it goes by the same choice.
 */
export const chosenWorktrees = (profile: string, read: (path: string) => string = (path) => readFileSync(path, 'utf8')): string | null => {
  try {
    const kept: unknown = JSON.parse(read(join(profile, 'desktop.json')))
    const chosen = typeof kept === 'object' && kept !== null ? (kept as Record<string, unknown>)[TASK_FOLDERS_KEY] : undefined
    return typeof chosen === 'string' && isAbsolute(chosen) ? chosen : null
  } catch {
    return null
  }
}

/** Who decided where new tasks' folders go: ALTHAR_WORKTREES, the person in Settings, or the platform. */
export type WorktreesFrom = 'environment' | 'setting' | 'default'

/** The file Althar leaves in a folder it made for task folders: a chosen folder without it, such as a drive's empty mount point, isn't Althar's. */
export const TASK_FOLDERS_MARK = '.althar-task-folders'

/**
 * Whether a chosen folder can take new tasks' folders now: a folder Althar made, with its mark, that it can write in. A drive not
 * connected can't, and neither can the folder its mount point leaves behind, which has no mark. Synchronous, and quick: a few calls.
 */
export const usableRoot = (folder: string): boolean => {
  try {
    if (!statSync(folder).isDirectory()) return false
    accessSync(folder, constants.W_OK)
    return existsSync(join(folder, TASK_FOLDERS_MARK))
  } catch {
    return false
  }
}

/**
 * Where new tasks' folders go, and who decided, in order: ALTHAR_WORKTREES where the environment sets it, the folder the person chose
 * where it can be used now, else `fallback`, where the platform keeps them. A chosen folder that can't be used now, as on a drive not
 * connected, is never made: new tasks' folders go to the fallback until it is back. Folders already made stay where they are.
 */
export const worktreesFrom = (
  env: NodeJS.ProcessEnv,
  chosen: string | null,
  fallback: string,
  usable: (folder: string) => boolean = usableRoot,
): { readonly folder: string; readonly from: WorktreesFrom } => {
  const told = given(env, 'ALTHAR_WORKTREES')
  if (told !== undefined) return { folder: told, from: 'environment' }
  if (chosen !== null && usable(chosen)) return { folder: chosen, from: 'setting' }
  return { folder: fallback, from: 'default' }
}

/**
 * Where new tasks' folders go now, asked each time a task's folder is made, so a drive taken out or put back counts whether or not
 * anyone has Settings open: the chosen folder while it can be used, else the fallback. Its check is kept for `every` milliseconds, so
 * reading it often costs nothing. `choose` takes the person's new choice, null for none.
 */
export const taskRoot = (
  fallback: string,
  chosen: string | null,
  /** The time in milliseconds, from the process that keeps it: the runtime's package reads no clock of its own. */
  now: () => number,
  usable: (folder: string) => boolean = usableRoot,
  every = 2000,
) => {
  let wanted = chosen
  let seen: { readonly at: number; readonly root: string } | null = null
  return {
    fallback,
    get chosen() {
      return wanted
    },
    choose: (next: string | null) => {
      wanted = next
      seen = null
    },
    root: (): string => {
      if (wanted === null) return fallback
      const at = now()
      if (seen !== null && at - seen.at < every) return seen.root
      seen = { at, root: usable(wanted) ? wanted : fallback }
      return seen.root
    },
  }
}

/**
 * Where programs a command runs on are kept in the home folder, which a
 * sandboxed command may read: bun, Node's version managers, Deno, Rust's,
 * Python's, and git's config file. Never a folder that holds a key: only
 * `~/.cargo/bin` of `~/.cargo`, whose credentials are beside it.
 */
export const TOOLCHAINS = [
  '.bun',
  '.nvm',
  '.volta',
  '.fnm',
  '.local/share/fnm',
  '.local/share/mise',
  '.asdf',
  '.deno',
  '.cargo/bin',
  '.rustup',
  '.pyenv',
  '.local/bin',
  '.gitconfig',
]

/** The profile's database, under the name Charrette gave it in a profile it left. */
export const databaseIn = (profile: string, exists: Exists = existsSync) =>
  either(join(profile, 'althar.sqlite'), join(profile, 'charrette.sqlite'), exists)

/** Where the store copies itself before an update migrates it: the newest three copies. */
export const backupsIn = (profile: string) => join(profile, 'backups')
