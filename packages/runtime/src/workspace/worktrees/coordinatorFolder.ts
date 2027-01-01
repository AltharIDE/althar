import { copyFileSync, existsSync, lstatSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { basename, dirname, join, resolve } from 'node:path'

import { removeFully, SANDBOX_SECRETS } from '@althar/provider-adapters'
import { Cause, Clock, Duration, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { RuntimeConfig } from '../../store/instance/config'
import { TOOLCHAINS } from '../../kit/files/locations'
import { GitFailed, NotFound } from '../../kit/errors/errors'
import { commitOf, fetchedInto, git, gitWithin } from '../../kit/git/git'
import { Instance } from '../../store/instance/instance'
import { startOf } from '../projects/startsFrom'
import { makeKeyedLock } from '../../kit/background/keyedLock'

/*
 * The coordinator's working folder (docs/architecture/04): an Althar-owned
 * folder with a copy of each of the project's repositories, detached at its
 * default branch. Each is brought up to date with the remote before the
 * coordinator's turn, and anything written there is thrown away when it is:
 * nothing the coordinator writes survives or reaches a task. A project with
 * no repositories gets an empty folder.
 *
 * A copy is a repository of its own (ADR-058): its git folder, made again
 * for every turn, borrows the person's repository's objects to read, and its
 * only remote is a bare mirror Althar keeps beside the folder, out of the
 * coordinator's reach, of the code host's branches as that repository last
 * fetched them, and this computer's tags. So the coordinator's `git fetch`
 * and `git tag` write only the copy, and reach no network, nor the person's
 * checkout. Althar fetches the project's remote into the person's repository
 * first, and its refs into the mirror; the copy's fetch brings what that
 * has, never the person's own branches (DEV-324), but in a repository with
 * no remote, which has no host to show. Where the remote doesn't answer, the
 * copy says so, and when it was last fetched. Nothing the coordinator left
 * in the git folder, its config, hooks or refs, is ever read by Althar's own
 * git.
 */

/**
 * How a copy's remote was brought up to date as it was made: all its host's branches fetched now; only the one it is
 * checked out at, with Althar's own sign-in, where the person's git couldn't reach the host; or none, so it is as Althar
 * last fetched them, at `lastFetched` (null where it never did, or now). A repository with no remote isn't `hosted`, and
 * its copy's remote shows this computer's branches.
 */
export interface CopyFetched {
  readonly fetched: 'all' | 'base' | 'none'
  readonly lastFetched: number | null
  readonly hosted: boolean
}

/** As Althar's own sign-in reaches a remote of the repository, where a connection does: null where none does. */
export type SignedIn = (
  repository: string,
  remote: string,
) => Effect.Effect<{ readonly url: string; readonly header: string | null } | null, unknown>

export interface CoordinatorFolder {
  readonly folder: string
  /**
   * Each repository's copy: `path` is where the project is in it, its root
   * or the folder inside it the project is about (`within`), and `root` the
   * copy's root.
   */
  readonly repositories: ReadonlyArray<
    {
      readonly name: string
      readonly path: string
      readonly root: string
      readonly within: string | null
      readonly base: string
    } & CopyFetched
  >
  /**
   * Secret paths its sandbox and read tools deny. Ordinary files are readable
   * anywhere (ADR-097); writes remain held to the coordinator's own folder.
   */
  readonly reads: { readonly allowed: ReadonlyArray<string>; readonly denied: ReadonlyArray<string> }
}

/**
 * Git's files in its config folder a command may read, named one by one:
 * never the folder, where git's credential store keeps passwords in plain
 * text (`credentials`).
 */
export const GIT_CONFIG_FILES = ['config', 'ignore', 'attributes']

/** A path as the filesystem has it, links followed, as far as it is there. */
const real = (path: string): string => {
  try {
    return realpathSync(path)
  } catch {
    const parent = dirname(path)
    return parent === path ? path : join(real(parent), basename(path))
  }
}

/**
 * Secret paths denied to coordinator commands and read tools. Include git's
 * credential store at its actual XDG location as well as the shared list,
 * but not the code-host tools' own folders (`CLI_SIGN_INS`): its `gh` and
 * `glab` start with the person's sign-in, as the coordinator's brief says.
 */
export const readsOf = (place: {
  readonly home: string
  readonly xdgConfig?: string | undefined
  readonly projectFolder: string
  readonly folder: string
  readonly mirrors: string
  readonly objects: ReadonlyArray<string>
  readonly repositories: ReadonlyArray<string>
}) => {
  const gitConfig = join(place.xdgConfig === undefined || place.xdgConfig === '' ? join(place.home, '.config') : place.xdgConfig, 'git')
  const allowed = [
    place.folder,
    place.mirrors,
    ...place.objects,
    ...TOOLCHAINS.map((toolchain) => join(place.home, toolchain)).filter((toolchain) => existsSync(toolchain)),
    // Whether or not they are there: git reading one held from it fails rather than going without.
    ...GIT_CONFIG_FILES.map((file) => join(gitConfig, file)),
  ].map(real)
  const denied = [...SANDBOX_SECRETS.map((secret) => join(place.home, secret)), join(gitConfig, 'credentials')].map(real)
  return { allowed: [...new Set(allowed)], denied: [...new Set(denied)] }
}

/** What a copy's fetch brings from where it fetches: its branches, each remote's as last fetched, and its tags. */
const MIRRORED = ['+refs/heads/*:refs/heads/*', '+refs/remotes/*:refs/remotes/*', '+refs/tags/*:refs/tags/*']

/** Whether the repository has a remote at all: one with none has no code host. */
const hasRemote = (repository: string) => Effect.map(git(repository, 'remote'), (remotes) => remotes.trim() !== '')

/**
 * What a mirror takes of the person's repository: the branches of `remote`, the code host its work starts from, as its
 * own, as the repository last fetched them, but its HEAD, which would be a branch named HEAD; each remote's; and its tags,
 * this computer's, some perhaps never pushed. Never the person's own branches, which the host may not have, or have moved
 * past, as after a merge or a history rewrite (DEV-324), but in a repository with no remote: there is no host to show.
 */
const mirroredFrom = (repository: string, remote: string) =>
  Effect.map(hasRemote(repository), (hosted) => [
    ...(hosted ? [`+refs/remotes/${remote}/*:refs/heads/*`, `^refs/remotes/${remote}/HEAD`] : ['+refs/heads/*:refs/heads/*']),
    '+refs/remotes/*:refs/remotes/*',
    '+refs/tags/*:refs/tags/*',
  ])

/**
 * Where Althar keeps when it last fetched all of a copy's remote, beside its mirror, where only Althar writes: git's own
 * FETCH_HEAD can't say, as a fetch that fails writes it too. None for a copy fetched from the repository itself.
 */
const stampOf = (repository: string, from: string) => (from === repository ? null : `${from.replace(/\.git$/, '')}.fetched`)

/** When Althar last fetched all of a copy's remote, as its stamp says: null where it never did. */
const lastFetchOf = (stamp: string | null) =>
  Effect.sync(() => {
    if (stamp === null) return null
    try {
      const at = Number(readFileSync(stamp, 'utf8'))
      return Number.isFinite(at) ? at : null
    } catch {
      return null
    }
  })

/** What a path is now, without following a link: the coordinator may have left anything there. */
const kindOf = (path: string): 'none' | 'folder' | 'file' | 'other' => {
  try {
    const found = lstatSync(path)
    return found.isDirectory() ? 'folder' : found.isFile() ? 'file' : 'other'
  } catch {
    return 'none'
  }
}

/**
 * The repository's record of the worktree a copy was made as before, where
 * the copy's git file names one that names the copy back: its folder in the
 * repository's `worktrees`. Any other it names, a task's worktree's or the
 * repository's own git folder, is none of the copy's.
 */
const formerWorktree = (common: string, path: string, dotGit: string): string | undefined => {
  if (kindOf(dotGit) !== 'file') return undefined
  const named = /^gitdir: (.+)$/m.exec(readFileSync(dotGit, 'utf8'))?.[1]?.trim()
  if (named === undefined) return undefined
  const record = resolve(path, named)
  if (dirname(record) !== join(common, 'worktrees') || kindOf(join(record, 'gitdir')) !== 'file') return undefined
  const back = readFileSync(join(record, 'gitdir'), 'utf8').trim()
  return realpathSync(dirname(back)) === realpathSync(path) ? record : undefined
}

/**
 * A folder of its own at `path`: a link or a file left there goes, only it, never what it points at, so what is made in
 * the folder, and thrown away there, is never anyone else's.
 */
const ownFolder = (path: string) =>
  Effect.sync(() => {
    // A link or a file alone, never recursively, so nothing it points at goes; clearing the place is the work, which fails if it can't.
    // oxlint-disable-next-line althar/one-removal
    if (kindOf(path) !== 'folder') rmSync(path, { force: true })
    mkdirSync(path, { recursive: true })
  })

/**
 * A folder of its own at `path`, and no git folder in it: a link or a file
 * left there goes (only it, never what it points at), and so does the git
 * folder, whatever it is. One a worktree of the repository's left behind, as
 * copies were made before, is dropped from the repository's worktrees too,
 * and no other worktree's record is touched.
 */
const clearedFor = (repository: string, path: string) =>
  Effect.gen(function* () {
    const common = realpathSync(resolve(repository, yield* git(repository, 'rev-parse', '--git-common-dir')))
    yield* ownFolder(path)
    const dotGit = join(path, '.git')
    const former = formerWorktree(common, path, dotGit)
    const cleared = (gone: string) =>
      removeFully(gone).pipe(Effect.mapError((failed) => new GitFailed({ args: ['init'], cwd: path, stderr: failed.reason })))
    yield* cleared(dotGit)
    if (former !== undefined) yield* cleared(former)
  }).pipe(Effect.catchDefect((error) => Effect.fail(new GitFailed({ args: ['init'], cwd: path, stderr: String(error) }))))

/** The folder of the person's repository's objects, which a copy and its mirror borrow. */
const objectsOf = (repository: string) =>
  Effect.map(git(repository, 'rev-parse', '--git-path', 'objects'), (objects) => resolve(repository, objects))

/** Has a repository borrow `objects`, to read, rather than holding them. */
const borrow = (gitFolder: string, objects: string) =>
  Effect.try({
    try: () => {
      mkdirSync(join(gitFolder, 'objects', 'info'), { recursive: true })
      writeFileSync(join(gitFolder, 'objects', 'info', 'alternates'), `${objects}\n`)
    },
    catch: (error) => new GitFailed({ args: ['init'], cwd: gitFolder, stderr: String(error) }),
  })

/**
 * A bare mirror of `repository`'s refs at `path`, which a copy fetches from
 * rather than the person's checkout: made if it isn't there, borrowing the
 * repository's objects, and brought up to date with what it last fetched of
 * `remote`'s branches, as its own, each remote's and its tags. Only Althar
 * writes it, out of the coordinator's folder.
 */
export const freshMirror = (repository: string, path: string, remote = 'origin') =>
  Effect.gen(function* () {
    if (!existsSync(join(path, 'HEAD'))) {
      mkdirSync(path, { recursive: true })
      yield* git(path, 'init', '--quiet', '--bare', '--template=')
    }
    yield* borrow(path, yield* objectsOf(repository))
    yield* git(path, 'fetch', '--quiet', '--prune', repository, ...(yield* mirroredFrom(repository, remote)))
  })

/**
 * A copy of `repository` at `path`, detached at `base` as `remote` has it
 * (the remote its tasks start from: a fork's upstream, where its work goes
 * there), or offline as this computer has it: made if it isn't there, its
 * git folder made again, and anything written in it since thrown away, but
 * what git ignores, such as installed packages. Its fetch comes from `from`,
 * a mirror of the repository's (`freshMirror`), or the repository itself,
 * its own branches and all. The coordinator answers only once its copies
 * are made, so the remote gets `within` milliseconds: one slow or asking for
 * a host key costs that. Where the person's git can't reach it, `base` is
 * fetched with Althar's own sign-in (`signedIn`), where a connection reaches
 * the host; failing that, the copy is made from the last fetch. How it was
 * fetched, for the coordinator to be told.
 */
export const freshCopy = (
  repository: string,
  path: string,
  base: string,
  from = repository,
  remote = 'origin',
  within = 15_000,
  signedIn?: SignedIn,
) =>
  Effect.gen(function* () {
    const hosted = yield* hasRemote(repository).pipe(Effect.orElseSucceed(() => false))
    const tracking = `refs/remotes/${remote}/${base}`
    const stamp = stampOf(repository, from)
    const asked = yield* Clock.currentTimeMillis
    // Every branch of the remote, so the copy's `git fetch` has them all as of this turn. Pruned only as the person's own git
    // prunes (`fetch.prune`): the remote's branches here are theirs, and Althar's own reads go by them too. Their FETCH_HEAD
    // stays theirs: a fetch of Althar's never rewrites it under a `git checkout FETCH_HEAD` of theirs.
    const fetched =
      hosted &&
      (yield* gitWithin(within, repository, 'fetch', '--quiet', '--no-write-fetch-head', remote).pipe(
        Effect.as(true),
        Effect.catch((failed) =>
          Effect.as(Effect.logWarning(`Could not fetch ${remote} for the coordinator's copy`, Cause.fail(failed)), false),
        ),
      ))
    // The branch it is checked out at, with Althar's own sign-in, as the conflict sweep fetches it: the person's git may
    // not reach the host from here, as with no SSH agent the app can use, where Althar's connection does.
    const signed =
      hosted &&
      !fetched &&
      signedIn !== undefined &&
      (yield* signedIn(repository, remote).pipe(
        Effect.flatMap((target) =>
          target === null
            ? Effect.succeed(false)
            : Effect.as(Effect.timeout(fetchedInto(repository, target, base, tracking), Duration.millis(within)), true),
        ),
        Effect.catch((failed) =>
          Effect.as(
            Effect.logWarning(`Could not fetch ${base} for the coordinator's copy with Althar's sign-in`, Cause.fail(failed)),
            false,
          ),
        ),
      ))
    const there = (ref: string) => commitOf(repository, ref).pipe(Effect.option)
    const fresh = fetched || signed ? yield* there(tracking) : Option.none()
    // Offline, the remote's as last fetched, as the mirror has it, never the person's own branch, which may be behind it or
    // rewritten away (DEV-324); else the branch here, in a repository that never fetched it.
    const commit = Option.isSome(fresh)
      ? fresh.value
      : yield* commitOf(repository, tracking).pipe(Effect.catch(() => commitOf(repository, `refs/heads/${base}`)))
    if (fetched && stamp !== null)
      yield* Effect.ignore(
        Effect.try(() => {
          mkdirSync(dirname(stamp), { recursive: true })
          writeFileSync(stamp, String(asked))
        }),
      )
    yield* copyAt(repository, path, commit, from, remote)
    return {
      fetched: fetched ? 'all' : signed ? 'base' : 'none',
      lastFetched: fetched ? null : yield* lastFetchOf(stamp),
      hosted,
    } satisfies CopyFetched
  })

/** A turn ending and a replacement session starting can refresh the same copy; neither may remove the other's git folder. */
const copies = makeKeyedLock()

/** Reads a copy while no refresh of it is under way, so what is read is the copy as checked out, never half of one. */
export const whileCopyHolds = <A, E, R>(root: string, read: Effect.Effect<A, E, R>) => copies.withLock(resolve(root), read)

/**
 * A copy of `repository` at `path`, detached at `commit`, as `freshCopy`
 * makes one: its git folder made again, borrowing the repository's objects,
 * and anything written in it since thrown away, but what git ignores. A
 * mirror at `from` shows `remote`'s branches.
 */
export const copyAt = (repository: string, path: string, commit: string, from = repository, remote = 'origin') =>
  copies.withLock(
    resolve(path),
    Effect.gen(function* () {
      const objects = yield* objectsOf(repository)
      if (from !== repository) yield* freshMirror(repository, from, remote)
      yield* clearedFor(repository, path)
      // No template: no sample hooks, nothing but what git needs.
      yield* git(path, 'init', '--quiet', '--template=', ...(commit.length === 64 ? ['--object-format=sha256'] : []))
      yield* borrow(join(path, '.git'), objects)
      yield* git(path, 'config', 'remote.origin.url', from)
      for (const refspec of MIRRORED) yield* git(path, 'config', '--add', 'remote.origin.fetch', refspec)
      // A tag made in the copy isn't signed with the person's key, whatever their own config says.
      yield* git(path, 'config', 'tag.gpgSign', 'false')
      yield* git(path, 'config', 'commit.gpgSign', 'false')
      // Its unborn branch may be one it fetches.
      yield* git(path, 'fetch', '--quiet', '--update-head-ok', 'origin')
      // The index the last copy ended with, kept beside the mirror, where only Althar writes: with it, checking the copy out again
      // compares each file with what it was, rather than writing every one afresh, which is most of a refresh in a large repository.
      // Only what was written in the copy since is put back. One kept in the copy itself could have been changed there.
      const kept = from === repository ? null : `${from.replace(/\.git$/, '')}.index`
      const index = join(path, '.git', 'index')
      if (kept !== null) yield* Effect.ignore(Effect.try(() => copyFileSync(kept, index)))
      const checkedOut = yield* Effect.exit(git(path, 'checkout', '--quiet', '--detach', '--force', commit))
      // An index git can't read is no help: checked out again without it, as before.
      if (checkedOut._tag === 'Failure') {
        yield* Effect.ignore(removeFully(index))
        yield* git(path, 'checkout', '--quiet', '--detach', '--force', commit)
      }
      yield* git(path, 'clean', '-fdq')
      if (kept !== null) yield* Effect.ignore(Effect.try(() => copyFileSync(index, kept)))
    }),
  )

/** Where a project's coordinator folder is, by the project's slug: its copies are in it, each by its repository's. */
export const coordinatorFolderAt = (worktreeRoot: string, slug: string) => join(worktreeRoot, slug, '.coordinator')

/**
 * The project's coordinator folder, made if it isn't there, and each repository fresh from its default branch: from its
 * host with Althar's own sign-in (`signedIn`) where the person's git can't reach it.
 */
export const coordinatorFolder = (projectId: string, signedIn?: SignedIn) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const config = yield* RuntimeConfig
    const [project] = yield* sql<{ slug: string }>`SELECT slug FROM projects WHERE id = ${projectId}`
    if (project === undefined) return yield* new NotFound({ kind: 'project', id: projectId })
    const bindings = yield* sql<{
      slug: string
      name: string
      base: string | null
      changeTarget: string | null
      workToward: string | null
      within: string | null
      repository: string
    }>`
      SELECT b.slug, b.display_name AS name, b.default_base_ref AS base, b.change_target, b.work_toward, b.folder AS within,
        l.path AS repository
      FROM repository_bindings b
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
      WHERE b.project_id = ${projectId} AND b.detached_at IS NULL
      ORDER BY b.created_at, b.rowid`
    const projectFolder = join(config.worktreeRoot, project.slug)
    const folder = coordinatorFolderAt(config.worktreeRoot, project.slug)
    // Beside the coordinator's folder, never in it: what its commands may write is only that folder.
    const mirrors = join(projectFolder, '.coordinator-mirrors')
    yield* ownFolder(folder)
    mkdirSync(mirrors, { recursive: true })
    const repositories = yield* Effect.forEach(bindings, (binding) =>
      Effect.gen(function* () {
        // Where its tasks start (ADR-093): the branch the project works toward, on a fork's upstream where its work goes there.
        const { remote, base } = yield* startOf({ ...binding, toward: binding.workToward })
        const path = join(folder, binding.slug)
        const fetched = yield* freshCopy(binding.repository, path, base, join(mirrors, `${binding.slug}.git`), remote, 15_000, signedIn)
        return {
          name: binding.name,
          path: binding.within === null ? path : join(path, binding.within),
          root: path,
          within: binding.within,
          base,
          ...fetched,
        }
      }),
    )
    const reads = readsOf({
      home: homedir(),
      xdgConfig: process.env.XDG_CONFIG_HOME,
      projectFolder,
      folder,
      mirrors,
      objects: yield* Effect.forEach(bindings, (binding) => objectsOf(binding.repository)),
      repositories: bindings.map((binding) => binding.repository),
    })
    return { folder, repositories, reads } satisfies CoordinatorFolder
  })
