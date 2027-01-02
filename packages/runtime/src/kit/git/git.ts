import { existsSync, mkdirSync, realpathSync, writeFileSync } from 'node:fs'
import { copyFile, mkdtemp, readFile, stat, utimes } from 'node:fs/promises'
import { homedir, tmpdir } from 'node:os'
import { basename, dirname, join, posix, resolve, sep } from 'node:path'

import type { ChangeTarget } from '@althar/domain'
import { cleanUp } from '@althar/provider-adapters'
import { Cause, Context, Deferred, Duration, Effect } from 'effect'

import { afterOpen, startup } from '../background/startup'
import { GitFailed } from '../errors/errors'
import { there } from '../files/there'
import { refStamp, historyWhole } from './refStamps'
import { noteLook, noteUnsure, timeAside, unnoted } from './standsOn'
import { Foreground, reachesRemote, startApart } from '../machine/spawner'
import { forkOf } from './forks'
import { linkBroke } from './worktreeLinks'

/*
 * The git commands the runtime runs itself, outside any agent. They never
 * prompt: a command that would ask for a password fails instead. They run
 * with the repository's hooks off (docs/architecture/07): adding a worktree
 * would otherwise run its `post-checkout` hook, code from the repository, on
 * the person's machine. A picked folder's path is the document portal's FUSE
 * mount inside a Flatpak, where git's own getcwd fails — `git -C <portal>
 * status` answers "unable to get current working directory" — so exactly
 * there the git directory and work tree are named outright, and the child is
 * given the app home as a known-existing cwd. Inheriting the app's cwd is not
 * safe: it may itself be a document-portal path whose grant has gone away.
 * Everywhere else the process starts in the folder, as it always has. In a
 * copy made to read someone else's code (`addReadCopy`), they run without
 * the person's config or the system's.
 */

/** Where a picked folder is inside a Flatpak: the document portal's FUSE mount, where a cwd makes getcwd fail. */
const PORTAL = '/run/flatpak/doc'

/**
 * How a git command runs in `cwd`: for the portal's FUSE mount, its git
 * directory and work tree are named, and the child starts in the app home,
 * never inheriting a possibly stale portal cwd; everywhere else it starts in
 * the folder itself.
 */
export const gitIn = (cwd: string, args: ReadonlyArray<string>): { readonly args: ReadonlyArray<string>; readonly cwd?: string } =>
  cwd === PORTAL || cwd.startsWith(`${PORTAL}/`)
    ? { args: ['--git-dir', posix.join(cwd, '.git'), '--work-tree', cwd, ...args], cwd: homedir() }
    : { args, cwd }

/** What marks a copy made to read someone else's code, in its git folder (`addReadCopy`). */
const READ_COPY = 'althar-read-copy'

/**
 * Whether a folder is a copy Althar made to read someone else's code, or in one: its git folder says so, or that of a folder
 * above it. It is looked for all the way up, a few looks at the disk for each command, never only to the nearest `.git`: git
 * itself goes on past one that is no repository, up to the copy's.
 */
export const isReadCopy = (cwd: string) => {
  for (let at = resolve(cwd); ;) {
    if (existsSync(join(at, '.git', READ_COPY))) return true
    const up = dirname(at)
    if (up === at) return false
    at = up
  }
}

/** Where the Flatpak keeps the bridge that runs Althar's own ssh on the device (flatpak/host-ssh.sh). */
export const HOST_SSH = '/app/bin/althar-host-ssh'

/**
 * The ssh Althar's own git runs, by its environment: inside a Flatpak, the
 * device's, through the bridge, so the person's SSH agent and known hosts
 * sign it in and nothing of either enters the sandbox (ADR-073). Everywhere
 * else nothing is set, and git runs the ssh the person's would, their
 * `core.sshCommand` included.
 */
export const sshEnvironment = (env: NodeJS.ProcessEnv = process.env): Record<string, string> =>
  env.FLATPAK_ID === undefined ? {} : { GIT_SSH_COMMAND: HOST_SSH, GIT_SSH_VARIANT: 'ssh' }

/** What git or ssh could ask through: an askpass program, which with no one at the screen waits for good. */
const ASKERS = new Set(['GIT_ASKPASS', 'SSH_ASKPASS'])

/**
 * The environment git runs with in `cwd`: never prompting, in English, with
 * `env` over it. Nothing asks: not git on a terminal, not an askpass program
 * of git's or ssh's, nor Git Credential Manager's dialog. In a copy made to
 * read someone else's code, with no config but the copy's own: not the
 * person's, not the system's, nor any the environment carries
 * (`GIT_CONFIG_*`).
 */
const environmentIn = (cwd: string, env: Readonly<Record<string, string>>): NodeJS.ProcessEnv => {
  // Looked at once: asked for each variable, it was a look at the disk for each, every git command.
  const readCopy = isReadCopy(cwd)
  return {
    ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !ASKERS.has(key) && !(readCopy && key.startsWith('GIT_CONFIG')))),
    ...(readCopy ? { GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null' } : {}),
    ...sshEnvironment(),
    GIT_TERMINAL_PROMPT: '0',
    SSH_ASKPASS_REQUIRE: 'never',
    GCM_INTERACTIVE: 'never',
    LC_ALL: 'C',
    ...env,
  }
}

/**
 * Runs git in `cwd` with nothing to ask on: in a session of its own, so no
 * terminal is its (ssh asks for a host key on the terminal, not on stdin),
 * and its stdin is what it is given or closed. After `timeout` the whole
 * session's group ends, ssh with git: a child git left behind would hold its
 * output open, and the call would wait on it.
 */
type GitProcessResult = {
  readonly error: (Error & { readonly code?: unknown }) | null
  readonly stdout: string
  readonly stderr: string
  readonly reason?: string
  readonly code?: number
  readonly signal?: string
  readonly timedOut?: true
  readonly timeout?: number
}

const spawnGit = (
  cwd: string,
  args: ReadonlyArray<string>,
  env: Readonly<Record<string, string>>,
  input: string | undefined,
  first: boolean,
  base64 = false,
  max = MAX_OUTPUT,
): {
  readonly result: Effect.Effect<GitProcessResult>
  readonly timeout: (milliseconds: number) => GitProcessResult
  readonly stop: () => void
} => {
  const at = gitIn(cwd, ['-c', 'core.hooksPath=/dev/null', ...args])
  // Windows has no sessions to leave, and a detached child there gets a console of its own.
  // Started on the runner's thread, not the one that answers the window (kit/machine/spawner.ts).
  const started = startApart({
    command: 'git',
    args: at.args,
    ...(at.cwd === undefined ? {} : { cwd: at.cwd }),
    detached: process.platform !== 'win32',
    env: environmentIn(cwd, env),
    ...(input === undefined ? {} : { input }),
    max,
    first,
    // A fetch or a push waits on the network, in a lane of its own: never what a read of the repository waits behind.
    network: reachesRemote(args),
    ...(base64 ? { base64 } : {}),
  })
  let ended = false
  let answer: GitProcessResult | undefined
  let timeoutMilliseconds: number | undefined
  const result = started.result.then((done): GitProcessResult => {
    ended = true
    const why = done.over
      ? 'git said more than Althar reads.'
      : timeoutMilliseconds === undefined
        ? null
        : `No answer within ${timeoutMilliseconds / 1000} s, so Althar stopped waiting.`
    // It couldn't start, as for a git that isn't there: what Node said, with its code.
    if (done.error !== null) {
      const error = Object.assign(new Error(done.error.message), { code: done.error.code ?? undefined })
      return (answer = {
        error,
        stdout: done.stdout,
        stderr: done.stderr,
        ...(timeoutMilliseconds === undefined ? { reason: why ?? done.error.message } : {}),
        ...(timeoutMilliseconds === undefined ? {} : { timedOut: true, timeout: timeoutMilliseconds }),
      })
    }
    const code = done.code ?? 128
    const reason = timeoutMilliseconds !== undefined ? undefined : (why ?? undefined)
    return (answer = {
      error:
        done.code === 0 && why === null
          ? null
          : Object.assign(new Error(why ?? `git ${args[0] ?? ''} failed (${done.code ?? done.signal})`), { code }),
      stdout: done.stdout,
      stderr: done.stderr,
      ...(reason === undefined ? {} : { reason }),
      code,
      ...(done.signal === null ? {} : { signal: done.signal }),
      ...(timeoutMilliseconds === undefined ? {} : { timedOut: true, timeout: timeoutMilliseconds }),
    })
  })
  return {
    result: Effect.promise(() => result),
    timeout: (milliseconds) => {
      if (answer !== undefined) return answer
      timeoutMilliseconds = milliseconds
      started.stop()
      // A root that exited can leave descendants holding its pipes. The deadline ends this read even if the runner's
      // close acknowledgement never arrives; cancellation still asks the runner to stop and release its streams.
      return {
        error: new Error(`No answer within ${milliseconds / 1000} s, so Althar stopped waiting.`),
        stdout: '',
        stderr: '',
        timedOut: true,
        timeout: milliseconds,
      }
    },
    stop: () => {
      if (!ended) started.stop()
    },
  }
}

/** As much output as Althar reads from one git command. */
const MAX_OUTPUT = 16 * 1024 * 1024

export const git = (cwd: string, ...args: ReadonlyArray<string>): Effect.Effect<string, GitFailed> => gitWithin(60_000, cwd, ...args)

/** A git command that gives up after `timeout` milliseconds, for those that reach the network. */
export const gitWithin = (timeout: number, cwd: string, ...args: ReadonlyArray<string>): Effect.Effect<string, GitFailed> =>
  run(timeout, cwd, args)

/** A git command's exit code and output, for a command whose failure says something, such as `merge-tree`'s conflicts. */
export const gitOutcome = (
  cwd: string,
  ...args: ReadonlyArray<string>
): Effect.Effect<{ readonly code: number; readonly stdout: string }> =>
  runProcess(60_000, cwd, args, {}, undefined).pipe(
    Effect.map(({ error, stdout }) => ({
      code: error === null ? 0 : typeof error.code === 'number' ? error.code : 128,
      stdout: stdout.trim(),
    })),
  )

/** The files git names with `-z`, which writes each name as it is: without it, one with an accent comes quoted, and is found nowhere. */
export const namesOf = (said: string) => said.split('\0').filter((name) => name !== '')

/** A git command run with `env` over Althar's own: a commit written as someone (commitIdentity.ts). */
export const gitWith = (
  env: Readonly<Record<string, string>>,
  cwd: string,
  ...args: ReadonlyArray<string>
): Effect.Effect<string, GitFailed> => run(60_000, cwd, args, env)

/** As `gitOutcome`, with `env` over Althar's own. */
export const gitOutcomeWith = (
  env: Readonly<Record<string, string>>,
  cwd: string,
  ...args: ReadonlyArray<string>
): Effect.Effect<{ readonly code: number; readonly stdout: string }> =>
  runProcess(60_000, cwd, args, env, undefined).pipe(
    Effect.map(({ error, stdout }) => ({
      code: error === null ? 0 : typeof error.code === 'number' ? error.code : 128,
      stdout: stdout.trim(),
    })),
  )

/** A git command's output exactly as it wrote it, for output whose spaces and last line matter, such as a diff. */
export const gitExactly = (cwd: string, ...args: ReadonlyArray<string>): Effect.Effect<string, GitFailed> =>
  run(60_000, cwd, args, {}, false)

/** A git command with text on stdin, for lists too large to pass in its arguments. */
export const gitWithInput = (cwd: string, input: string, ...args: ReadonlyArray<string>): Effect.Effect<string, GitFailed> =>
  run(60_000, cwd, args, {}, false, input)

/** A blob's bytes, as base64, every byte as it was: a picture at a commit, which text would spoil. `most` is how many bytes it may have, where it may have more than any other answer of git's. */
export const blobBase64 = (cwd: string, object: string, most?: number): Effect.Effect<string, GitFailed> =>
  runProcess(
    60_000,
    cwd,
    ['cat-file', 'blob', object],
    {},
    undefined,
    true,
    most === undefined ? MAX_OUTPUT : Math.max(MAX_OUTPUT, Math.ceil(most / 3) * 4),
  ).pipe(
    Effect.flatMap((result) =>
      result.error === null
        ? Effect.succeed(result.stdout)
        : Effect.fail(new GitFailed({ args: ['cat-file', 'blob', object], cwd, stderr: result.stderr.trim() })),
    ),
  )

/** Exact patch identities, including whitespace, for matching a copied commit sequence after a branch move. */
export const patchIdsOf = (cwd: string, commits: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    if (commits.length === 0) return new Map<string, string>()
    const patches = yield* gitExactly(
      cwd,
      'show',
      '--format=commit %H',
      '--no-ext-diff',
      '--no-textconv',
      '--no-renames',
      '--binary',
      '--full-index',
      ...commits,
    )
    const listed = yield* run(60_000, cwd, ['patch-id', '--verbatim'], {}, true, patches)
    return new Map(
      listed
        .split('\n')
        .filter((line) => line !== '')
        .map((line) => {
          const [patch = '', commit = ''] = line.split(' ')
          return [commit, patch] as const
        }),
    )
  })

/** What every git command in an effect runs with besides, as `untouched` sets it for a folder someone else works in. */
const Untouched = Context.Reference<Readonly<Record<string, string>>>('@althar/runtime/git/Untouched', { defaultValue: () => ({}) })

/** What a Mac's own `git` says where the Command Line Tools it stands for aren't installed. */
const NO_TOOLS = /xcode-select: |invalid active developer path/

/**
 * The system this computer runs, where a command failed as there is no git on it: none was found to start, though the
 * folder it was to start in is there (for one that's gone the system says the same), or a Mac's stands for tools it lacks.
 */
export const noGit = (
  failure: { readonly code: unknown; readonly stderr: string },
  folderThere: boolean,
  platform: NodeJS.Platform = process.platform,
): 'macos' | 'windows' | 'linux' | undefined => {
  const missing = failure.code === 'ENOENT' ? folderThere : platform === 'darwin' && NO_TOOLS.test(failure.stderr)
  if (!missing) return undefined
  return platform === 'darwin' ? 'macos' : platform === 'win32' ? 'windows' : 'linux'
}

/** A git command's failure as GitFailed: what it said, and how it ended. */
const failedWith = (args: ReadonlyArray<string>, cwd: string, result: GitProcessResult) => {
  const there = existsSync(gitIn(cwd, args).cwd ?? cwd)
  const missing = noGit({ code: result.error?.code, stderr: result.stderr }, there)
  return new GitFailed({
    args: [...args],
    cwd,
    stderr: result.stderr.trim(),
    ...(result.reason === undefined ? {} : { reason: result.reason }),
    ...(result.code === undefined ? {} : { code: result.code }),
    ...(result.signal === undefined ? {} : { signal: result.signal }),
    ...(result.timedOut === undefined ? {} : { timedOut: result.timedOut, timeout: result.timeout }),
    ...(missing === undefined ? {} : { missing }),
    ...(there ? {} : { gone: true }),
  })
}

const runOnce = (
  timeout: number,
  cwd: string,
  args: ReadonlyArray<string>,
  env: Readonly<Record<string, string>>,
  trim: boolean,
  input: string | undefined,
): Effect.Effect<string, GitFailed> =>
  runProcess(timeout, cwd, args, env, input)
    .pipe(
      Effect.flatMap((result) =>
        result.error === null ? Effect.succeed(trim ? result.stdout.trim() : result.stdout) : Effect.fail(failedWith(args, cwd, result)),
      ),
    )
    .pipe((effect) => (args[0] === 'fetch' || args[0] === 'ls-remote' ? afterOpen(startup('repository-fetch', effect)) : effect))

/**
 * What repairs a worktree whose link to its repository broke, for the
 * worktrees under a folder: whether it did. The runtime sets one for its
 * worktrees (workspace/worktrees/repair.ts), which knows where each one's repository is.
 * Whether a command that failed `since` (by the clock, in ms) should run
 * again: one it repaired, or that was repaired after the command started. A
 * mender runs git with `runProcess`, never `run`, which would come back to it.
 */
export type Mender = (cwd: string, since: number) => Effect.Effect<boolean>

/** Each folder's mender, by the folder its worktrees are under. */
const menders = new Map<string, Mender>()

/** Has `mender` repair the worktrees under `within` while the scope lasts. */
export const mendingUnder = (within: string, mender: Mender) => {
  const key = resolve(within)
  return Effect.acquireRelease(
    Effect.sync(() => void menders.set(key, mender)),
    () => Effect.sync(() => void (menders.get(key) === mender && menders.delete(key))),
  )
}

/** Repairs the worktree `cwd` is in, where a mender knows it: whether it did. */
const mendAt = (cwd: string, since: number): Effect.Effect<boolean> => {
  const at = resolve(cwd)
  for (const [within, mender] of menders) if (at === within || at.startsWith(`${within}${sep}`)) return mender(at, since)
  return Effect.succeed(false)
}

const run = (
  timeout: number,
  cwd: string,
  args: ReadonlyArray<string>,
  env: Readonly<Record<string, string>> = {},
  trim = true,
  /** What the command reads, for one such as `cat-file --batch-check`. */
  input?: string,
): Effect.Effect<string, GitFailed> =>
  // A worktree git can't open for its link to its repository is repaired, where Althar knows it, and the command runs once more.
  // When it began is read aside: it says nothing of git's answer, and a card standing on that answer is kept as before.
  Effect.flatMap(timeAside, (since) =>
    runOnce(timeout, cwd, args, env, trim, input).pipe(
      Effect.catchTag('GitFailed', (failed) =>
        linkBroke(failed.stderr)
          ? Effect.flatMap(mendAt(cwd, since), (mended) => (mended ? runOnce(timeout, cwd, args, env, trim, input) : Effect.fail(failed)))
          : Effect.fail(failed),
      ),
    ),
  )

/**
 * Has git repair the link between a worktree and its repository, from the
 * repository's main checkout (`git worktree repair`): both sides, the
 * worktree's `.git` file and the repository's record of it. Nothing is
 * moved, removed or reset. What git said of it, or its failure.
 */
export const repairWorktree = (root: string, folder: string): Effect.Effect<string, GitFailed> =>
  runProcess(60_000, root, ['worktree', 'repair', folder], {}, undefined).pipe(
    Effect.flatMap((result) =>
      result.error === null
        ? Effect.succeed(`${result.stdout}\n${result.stderr}`.trim())
        : Effect.fail(failedWith(['worktree', 'repair', folder], root, result)),
    ),
  )

/** Runs a git process with a clock-controlled timeout and stops it when its caller leaves. */
const runProcess = (
  timeout: number,
  cwd: string,
  args: ReadonlyArray<string>,
  env: Readonly<Record<string, string>>,
  input: string | undefined,
  base64 = false,
  max = MAX_OUTPUT,
): Effect.Effect<GitProcessResult> =>
  // What git says when asked straight out can't be looked at again without asking it again: an answer that waits on it isn't kept.
  Effect.flatMap(Effect.all([Untouched, Foreground, noteUnsure(`git ${args[0] ?? ''}`)]), ([aside, first]) =>
    Effect.acquireUseRelease(
      Effect.sync(() => spawnGit(cwd, args, { ...aside, ...env }, input, first, base64, max)),
      (running) =>
        Effect.race(
          running.result,
          Effect.sleep(Duration.millis(timeout)).pipe(Effect.andThen(Effect.sync(() => running.timeout(timeout)))),
        ),
      (running) => Effect.sync(running.stop),
    ),
  )

/**
 * Of `paths`, those git leaves out of a worktree for its ignore rules (its own .gitignore files, its info/exclude, the
 * person's global ignores): a file it doesn't track that one of them matches. Asked on its input, never in its arguments.
 * `env` is over Althar's own, as for another index and worktree than the folder's.
 */
export const ignoredAmong = (
  cwd: string,
  paths: ReadonlyArray<string>,
  env: Readonly<Record<string, string>> = {},
): Effect.Effect<ReadonlyArray<string>, GitFailed> => {
  if (paths.length === 0) return Effect.succeed([])
  const args = ['check-ignore', '-z', '--stdin']
  return Effect.flatMap(runProcess(60_000, cwd, args, env, paths.map((path) => path + '\0').join('')), (result) => {
    const code = result.error === null ? 0 : typeof result.error.code === 'number' ? result.error.code : 128
    // 1: none of them is ignored.
    if (code === 1) return Effect.succeed([])
    if (code !== 0) return Effect.fail(new GitFailed({ args, cwd, stderr: result.stderr.trim() }))
    return Effect.succeed(result.stdout.split('\0').filter((path) => path !== ''))
  })
}

/**
 * A copy of a worktree's index, in a folder of its own: git may refresh the copy as it reads, never the worktree's own.
 * It keeps the index's own time. Git trusts a file whose size and times match what the index recorded, unless it was
 * written in the same moment as the index (racily clean), when it reads it again: a copy made now would trust a file
 * changed in that moment to the same size, as a checkout and an edit just after it do, and leave the edit out.
 */
const indexCopy = (cwd: string, args: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const index = resolve(cwd, yield* git(cwd, 'rev-parse', '--git-path', 'index'))
    // Copied off the runtime's thread: an index can be megabytes, and the disk busy.
    return yield* Effect.tryPromise({
      try: async () => {
        const copy = join(await mkdtemp(join(tmpdir(), 'althar-index-')), 'index')
        try {
          const { mtimeNs } = await stat(index, { bigint: true })
          await copyFile(index, copy)
          // A millisecond before it: a moment earlier only has git read a few more files again, a later one misses one, and
          // Node writes a time through a float of seconds, a fraction of a microsecond off what it is asked (…002 as
          // …002000093), which a git that compares nanoseconds would see.
          const at = new Date(Number(mtimeNs / 1_000_000n) - 1)
          await utimes(copy, at, at)
        } catch (error) {
          // No index yet, as in a repository nothing was ever staged in: git reads none.
          if ((error as { readonly code?: string }).code !== 'ENOENT') throw error
        }
        return copy
      },
      catch: (error) => new GitFailed({ args: [...args], cwd, stderr: String(error) }),
    })
  })

/**
 * Runs an effect's git commands, where they only look, with git's optional
 * locks off: `git status` then neither takes the index's lock nor writes a
 * refreshed index back, so a folder another tool has open reads as it is,
 * with no copy of its index to make, as reading many does (`workspace/elsewhere/look.ts`).
 */
export const looking = <A, E, R>(effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> =>
  Effect.provideService(effect, Untouched, { GIT_OPTIONAL_LOCKS: '0' })

/**
 * Runs an effect's git commands in a folder someone else is working in,
 * another task's worktree or the person's checkout, without touching it:
 * on a copy of its index, which `git diff` would otherwise refresh and write
 * back under its lock, and with git's optional locks off. What it reads of
 * the files themselves it only reads. The copy goes once the effect ends.
 */
export const untouched = <A, E, R>(cwd: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E | GitFailed, R> =>
  Effect.acquireUseRelease(
    indexCopy(cwd, ['diff']),
    (copy) => Effect.provideService(effect, Untouched, { GIT_INDEX_FILE: copy, GIT_OPTIONAL_LOCKS: '0' }),
    (copy) => cleanUp(dirname(copy), "where another task's worktree was read"),
  )

/**
 * What a worktree holds, as a tree id: tracked and untracked files alike,
 * ignored ones aside, so any edit changes it. It stages into a copy of the
 * index, leaving the agent's own staging as it was. Files at `paths` are in it
 * though they are ignored: each a file, or nothing there.
 */
export const treeOf = (cwd: string, paths: ReadonlyArray<string> = []): Effect.Effect<string, GitFailed> =>
  Effect.acquireUseRelease(
    indexCopy(cwd, ['add', '-A']),
    (copy) =>
      Effect.gen(function* () {
        const env = { GIT_INDEX_FILE: copy }
        yield* run(60_000, cwd, ['add', '-A'], env)
        const asked = paths.map((path) => path + '\0').join('')
        if (asked !== '') yield* run(60_000, cwd, ['update-index', '--add', '--remove', '-z', '--stdin'], env, false, asked)
        return yield* run(60_000, cwd, ['write-tree'], env)
      }),
    // The index's copy goes as best it can: a folder git still holds a moment after it exits leaves the tree as it was read.
    (copy) => cleanUp(dirname(copy), "where a worktree's tree was read"),
  )

/**
 * Althar's own folder in a worktree, `.althar/`: its scratch, canvases, evidence and saved CI logs, whether or not the
 * repository ignores it. Never the work itself.
 */
export const ALTHAR_FOLDER = '.althar'

/**
 * What a worktree holds as its work, as a tree id: as `treeOf`, but Althar's own folder as its head commit has it, so
 * what a lead keeps there, a screenshot it hands as evidence, say, never counts, in a repository that doesn't ignore it.
 * Staging never goes into that folder: a clone the lead left there, with or without commits, is never read.
 */
export const workTreeOf = (cwd: string): Effect.Effect<string, GitFailed> =>
  Effect.acquireUseRelease(
    indexCopy(cwd, ['add', '-A']),
    (copy) =>
      Effect.gen(function* () {
        yield* run(60_000, cwd, ['add', '-A', '--', '.', `:(exclude)${ALTHAR_FOLDER}`], { GIT_INDEX_FILE: copy })
        yield* run(60_000, cwd, ['reset', '-q', 'HEAD', '--', ALTHAR_FOLDER], { GIT_INDEX_FILE: copy })
        return yield* run(60_000, cwd, ['write-tree'], { GIT_INDEX_FILE: copy })
      }),
    (copy) => cleanUp(dirname(copy), "where a worktree's tree was read"),
  )

/**
 * A tree's work, as a tree id: the tree with Althar's own folder taken out of it, or the tree itself where it has none.
 * Every other entry is as it was, a submodule's commit too, whatever the repository's settings would have a diff skip.
 */
const workOf = (cwd: string, tree: string): Effect.Effect<string, GitFailed> =>
  Effect.gen(function* () {
    const entries = (yield* gitExactly(cwd, 'ls-tree', '-z', `${tree}^{tree}`)).split('\0').filter((entry) => entry !== '')
    const kept = entries.filter((entry) => entry.slice(entry.indexOf('\t') + 1) !== ALTHAR_FOLDER)
    if (kept.length === entries.length) return yield* git(cwd, 'rev-parse', `${tree}^{tree}`)
    return (yield* gitWithInput(cwd, kept.map((entry) => `${entry}\0`).join(''), 'mktree', '-z')).trim()
  })

/** Whether two trees, or commits, hold the same work: the same tree, Althar's own folder aside (`workTreeOf`). False where git can't tell. */
export const sameWork = (cwd: string, one: string, other: string): Effect.Effect<boolean> =>
  Effect.gen(function* () {
    return (yield* workOf(cwd, one)) === (yield* workOf(cwd, other))
  }).pipe(Effect.orElseSucceed(() => false))

/** The address Althar commits with, where it does as itself: no person's. */
export const ALTHAR_EMAIL = 'althar@localhost'

/** Who Althar commits as: its snapshots, and a new repository's first commit where git doesn't know who the person is. */
const ALTHAR_IDENTITY = {
  GIT_AUTHOR_NAME: 'Althar',
  GIT_AUTHOR_EMAIL: ALTHAR_EMAIL,
  GIT_COMMITTER_NAME: 'Althar',
  GIT_COMMITTER_EMAIL: ALTHAR_EMAIL,
}

/** Commits a tree on top of a parent without touching any branch, as Althar: a snapshot a worktree can check out. */
export const commitTree = (cwd: string, tree: string, parent: string, message: string): Effect.Effect<string, GitFailed> =>
  run(60_000, cwd, ['commit-tree', tree, '-p', parent, '-m', message], ALTHAR_IDENTITY)

/** Who made a commit, and when, as git keeps it: `1760000000 +0200` for a date. */
export interface Signature {
  readonly name: string
  readonly email: string
  readonly date: string
}

/** A commit as git keeps it: its tree, its parents, who made it and committed it, and its message exactly. */
export interface CommitRecord {
  readonly tree: string
  readonly parents: ReadonlyArray<string>
  readonly author: Signature
  readonly committer: Signature
  readonly message: string
  /**
   * It has what making it again would lose: a message in an encoding other
   * than UTF-8, which reads here as UTF-8, or a signed tag it merged.
   */
  readonly keeps: boolean
  /** It was signed, whatever git does by default here now. */
  readonly signed: boolean
}

const signatureOf = (line: string): Signature | null => {
  const match = /^(.*) <(.*)> (\d+ [+-]\d{4})$/.exec(line)
  return match === null ? null : { name: match[1] ?? '', email: match[2] ?? '', date: match[3] ?? '' }
}

/** A commit's record, read from its object, so its message is what was written. */
export const commitRecord = (cwd: string, commit: string): Effect.Effect<CommitRecord, GitFailed> =>
  Effect.flatMap(run(60_000, cwd, ['cat-file', 'commit', commit], {}, false), (raw) => {
    const split = raw.indexOf('\n\n')
    const headers = (split === -1 ? raw : raw.slice(0, split)).split('\n')
    const field = (name: string) => headers.filter((line) => line.startsWith(`${name} `)).map((line) => line.slice(name.length + 1))
    const author = signatureOf(field('author')[0] ?? '')
    const committer = signatureOf(field('committer')[0] ?? '')
    const tree = field('tree')[0]
    if (author === null || committer === null || tree === undefined)
      return Effect.fail(new GitFailed({ args: ['cat-file', 'commit', commit], cwd, stderr: 'A commit git could not be read.' }))
    const encoding = field('encoding')[0]?.toLowerCase()
    const keeps = (encoding !== undefined && encoding !== 'utf-8' && encoding !== 'utf8') || field('mergetag').length > 0
    const signed = field('gpgsig').length > 0 || field('gpgsig-sha256').length > 0
    return Effect.succeed({
      tree,
      parents: field('parent'),
      author,
      committer,
      message: split === -1 ? '' : raw.slice(split + 2),
      keeps,
      signed,
    })
  })

/** Whether the person has git sign every commit here (`commit.gpgSign`), which `commit-tree` doesn't do by itself. */
export const signsCommits = (cwd: string) =>
  Effect.map(gitOutcome(cwd, 'config', '--type=bool', '--get', 'commit.gpgsign'), (outcome) => outcome.stdout === 'true')

/**
 * The same commit made again with another message, or other parents: its
 * tree, its author and committer and their dates kept, so only what changed
 * differs. The message goes in as written. Signed, where the person has git
 * sign their commits, with their key, as `git commit` would.
 */
export const recommit = (cwd: string, record: CommitRecord, parents: ReadonlyArray<string>, message: string, sign = false) =>
  run(
    60_000,
    cwd,
    ['commit-tree', record.tree, ...parents.flatMap((parent) => ['-p', parent]), ...(sign ? ['-S'] : []), '-F', '-'],
    {
      GIT_AUTHOR_NAME: record.author.name,
      GIT_AUTHOR_EMAIL: record.author.email,
      GIT_AUTHOR_DATE: `@${record.author.date}`,
      GIT_COMMITTER_NAME: record.committer.name,
      GIT_COMMITTER_EMAIL: record.committer.email,
      GIT_COMMITTER_DATE: `@${record.committer.date}`,
    },
    true,
    message,
  )

/** The environment that signs git in to a remote by URL: the header goes through it, so it is in no process's arguments. */
export const signedIn = (target: { readonly header: string | null }): Record<string, string> =>
  target.header === null ? {} : { GIT_CONFIG_COUNT: '1', GIT_CONFIG_KEY_0: 'http.extraHeader', GIT_CONFIG_VALUE_0: target.header }

/**
 * The sign-in this computer's own git has for an HTTPS address, as its credential helpers give it (`gh auth setup-git`'s,
 * the keychain's, Git Credential Manager's), never asking anyone: the header git would send with it, to lend a worker's
 * git for one command. Null where it has none.
 */
export const gitSignInFor = (cwd: string, url: string): Effect.Effect<string | null> =>
  Effect.gen(function* () {
    const address = yield* Effect.try(() => new URL(url)).pipe(Effect.orElseSucceed(() => null))
    if (address === null || address.protocol !== 'https:' || address.username !== '' || address.password !== '') return null
    const asked = `protocol=https\nhost=${address.host}\npath=${address.pathname.replace(/^\//u, '')}\n\n`
    const said = yield* run(15_000, cwd, ['-c', 'credential.interactive=false', 'credential', 'fill'], {}, false, asked).pipe(
      Effect.orElseSucceed(() => ''),
    )
    const field = (name: string) =>
      said
        .split('\n')
        .find((line) => line.startsWith(`${name}=`))
        ?.slice(name.length + 1)
    const username = field('username')
    const password = field('password')
    if (username === undefined || password === undefined || password === '') return null
    return `Authorization: Basic ${Buffer.from(`${username}:${password}`).toString('base64')}`
  })

/** The commit a remote's branch is on, asked of the remote by URL, as a push would be: null where it has no such branch, or can't be asked. */
export const remoteTip = (cwd: string, target: { readonly url: string; readonly header: string | null }, branch: string) =>
  askedRemoteTip(cwd, target, branch).pipe(Effect.orElseSucceed(() => null))

/** As remoteTip, but a remote that doesn't answer fails, rather than looking as if it hasn't the branch. */
export const askedRemoteTip = (cwd: string, target: { readonly url: string; readonly header: string | null }, branch: string) =>
  run(60_000, cwd, ['ls-remote', '--heads', target.url, `refs/heads/${branch}`], signedIn(target)).pipe(
    Effect.map((listed) => branchIn(listed, branch)),
  )

/**
 * The commit a branch is on, by what `git ls-remote --heads` listed: of that very branch, as git lists each whose name ends
 * in the one asked for (`refs/heads/refs/heads/x` for `refs/heads/x`). Null where it isn't among them.
 */
const branchIn = (listed: string, branch: string) => {
  const line = listed.split('\n').find((one) => one.endsWith(`\trefs/heads/${branch}`))
  return line === undefined ? null : (/^[0-9a-f]{40,64}/.exec(line)?.[0] ?? null)
}

/**
 * Whether a remote, by URL, advertises any ref at all, a branch, a tag or any other: a repository just made on its host,
 * with no commits yet, advertises none.
 */
export const remoteHasRefs = (cwd: string, target: { readonly url: string; readonly header: string | null }) =>
  run(60_000, cwd, ['ls-remote', target.url], signedIn(target)).pipe(Effect.map((listed) => listed.trim() !== ''))

/**
 * Said with every fetch: what is named comes, and nothing else. A submodule that moved isn't fetched from its own remote after
 * it, as git does where one is checked out: that remote not answering would fail, or hold up, the whole fetch.
 */
const FETCH_ALONE = ['fetch', '--quiet', '--no-tags', '--no-write-fetch-head', '--recurse-submodules=no'] as const

/**
 * Fetches a remote's branch by URL into a ref here, as a push is signed in:
 * the commit it is at, or git's failure where it can't be fetched.
 */
export const fetchedInto = (cwd: string, target: { readonly url: string; readonly header: string | null }, branch: string, ref: string) =>
  run(120_000, cwd, [...FETCH_ALONE, target.url, `+refs/heads/${branch}:${ref}`], signedIn(target)).pipe(Effect.andThen(commitOf(cwd, ref)))

/**
 * A fetch that failed, kept in the debug log with all git said (its fields,
 * redacted, by the logger) where its caller goes on without it: some ask for
 * what may not be there, as a branch before a tag, and a miss is no failure.
 * A caller to which it is one uses `fetchedInto`, and has git's reason.
 */
const loggedFetch = (what: string) => (failed: GitFailed) =>
  Effect.logDebug(`Althar couldn't fetch ${what}; going on without it`, Cause.fail(failed))

/** As fetchedInto, but null where it can't be fetched, the reason only in the log. */
export const fetchInto = (cwd: string, target: { readonly url: string; readonly header: string | null }, branch: string, ref: string) =>
  fetchedInto(cwd, target, branch, ref).pipe(
    Effect.tapError(loggedFetch(`a branch, ${branch}`)),
    Effect.orElseSucceed(() => null),
  )

/**
 * Fetches refs from a remote by URL into refs here, as a push is signed in,
 * each `from` into its `into`, forced, or git's failure. Tags aren't
 * fetched, and nothing is written to FETCH_HEAD.
 */
export const fetchedRefs = (
  cwd: string,
  target: { readonly url: string; readonly header: string | null },
  refs: ReadonlyArray<{ readonly from: string; readonly into: string }>,
) => run(120_000, cwd, [...FETCH_ALONE, target.url, ...refs.map((ref) => `+${ref.from}:${ref.into}`)], signedIn(target)).pipe(Effect.asVoid)

/**
 * Where git fetches from: a URL with the header that signs Althar in, or a
 * remote by name, with no header, as the person's own git reaches it.
 */
export interface FetchSource {
  readonly url: string
  readonly header: string | null
}

/** The branches a remote has, each with its commit, as it says now: null where it can't be asked. */
export const remoteHeads = (cwd: string, source: FetchSource) =>
  run(60_000, cwd, ['ls-remote', '--heads', source.url], signedIn(source)).pipe(
    Effect.map((listed) =>
      listed.split('\n').flatMap((line) => {
        const found = /^([0-9a-f]{40,64})\trefs\/heads\/(.+)$/.exec(line)
        return found === null ? [] : [{ name: found[2] ?? '', commit: found[1] ?? '' }]
      }),
    ),
    Effect.orElseSucceed(() => null),
  )

/**
 * Where a remote's branch is, asked of it now: its commit, null where the
 * remote has no such branch, undefined where it can't be asked, as offline.
 */
export const branchOn = (cwd: string, source: FetchSource, branch: string) =>
  run(15_000, cwd, ['ls-remote', '--heads', source.url, `refs/heads/${branch}`], signedIn(source)).pipe(
    Effect.map((listed): string | null | undefined => branchIn(listed, branch)),
    Effect.orElseSucceed(() => undefined),
  )

/**
 * Fetches refspecs as written, a `+` before one that may move however it
 * likes: whether git could. Tags come only where a refspec names them, and
 * nothing is written to FETCH_HEAD.
 */
export const fetchSpecs = (cwd: string, source: FetchSource, refspecs: ReadonlyArray<string>) =>
  run(120_000, cwd, [...FETCH_ALONE, source.url, ...refspecs], signedIn(source)).pipe(
    Effect.as(true),
    Effect.orElseSucceed(() => false),
  )

/** The top of the repository a path is in. */
export const topLevel = (path: string) => git(path, 'rev-parse', '--show-toplevel')

/** The commit a ref points at. */
export const commitOf = (cwd: string, ref: string) => git(cwd, 'rev-parse', '--verify', '--quiet', `${ref}^{commit}`)

/**
 * The commit each of `revisions` names, in one git process: null for one git
 * doesn't know here, or that isn't one name. They go to git as its input,
 * never as arguments, so none is read as an option.
 */
export const commitsOf = (cwd: string, revisions: ReadonlyArray<string>): Effect.Effect<ReadonlyArray<string | null>> => {
  const named = revisions.filter((revision) => /^[^\s^:]+$/.test(revision))
  if (named.length === 0) return Effect.succeed(revisions.map(() => null))
  const ask = run(
    60_000,
    cwd,
    ['cat-file', '--batch-check=%(objectname)'],
    {},
    true,
    named.map((revision) => `${revision}^{commit}\n`).join(''),
  ).pipe(
    Effect.map((output) => {
      // A line for each name asked about: its commit, or the name and why there is none (`missing`, `ambiguous`).
      const lines = output.split('\n')
      const commits = new Map(named.map((revision, at) => [revision, lines[at]]))
      return revisions.map((revision) => {
        const commit = commits.get(revision)
        return commit !== undefined && /^[0-9a-f]{40,64}$/.test(commit) ? commit : null
      })
    }),
  )
  // Where git couldn't answer (it timed out, or couldn't start), no commits this once: nothing is kept, and the next read asks
  // again. What git did answer is kept, a name it said is missing too, until the refs move.
  return keptByStamp(`${cwd}\0${revisions.join('\0')}`, () => refStamp(cwd, named), ask).pipe(
    Effect.orElseSucceed(() => revisions.map(() => null)),
  )
}

/** Answers `commitsOf` gave, by what they stood on (refStamps.ts), the newest 2,000: most reads find their refs unmoved. */
const commitsKept = new Map<string, { readonly stamp: string; readonly value: ReadonlyArray<string | null> }>()
/** Those being answered now, by their stamp: the board and the home asking for the same at once start git once. */
const commitsGoing = new Map<string, Deferred.Deferred<ReadonlyArray<string | null>, GitFailed>>()

/** What `ask` answers, kept under the stamp it stood on; a failure is never kept. */
const keptByStamp = (
  key: string,
  stampOf: () => Promise<string | undefined>,
  ask: Effect.Effect<ReadonlyArray<string | null>, GitFailed>,
): Effect.Effect<ReadonlyArray<string | null>, GitFailed> =>
  Effect.gen(function* () {
    const stamp = yield* Effect.promise(stampOf)
    if (stamp === undefined) return yield* ask
    // Its answer stands on its stamp, whoever asks git for it: an answer worked out from it holds while the stamp does.
    yield* noteLook({ key: `refs ${key}`, again: () => stampOf().then((now) => now ?? ''), said: stamp })
    // Where git couldn't answer, what is made of the commits it gave none of isn't kept.
    const quietly = unnoted(ask).pipe(Effect.tapCause(() => noteUnsure('git failed')))
    const was = commitsKept.get(key)
    if (was !== undefined && was.stamp === stamp) return was.value
    const asking = `${key}\n${stamp}`
    const under = commitsGoing.get(asking)
    // Asked again while it is being answered: that answer, or its failure; where it was stopped before either, its own.
    if (under !== undefined)
      return yield* Deferred.await(under).pipe(
        Effect.catchCause((cause) =>
          Cause.hasInterruptsOnly(cause) ? quietly : Effect.andThen(noteUnsure('git failed'), Effect.failCause(cause)),
        ),
      )
    const answer = Deferred.makeUnsafe<ReadonlyArray<string | null>, GitFailed>()
    commitsGoing.set(asking, answer)
    return yield* quietly.pipe(
      Effect.tap((value) =>
        Effect.sync(() => {
          commitsKept.delete(key)
          commitsKept.set(key, { stamp, value })
          if (commitsKept.size > 2_000) commitsKept.delete(commitsKept.keys().next().value ?? '')
        }),
      ),
      Effect.onExit((exit) =>
        Effect.andThen(
          Effect.sync(() => commitsGoing.delete(asking)),
          Deferred.done(answer, exit),
        ),
      ),
    )
  })

/**
 * A worktree's index file as the file system has it now: where it is, its
 * size and when it was written. Git writes it anew, by renaming a new file
 * over it, whenever anything is staged, so any of that changes this. Empty
 * where it can't be read. A linked worktree's `.git` is a file that names
 * its folder in the repository's, where its index is.
 */
export const indexStamp = (worktree: string): Effect.Effect<string> =>
  Effect.gen(function* () {
    const said = yield* Effect.promise(() => indexStampOf(worktree))
    yield* noteLook({ key: `index ${worktree}`, again: () => indexStampOf(worktree), said })
    return said
  })

const indexStampOf = async (worktree: string) => {
  try {
    const dotGit = join(worktree, '.git')
    const linked = (await stat(dotGit)).isFile() ? /^gitdir: (.+)$/m.exec(await readFile(dotGit, 'utf8'))?.[1] : undefined
    const index = await stat(join(linked === undefined ? dotGit : resolve(worktree, linked.trim()), 'index'), { bigint: true })
    return `${index.ino}:${index.size}:${index.mtimeNs}`
  } catch {
    return ''
  }
}

/**
 * Makes a new repository in the empty folder `path`, on `main`, with a first
 * commit and nothing in it, so a task has a commit to branch from. The commit
 * is the person's, as git knows them; where git doesn't, Althar's. It is
 * never signed, as signing could wait on a passphrase nobody is asked for.
 */
export const startRepository = (path: string): Effect.Effect<void, GitFailed> =>
  Effect.gen(function* () {
    yield* run(60_000, path, ['init', '--quiet', '--initial-branch=main'])
    yield* commitFirst(path)
  })

/**
 * A repository's first commit, of what is staged: the person's, as git
 * knows them, else Althar's, and never signed, as signing could wait on a
 * passphrase nobody is asked for. Empty where nothing is staged.
 */
export const commitFirst = (path: string): Effect.Effect<void, GitFailed> =>
  Effect.gen(function* () {
    const known = yield* run(60_000, path, ['var', 'GIT_COMMITTER_IDENT']).pipe(
      Effect.as(true),
      Effect.orElseSucceed(() => false),
    )
    yield* run(
      60_000,
      path,
      ['commit', '--quiet', '--allow-empty', '--no-gpg-sign', '--no-verify', '--message', 'Initial commit'],
      known ? {} : ALTHAR_IDENTITY,
    )
  })

/** How long a clone may take: a large repository on a slow line takes minutes. */
export const CLONE_TIMEOUT = 30 * 60_000

/**
 * Clones a repository by URL into `folder`, a folder in `parent` not there
 * yet, signed in as a push is: the header goes through git's environment, so
 * it is in no process's arguments, nor in the clone's config after. Its
 * `origin` is the URL. The person's own sign-in is used where the header is
 * null.
 */
export const cloneInto = (parent: string, folder: string, target: { readonly url: string; readonly header: string | null }) =>
  run(CLONE_TIMEOUT, parent, ['clone', '--quiet', '--', target.url, folder], signedIn(target))

/** Whether a local branch exists. */
export const branchExists = (cwd: string, branch: string) =>
  git(cwd, 'show-ref', '--verify', '--quiet', `refs/heads/${branch}`).pipe(
    Effect.as(true),
    Effect.orElseSucceed(() => false),
  )

/** The branch checked out, or undefined when HEAD is detached. */
export const currentBranch = (cwd: string) =>
  git(cwd, 'symbolic-ref', '--quiet', '--short', 'HEAD').pipe(
    Effect.map((branch): string | undefined => branch),
    Effect.orElseSucceed(() => undefined),
  )

const COMMON_DEFAULTS = ['main', 'master', 'trunk', 'develop']

/**
 * The repository's default branch: what origin says (as git last saw it, or
 * by asking it), else the first of the usual names that exists here, else
 * `main`. Never the branch the person happens to have checked out, which may
 * be a feature branch the push rules would then protect instead. A
 * repository without that remote, as the place for chats with no project
 * is, isn't asked over the network: an `ls-remote` waits for the window to
 * open, and a project made at startup would wait for it forever.
 */
export const defaultBranch = (cwd: string, remote = 'origin') =>
  git(cwd, 'symbolic-ref', '--quiet', `refs/remotes/${remote}/HEAD`).pipe(
    Effect.map((ref) => ref.slice(`refs/remotes/${remote}/`.length)),
    Effect.catch(() =>
      Effect.flatMap(git(cwd, 'remote'), (remotes) =>
        remotes.split('\n').includes(remote)
          ? gitWithin(15_000, cwd, 'ls-remote', '--symref', remote, 'HEAD').pipe(
              Effect.flatMap((output) => {
                const branch = /^ref: refs\/heads\/(\S+)\s+HEAD$/m.exec(output)?.[1]
                return branch === undefined
                  ? Effect.fail(new GitFailed({ args: ['ls-remote'], cwd, stderr: 'no HEAD' }))
                  : Effect.succeed(branch)
              }),
            )
          : Effect.fail(new GitFailed({ args: ['remote'], cwd, stderr: `no ${remote}` })),
      ),
    ),
    Effect.catch(() =>
      Effect.gen(function* () {
        for (const branch of COMMON_DEFAULTS) if (yield* branchExists(cwd, branch)) return branch
        return 'main'
      }),
    ),
  )

/**
 * Brings a remote branch up to date locally, as `refs/remotes/<remote>/<branch>`; false when that can't be done, as
 * offline. Named whole, so a branch the clone has never fetched lands there too, cut on the host a minute ago or outside
 * what the clone's own fetch takes (a clone of one branch, or a remote added with one). FETCH_HEAD is left as it was,
 * as these run in the person's own repository too, where theirs is.
 */
export const fetchBranch = (cwd: string, branch: string, remote = 'origin') =>
  gitWithin(60_000, cwd, ...FETCH_ALONE, remote, `+refs/heads/${branch}:refs/remotes/${remote}/${branch}`).pipe(
    Effect.as(true),
    Effect.orElseSucceed(() => false),
  )

/** Fetches every branch of a remote, quietly: false where it couldn't be reached. FETCH_HEAD is left as it was (`fetchBranch`). */
export const fetchRemote = (cwd: string, remote: string) =>
  gitWithin(60_000, cwd, ...FETCH_ALONE, remote).pipe(
    Effect.as(true),
    Effect.orElseSucceed(() => false),
  )

/**
 * A remote URL without the credentials it may carry: `https://user:token@host/…`
 * becomes `https://host/…`. The record never holds a secret (docs/architecture/07).
 */
export const redactUrl = (url: string) => url.replace(/^([a-z][a-z0-9+.-]*:\/\/)[^/]*@/i, '$1')

/** The host a remote URL names, as `gitlab.example.com`: of `https://…`, `ssh://git@…` or `git@host:path`; null where it names none (a local path). */
export const hostNameOf = (url: string) => {
  const found = /^[a-z][a-z0-9+.-]*:\/\/(?:[^/]*@)?(\[[^\]]+\]|[^/:]+)/i.exec(url) ?? /^(?:[^/@:\s]+@)?([^/@:\s]+):(?!\/\/)/.exec(url)
  const name = found?.[1]?.toLowerCase()
  // A single letter is a Windows drive (`C:\\code`), not a host.
  return name === undefined || name.length < 2 ? null : name
}

/** Whether a line of `git remote -v` is a remote's URL to fetch from, or to push to. A partial clone's to fetch from ends in its filter: `(fetch) [blob:none]`. */
const listedFor = (which: 'fetch' | 'push', line: string) => (which === 'fetch' ? /\(fetch\)(?: \[.*\])?$/ : /\(push\)$/).test(line)

/** Every remote's fetch URL, without credentials. */
export const remoteUrls = (cwd: string) =>
  Effect.map(git(cwd, 'remote', '-v'), (output) => [
    ...new Set(
      output
        .split('\n')
        .filter((line) => listedFor('fetch', line))
        .map((line) => redactUrl(line.split(/\s+/)[1] ?? ''))
        .filter((url) => url !== ''),
    ),
  ])

/**
 * The remote a task's branch goes to with the person's own git. A fork's go to
 * the fork, or the repository it was forked from, by whatever name the clone
 * has it, where the person chose that, whichever its default branch follows:
 * a fork's usually follows its parent, as that is where it comes from; none
 * where that repository is among none of the clone's remotes, rather than the
 * fork the person chose against, until they add it. Any other's goes where its
 * work goes.
 */
export const branchRemoteIn = (cwd: string, base: string, target: ChangeTarget | null) =>
  Effect.gen(function* () {
    const remotes = yield* namedRemotes(cwd).pipe(Effect.orElseSucceed(() => []))
    const fork = forkOf(remotes)
    if (fork === null) return yield* remoteOf(cwd, base)
    return target === 'upstream_branch' ? fork.upstream.remote : fork.fork.remote
  })

/** Each remote by name, with its fetch URL (or the URLs it pushes to) without credentials, in the order git lists them. */
export const namedRemotes = (cwd: string, which: 'fetch' | 'push' = 'fetch') =>
  Effect.map(git(cwd, 'remote', '-v'), (output) =>
    output
      .split('\n')
      .filter((line) => listedFor(which, line))
      .map((line) => {
        const [name = '', url = ''] = line.split(/\s+/)
        return { name, url: redactUrl(url) }
      })
      .filter((remote) => remote.name !== '' && remote.url !== ''),
  )

/** Adds a worktree on a new branch from a base. */
export const addWorktree = (repository: string, path: string, branch: string, base: string) =>
  git(repository, 'worktree', 'add', '-b', branch, path, base)

/** Adds a worktree with no branch, detached at a commit: a plain task's, until its lead first changes the repository. */
export const addDetachedWorktree = (repository: string, path: string, commit: string) =>
  git(repository, 'worktree', 'add', '--detach', path, commit)

/** Where a path is on the disk, whether or not its own folder, or those it is in, are there still. */
const placeOf = (path: string): string => {
  const [around, name] = [dirname(path), basename(path)]
  if (around === path) return path
  try {
    return join(realpathSync(around), name)
  } catch {
    return join(placeOf(around), name)
  }
}

/**
 * Has git forget the worktree at `path`, and the one on `branch` where one is named, where their folders are gone: their
 * records alone, never what is on the disk. `git worktree prune` would forget every worktree whose folder isn't there now,
 * one of the person's on a disk that isn't plugged in too, and with its record what only that holds: a detached head's
 * commits, and what was staged. One that is locked stays, and git says so as a worktree is added in its place.
 */
export const forgetGone = (repository: string, path: string, branch: string | null = null) =>
  Effect.flatMap(git(repository, 'worktree', 'list', '--porcelain'), (listed) => {
    const at = placeOf(path)
    // The first is the repository's own checkout.
    const inTheWay = listed
      .split('\n\n')
      .slice(1)
      .flatMap((entry) => {
        const lines = entry.split('\n')
        const place = lines.find((line) => line.startsWith('worktree '))?.slice('worktree '.length)
        if (place === undefined) return []
        const its = placeOf(place) === at || (branch !== null && lines.includes(`branch refs/heads/${branch}`))
        return its && !there(place) ? [place] : []
      })
    // Without `--force`: should a folder come back meanwhile, git removes it only with nothing uncommitted in it.
    return Effect.forEach(inTheWay, (place) => Effect.ignore(git(repository, 'worktree', 'remove', place)), { discard: true })
  })

/**
 * The commit a worktree whose folder is gone was at, where it was on no branch: only git's record of the worktree has it,
 * which `forgetGone` lets go of. Null where it was on one, whose branch stays, or git has no record of it.
 */
export const detachedGone = (repository: string, path: string) =>
  Effect.map(git(repository, 'worktree', 'list', '--porcelain'), (listed) => {
    const at = placeOf(path)
    for (const entry of listed.split('\n\n').slice(1)) {
      const lines = entry.split('\n')
      const place = lines.find((line) => line.startsWith('worktree '))?.slice('worktree '.length)
      if (place === undefined || placeOf(place) !== at || there(place) || !lines.includes('detached')) continue
      return lines.find((line) => line.startsWith('HEAD '))?.slice('HEAD '.length) ?? null
    }
    return null
  })

/** Puts back a worktree whose folder is gone, on the branch it had: git forgets the missing one first. */
export const restoreWorktree = (repository: string, path: string, branch: string) =>
  Effect.andThen(forgetGone(repository, path, branch), git(repository, 'worktree', 'add', path, branch))

/**
 * Changes not committed in a checkout, its own files only: a submodule's
 * state is left out (`all`), or only whether it is at the commit recorded for
 * it (`dirty`), so git never runs a status inside one. That one runs from the
 * submodule's folder, where in the document portal getcwd fails, and a
 * submodule the merge leaves alone never needs reading. A failed read stays a
 * failure, even when git wrote no status. Untracked files are checked
 * separately by the merge.
 */
export const trackedStatus = (cwd: string, submodules: 'all' | 'dirty' = 'all'): Effect.Effect<string, GitFailed> =>
  looking(git(cwd, 'status', '--porcelain', '--untracked-files=no', `--ignore-submodules=${submodules}`))

/** Puts back a worktree whose folder is gone that never had a branch, detached where it started. */
export const restoreDetachedWorktree = (repository: string, path: string, commit: string) =>
  Effect.andThen(forgetGone(repository, path), addDetachedWorktree(repository, path, commit))

/**
 * Makes a copy to read someone else's code in a new folder, `path`, checked
 * out detached at `commit`, with `refs` of its own: a repository of its own
 * that borrows the person's repository's objects (`objects/info/alternates`),
 * never a worktree of it, so none of its config applies. It is marked a copy
 * before git first runs in it, and git runs there without the person's
 * config or the system's (`isReadCopy`): no filter, diff or merge driver is
 * defined, so none that the code's `.gitattributes` chooses runs, as checking
 * it out, reading its status or its diff would otherwise run it, in the copy,
 * where a program it starts finds the code's own modules first. A copy git
 * couldn't finish, or was stopped in making, is removed.
 */
export const addReadCopy = (repository: string, path: string, commit: string, refs: Readonly<Record<string, string>> = {}) =>
  Effect.gen(function* () {
    if (existsSync(path)) return yield* new GitFailed({ args: ['init'], cwd: path, stderr: 'The copy’s folder is taken.' })
    const objects = resolve(repository, yield* git(repository, 'rev-parse', '--git-path', 'objects'))
    const write = (file: string, text: string) =>
      Effect.try({
        try: () => {
          mkdirSync(dirname(file), { recursive: true })
          writeFileSync(file, text)
        },
        catch: (error) => new GitFailed({ args: ['init'], cwd: path, stderr: String(error) }),
      })
    return yield* Effect.gen(function* () {
      yield* write(join(path, '.git', READ_COPY), '')
      yield* git(path, 'init', '--quiet', ...(commit.length === 64 ? ['--object-format=sha256'] : []))
      yield* write(join(path, '.git', 'objects', 'info', 'alternates'), `${objects}\n`)
      for (const [ref, at] of Object.entries(refs)) yield* git(path, 'update-ref', ref, at)
      yield* git(path, 'checkout', '--quiet', '--detach', commit)
    }).pipe(Effect.onError(() => cleanUp(path, 'a read copy that was never finished')))
  })

/** Paths as git lists them with `-z`: each as it is, never quoted, whatever characters it has. */
const pathsOf = (said: string) =>
  said
    .split('\0')
    .filter((path) => path !== '')
    .toSorted()

/** The files git tracks that the worktree hasn't committed: changed, staged or deleted; by path, sorted. */
export const changedFiles = (cwd: string) => Effect.map(gitExactly(cwd, 'diff', '--name-only', '-z', 'HEAD'), pathsOf)

/** The files git doesn't track in the worktree, ignored files aside; by path, sorted. */
export const untrackedFiles = (cwd: string) => Effect.map(gitExactly(cwd, 'ls-files', '-z', '--others', '--exclude-standard'), pathsOf)

/** The files the worktree hasn't committed, changed, new or deleted, ignored files aside; by path, sorted. */
export const uncommittedFiles = (cwd: string) =>
  Effect.gen(function* () {
    const changed = yield* changedFiles(cwd)
    const added = yield* untrackedFiles(cwd)
    return [...new Set([...changed, ...added])].toSorted()
  })

/** A commit by its full id. */
const COMMIT_ID = /^[0-9a-f]{40}(?:[0-9a-f]{24})?$/

/** How many answers about commits by their ids are kept, before the oldest go. */
export const KEPT_BY_IDS = 4096

/*
 * What git says of commits named by their ids alone: which is under which,
 * and what one has that another doesn't. In a repository with its whole
 * history, two commits it has answer the same for good, so it is asked once,
 * and a card standing on it is kept as any other (standsOn.ts) rather than
 * worked out again, with git started for it, on every read. Not where the
 * history is shallow, whose answers change as a fetch deepens it; not where
 * a name could move (a branch, HEAD); and never what git failed to say, as
 * of a commit not fetched yet: those are asked each time, and the answer
 * waiting on them isn't kept.
 */
const byIds = new Map<string, unknown>()
const keptByIds = <A, E>(
  cwd: string,
  key: ReadonlyArray<string>,
  ask: Effect.Effect<A, E>,
  sure: (answer: A) => boolean = () => true,
): Effect.Effect<A, E> => {
  const named = [cwd, ...key].join('\0')
  return Effect.gen(function* () {
    if (byIds.has(named)) return byIds.get(named) as A
    // Asked of git outright, as any other question, where the history is shallow: what waits on it isn't kept.
    if (!(yield* Effect.promise(() => historyWhole(cwd)))) return yield* ask
    const answer = yield* unnoted(ask).pipe(Effect.tapCause(() => noteUnsure('git failed')))
    if (!sure(answer)) {
      yield* noteUnsure('git could not say')
      return answer
    }
    if (byIds.size >= KEPT_BY_IDS) byIds.delete(byIds.keys().next().value ?? '')
    byIds.set(named, answer)
    return answer
  })
}

/** Whether git says `commit` is `under` or behind it: yes, no, or null where it couldn't say, as of a commit it hasn't got. */
const ancestry = (cwd: string, commit: string, under: string) =>
  Effect.map(gitOutcome(cwd, 'merge-base', '--is-ancestor', commit, under), ({ code }) => (code === 0 ? true : code === 1 ? false : null))

/**
 * Whether `commit` is `under` or behind it: false where git can't say. Kept where both are ids and the history is whole,
 * and only git's own yes or no, never a failure read as no.
 */
export const isUnder = (cwd: string, commit: string, under: string): Effect.Effect<boolean> =>
  Effect.map(
    COMMIT_ID.test(commit) && COMMIT_ID.test(under)
      ? keptByIds(cwd, ['under', commit, under], ancestry(cwd, commit, under), (said) => said !== null)
      : ancestry(cwd, commit, under),
    (said) => said === true,
  )

/**
 * Whether `commit` is in `branch`: here, or as its remote has it, as last fetched (the branch it follows, else the remote's
 * branch of that name). Merged on its host counts as merged, whether or not this Mac has pulled since: a host merges a
 * pull request, or work goes up from another computer, and the person's own copy of the branch is behind until they pull.
 * As T3 Code and Orca tell a worktree's work merged, by the remote's default branch, never by this copy alone.
 */
export const inBranchOrItsRemote = (cwd: string, commit: string, branch: string): Effect.Effect<boolean> =>
  Effect.gen(function* () {
    if (yield* isUnder(cwd, commit, `refs/heads/${branch}`)) return true
    const followed = yield* gitOutcome(cwd, 'for-each-ref', '--format=%(upstream)', `refs/heads/${branch}`)
    const upstream = followed.code === 0 && followed.stdout.startsWith('refs/remotes/') ? followed.stdout : null
    const remote = upstream === null ? yield* remoteOf(cwd, branch) : null
    const theirs = upstream ?? (remote === null ? null : `refs/remotes/${remote}/${branch}`)
    return theirs !== null && (yield* isUnder(cwd, commit, theirs))
  }).pipe(Effect.orElseSucceed(() => false))

/** How many commits `head` has that `base` doesn't: kept where both are ids and the history is whole. */
export const countBetween = (cwd: string, base: string, head: string): Effect.Effect<number, GitFailed> => {
  const ask = commitsAhead(cwd, base, head)
  return COMMIT_ID.test(base) && COMMIT_ID.test(head) ? keptByIds(cwd, ['count', base, head], ask) : ask
}

/** The commits `head` has that `base` doesn't, oldest first, one line each in `format`: kept as `countBetween` is. */
export const logBetween = (cwd: string, base: string, head: string, format: string): Effect.Effect<string, GitFailed> => {
  const ask = git(cwd, 'log', '--reverse', `--format=${format}`, `${base}..${head}`)
  return COMMIT_ID.test(base) && COMMIT_ID.test(head) ? keptByIds(cwd, ['log', base, head, format], ask) : ask
}

/** How many commits `head` (HEAD, unless named) has that a base doesn't. */
export const commitsAhead = (cwd: string, base: string, head = 'HEAD') =>
  Effect.map(git(cwd, 'rev-list', '--count', `${base}..${head}`), Number)

/** Whether `commit` is the worktree's head or behind it. */
export const onHead = (cwd: string, commit: string) =>
  Effect.match(git(cwd, 'merge-base', '--is-ancestor', commit, 'HEAD'), { onFailure: () => false, onSuccess: () => true })

/** Where Althar keeps, by branch, the commit it last pushed of it: evidence the branch is published that git's own refs don't have. */
export const PUSHED = 'refs/althar/pushed/'

/**
 * Where Althar keeps, by branch, the head publishing found wholly in the branch it goes into, here or as its destination had it:
 * that head has nothing of its own to merge, and a commit after it does.
 */
export const IN_TARGET = 'refs/althar/in-target/'

/** Where Althar keeps, by worktree, the commit the person left out what came before (ADR-034): only what comes after counts. */
export const LEFT_OUT = 'refs/althar/left-out/'

/**
 * Where Althar keeps, by its id, a commit it made itself of what was left in a folder, so it is known for one of its own:
 * made as the person, and between turns, it would read as theirs by hand.
 */
export const OWN = 'refs/althar/own/'

/** Keeps the commit a folder is on as one Althar made itself (`OWN`). */
export const madeByAlthar = (cwd: string) =>
  Effect.flatMap(git(cwd, 'rev-parse', 'HEAD'), (commit) => git(cwd, 'update-ref', `${OWN}${commit}`, commit)).pipe(
    Effect.catch((error) => Effect.logWarning('Could not keep a commit as one Althar made', error)),
  )

/** Said with every push: what is named goes, and nothing the person's own config adds to theirs, their tags or their submodules' commits. */
export const PUSH_ALONE = ['--no-follow-tags', '--recurse-submodules=no'] as const

/**
 * Pushes HEAD to a branch of a remote by URL, never forced, unless `lease`
 * names the commit the branch must still be on there: then it replaces what
 * the branch has, and only that (`--force-with-lease`), so commits someone
 * else pushed meanwhile are never lost. Pushed, the branch is kept under
 * `PUSHED`. The header that signs the push in goes to git through its
 * environment, so it is in no process's arguments. `onto` is the branch's
 * name there, where it isn't the one here: the head of a pull request the
 * task was attached to (ADR-052).
 */
export const pushTo = (
  cwd: string,
  target: { readonly url: string; readonly header: string | null },
  branch: string,
  /** What is pushed: the worktree's head, or a commit the person saw. */
  commit = 'HEAD',
  lease?: string,
  onto = branch,
) =>
  run(
    120_000,
    cwd,
    [
      'push',
      '--quiet',
      '--no-verify',
      ...PUSH_ALONE,
      ...(lease === undefined ? [] : [`--force-with-lease=refs/heads/${onto}:${lease}`]),
      target.url,
      `${commit}:refs/heads/${onto}`,
    ],
    signedIn(target),
  ).pipe(
    // A push by URL moves no remote-tracking ref: Althar keeps its own, so the branch is known here to be published.
    Effect.tap(() => Effect.ignore(git(cwd, 'update-ref', `${PUSHED}${branch}`, commit))),
  )

/**
 * The remote a repository's work goes to, as the person's own git would
 * send it: the one its default branch follows, else `origin`, else its only
 * remote; null where it has none, or several and no way to tell. A default
 * branch that follows a branch here (`.`), or a bare URL, follows no remote.
 */
export const remoteOf = (cwd: string, base: string) =>
  Effect.gen(function* () {
    const remotes = yield* namedRemotes(cwd).pipe(Effect.orElseSucceed(() => []))
    const names = [...new Set(remotes.map((remote) => remote.name))]
    const followed = yield* gitOutcome(cwd, 'for-each-ref', '--format=%(upstream:remotename)', `refs/heads/${base}`)
    if (followed.code === 0 && names.includes(followed.stdout)) return followed.stdout
    return names.includes('origin') ? 'origin' : names.length === 1 ? (names[0] ?? null) : null
  })

/**
 * A repository's branches on a remote, as this Mac last fetched them, `first`
 * first and the rest by name: what Work toward and the plan card offer. None
 * where git can't say.
 */
export const remoteBranches = (repository: string, remote: string, first: string) =>
  git(repository, 'for-each-ref', '--format=%(refname:lstrip=3)', `refs/remotes/${remote}`).pipe(
    Effect.map((listed) => {
      const names = [...new Set(listed.split('\n').filter((name) => name !== '' && name !== 'HEAD'))]
      return [first, ...names.filter((name) => name !== first).toSorted((a, b) => a.localeCompare(b))]
    }),
    Effect.orElseSucceed(() => [first]),
  )
