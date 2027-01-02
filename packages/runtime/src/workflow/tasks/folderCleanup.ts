import { execFile } from 'node:child_process'
import { existsSync, readdirSync } from 'node:fs'
import { lstat, readdir, rmdir, stat, unlink } from 'node:fs/promises'
import { basename, dirname, join, sep } from 'node:path'

import type { FolderHeld, FolderKind, FolderWait, FoldersFreed, TaskFolders } from '@althar/contracts'
import type { ActorId, ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { cleanUp } from '@althar/provider-adapters'
import { Clock, Context, Duration, Effect, Layer, Option, Scope, Semaphore } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'
import type { SqlError } from 'effect/sql/SqlError'

import { Background } from '../../kit/background/background'
import { Changes } from '../changes/changes'
import { measure } from '../../kit/files/diskUsage'
import { there } from '../../kit/files/there'
import { RuntimeConfig } from '../../store/instance/config'
import { ChangedSinceSeen, FolderStayed, NotInWorkspace, TaskRefused } from '../../kit/errors/errors'
import { contained } from '../../store/instance/failures'
import { KEPT, taskThreadOf, withFolder } from '../../workspace/worktrees/bringBack'
import { detachedGone, forgetGone, git, gitOutcome, isReadCopy } from '../../kit/git/git'
import { commitsInSubmodules, uncommittedWhole } from '../../kit/git/submodules'
import { isWorktreeOf } from '../../kit/git/worktreeLinks'
import { keptEvidencePaths } from '../../store/artifacts/evidence'
import { Instance } from '../../store/instance/instance'
import { quickIn } from '../../workspace/tasks/kinds'
import { Launches } from '../../workspace/launches/launches'
import { isSettingUp, whileItGoes } from '../../workspace/launches/settingUp'
import { setUpOf } from '../../workspace/launches/setups'
import { tearDown } from '../../workspace/launches/teardowns'
import { Terminals } from '../../workspace/launches/terminals'
import { change, fact, timestamp } from '../../store/records/records'
import { asideOf, erase, finishAsides, isAside, take } from '../../workspace/worktrees/removal'
import { reviewCopyOf } from '../../workspace/worktrees/reviewCopy'
import { diskOf } from '../../workspace/worktrees/room'
import { Sessions } from '../../sessions/sessions'
import { addItem } from '../../store/threads/threads'
import { workerCalled } from '../../workspace/workers/workerRun'

/*
 * Finished tasks' folders, removed to free the disk (ADR-056). A task is
 * finished once it is in Settled: merged, done or abandoned, and not a
 * merged one with commits after its pull request. Its folders go as it
 * finishes, Smart, unless the person chose to keep them a while (a day, a
 * week, a month) or until they clean up. The wait runs from the latest of
 * when it settled, when its screen was opened and when its folder was
 * opened from Althar. A folder that is gone already, as one removed by hand,
 * is marked so the same way.
 *
 * Only what may still be needed keeps a folder: something running from it
 * or coming back into it, files not committed that never left it (a picture
 * handed as evidence that Althar keeps a copy of did), git not being able to
 * read it, its being opened in an editor within the day, or its lead's work
 * on a worker not having come back into it yet. Its commits never keep it: they stay on its branch, and its last one under
 * `refs/althar/kept/<folder>`; a submodule's never pushed do, as its repository goes with the folder. An artifact's own chat keeps its folder
 * while the artifact is there: its canvas's files are drawn there. The person
 * can still remove a held folder by hand, but while something runs from it.
 * What holds a folder is asked again just before it goes, while nothing can
 * start on its thread, bring it back, open it or start running from it
 * (`withFolder`); by hand, it stays where more would be lost with it than the
 * person was told. Just before a worktree goes, its repository's teardown
 * runs in it (`workspace/launches/teardowns.ts`), and never holds it up. A
 * folder goes only once its last commit is kept, so its changes still read
 * and it comes back from there (`workspace/worktrees/bringBack.ts`), and
 * counts as gone only once nothing of it is left; its branch stays. An idle
 * lead still held on it stops first. Its thread says it went, as a line.
 * The task's own folder, around its repositories' worktrees, goes once
 * nothing is left in it but what agents' tools keep there (`LEFT_BY_TOOLS`)
 * and a sandbox's empty placeholders; one left so from before, its worktrees
 * gone already, is listed and goes as a finished task's folder does, on the
 * same wait and checks. Files its agents wrote there beside the worktrees, never
 * committed, hold the task's folders as a worktree's changes do, and are
 * listed so, its worktrees gone already or not, and go with it by hand.
 *
 * A removed project's finished tasks' folders are held back from the sweep
 * while it is gone, since it comes back as it was, but listed, and taken by
 * Clean up and by hand: a project removed may never come back, as where
 * another has its folder now.
 *
 * What each folder takes on the disk, and what holds it, is measured in
 * the background as Settings asks, and kept a while. A sweep runs a while
 * after Althar starts, every few minutes after, and at once when the person
 * chooses another wait.
 */

/** Smart's waits, in days, by how a task ended: each goes as it finishes, since it comes back by itself when it is needed. */
const SMART: Readonly<Record<FolderKind, number>> = { review: 0, merged: 0, done: 0, abandoned: 0 }

/** The other choices' waits, in days, whatever the task. */
const WAITS: Readonly<Record<Exclude<FolderWait, 'smart'>, number>> = { day: 1, week: 7, month: 30, never: Infinity }

/** How long a folder waits, in days, for a task that ended so. */
export const waitDays = (wait: FolderWait, kind: FolderKind) => (wait === 'smart' ? SMART[kind] : WAITS[wait])

/** Below this share of the disk free, finished tasks' folders go whatever their wait, the oldest first, until there is this much. */
export const LOW = 0.1
export const ROOMY = 0.15

/** A folder opened from Althar this long ago or less is held back. */
const OPENED = Duration.toMillis(Duration.days(1))

/** How long what a folder takes and what holds it are kept before Settings measures them again. */
const KEPT_FOR = Duration.toMillis(Duration.minutes(10))

/** When the first sweep runs after Althar starts, and how often after: a task's folder goes within minutes of its agents stopping. */
export const FIRST_SWEEP = Duration.minutes(2)
export const EVERY_SWEEP = Duration.minutes(5)

/**
 * What agents' tools keep in a task's own folder, around its repositories' worktrees, as they start there: their state,
 * never anyone's work. A task's folder holding nothing else goes once its worktrees have. Althar's own (`.althar`) holds
 * the files the person sent its lead, which are copies. So do the empty folders and files an agent's sandbox puts at the
 * names it guards (`GUARDED`: `.git`, `.aws`, `.agents`) and leaves as it ends.
 */
const LEFT_BY_TOOLS: ReadonlySet<string> = new Set([
  '.althar',
  '.claude',
  '.codex',
  '.cursor',
  '.gemini',
  '.opencode',
  '.playwright-mcp',
  '.DS_Store',
])

const KEY = 'folder_wait'

const DAY = Duration.toMillis(Duration.days(1))

type Store = SqlClient.SqlClient | Instance | Ledger | SecureRandom.SecureRandom | RuntimeConfig | Sessions | Launches | Terminals | Changes

/** Why a folder went: its wait was up, the disk ran low, the person cleaned up, or removed it by hand. */
type Why = 'wait' | 'low' | 'clean' | 'hand'

interface Folder {
  readonly id: string
  readonly taskId: string
  readonly projectId: ProjectId
  readonly path: string
  readonly access: string
  readonly repository: string
  /** The commit its work started from; null for one from before those were kept. */
  readonly baseCommit: string | null
  /** Whether it was put back from removal. */
  readonly back: number
  /** How it was set up, as it keeps it (`setUpOf`); null where it never was. */
  readonly setup: string | null
}

interface Candidate {
  readonly taskId: string
  readonly threadId: string | null
  readonly projectId: ProjectId
  readonly title: string
  readonly project: string
  readonly kind: FolderKind
  readonly settledAt: string
  /** When its wait runs from, in milliseconds. */
  readonly clock: number
  /** When its folder was last opened from Althar, in milliseconds; null where never. */
  readonly opened: number | null
  /**
   * Its project was removed from Althar: its folder is held back from the sweep, but listed, and goes on Clean up; one
   * still at work as it was removed is listed too, as abandoned, settled as the project was removed.
   */
  readonly removed: boolean
  /** Its folders here still there. */
  readonly folders: ReadonlyArray<Folder>
  /** Its own folders, around its repositories' worktrees, named for it: those still there, its worktrees gone or not. */
  readonly taskFolders: ReadonlyArray<TaskFolder>
}

/** A task's own folder, around its repositories' worktrees, and the names in it of its folders still there, worktrees or not. */
interface TaskFolder {
  readonly path: string
  readonly own: ReadonlySet<string>
}

/** A folder to remove: why it goes, the wait it had, and, by hand, what the person was told holds it as they chose to. */
interface Chosen {
  readonly candidate: Candidate
  readonly why: Why
  readonly days: number
  readonly seen?: FolderHeld | null
}

/** What a folder takes on the disk, what of what is in it would be lost with it, and whether it isn't finished after all: measured, and when. */
interface Facts {
  readonly bytes: number | null
  readonly lost: FolderHeld | null
  /** A merged change with commits after its pull request: it waits in Needs you, not Settled. */
  readonly unshipped: boolean
  readonly at: number
}

/**
 * What would be lost with a folder, the gravest first: files not committed, then commits that are nowhere else, as a
 * submodule's never pushed, then what git can't read. Commits on its branch aren't: they stay there, and its last one is kept.
 */
const GRAVITY: ReadonlyArray<FolderHeld['why']> = ['uncommitted', 'unpushed', 'unreadable']

/** What holds a folder, the gravest where several do: something running from it, then what would be lost with it, then its being opened lately. */
const holdOf = (running: boolean, lost: FolderHeld | null, opened: boolean): FolderHeld | null =>
  running ? { why: 'running', count: null } : (lost ?? (opened ? { why: 'opened', count: null } : null))

/**
 * On APFS, what a task's folders hold that nothing outside them shares, in
 * bytes, by getattrlist through the perl every Mac has. bun installs
 * `node_modules` as clones of its cache: `du` and Finder count them in full,
 * but removing them frees next to nothing. A file counts its private size
 * (ATTR_CMNEXT_PRIVATESIZE), what a package built or changed after it was
 * installed. Blocks a clone shares count nothing, even where every clone of
 * them is among the folders: APFS can't say so, as editing a clone gives it
 * a clone ID of its own and drops it from its source's count while it still
 * shares their blocks. So clones made of each other inside the folders count
 * short, never what removing them doesn't free. A file hardlinked from
 * outside them counts nothing; one whose links are all inside, once. What it
 * can't read fails it: a part is not the whole.
 */
const PRIVATE = String.raw`
use strict; use warnings; use File::Find;
my $list = pack('SSLLLLL', 5, 0, 0x80000000, 0, 0, 0, 0x8);
my ($total, $failed, %seen) = (0, 0);
local $SIG{__WARN__} = sub { $failed = 1 };
find({ no_chdir => 1, wanted => sub {
  my @st = lstat $_;
  unless (@st) { $failed = 1 unless $!{ENOENT}; return }
  my $own = $st[12] * 512;
  if (-f _) {
    return if $st[3] > 1 && ++$seen{"$st[0]:$st[1]"} != $st[3];
    my $buf = "\0" x 64;
    if (syscall(220, $_, $list, $buf, 64, 0x21) == 0 && unpack('L', $buf) >= 32) {
      $own = unpack('q', substr($buf, 24, 8));
    }
  }
  $total += $own;
}}, @ARGV);
exit 1 if $failed;
print "$total\n";
`

/**
 * What folders' files hold that nothing outside them shares, in bytes: a file
 * hardlinked from outside them, as bun and pnpm install `node_modules` on
 * Linux and Windows, counts nothing; one whose links are all inside, once.
 * Where the disk says no blocks, a file's length. What it can't read throws:
 * a part is not the whole.
 */
export const ownedBytes = async (roots: ReadonlyArray<string>): Promise<number> => {
  let total = 0
  const owned = new Map<string, number>()
  for (const root of roots) {
    // The same walk About › Storage measures with (kit/files/diskUsage.ts), but counting only what the folders own, and with no time limit.
    const size = await measure(root, { owned, timeout: Infinity })
    if (size.state === 'failed' || (size.state === 'done' && size.unreadable > 0)) throw new Error(`Couldn't read all of ${root}`)
    if (size.state === 'done') total += size.bytes
  }
  return total
}

/** Whether a path is a folder with nothing in it; one it can't read is taken to hold something. */
const isEmptyFolder = (path: string) => {
  try {
    return readdirSync(path).length === 0
  } catch {
    return false
  }
}

/** What removing folders together frees, in bytes, by what their files hold that nothing outside them shares; null where it can't say. */
const sizeOf = (paths: ReadonlyArray<string>) =>
  process.platform !== 'darwin'
    ? Effect.tryPromise(() => ownedBytes(paths)).pipe(Effect.orElseSucceed(() => null))
    : Effect.callback<number | null>((resume) => {
        execFile('/usr/bin/perl', ['-e', PRIVATE, ...paths], { timeout: 300_000 }, (error, stdout) => {
          const bytes = /^(\d+)\s*$/.exec(stdout)?.[1]
          resume(
            error === null && bytes !== undefined
              ? Effect.succeed(Number(bytes))
              : // perl ran and couldn't read it all: so can't Node
                error !== null && typeof error.code === 'number'
                ? Effect.succeed(null)
                : Effect.tryPromise(() => ownedBytes(paths)).pipe(Effect.orElseSucceed(() => null)),
          )
        })
      })

/** The device a path is on, which tells two disks apart where one is mounted inside the other; null where it can't be read. */
export const deviceOf = (path: string) =>
  Effect.promise(() =>
    stat(path).then(
      (found) => found.dev,
      () => null,
    ),
  )

/** A size for the thread: 2.3 GB, 14 GB, 640 MB, under 1 MB. */
export const sizeWords = (bytes: number) => {
  const gb = bytes / 1024 ** 3
  if (bytes < 1024 ** 2) return bytes === 0 ? '0 MB' : 'under 1 MB'
  if (gb < 1) return `${Math.round(bytes / 1024 ** 2)} MB`
  return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`
}

const daysWords = (days: number) =>
  days === 1 ? 'a day' : days === 7 ? 'a week' : days === 30 ? 'a month' : days % 7 === 0 ? `${days / 7} weeks` : `${days} days`

/** What the thread says as a task's folder goes, as a line across it. */
export const goneWords = (why: Why, days: number, bytes: number | null) => {
  const size = bytes === null || bytes === 0 ? '' : ` · ${sizeWords(bytes)}`
  switch (why) {
    case 'wait':
      return `Folder removed ${days === 0 ? 'as the task finished' : `${daysWords(days)} after the task finished`}${size}`
    case 'low':
      return `Folder removed when this computer ran low on space${size}`
    case 'clean':
      return `Folder removed when you cleaned up${size}`
    case 'hand':
      return `You removed its folder${size}`
  }
}

/**
 * Whether what is at a folder's path is what was made there: a worktree of its own repository, or, for its agents only to
 * read, a copy of its own. Another clone put in its place isn't, though git reads it, and says there is nothing to commit.
 */
const asMade = (folder: Pick<Folder, 'path' | 'access' | 'repository'>) =>
  isWorktreeOf(folder.path, folder.repository) ||
  (folder.access !== 'write' && existsSync(join(folder.path, '.git')) && isReadCopy(folder.path))

/**
 * Whether a folder isn't there because the disk it was on isn't: neither it nor the place Althar keeps every project's
 * folders in, `<place>/<project>/<task>/<repository>`. It is no folder deleted by hand, and comes back with its disk.
 */
const offWithItsDisk = (path: string) => !there(dirname(dirname(dirname(path)))) && !there(path)

/**
 * How many commits go with a folder that are nowhere else: a submodule's never pushed, whose repository a worktree keeps
 * for itself, and those made in a copy meant to be read, asked of the repository it was made from.
 */
const commitsLost = (folder: Pick<Folder, 'path' | 'access' | 'repository' | 'baseCommit'>) =>
  Effect.gen(function* () {
    let lost = yield* commitsInSubmodules(folder.path, folder.baseCommit)
    if (folder.access === 'write' || !isReadCopy(folder.path)) return lost
    for (const head of (yield* git(folder.path, 'rev-list', '--no-walk', 'HEAD', '--branches')).split('\n'))
      if ((yield* gitOutcome(folder.repository, 'cat-file', '-e', `${head}^{commit}`)).code !== 0) lost += 1
    return lost
  })

/**
 * Undoes what a folder's setup started outside it, in it, as its repository's teardown says, before it goes: it goes all the
 * same where that fails. A teardown has minutes, and what is in the folder was looked at before it: a file nobody was told
 * of, written there meanwhile, keeps the folder, and is counted the next time it is looked at.
 */
const tornDown = ({ id, path }: Pick<Folder, 'id' | 'path'>, unreadable: boolean) =>
  Effect.gen(function* () {
    const before = yield* Effect.exit(uncommittedWhole(path))
    if (!(yield* tearDown(id)) || unreadable) return
    const known = new Set(yield* before)
    const more = (yield* uncommittedWhole(path)).filter((file) => !known.has(file)).length
    if (more > 0) yield* new FolderStayed({ path, reason: `${more} files changed in it as it was torn down` })
  })

/** Whether a folder is coming back: put back, and not set up again yet, unless its setup was cut short. */
const comingBack = ({ id, back, setup }: Folder) => back === 1 && setUpOf(setup) === null && (setup === null || isSettingUp(id))

/** Keeps a checkout's last commit under `ref`, in the repository it shares its refs with. Fails where it can't. */
const keep = (checkout: string, ref: string) =>
  Effect.gen(function* () {
    const head = yield* git(checkout, 'rev-parse', '--verify', 'HEAD^{commit}')
    yield* git(checkout, 'update-ref', ref, head)
  })

/**
 * The names an agent's sandbox guards in the folder it starts in, and leaves there as it ends as empty files and folders
 * (Codex's and Claude Code's on Linux mask each with one): one at such a name holding nothing is no one's work.
 */
const GUARDED: ReadonlySet<string> = new Set([
  '.agents',
  '.aws',
  '.bash_profile',
  '.bashrc',
  '.git',
  '.gitconfig',
  '.gitmodules',
  '.idea',
  '.mcp.json',
  '.profile',
  '.ripgreprc',
  '.vscode',
  '.zprofile',
  '.zshrc',
])

/** What is at a path, deepest first, where it is only empty files and folders, as a sandbox's placeholder; null where anything else is in it, or can't be read. */
const hollow = async (path: string): Promise<ReadonlyArray<{ readonly path: string; readonly folder: boolean }> | null> => {
  const found: Array<{ readonly path: string; readonly folder: boolean }> = []
  const left = [path]
  for (let next = left.pop(); next !== undefined; next = left.pop()) {
    try {
      const one = await lstat(next)
      if (one.isDirectory()) {
        found.push({ path: next, folder: true })
        for (const name of await readdir(next)) left.push(join(next, name))
      } else if (one.isFile() && one.size === 0) found.push({ path: next, folder: false })
      else return null
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') return null
    }
  }
  return found.toReversed()
}

/** How many files are at a path, itself or under it, and an empty folder as one: a link counts, and what can't be read counts as one. */
const filesIn = async (path: string): Promise<number> => {
  let count = 0
  const left = [path]
  for (let next = left.pop(); next !== undefined; next = left.pop()) {
    try {
      const found = await lstat(next)
      if (!found.isDirectory()) count += 1
      else {
        const names = await readdir(next)
        if (names.length === 0) count += 1
        for (const name of names) left.push(join(next, name))
      }
    } catch (error) {
      // Gone meanwhile is nothing; anything else that can't be read may be someone's.
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') count += 1
    }
  }
  return count
}

/**
 * The files of its own a task's folder holds beside its repositories'
 * worktrees (`own`, by name) and what agents' tools keep there: what its
 * agents wrote there rather than in a repository (a report, an export,
 * screenshots, a build of their own), which nothing else keeps. Never
 * committed, they would be lost with it, as a worktree's changes would.
 * Only what a sandbox leaves at a name it guards, holding nothing, counts
 * nothing: an empty file or folder anywhere else is someone's. Null where
 * the folder can't be read, as one searchable but not readable, which git
 * reads a worktree in all the same: what is beside it can't be said.
 */
const filesOfItsOwn = (folder: string, own: ReadonlySet<string>) =>
  Effect.promise(async (): Promise<number | null> => {
    let names: ReadonlyArray<string>
    try {
      names = await readdir(folder)
    } catch (error) {
      // Gone meanwhile holds nothing; anything else that can't be read may hold someone's.
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return 0
      return null
    }
    let count = 0
    for (const name of names) {
      // Nor what a removal that stopped half way left there.
      if (own.has(name) || LEFT_BY_TOOLS.has(name) || isAside(name)) continue
      const path = join(folder, name)
      if (!GUARDED.has(name) || (await hollow(path)) === null) count += await filesIn(path)
    }
    return count
  })

/**
 * Removes a folder once nothing is left in it but what agents' tools keep
 * there (`LEFT_BY_TOOLS`), and the placeholders a sandbox left at the names
 * it guards, holding nothing: the task's own, beside its repositories'
 * worktrees. What Althar keeps there of its own, the files the person sent
 * its lead (`.althar/attachments`, ADR-064), goes with it, as does what an
 * agent's tool kept there as it started in it (`.claude`, `.playwright-mcp`).
 * A placeholder goes an empty file and an empty folder at a time, never
 * whole, so what was written into it meanwhile stays, and the folder with it.
 * Only for a folder that is its task's alone, as it goes under the folder's
 * lock with its task's agents, runs and terminals stopped: nothing that
 * could write in a placeholder is left running then.
 */
const eraseEmpty = (path: string) =>
  Effect.gen(function* () {
    const left = yield* Effect.try(() => readdirSync(path)).pipe(Effect.orElseSucceed(() => null))
    // One that went already stays gone; one with files of its own stays, held for them where its task is listed.
    if (left === null || (yield* filesOfItsOwn(path, new Set())) !== 0) return
    for (const name of left) {
      if (LEFT_BY_TOOLS.has(name)) {
        yield* cleanUp(join(path, name), "what agents' tools kept in a finished task's folder")
        continue
      }
      if (isAside(name)) {
        yield* cleanUp(join(path, name), 'what a removal that stopped half way left')
        continue
      }
      // Only a placeholder at a name a sandbox guards: anything else that came meanwhile stays, and the folder with it.
      if (!GUARDED.has(name)) continue
      yield* Effect.promise(async () => {
        for (const part of (await hollow(join(path, name))) ?? []) {
          // oxlint-disable-next-line althar/one-removal -- a placeholder's folder removed only if it is empty, as `eraseEmpty`'s own
          if (part.folder) await rmdir(part.path).catch(() => undefined)
          else if ((await lstat(part.path).catch(() => null))?.size === 0) await unlink(part.path).catch(() => undefined)
        }
      })
    }
    // oxlint-disable-next-line althar/one-removal
    yield* Effect.ignore(Effect.tryPromise(() => rmdir(path)))
  })

export class FolderCleanup extends Context.Service<
  FolderCleanup,
  {
    /** When finished tasks' folders go: Smart, unless the person chose otherwise. */
    readonly wait: Effect.Effect<FolderWait, SqlError>
    /** Keeps another choice, and sweeps by it at once. */
    setWait(wait: FolderWait): Effect.Effect<void, SqlError>
    /** Finished tasks' folders on this computer, with the disk they are on; those not measured yet start being measured. */
    readonly list: Effect.Effect<TaskFolders, unknown>
    /** Removes every finished task's folder nothing holds, whatever its wait. */
    cleanUp(actorId: ActorId): Effect.Effect<FoldersFreed, unknown>
    /**
     * Removes one finished task's folder by hand, though something of what is
     * in it holds it: refused while something runs from it, where more
     * would be lost with it than `seen`, what the person was told holds it,
     * and while its lead's work on a worker hasn't come back into it.
     */
    remove(taskId: string, seen: FolderHeld | null, actorId: ActorId): Effect.Effect<FoldersFreed, unknown>
    /** Removes the folders whose wait is up, and, with Smart, makes room when the disk runs low. */
    readonly sweep: Effect.Effect<void, unknown>
  }
>()('@althar/runtime/FolderCleanup') {
  static readonly layer: Layer.Layer<FolderCleanup, never, Store> = Layer.effect(
    FolderCleanup,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      const instance = yield* Instance
      const config = yield* RuntimeConfig
      const sessions = yield* Sessions
      const launches = yield* Launches
      const terminals = yield* Terminals
      const changes = yield* Changes
      const background = yield* Background
      const scope = yield* Scope.fork(yield* Effect.scope, 'sequential')
      const diskAt = config.disk ?? diskOf
      const deviceAt = config.device ?? deviceOf
      const facts = new Map<string, Facts>()
      let measuring = false
      // One sweep, clean-up or removal at a time.
      const one = Semaphore.makeUnsafe(1)

      const wait = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [kept] = yield* sql<{ value: string }>`SELECT value FROM settings WHERE key = ${KEY}`
        const value = kept?.value
        return value === 'day' || value === 'week' || value === 'month' || value === 'never' ? value : ('smart' as const)
      })

      /**
       * Every finished task with a folder here, the latest settled first: a worktree still there, or, its worktrees gone,
       * its own folder, left with something in it. A removed project's too: listed, and held back from the sweep alone.
       */
      const candidates = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        // Settled; or, its project removed, at an end whatever it was at, as of when the project was removed.
        const over = sql.unsafe("((k.state IN ('done', 'abandoned') AND k.settled_at IS NOT NULL) OR p.archived_at IS NOT NULL)")
        const tasks = yield* sql<{
          taskId: string
          threadId: string | null
          projectId: ProjectId
          title: string
          slug: string
          project: string
          removed: number
          state: string
          settledAt: string
          seenAt: string | null
          openedAt: string | null
          review: number
          quick: number
        }>`
          SELECT k.id AS task_id, k.project_id, k.title, k.slug, p.name AS project, p.archived_at IS NOT NULL AS removed, k.state,
            COALESCE(k.settled_at, p.archived_at) AS settled_at, k.seen_at, k.opened_at,
            EXISTS (SELECT 1 FROM external_links rl WHERE rl.task_id = k.id AND rl.kind = 'review') AS review,
            CASE WHEN ${sql.unsafe(quickIn('k'))} THEN 1 ELSE 0 END AS quick,
            (SELECT t.id FROM threads t WHERE t.task_id = k.id AND t.kind = 'task' ORDER BY t.created_at, t.rowid LIMIT 1) AS thread_id
          FROM tasks k JOIN projects p ON p.id = k.project_id
          WHERE ${over}
            -- An artifact's own chat keeps its folder while the artifact is there: its canvas's files are drawn there.
            AND NOT (k.artifact_chat = 1 AND EXISTS (SELECT 1 FROM canvases c WHERE c.id = k.artifact_canvas_id AND c.archived_at IS NULL))
            AND (EXISTS (SELECT 1 FROM folders w WHERE w.task_id = k.id AND w.device_id = ${instance.deviceId} AND w.state = 'ready'
                AND w.kind IS NULL AND w.made_by IS NULL)
              -- Its worktrees all gone: its own folder may still be there, left with what its agents wrote beside them.
              OR (EXISTS (SELECT 1 FROM folders w WHERE w.task_id = k.id AND w.device_id = ${instance.deviceId} AND w.kind IS NULL
                  AND w.made_by IS NULL)
                AND NOT EXISTS (SELECT 1 FROM folders o WHERE o.task_id = k.id AND o.device_id = ${instance.deviceId}
                  AND o.state != 'cleaned')))
          ORDER BY COALESCE(k.settled_at, p.archived_at) DESC, k.id`
        // Every folder here, or where one was, whatever its task and whoever made it: a worktree's folder is its task's own
        // where it is named for it, as Althar makes them, and nothing else is in it, under it or around it.
        const places = yield* sql<{ taskId: string; path: string; state: string; ours: number }>`
          SELECT w.task_id, w.path, w.state, (w.kind IS NULL AND w.made_by IS NULL) AS ours FROM folders w
          WHERE w.device_id = ${instance.deviceId}`
        const folders = yield* sql<Folder>`
          SELECT w.id, w.task_id, w.project_id, w.path, w.access, w.base_commit, l.path AS repository,
            (w.access = 'write' AND w.cleaned_at IS NOT NULL) AS back, w.setup
          FROM folders w
          JOIN tasks k ON k.id = w.task_id JOIN projects p ON p.id = k.project_id
          JOIN repository_bindings b ON b.id = w.binding_id
          JOIN repository_locations l ON l.binding_id = w.binding_id AND l.device_id = ${instance.deviceId}
          WHERE w.device_id = ${instance.deviceId} AND w.state = 'ready' AND w.kind IS NULL AND ${over}
            -- A folder another tool made is that tool's to remove, never Althar's (Elsewhere.ts).
            AND w.made_by IS NULL
          ORDER BY b.created_at, b.rowid`
        const placesOf = new Map<string, Array<(typeof places)[number]>>()
        for (const place of places) {
          const known = placesOf.get(place.taskId)
          if (known === undefined) placesOf.set(place.taskId, [place])
          else known.push(place)
        }
        return tasks.flatMap((task): ReadonlyArray<Candidate> => {
          const opened = task.openedAt === null ? null : Date.parse(task.openedAt)
          const kind: FolderKind =
            task.review === 1
              ? 'review'
              : // One its removed project left unsettled was dropped with it.
                task.state !== 'done'
                ? 'abandoned'
                : task.quick === 1
                  ? 'done'
                  : 'merged'
          // A worktree that holds another folder Althar knows, any task's or tool's, isn't cleanup's to erase whole: it stays.
          const mine = folders.filter(
            (folder) =>
              folder.taskId === task.taskId &&
              !places.some((place) => place.state !== 'cleaned' && place.path.startsWith(folder.path + sep)),
          )
          if (mine.some((folder) => offWithItsDisk(folder.path))) return []
          const its = placesOf.get(task.taskId) ?? []
          const taskFolders = [
            ...new Set(
              its
                .filter((place) => place.ours === 1 && (place.state === 'ready' || place.state === 'cleaned'))
                .map((place) => dirname(place.path)),
            ),
          ].flatMap((path): ReadonlyArray<TaskFolder> => {
            if (basename(path) !== task.slug || !existsSync(path)) return []
            // Every folder here in it, under it or around it, whatever its task: each must be this task's own worktree, gone or
            // one asked as it goes, right in it, or the folder is no task's alone, and nothing of it is counted or erased.
            const near = places.filter(
              (place) => place.path === path || place.path.startsWith(path + sep) || path.startsWith(place.path + sep),
            )
            const inspected = new Set(mine.map((folder) => folder.path))
            const alone = near.every(
              (place) =>
                place.taskId === task.taskId &&
                place.ours === 1 &&
                // A worktree still here only where it is one cleanup asks and removes itself, its repository found here.
                (place.state === 'cleaned' || (place.state === 'ready' && inspected.has(place.path))) &&
                dirname(place.path) === path,
            )
            if (!alone) return []
            return [
              {
                path,
                own: new Set(near.filter((place) => place.state === 'ready').map((place) => basename(place.path))),
              },
            ]
          })
          // Its worktrees and its own folder all gone already: nothing of it is here.
          if (mine.length === 0 && taskFolders.length === 0) return []
          return [
            {
              taskId: task.taskId,
              threadId: task.threadId,
              projectId: task.projectId,
              title: task.title,
              project: task.project,
              kind,
              settledAt: task.settledAt,
              clock: Math.max(Date.parse(task.settledAt), task.seenAt === null ? 0 : Date.parse(task.seenAt), opened ?? 0),
              opened,
              removed: task.removed === 1,
              folders: mine,
              taskFolders,
            },
          ]
        })
      })

      /**
       * Something runs from a task's folder that the person started since it settled, or is starting to; an agent works in it;
       * or it is coming back, not set up again yet. What it ran before it settled holds nothing: settling stops it (leftBehind.ts),
       * and one that outlived that goes with the folder.
       */
      const runningFrom = (candidate: Candidate) =>
        Effect.gen(function* () {
          if (yield* launches.using(candidate.taskId, candidate.settledAt)) return true
          const working = (yield* sessions.onTasks).some(
            (session) => session.taskId === candidate.taskId && (session.turnRunning || session.background),
          )
          return working || candidate.folders.some(comingBack)
        })

      /** Opened from Althar within the day. */
      const openedLately = (candidate: Candidate) =>
        Effect.map(Clock.currentTimeMillis, (now) => candidate.opened !== null && now - candidate.opened < OPENED)

      /**
       * What of what is in a task's folders would be lost with them, the
       * gravest where several repositories differ: changes not committed,
       * commits that are nowhere else, or what git can't read, or what isn't
       * what was made there, whose commits may be nowhere else. A picture its lead handed as evidence, or showed
       * in its thread, that Althar keeps its own copy of isn't lost; one it
       * couldn't keep (too large, or of a kind it doesn't keep) is. A copy
       * its agents only read, as a review's, is asked the same: read-only to
       * them is no word on what is in it, or that git can still read it.
       */
      const lostWith = (candidate: Candidate) =>
        Effect.gen(function* () {
          const found: Array<FolderHeld> = []
          const handed = yield* keptEvidencePaths(candidate.taskId).pipe(Effect.orElseSucceed(() => () => false))
          for (const folder of candidate.folders) {
            if (!there(folder.path)) continue
            const changed = asMade(folder) ? yield* uncommittedWhole(folder.path).pipe(Effect.option) : Option.none()
            const commits = Option.isNone(changed) ? Option.none() : yield* commitsLost(folder).pipe(Effect.option)
            if (Option.isNone(changed) || Option.isNone(commits)) {
              found.push({ why: 'unreadable', count: null })
              continue
            }
            const kept = changed.value.filter((file) => !handed(folder.path, file))
            if (kept.length > 0) found.push({ why: 'uncommitted', count: kept.length })
            else if (commits.value > 0) found.push({ why: 'unpushed', count: commits.value })
          }
          // What its agents wrote in its own folder, beside its worktrees, is never committed either.
          for (const taskFolder of candidate.taskFolders) {
            const files = yield* filesOfItsOwn(taskFolder.path, taskFolder.own)
            if (files === null) found.push({ why: 'unreadable', count: null })
            else if (files > 0) found.push({ why: 'uncommitted', count: files })
          }
          const gravest = GRAVITY.find((why) => found.some((one) => one.why === why))
          if (gravest === undefined) return null
          const counts = found.filter((one) => one.why === gravest).map((one) => one.count)
          return {
            why: gravest,
            count: counts.includes(null) ? null : counts.reduce<number>((sum, count) => sum + (count ?? 0), 0),
          } satisfies FolderHeld
        })

      /**
       * What removing a task's folders frees, their review copies too, measured together; null where it can't say. Its own
       * folder is measured whole, with what its agents wrote beside its worktrees.
       */
      const sizeOfAll = (candidate: Candidate) => {
        const paths = [
          ...candidate.taskFolders.map((taskFolder) => taskFolder.path),
          ...candidate.folders.flatMap((folder) => [
            // What a removal that stopped half way left of them goes with them.
            ...(candidate.taskFolders.some((taskFolder) => taskFolder.path === dirname(folder.path))
              ? []
              : [folder.path, asideOf(folder.path)]),
            ...(folder.access === 'write' ? [reviewCopyOf(folder.path), asideOf(reviewCopyOf(folder.path))] : []),
          ]),
        ]
        // An empty folder, as a task's own once its checkout was deleted by hand, frees nothing to speak of: not its block.
        const present = paths.filter((path) => existsSync(path) && !isEmptyFolder(path))
        return present.length === 0 ? Effect.succeed(0) : sizeOf(present)
      }

      /**
       * Its lead's work on a worker that its worker still has and hasn't pushed, as things stand, without asking the worker:
       * the task's folder there open, or kept there while the worker is away. It goes up from there, and comes into this one.
       */
      const notInWorkspaceIn = (candidate: Candidate): { readonly name: string; readonly why: 'kept' | 'push' } | null => {
        for (const folder of candidate.folders) {
          if (folder.access !== 'write') continue
          const away = config.workers?.away?.(folder.path)
          if (away?.why === 'open' || away?.why === 'kept')
            return { name: workerCalled(config.workers, folder.projectId, away.workerId), why: away.why === 'kept' ? 'kept' : 'push' }
        }
        return null
      }

      /** A merged change with commits after its pull request: not finished after all. Null where git can't say, which is no word that it is. */
      const unshippedOf = (candidate: Candidate): Effect.Effect<boolean | null> =>
        candidate.kind === 'merged'
          ? changes.unshipped(candidate.taskId, { whole: true }).pipe(
              Effect.map((after): boolean | null => after.length > 0),
              Effect.catchCause((cause) =>
                Effect.as(Effect.logWarning('Could not tell whether a finished task has commits in no pull request', cause), null),
              ),
            )
          : Effect.succeed(false)

      /** What a task's folder takes, what of what is in it would be lost with it, and whether it is finished after all; kept a while. */
      const measure = (candidate: Candidate) =>
        Effect.gen(function* () {
          const bytes = yield* sizeOfAll(candidate)
          const unshipped = yield* unshippedOf(candidate)
          // Where git can't say what its branch has more of, it is one git can't read.
          const lost = (yield* lostWith(candidate)) ?? (unshipped === null ? { why: 'unreadable' as const, count: null } : null)
          const measured: Facts = { bytes, lost, unshipped: unshipped === true, at: yield* Clock.currentTimeMillis }
          facts.set(candidate.taskId, measured)
          return measured
        })

      /** Measures, in the background, the folders whose facts are missing or old; one round at a time. */
      const measureLater = (all: ReadonlyArray<Candidate>) =>
        Effect.gen(function* () {
          const now = yield* Clock.currentTimeMillis
          const stale = all.filter((candidate) => (facts.get(candidate.taskId)?.at ?? 0) < now - KEPT_FOR)
          if (stale.length === 0 || measuring) return
          measuring = true
          yield* background.fork(
            'Folders.measure',
            provide(
              Effect.forEach(stale, (candidate) => measure(candidate), { concurrency: 2, discard: true }).pipe(
                contained('Folders.measure', () => undefined),
                Effect.ensuring(Effect.sync(() => (measuring = false))),
              ),
            ),
            scope,
          )
        })

      const list = Effect.gen(function* () {
        const all = yield* candidates
        yield* measureLater(all)
        const disk = yield* diskAt(config.worktreeRoot)
        const folders = []
        for (const candidate of all) {
          const known = facts.get(candidate.taskId)
          // Its work still on its worker, or more of it to come: not finished after all, as it reads once it has come back.
          if (known?.unshipped === true || notInWorkspaceIn(candidate) !== null) continue
          folders.push({
            taskId: candidate.taskId,
            threadId: candidate.threadId ?? '',
            title: candidate.title,
            project: candidate.project,
            kind: candidate.kind,
            settledAt: candidate.settledAt,
            bytes: known?.bytes ?? null,
            held: holdOf(yield* runningFrom(candidate), known?.lost ?? null, yield* openedLately(candidate)),
          })
        }
        return {
          disk: disk === null ? null : { total: disk.total, used: disk.used },
          folders,
          measuring,
        } satisfies TaskFolders
      })

      /** Whether a folder stays by itself as things stand: something holds it, or it isn't finished after all. */
      const staysBy = (candidate: Candidate) =>
        Effect.gen(function* () {
          if ((yield* runningFrom(candidate)) || notInWorkspaceIn(candidate) !== null) return true
          if (holdOf(false, yield* lostWith(candidate), yield* openedLately(candidate)) !== null) return true
          return (yield* unshippedOf(candidate)) !== false
        })

      /** Those of `all` nothing holds as things stand, chosen to go so; each is asked again as it goes. */
      const free = (all: ReadonlyArray<Candidate>, why: Exclude<Why, 'hand'>, wait: FolderWait) =>
        Effect.filter(all, (candidate) => Effect.map(staysBy(candidate), (stays) => !stays)).pipe(
          Effect.map((chosen) => chosen.map((candidate): Chosen => ({ candidate, why, days: waitDays(wait, candidate.kind) }))),
        )

      /**
       * Removes a task's folders, each once its last commit is kept, and
       * marks each removed once nothing of it is left: a review copy beside
       * a worktree goes with it. Where the person removes one git can't read,
       * knowing whatever is in it goes, it goes though its commit can't be
       * kept; one that isn't its repository's worktree goes no other way. Fails at the first that stays; those before it are removed.
       */
      const removeFolders = (candidate: Candidate, unreadable: boolean, why: Why, bytes: number | null, actorId: ActorId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          // Each once its setup is stopped, as one still under way would start things after it was torn down.
          for (const folder of candidate.folders)
            yield* whileItGoes(
              folder.id,
              Effect.gen(function* () {
                const kept = (checkout: string, ref: string) => {
                  if (!isWorktreeOf(checkout, folder.repository))
                    return unreadable ? Effect.void : Effect.fail(new FolderStayed({ path: checkout }))
                  return unreadable ? Effect.ignore(keep(checkout, ref)) : keep(checkout, ref)
                }
                // What a removal that stopped half way left of it goes first.
                yield* erase(asideOf(folder.path))
                if (folder.access === 'write') {
                  const copy = reviewCopyOf(folder.path)
                  yield* erase(asideOf(copy))
                  if (there(folder.path)) {
                    yield* tornDown(folder, unreadable)
                    // Its last commit is kept, so its changes still read and it comes back from there; its branch stays.
                    yield* kept(folder.path, `${KEPT}${folder.id}`)
                    if (there(copy)) {
                      yield* kept(copy, `${KEPT}${folder.id}-review`)
                      yield* take(copy, isWorktreeOf(copy, folder.repository) ? folder.repository : null)
                    }
                    yield* take(folder.path, isWorktreeOf(folder.path, folder.repository) ? folder.repository : null)
                  }
                  // Where a folder was gone before its git knew.
                  for (const [path, ref] of [
                    [copy, `${KEPT}${folder.id}-review`],
                    [folder.path, `${KEPT}${folder.id}`],
                  ] as const)
                    yield* Effect.ignore(
                      Effect.gen(function* () {
                        // Deleted, or moved, by hand: a detached head's commit is only in git's record of it, which goes only
                        // once it is kept.
                        const head = yield* detachedGone(folder.repository, path)
                        if (head !== null) yield* git(folder.repository, 'update-ref', ref, head)
                        yield* forgetGone(folder.repository, path)
                      }),
                    )
                } else yield* take(folder.path, null)
                yield* sql.withTransaction(
                  Effect.gen(function* () {
                    const at = yield* timestamp
                    const revision = yield* change('folders', folder.id, { state: 'cleaned', cleanedAt: at })
                    yield* fact({
                      projectId: folder.projectId,
                      aggregateType: 'folder',
                      aggregateId: folder.id,
                      revision,
                      type: 'folder.cleaned',
                      payload: { why, bytes },
                      actorId,
                    })
                  }),
                )
              }),
            )
          // Its own folder, its worktrees gone, and only one that is its alone: by hand with whatever its agents wrote there,
          // which the person was told goes; by itself only once nothing is left in it but tools' state and placeholders. Either
          // only here, under its folder's lock with its agents, runs and terminals stopped, so nothing writes in it meanwhile.
          for (const { path } of candidate.taskFolders) yield* why === 'hand' ? erase(path) : eraseEmpty(path)
          // What its reviews read, beside its folders: their copies went with them, and what is left is the reviewers' evidence.
          const [first] = candidate.folders
          if (first !== undefined && first.access === 'write') yield* erase(dirname(reviewCopyOf(first.path))).pipe(Effect.ignore)
        })

      /**
       * Removes a finished task's folders, by hand or not. What holds them is
       * asked again while nothing can start on its thread, bring them back,
       * open them or start running from them: by itself, one held stays; by
       * hand, one something runs from is refused, as is one where more would
       * be lost than the person was told, or its lead's work on a worker
       * hasn't come back into it. An idle lead held on it stops first. What
       * went, its size measured just before it went, null where it couldn't
       * be; null where nothing did, as when the task went back to work
       * meanwhile; the refusal, by hand.
       */
      const removeTask = ({ candidate, why, days, seen = null }: Chosen, actorId: ActorId) =>
        Effect.gen(function* () {
          const held = (yield* sessions.onTasks).filter((session) => session.taskId === candidate.taskId)
          if (held.some((session) => session.turnRunning || session.background))
            return why === 'hand' ? new TaskRefused({ taskId: candidate.taskId, why: 'folder_in_use' }) : null
          for (const session of held) yield* sessions.stop(session.threadId).pipe(Effect.ignore)
          const go = withFolder(
            candidate.taskId,
            Effect.gen(function* () {
              // As it is now: it may have gone back to work, come back, been opened, changed or started running meanwhile.
              const now = (yield* candidates).find((one) => one.taskId === candidate.taskId)
              if (now === undefined) return null
              // Its project removed meanwhile: held back from the sweep, as it would have been chosen, and only Clean up or Remove take it.
              if (now.removed && (why === 'wait' || why === 'low')) return null
              // Its lead's work still on its worker, or coming back from it as its idle lead stops: it comes into this folder.
              const away = notInWorkspaceIn(now)
              if (away !== null) return why === 'hand' ? new NotInWorkspace({ taskId: now.taskId, ...away }) : null
              const lost = yield* lostWith(now)
              if (why === 'hand') {
                if (yield* runningFrom(now)) return new TaskRefused({ taskId: now.taskId, why: 'folder_in_use' })
                if (lost !== null && (lost.why !== seen?.why || lost.count !== seen.count))
                  return new ChangedSinceSeen({ taskId: now.taskId, what: 'folder' })
              } else if (
                (yield* runningFrom(now)) ||
                holdOf(false, lost, yield* openedLately(now)) !== null ||
                (yield* unshippedOf(now)) !== false
              )
                return null
              // What still runs from them, from before it settled, stops first, and the person's terminals in them close.
              yield* launches.stopAll(now.projectId, now.taskId)
              yield* terminals.closeAll(now.projectId, now.taskId)
              // Measured again, as it is now: what it holds may have changed since it was listed.
              const bytes = yield* sizeOfAll(now)
              // Gone already, as one deleted by hand: only marked so, with nothing said of Althar removing it.
              const was = now.folders.some((folder) => there(folder.path) || there(asideOf(folder.path)))
              yield* removeFolders(now, why === 'hand' && lost?.why === 'unreadable', why, bytes, actorId)
              facts.delete(now.taskId)
              // What its lead kept to run goes with its worktree: it ran what was on its branch.
              yield* launches
                .dropCleanedUp(now.taskId)
                .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not drop what a finished task kept to run', cause)))
              const thread = yield* taskThreadOf(now.taskId)
              if (thread !== null && (was || why === 'hand'))
                yield* addItem({ projectId: thread.projectId, threadId: thread.id }, 'notice', {
                  source: 'runtime',
                  severity: 'info',
                  title: goneWords(why, days, bytes),
                  description: null,
                  role: 'folder',
                })
              return { bytes }
            }),
          )
          // Nothing starts on the task's thread while its folders go.
          return candidate.threadId === null ? yield* go : yield* sessions.quiet(candidate.threadId, go)
        })

      /**
       * Removes what it is given, one by one; what it freed, the sizes of
       * what went as they were measured, and how many couldn't go, as a
       * folder that stays. The disk's free space says what it freed only
       * where a size couldn't be measured: other writes move it by as much as
       * a worktree frees. A refusal, by hand, is said instead.
       */
      const removeAll = (chosen: ReadonlyArray<Chosen>, actorId: ActorId, enough?: () => Effect.Effect<boolean>) =>
        Effect.gen(function* () {
          const before = yield* diskAt(config.worktreeRoot)
          let failed = 0
          let measured = 0
          let unknown = false
          for (const one of chosen) {
            if (enough !== undefined && (yield* enough())) break
            const went = yield* removeTask(one, actorId).pipe(
              Effect.catch((error) =>
                Effect.as(
                  Effect.logWarning(
                    'A finished task’s folder couldn’t be removed',
                    error,
                    error instanceof FolderStayed ? error.reason : undefined,
                  ),
                  'failed' as const,
                ),
              ),
              contained('Folders.remove', () => 'failed' as const),
            )
            if (went === 'failed') failed += 1
            else if (went instanceof TaskRefused || went instanceof ChangedSinceSeen || went instanceof NotInWorkspace) return yield* went
            else if (went !== null) {
              if (went.bytes === null) unknown = true
              else measured += went.bytes
            }
          }
          if (!unknown) return { freed: measured, failed } satisfies FoldersFreed
          const after = yield* diskAt(config.worktreeRoot)
          const onDisk = before === null || after === null ? 0 : Math.max(0, after.free - before.free)
          return { freed: Math.max(measured, onDisk), failed } satisfies FoldersFreed
        })

      const sweep = one.withPermits(1)(
        Effect.gen(function* () {
          // What was to go already, whatever the person chose of what goes by itself.
          yield* finishAsides(config.worktreeRoot)
          const chosen = yield* wait
          if (chosen === 'never') return
          const now = yield* Clock.currentTimeMillis
          // A removed project's are held back while it is gone, as it comes back as it was; Settings lists them, and Clean up takes them.
          const oldest = (yield* candidates).filter((candidate) => !candidate.removed).toSorted((a, b) => a.clock - b.clock)
          const up = oldest.filter((candidate) => candidate.clock + waitDays(chosen, candidate.kind) * DAY <= now)
          yield* removeAll(yield* free(up, 'wait', chosen), instance.systemId)
          // A wait the person chose gives way when the disk runs low: the oldest finished folders first, whatever their wait, until
          // there is enough. Smart's folders went as their tasks finished, but those something held.
          // One disk for the whole pass, where new tasks' folders go as it begins, measured and stopped on that disk alone, whatever
          // the person chooses meanwhile; and only folders on that disk, by its device, since removing one elsewhere frees nothing
          // here, as one made before the person chose another place, or on a disk mounted inside this one.
          const root = config.worktreeRoot
          const disk = yield* diskAt(root)
          if (disk === null || disk.free / disk.total >= LOW) return
          const device = yield* deviceAt(root)
          if (device === null) return
          const tried = new Set(up.map((candidate) => candidate.taskId))
          const here: Array<Candidate> = []
          for (const candidate of oldest) {
            if (tried.has(candidate.taskId)) continue
            // Its worktrees and its own folder, as one left with only that, its worktrees gone.
            const paths = [...candidate.folders.map((folder) => folder.path), ...candidate.taskFolders.map((taskFolder) => taskFolder.path)]
            const devices = yield* Effect.forEach(paths, (path) => deviceAt(path))
            if (devices.length > 0 && devices.every((one) => one === device)) here.push(candidate)
          }
          const rest = yield* free(here, 'low', chosen)
          yield* removeAll(rest, instance.systemId, () =>
            diskAt(root).pipe(Effect.map((now) => now === null || now.free / now.total >= ROOMY)),
          )
        }),
      )

      const cleanUp = (actorId: ActorId) =>
        one.withPermits(1)(
          Effect.gen(function* () {
            return yield* removeAll(yield* free(yield* candidates, 'clean', yield* wait), actorId)
          }),
        )

      // Beside a sweep, whose teardowns of other tasks' folders have minutes each: its own task's lock keeps the two apart.
      const remove = (taskId: string, seen: FolderHeld | null, actorId: ActorId) =>
        Effect.gen(function* () {
          const candidate = (yield* candidates).find((one) => one.taskId === taskId)
          if (candidate === undefined) return { freed: 0, failed: 0 } satisfies FoldersFreed
          const chosen = yield* wait
          return yield* removeAll([{ candidate, why: 'hand', days: waitDays(chosen, candidate.kind), seen }], actorId)
        })

      const setWait = (next: FolderWait) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          if (next === 'smart') yield* sql`DELETE FROM settings WHERE key = ${KEY}`
          else {
            const at = yield* timestamp
            yield* sql`INSERT INTO settings ${sql.insert({ key: KEY, value: next, updatedAt: at })}
              ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
          }
          // The new wait takes effect at once, in the background.
          yield* background.fork('Folders.sweepNow', provide(sweep.pipe(contained('Folders.sweep', () => undefined))), scope)
        })

      // A while after Althar starts, then every hour: what came due while it was closed goes too.
      yield* background.every(
        'Folders.sweep',
        config.foldersEvery ?? EVERY_SWEEP,
        provide(sweep.pipe(contained('Folders.sweep', () => undefined))),
        { first: config.foldersFirst ?? FIRST_SWEEP, scope },
      )

      return FolderCleanup.of({
        wait: provide(wait),
        setWait: (next) => provide(setWait(next)),
        list: provide(list),
        cleanUp: (actorId) => provide(cleanUp(actorId)),
        remove: (taskId, seen, actorId) => provide(remove(taskId, seen, actorId)),
        sweep: provide(sweep),
      })
    }),
  )
}
