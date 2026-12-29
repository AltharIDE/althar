import { execFile } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import {
  closeSync,
  existsSync,
  lstatSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmdirSync,
  writeFileSync,
} from 'node:fs'
import { homedir } from 'node:os'
import { basename, dirname, join, parse, resolve, sep } from 'node:path'

import { cleanUp } from '@althar/provider-adapters'
import { Effect, Option } from 'effect'

import { CloneRefused, FolderRefused, type GitFailed } from '../../kit/errors/errors'
import { cloneInto, commitFirst, commitOf, currentBranch, git, topLevel } from '../../kit/git/git'

/*
 * A folder made ready to be a project's repository, as the project is made:
 * one that isn't a repository gets git, on main, with what is in it as its
 * first commit; one that is, with no commit yet, gets its first. A task
 * branches from a commit, so a project's repository needs one. A folder too
 * wide to be one project, the home folder or the disk's root, is refused,
 * as is one with more files than a repository starts with, or with
 * repositories inside it, which git would take in as empty links, or with a
 * .git git can't read. What this made is taken away again where it fails,
 * so the folder is as it was; what was there before never is, nor what came
 * there meanwhile, and what was staged is staged again. What holds secrets
 * stays out of a first commit made here.
 *
 * And a repository cloned onto this computer from its host, into a folder
 * of its name in the one the person chose: refused where that folder has
 * something in it already, and taken away again where the clone fails.
 */

/** As many files as a folder's first commit takes: more is a folder of folders, or of things built, not a project's code. */
export const MOST_FILES = 20_000

/**
 * What a new repository ignores where the folder has no .gitignore of its
 * own: the system's litter, dependencies installed, and the files secrets
 * are kept in, which must never reach a host.
 */
export const IGNORED = ['.DS_Store', 'node_modules/', '.venv/', '__pycache__/', '.env', '.env.*', '!.env.example', ''].join('\n')

/**
 * Files that hold secrets, kept out of a first commit Althar makes whatever
 * the folder's own ignore rules say, as a first commit may go to a host as
 * the project is made: .env and its kin (not an example of it), keys and
 * certificates. They stay in the folder, untracked.
 */
export const SECRET = /(?:^|\/)(?:\.env(?:\.(?!example$|sample$|template$)[^/]+)?|[^/]+\.(?:pem|key|p12|pfx)|id_(?:rsa|dsa|ecdsa|ed25519))$/

/** What making a folder ready did: started git, made its first commit, or nothing, it had one; and on which branch. */
export interface Prepared {
  readonly did: 'started' | 'committed' | 'nothing'
  /** The repository's root. */
  readonly path: string
  readonly branch: string
  /** The files its first commit has, where this made one. */
  readonly files: number
}

const real = (path: string) => {
  try {
    return realpathSync(path)
  } catch {
    return path
  }
}

/** Whether `path` is too wide to be a project: the disk's root, the home folder, or a folder the home folder is in. */
const tooWide = (path: string) => {
  const home = real(homedir())
  // By the system's separator: on Windows a folder the workspace is in is `C:\Users`, followed by a backslash.
  return path === parse(path).root || path === home || home.startsWith(path.endsWith(sep) ? path : `${path}${sep}`)
}

/** What is staged, as git lists it: each file's mode and path. */
const staged = (path: string) =>
  git(path, 'ls-files', '--stage', '-z').pipe(
    Effect.map((listed) =>
      listed
        .split('\0')
        .filter((line) => line !== '')
        .map((line) => ({ mode: line.slice(0, 6), path: line.slice(line.indexOf('\t') + 1) })),
    ),
  )

/** Stages everything in the folder git doesn't ignore, then its first commit, refused where what's staged is too much or holds repositories. */
const commitWhatIsThere = (path: string, most: number) =>
  Effect.gen(function* () {
    // A repository inside with no commit yet git won't stage at all, and names it.
    yield* git(path, 'add', '--all').pipe(
      Effect.catchIf(
        (failed) => /does not have a commit checked out/.test(failed.stderr),
        (failed) =>
          Effect.fail(
            new FolderRefused({
              reason: 'repositories_inside',
              path,
              names: [...failed.stderr.matchAll(/'([^']+?)\/?' does not have a commit checked out/g)].flatMap((found) => found[1] ?? []),
            }),
          ),
      ),
    )
    const all = yield* staged(path)
    // What holds secrets never goes in by itself: taken out of what's staged, each by its literal path.
    const secrets = all.filter((file) => SECRET.test(file.path)).map((file) => `:(literal)${file.path}`)
    if (secrets.length > 0) yield* git(path, 'rm', '--cached', '--quiet', '--', ...secrets)
    const files = all.filter((file) => !SECRET.test(file.path))
    // A folder with a .git of its own, staged as an empty link: its files would be in no commit.
    const inside = files.filter((file) => file.mode === '160000').map((file) => file.path)
    if (inside.length > 0) return yield* new FolderRefused({ reason: 'repositories_inside', path, names: inside })
    if (files.length > most) return yield* new FolderRefused({ reason: 'too_many', path, count: files.length })
    yield* commitFirst(path)
    return files.length
  })

/**
 * What a repository has staged now, to put back where its first commit fails: written as git writes an index, whole and
 * under git's own lock for it, so one git is at then is left to it.
 */
const heldIndex = (root: string) =>
  Effect.map(git(root, 'rev-parse', '--git-path', 'index'), (named) => {
    const index = resolve(root, named)
    let held: Buffer | null = null
    try {
      held = readFileSync(index)
    } catch {
      // Nothing is staged yet.
    }
    return Effect.gen(function* () {
      if (held === null) return yield* Effect.ignore(git(root, 'reset', '--quiet'))
      const [lock, staged] = [`${index}.lock`, held]
      yield* Effect.try(() => closeSync(openSync(lock, 'wx'))).pipe(
        Effect.andThen(
          Effect.try(() => {
            writeFileSync(lock, staged)
            renameSync(lock, index)
          }).pipe(Effect.tapError(() => cleanUp(lock, 'where what was staged couldn’t be staged again'))),
        ),
        Effect.catch((failed) => Effect.logWarning(`What was staged in ${root} couldn’t be staged again: ${String(failed.cause)}`)),
      )
    })
  })

/** Hides a folder in Windows' Explorer; one it can't is only seen there. */
const hidden = (path: string) =>
  Effect.callback<void>((resume) => {
    execFile('attrib', ['+h', path], { windowsHide: true }, () => resume(Effect.void))
  })

/**
 * Makes the folder at `path` ready to be a project's repository: git, and a
 * first commit, where it hasn't them. A folder inside a repository is that
 * repository's, ready or not, and is left as it is.
 */
export const prepareFolder = (opened: string, most = MOST_FILES): Effect.Effect<Prepared, FolderRefused | GitFailed> =>
  Effect.gen(function* () {
    const path = real(opened)
    const listed = yield* Effect.try({
      try: () => readdirSync(path),
      catch: () => new FolderRefused({ reason: 'unreadable', path }),
    })
    // Not a repository, as git says; any other failure is said as it is, never taken for none.
    const root = yield* topLevel(path).pipe(
      Effect.map(real),
      Effect.catchIf(
        (failed) => /not a git repository/i.test(failed.stderr),
        () => Effect.succeed(null),
      ),
    )
    if (root !== null) {
      const branch = (yield* currentBranch(root)) ?? 'main'
      if (root !== path || Option.isSome(yield* commitOf(root, 'HEAD').pipe(Effect.option)))
        return { did: 'nothing', path: root, branch, files: 0 }
      // A repository with no commit yet: what's in it is its first, on the branch it is on.
      const putBack = yield* heldIndex(root)
      const files = yield* commitWhatIsThere(root, most).pipe(Effect.onError(() => putBack))
      return { did: 'committed', path: root, branch, files }
    }
    if (tooWide(path)) return yield* new FolderRefused({ reason: 'too_wide', path })
    // A .git git can't read is someone's repository, damaged: refused, and never started over or taken away.
    if (listed.includes('.git')) return yield* new FolderRefused({ reason: 'broken_repository', path })
    // Only what this made goes again: each is made only where nothing has its name yet, in one step that says so.
    const made: Array<string> = []
    const undo = Effect.suspend(() => Effect.forEach(made, (one) => cleanUp(one, 'where git couldn’t be started')))
    return yield* Effect.gen(function* () {
      yield* Effect.try({
        try: () => {
          const dotGit = join(path, '.git')
          try {
            mkdirSync(dotGit)
            made.push(dotGit)
          } catch (failed) {
            // One that came since the folder was read is refused; where none can be made, git says why.
            if ((failed as NodeJS.ErrnoException).code === 'EEXIST') throw failed
          }
        },
        catch: () => new FolderRefused({ reason: 'broken_repository', path }),
      })
      // Git hides only one it makes itself.
      if (process.platform === 'win32') yield* hidden(join(path, '.git'))
      yield* git(path, 'init', '--quiet', '--initial-branch=main')
      if (!listed.includes('.gitignore'))
        yield* Effect.try({
          try: () => {
            const ignore = join(path, '.gitignore')
            const file = openSync(ignore, 'wx')
            made.push(ignore)
            try {
              writeFileSync(file, IGNORED)
            } finally {
              closeSync(file)
            }
          },
          catch: () => new FolderRefused({ reason: 'unreadable', path }),
        })
      const files = yield* commitWhatIsThere(path, most)
      return { did: 'started' as const, path, branch: 'main', files }
    }).pipe(Effect.onError(() => undo))
  })

/**
 * Whether `path` holds nothing: nothing there, or an empty folder. A link is
 * never free, even to an empty folder: what went there would land wherever
 * it points, outside the place it was asked for.
 */
export const free = (path: string) => {
  try {
    const found = lstatSync(path)
    return found.isDirectory() && readdirSync(path).length === 0
  } catch (failure) {
    return (failure as NodeJS.ErrnoException).code === 'ENOENT'
  }
}

/**
 * Builds what goes at `path` in a hidden folder of its own beside it, then
 * moves it in whole, and only where `path` is still free. Nothing owns `path`
 * until that one move: a clone and a new repository of one name at once never
 * meet, nor two of either, and the one that finds it taken takes away only its
 * own. Where the build fails, or is stopped, its folder goes.
 */
export const landWhole = <E, T, R>(
  path: string,
  doing: 'cloning' | 'making',
  build: (staging: string) => Effect.Effect<void, E, R>,
  taken: () => T,
): Effect.Effect<void, E | T, R> =>
  Effect.acquireUseRelease(
    // Hidden, as the finder passes it over, and on the same disk, so it moves into place whole.
    Effect.sync(() => join(dirname(path), `.${basename(path)}.${doing}-${randomBytes(6).toString('hex')}`)),
    (staging) =>
      Effect.gen(function* () {
        yield* build(staging)
        yield* Effect.try({ try: () => settleInto(staging, path), catch: taken })
      }),
    // Gone once it's in place; what's left of it where it isn't goes.
    (left) => (existsSync(left) ? cleanUp(left, `where ${doing} ${basename(path)} didn’t finish`) : Effect.void),
  )

/** The folder a repository's clone goes in: its name, as its host names it, the last part of its path. */
export const cloneFolderOf = (path: ReadonlyArray<string>) => (path.at(-1) ?? '').replace(/\.git$/, '')

/** What git, or the ssh it runs, says of a host it had no connection to. */
const UNREACHED =
  /could not resolve (?:host|proxy)|temporary failure in name resolution|failed to connect to|could(?: not|n't) connect to server|network is unreachable|no route to host|(?:connection|operation) timed out/i

/** Reads git's words for why a clone failed: which of CloneRefused's reasons, and where the person can sign in, for single sign-on. */
export const whyCloneFailed = (stderr: string): { readonly reason: CloneRefused['reason']; readonly url?: string } => {
  // Before the rest: a host's own address, which these name, may hold any of their words.
  if (UNREACHED.test(stderr)) return { reason: 'unreachable' }
  if (/SAML|single sign-on|SSO/i.test(stderr)) {
    const url = /https:\/\/\S+\/sso\S*/.exec(stderr)?.[0]
    return url === undefined ? { reason: 'sso' } : { reason: 'sso', url }
  }
  if (/not found|does not exist|could not be found|Repository not found|404/i.test(stderr)) return { reason: 'not_found' }
  return { reason: 'failed' }
}

/**
 * Clones a repository into a folder of its name in `parent`, each folder
 * made where it isn't there: its path. An empty folder of that name is used
 * as it is; one with something in it is refused, as it may be someone's
 * work. git clones into a hidden folder of this clone's own beside it, moved
 * into place once it's whole, and only where that is still free: two clones
 * of one name at once never meet, and the one that finds the place taken
 * takes away only its own. Where the clone fails, or is stopped, what it made
 * goes, so trying again finds the place free. With no git to clone with, it
 * fails as git's own.
 */
export const cloneRepository = (input: {
  readonly parent: string
  /** As its host names it, to say which: northwind/app. */
  readonly remote: string
  readonly host: string
  readonly folder: string
  readonly target: { readonly url: string; readonly header: string | null }
}): Effect.Effect<string, FolderRefused | CloneRefused | GitFailed> =>
  Effect.gen(function* () {
    const parent = real(input.parent)
    const path = join(parent, input.folder)
    if (input.folder === '' || input.folder === '.' || input.folder === '..' || dirname(path) !== parent)
      return yield* new FolderRefused({ reason: 'taken', path })
    if (!free(path)) return yield* new FolderRefused({ reason: 'taken', path })
    // The place itself is made where it isn't there yet, as a workspace's first place for projects is.
    yield* Effect.sync(() => mkdirSync(parent, { recursive: true }))
    yield* landWhole(
      path,
      'cloning',
      (staging) =>
        cloneInto(parent, basename(staging), input.target).pipe(
          Effect.mapError((failed) => {
            if (failed.missing !== undefined) return failed
            const why = whyCloneFailed(failed.stderr)
            return new CloneRefused({
              ...why,
              remote: input.remote,
              host: input.host,
              ...(why.reason === 'failed' ? { detail: failed.timedOut === true ? 'It took too long.' : failed.stderr } : {}),
            })
          }),
        ),
      () => new FolderRefused({ reason: 'taken', path }),
    )
    return real(path)
  })

/**
 * Moves a whole folder to `path`, where that is free: not there, or an empty
 * folder, which goes (only an empty one can). Refused where something is in
 * it by now, another clone of the same name say, which stays as it is, or
 * where it's a link, which is never followed.
 */
const settleInto = (from: string, path: string) => {
  try {
    // oxlint-disable-next-line althar/one-removal -- Only an empty folder may go: removing more would take what another clone just put there. A link isn't a folder, so it's refused.
    rmdirSync(path)
  } catch (failure) {
    if ((failure as NodeJS.ErrnoException).code !== 'ENOENT') throw failure
  }
  // A rename never replaces a folder with anything in it, nor a file or a link: what landed since stays, and this one is refused.
  renameSync(from, path)
}
