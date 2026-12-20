import { createHash } from 'node:crypto'
import { createReadStream } from 'node:fs'
import { mkdtemp, open, stat, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { cleanUp, removeFully } from '@althar/provider-adapters'
import { MOST_HELD, sendSizeWords, sizeOfBytes, type WorkerBytes } from '@althar/worker-protocol/agent-runs'
import { Effect } from 'effect'

import { GitFailed } from '../../kit/errors/errors'
import {
  commitTree,
  git,
  gitExactly,
  gitOutcome,
  gitWith,
  gitWithin,
  gitWithInput,
  ignoredAmong,
  treeOf,
  untouched,
} from '../../kit/git/git'

const SNAPSHOT_REF = 'refs/althar/worker-snapshot'
const INDEX_REF = 'refs/althar/worker-index'
const COMMITS_REF = 'refs/althar/worker-head'

const failed = (cwd: string, args: ReadonlyArray<string>, reason: string) => new GitFailed({ cwd, args, reason, stderr: '' })

/** As many commits the worker holds as a send's commit takes as parents, beside HEAD. */
const MAX_EXTRA_PARENTS = 16
/** Who Althar commits a send as, with no date of its own: the same each time. */
const SNAPSHOT_IDENTITY = {
  GIT_AUTHOR_NAME: 'Althar',
  GIT_AUTHOR_EMAIL: 'althar@localhost',
  GIT_COMMITTER_NAME: 'Althar',
  GIT_COMMITTER_EMAIL: 'althar@localhost',
}
/**
 * A tree's basis: a commit of it with no parent, author, date or message of its own, so the workspace and the worker make the
 * same one (apps/worker/src/agent_history.rs, `basis_of`). The worker keeps one for each send's files.
 */
export const BASIS_MESSAGE = 'Althar worker basis'
const BASIS_DATE = '1700000000 +0000'
const basisOf = (worktree: string, tree: string) =>
  gitWith(
    { ...SNAPSHOT_IDENTITY, GIT_AUTHOR_DATE: BASIS_DATE, GIT_COMMITTER_DATE: BASIS_DATE },
    worktree,
    'commit-tree',
    // Signed by the person's own Git it would be another commit than the worker's.
    '--no-gpg-sign',
    tree,
    '-m',
    BASIS_MESSAGE,
  )

/** Long enough to bundle a large project's whole history, as a worker's first send of it does. */
const BUNDLE_TIMEOUT_MS = 30 * 60_000
/** Long enough to take in a large checkpoint from a worker: its commits, or a patch of large files. */
const APPLY_TIMEOUT_MS = 10 * 60_000

/** What a send to a worker may leave out and how large it may be (`WorkerHistory` in the worker protocol). */
export interface WorkerSendLimits {
  readonly maxBytes: number
  /** The worker keeps the project's history: it took a send that carries only what its copy lacks. */
  readonly keeps?: boolean
  /** Commits its copy holds, with all their history: the send leaves those out. */
  readonly known?: ReadonlyArray<string>
  /**
   * Where the worker fetches the repository from first, with its own sign-in (a worker of version 2): its code host's
   * address, and the remote here whose branches say what the host has. The send then leaves out all the host has, and is
   * nothing at all where it has the task's commit and nothing changed since.
   */
  readonly remote?: { readonly url: string; readonly name: string; readonly header?: string }
  /** It fetches a repository from its code host itself, where the workspace names one (`remote`). */
  readonly fetches?: boolean
}

/** The most commits a send names as what it builds on of the host's (`MAX_REMOTE_HAVE` in the worker protocol). */
const MOST_HAVE = 64

/**
 * Of `head`'s history, the newest commits the code host has, as this repository last fetched its branches (`remote`'s):
 * `head` itself where the host has it, else the published parents of the task's own commits. Those are what the worker
 * fetches, and the send builds on.
 */
export const publishedOf = (worktree: string, head: string, remote: string) =>
  gitExactly(worktree, 'rev-list', '--boundary', head, '--not', `--remotes=${remote}`, '--').pipe(
    Effect.map((listed) => {
      const lines = listed.split('\n').filter((line) => line !== '')
      if (lines.length === 0) return [head]
      return lines.flatMap((line) => (line.startsWith('-') ? [line.slice(1)] : [])).slice(0, MOST_HAVE)
    }),
    Effect.orElseSucceed((): ReadonlyArray<string> => []),
  )

/** The SHA-256 of nothing: a send of nothing's, as its digest. */
const NOTHING_SHA256 = createHash('sha256').digest()

/** Of `commits`, those this repository has, so a bundle can leave them out: asked of git on its input, never as arguments. */
const commitsHere = (worktree: string, commits: ReadonlyArray<string>) => {
  const asked = commits.filter((commit) => /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(commit))
  if (asked.length === 0) return Effect.succeed([] as ReadonlyArray<string>)
  return gitWithInput(worktree, asked.map((commit) => `${commit}^{commit}\n`).join(''), 'cat-file', '--batch-check=%(objectname)').pipe(
    Effect.map((output) => {
      const found = new Set(output.split('\n').map((line) => line.trim()))
      return asked.filter((commit) => found.has(commit))
    }),
    Effect.orElseSucceed(() => [] as ReadonlyArray<string>),
  )
}

/** The files the task changed and hasn't committed, by size: their total, and the largest. */
const uncommittedSizes = (worktree: string, head: string, snapshot: string) =>
  Effect.gen(function* () {
    const raw = yield* gitExactly(worktree, 'diff-tree', '-r', '-z', '--no-renames', '--diff-filter=AMT', head, snapshot)
    // `:<mode> <mode> <old> <new> <status>` then the path, each ending in NUL.
    const fields = raw.split('\0')
    const changed: Array<{ readonly path: string; readonly blob: string; readonly tracked: boolean }> = []
    for (let at = 0; at + 1 < fields.length; at += 2) {
      const [, , , blob, status] = fields[at]?.split(' ') ?? []
      const path = fields[at + 1]
      // A file new since HEAD (`A`), or one HEAD tracks whose contents changed (`M`, `T`).
      if (blob !== undefined && path !== undefined && /^[0-9a-f]{40,64}$/.test(blob)) changed.push({ path, blob, tracked: status !== 'A' })
    }
    if (changed.length === 0) return { total: 0, largest: undefined }
    const sizes = (yield* gitWithInput(
      worktree,
      changed.map(({ blob }) => blob + '\n').join(''),
      'cat-file',
      '--batch-check=%(objectsize)',
    ))
      .split('\n')
      .map(Number)
    let total = 0
    let largest: UncommittedFile | undefined
    changed.forEach(({ path, tracked }, at) => {
      const size = sizes[at] ?? 0
      if (!Number.isFinite(size)) return
      total += size
      if (largest === undefined || size > largest.size) largest = { path, size, tracked }
    })
    return { total, largest }
  }).pipe(Effect.orElseSucceed(() => ({ total: 0, largest: undefined })))

/** The largest file the task changed and hasn't committed: one HEAD tracks, or one new since. */
interface UncommittedFile {
  readonly path: string
  readonly size: number
  readonly tracked: boolean
}

/** Why a send is too large for the worker, and what to do: the file that makes it so, an update, or running it on the workspace. */
export const tooLargeWords = (
  size: number,
  limits: WorkerSendLimits,
  uncommitted: { readonly total: number; readonly largest: UncommittedFile | undefined },
): string => {
  const said = `The task’s Git history and changes come to ${sendSizeWords(size)}; the worker takes at most ${sendSizeWords(limits.maxBytes)} in one send.`
  const { largest } = uncommitted
  if (largest !== undefined && uncommitted.total * 2 >= size)
    return largest.tracked
      ? // Ignoring a file Git tracks changes nothing: the change itself is what goes.
        `${said} Most of it is an uncommitted change to ${largest.path} (${sendSizeWords(largest.size)}), which Git tracks: undo it with git restore ${largest.path}, commit the file with Git LFS, or run this task on the workspace.`
      : `${said} Most of it is ${largest.path} (${sendSizeWords(largest.size)}), which isn’t committed or ignored: add it to .gitignore, or move it out of the task’s folder.`
  if (limits.keeps !== true)
    return `${said} Update the worker: it then keeps the project’s history, takes up to 4 GB the first time, and later sends carry only what’s new.`
  return `${said} Run this task on the workspace instead.`
}

/**
 * Build a portable Git view of one task worktree. The synthetic commit has
 * the current HEAD as its parent and carries tracked and unignored changes.
 * A private bare repository gives it a bundle ref without changing any of
 * the task's own refs, index, configuration or working files. A worker that
 * keeps the project's history gets only what its copy lacks (`limits.known`).
 */
export const prepareWorkerFolder = (worktree: string, limits: WorkerSendLimits, saveIndex = false, verifiedIndex?: string) => {
  const { maxBytes } = limits
  const failed = (reason: string) =>
    new GitFailed({
      args: ['bundle', 'create'],
      reason,
      cwd: worktree,
      stderr: '',
    })
  const io = <A>(run: () => Promise<A>, message: string) => Effect.tryPromise({ try: run, catch: () => failed(message) })
  const folder = Effect.acquireRelease(
    io(() => mkdtemp(join(tmpdir(), 'althar-worker-bundle-')), 'Could not create a private folder transfer folder.'),
    (path) => cleanUp(path, 'the prepared worker folder'),
  )
  return Effect.gen(function* () {
    const head = yield* git(worktree, 'rev-parse', '--verify', 'HEAD')
    const index = verifiedIndex ?? (saveIndex ? yield* git(worktree, 'write-tree') : undefined)
    const tree = yield* treeOf(worktree)
    // Refuse to project a tree read across a concurrent checkout or commit.
    if ((yield* git(worktree, 'rev-parse', '--verify', 'HEAD')) !== head) {
      return yield* failed('The task changed while making its worker checkout. Try again when it settles.')
    }
    // What the code host has, which the worker fetches from there itself: nothing of it goes from here.
    const have = limits.remote === undefined ? [] : yield* publishedOf(worktree, head, limits.remote.name)
    const remote =
      limits.remote === undefined
        ? undefined
        : { url: limits.remote.url, have, ...(limits.remote.header === undefined ? {} : { header: limits.remote.header }) }
    if (remote !== undefined && have.length === 1 && have[0] === head) {
      const headTree = yield* git(worktree, 'rev-parse', '--verify', 'HEAD^{tree}')
      // The host has the task's commit, and nothing changed since, staged or not: nothing to send.
      if (tree === headTree && (index === undefined || index === headTree))
        return {
          size: 0,
          sha256: NOTHING_SHA256,
          head,
          tree,
          index,
          // The worker keeps its files' basis as it takes the commit in, as it does a send's: made alike here.
          basis: yield* basisOf(worktree, tree),
          thin: true,
          remote,
          contents: (_signal: AbortSignal): AsyncIterable<Uint8Array> => (async function* () {})(),
          range: (_offset: number, _length: number) => Effect.succeed(Buffer.alloc(0)),
        }
    }
    // What the worker's copy holds goes no further: its commits and all before them, and the files it was sent before.
    // Git leaves out only what the commit sent reaches through its parents, so those it holds become its parents too,
    // after HEAD, which stays its first: the worker checks it is.
    const basis = yield* commitsHere(worktree, limits.known ?? [])
    // The bundle builds on what the worker holds and what it fetches from the host: only the first become parents.
    const prerequisites = [...new Set([...basis, ...have])]
    const snapshot = yield* gitWith(
      SNAPSHOT_IDENTITY,
      worktree,
      'commit-tree',
      tree,
      '-p',
      head,
      ...basis
        .filter((commit) => commit !== head)
        .slice(0, MAX_EXTRA_PARENTS)
        .flatMap((commit) => ['-p', commit]),
      '-m',
      'Althar worker folder',
    )
    // The files this send carries, as a commit both sides make alike: the worker keeps it, and a later send leaves them out.
    const sentFiles = yield* basisOf(worktree, tree)
    const objectPath = yield* git(worktree, 'rev-parse', '--path-format=absolute', '--git-path', 'objects')
    if (objectPath.includes('\n') || objectPath.includes('\r')) {
      return yield* failed('Git object storage with a line break in its path cannot be transferred to a worker.')
    }
    const target = yield* folder
    yield* git(target, 'init', '--quiet', '--bare', '--template=', head.length === 64 ? '--object-format=sha256' : '--object-format=sha1')
    yield* io(
      () => writeFile(join(target, 'objects', 'info', 'alternates'), objectPath + '\n', { mode: 0o600 }),
      'Could not read the worktree’s Git objects for transfer.',
    )
    yield* git(target, 'update-ref', SNAPSHOT_REF, snapshot)
    const bundle = join(target, 'folder.bundle')
    let staged: string | undefined
    if (index !== undefined) {
      staged = yield* commitTree(worktree, index, head, 'Althar folder index')
      yield* git(target, 'update-ref', INDEX_REF, staged)
    }
    yield* gitWithin(
      BUNDLE_TIMEOUT_MS,
      target,
      'bundle',
      'create',
      bundle,
      SNAPSHOT_REF,
      ...(index === undefined ? [] : [INDEX_REF]),
      ...prerequisites.map((commit) => '^' + commit),
    )
    const { size } = yield* io(() => stat(bundle), 'The worker bundle was not written.')
    if (size === 0) return yield* failed('The worker bundle was not written.')
    if (size > maxBytes) return yield* failed(tooLargeWords(size, limits, yield* uncommittedSizes(worktree, head, snapshot)))
    const sha256 = yield* Effect.tryPromise({
      try: async (signal) => {
        const hash = createHash('sha256')
        for await (const chunk of createReadStream(bundle, { signal })) hash.update(chunk)
        return hash.digest()
      },
      catch: () => failed('Could not verify the prepared worker folder.'),
    })
    const range = (offset: number, length: number) =>
      io(async () => {
        const file = await open(bundle, 'r')
        try {
          const bytes = Buffer.alloc(length)
          let read = 0
          while (read < length) {
            const result = await file.read(bytes, read, length - read, offset + read)
            if (result.bytesRead === 0) throw new Error('The folder bundle is incomplete')
            read += result.bytesRead
          }
          return bytes
        } finally {
          await file.close()
        }
      }, 'Could not read the prepared folder.')
    return {
      size,
      sha256,
      head,
      tree,
      index,
      ...(staged === undefined ? {} : { staged }),
      /** The commit of the files it carries, made alike on the worker, which keeps it: a later send leaves them out. */
      basis: sentFiles,
      /** It leaves out history the worker holds: it carries only what's new to it. */
      thin: prerequisites.length > 0,
      ...(remote === undefined ? {} : { remote }),
      contents: (signal: AbortSignal) => createReadStream(bundle, { signal }),
      range,
    }
  })
}

/**
 * A bundle of refs the workspace fetched for a task (`refs/remotes/origin/main`, a tag, a pull request's), to bring into its
 * checkout on a worker as its start went there: thin against commits the checkout holds (`have`, those of them this
 * repository has), so it carries only what is new to it. Made in a private bare repository over the worktree's objects,
 * as a start's is, so none of the task's own refs moves. Its bytes are read from a file that goes with the scope.
 */
export const prepareWorkerRefs = (
  worktree: string,
  refs: ReadonlyArray<{ readonly name: string; readonly commit: string }>,
  have: ReadonlyArray<string>,
) =>
  Effect.gen(function* () {
    const failed = (reason: string) => new GitFailed({ args: ['bundle', 'create'], reason, cwd: worktree, stderr: '' })
    const io = <A>(run: () => Promise<A>, message: string) => Effect.tryPromise({ try: run, catch: () => failed(message) })
    const target = yield* Effect.acquireRelease(
      io(() => mkdtemp(join(tmpdir(), 'althar-worker-refs-')), 'Could not make a private folder for the refs.'),
      (path) => cleanUp(path, 'the refs sent to a worker'),
    )
    const objectPath = yield* git(worktree, 'rev-parse', '--path-format=absolute', '--git-path', 'objects')
    if (objectPath.includes('\n') || objectPath.includes('\r'))
      return yield* failed('Git object storage with a line break in its path cannot be transferred to a worker.')
    const [first] = refs
    if (first === undefined) return yield* failed('There are no refs to send.')
    yield* git(
      target,
      'init',
      '--quiet',
      '--bare',
      '--template=',
      first.commit.length === 64 ? '--object-format=sha256' : '--object-format=sha1',
    )
    yield* io(
      () => writeFile(join(target, 'objects', 'info', 'alternates'), objectPath + '\n', { mode: 0o600 }),
      'Could not read the worktree’s Git objects for transfer.',
    )
    // Each by its own name at the commit asked for: as the worktree has it there where it is there still (a tag as itself),
    // else at that commit, as a ref fetched again since has moved. One whose commit the workspace no longer has is left out, so
    // it keeps none of the others from going.
    const sent: Array<{ readonly name: string; readonly commit: string }> = []
    for (const ref of refs) {
      const here = yield* gitOutcome(worktree, 'rev-parse', '--verify', '--quiet', `${ref.name}^{commit}`)
      const object =
        here.code === 0 && here.stdout.trim() === ref.commit
          ? yield* git(worktree, 'rev-parse', '--verify', `${ref.name}^{object}`)
          : (yield* gitOutcome(worktree, 'cat-file', '-e', `${ref.commit}^{commit}`)).code === 0
            ? ref.commit
            : undefined
      if (object === undefined) continue
      yield* git(target, 'update-ref', ref.name, object)
      sent.push(ref)
    }
    if (sent.length === 0) return yield* failed(`The workspace no longer has ${refs.map((ref) => ref.name).join(', ')} as it was fetched.`)
    const bundle = join(target, 'refs.bundle')
    const known = yield* commitsHere(worktree, have)
    const make = (not: ReadonlyArray<string>) =>
      gitWithin(BUNDLE_TIMEOUT_MS, target, 'bundle', 'create', bundle, ...sent.map((ref) => ref.name), ...not)
    // Where the checkout holds them all already, Git makes no bundle of nothing: one of their tips alone, on their parents,
    // which it holds too, still sets them.
    yield* make(known.map((commit) => '^' + commit)).pipe(Effect.catchTag('GitFailed', () => make(sent.map((ref) => `^${ref.commit}^@`))))
    // Git leaves out a ref whose commit the bundle builds on (bundle.c): the checkout holds it already, and the worker sets
    // it there at that commit. Any other left out, it couldn't, and the bundle isn't sent.
    const heads = new Set((yield* git(target, 'bundle', 'list-heads', bundle)).split('\n').map((line) => line.slice(line.indexOf(' ') + 1)))
    for (const ref of sent) {
      if (heads.has(ref.name)) continue
      const held = yield* Effect.forEach(known, (commit) => gitOutcome(worktree, 'merge-base', '--is-ancestor', ref.commit, commit))
      if (!held.some((outcome) => outcome.code === 0))
        return yield* failed(`The refs’ bundle left out ${ref.name}, which the worker lacks.`)
    }
    const { size } = yield* io(() => stat(bundle), 'The refs’ bundle was not written.')
    const sha256 = yield* Effect.tryPromise({
      try: async (signal) => {
        const hash = createHash('sha256')
        for await (const chunk of createReadStream(bundle, { signal })) hash.update(chunk)
        return hash.digest()
      },
      catch: () => failed('Could not read the refs’ bundle.'),
    })
    return {
      /** The refs it carries: those asked for whose commits the workspace still has. */
      refs: sent,
      size,
      sha256: new Uint8Array(sha256),
      contents: (signal: AbortSignal) => createReadStream(bundle, { signal }),
    }
  })

export interface WorkerGitState {
  readonly head: string
  readonly tree: string
  /**
   * The workspace's own tree for the same files, where it differs from the worker's: without what the workspace ignores and the
   * worker sends, as a task's canvases. Where none is given, the two are one.
   */
  readonly workspace?: string
}

/** Of the files between two trees, at most a few, said: the last line of a refusal. */
const filesBetween = (worktree: string, from: string, to: string) =>
  gitExactly(worktree, 'diff-tree', '-r', '--no-renames', '--name-only', '-z', from, to).pipe(
    Effect.map((raw) => {
      const paths = raw.split('\0').filter((path) => path !== '')
      const shown = paths.slice(0, 5).join(', ')
      return paths.length === 0 ? '' : paths.length > 5 ? ` (${shown} and ${paths.length - 5} more)` : ` (${shown})`
    }),
    Effect.orElseSucceed(() => ''),
  )
/** Materialize the worker's staged tree in Git objects without touching either active index. */
export const verifyWorkerIndex = (worktree: string, base: string, index: { readonly tree: string; readonly patch: WorkerBytes }) =>
  Effect.scoped(
    Effect.gen(function* () {
      const mismatch = () => failed(worktree, ['apply', '--cached'], 'The worker’s staged files do not match their reported Git tree.')
      if (sizeOfBytes(index.patch) === 0) return index.tree === base ? base : yield* mismatch()
      const folder = yield* Effect.acquireRelease(
        Effect.tryPromise({
          try: () => mkdtemp(join(tmpdir(), 'althar-worker-index-')),
          catch: () => mismatch(),
        }),
        (folder) => cleanUp(folder, 'the received worker index patch'),
      )
      const given = index.patch
      const patch = given instanceof Uint8Array ? join(folder, 'staged.diff') : given.file
      if (given instanceof Uint8Array)
        yield* Effect.tryPromise({ try: () => writeFile(patch, given, { mode: 0o600 }), catch: () => mismatch() })
      const tree = yield* untouched(
        worktree,
        Effect.gen(function* () {
          yield* git(worktree, 'read-tree', base)
          yield* gitWithin(APPLY_TIMEOUT_MS, worktree, 'apply', '--cached', '--whitespace=nowarn', '--', patch)
          return yield* git(worktree, 'write-tree')
        }),
      )
      return tree === index.tree ? tree : yield* mismatch()
    }),
  )

/**
 * The commits the workspace holds with all their history, which a worker's checkpoint leaves out of what it sends (`holds`
 * in the worker protocol): the project's main as each remote names it first, which a task far behind it merges in, then the
 * heads of its branches and remote-tracking branches, the latest first. None from a shallow repository, whose history isn't
 * all here, or where they can't be read: the worker then sends all it has since its base.
 */
export const heldCommits = (worktree: string) =>
  Effect.gen(function* () {
    if ((yield* git(worktree, 'rev-parse', '--is-shallow-repository')) !== 'false') return []
    // First, so that a repository of many branches newer than its main still names it.
    const mains = yield* git(worktree, 'for-each-ref', '--format=%(objectname)', 'refs/remotes/*/HEAD')
    const latest = yield* git(
      worktree,
      'for-each-ref',
      '--sort=-committerdate',
      `--count=${MOST_HELD}`,
      '--format=%(objectname)',
      'refs/remotes/',
      'refs/heads/',
    )
    return [...new Set(`${mains}\n${latest}`.split('\n').filter((commit) => commit !== ''))].slice(0, MOST_HELD)
  }).pipe(Effect.orElseSucceed((): ReadonlyArray<string> => []))

/** What a worker sent of its changes since a base: its tree and head, its patch and the commits the workspace lacked. */
interface WorkerSent extends WorkerGitState {
  readonly patch: WorkerBytes
  /** None where its head is the base's, or a commit the workspace holds already (`heldCommits`). */
  readonly commits: WorkerBytes
  /** Its patch is against its head's tree, not the base's, as a worker sends it once its head is new. */
  readonly fromHead?: boolean
}

/**
 * Land the worker's changes on the exact tree and commit the workspace last sent or received, all of them or none: what the
 * workspace ignores and the worker sent (a task's canvases, the person's own ignores) is taken as the worker has it, and
 * left out of the workspace's own tree. The workspace's tree after, to check it against next time. `landing` hears once every
 * check has passed, just before the first write: one refused never wrote anything (`changesIn` tells, after a restart,
 * how far one that began got).
 */
export const acceptWorkerPatch = (
  worktree: string,
  base: WorkerGitState,
  incoming: WorkerSent,
  ownsRun?: () => boolean,
  landing?: () => void,
) =>
  Effect.scoped(
    Effect.gen(function* () {
      const refuse = (reason: string) => failed(worktree, ['apply'], reason)
      const lost = 'The worker no longer owns this run. Its changes are still on the worker.'
      const workspaceBase = base.workspace ?? base.tree
      if (ownsRun?.() === false) return yield* refuse(lost)
      const head = yield* git(worktree, 'rev-parse', '--verify', 'HEAD')
      const now = yield* treeOf(worktree)
      if (head !== base.head)
        return yield* refuse('This task’s checkout moved to another commit on the workspace. The worker’s changes are still on the worker.')
      if (now !== workspaceBase)
        return yield* refuse(
          `This task’s checkout changed on the workspace${yield* filesBetween(worktree, workspaceBase, now)}. The worker’s changes are still on the worker.`,
        )
      const patchSize = sizeOfBytes(incoming.patch)
      const commitsSize = sizeOfBytes(incoming.commits)
      if (incoming.head === base.head && commitsSize > 0) return yield* refuse('The worker’s commit transfer does not match its checkout.')
      if (incoming.head === base.head && patchSize === 0 && incoming.fromHead !== true) {
        if (incoming.tree !== base.tree) return yield* refuse('The worker reported a new tree without a patch.')
        return workspaceBase
      }
      const folder = yield* Effect.acquireRelease(
        Effect.tryPromise({
          try: () => mkdtemp(join(tmpdir(), 'althar-worker-patch-')),
          catch: () => refuse('Could not make a private folder for the worker’s changes.'),
        }),
        (path) => cleanUp(path, 'the received worker patch'),
      )
      // Received into a file already, as the worker pool does with what a worker sends; else written to one here.
      const received = (filename: string, bytes: WorkerBytes) =>
        bytes instanceof Uint8Array ? written(filename, bytes) : Effect.succeed(bytes.file)
      const written = (filename: string, bytes: Uint8Array) =>
        Effect.tryPromise({
          try: async () => {
            const path = join(folder, filename)
            await writeFile(path, bytes, { mode: 0o600 })
            return path
          },
          catch: () => refuse('Could not save the worker’s changes.'),
        })
      // Its commits first, into the workspace's objects alone: its patch may be against its head's tree.
      const from = yield* commitsIn(worktree, base, incoming, received, COMMITS_REF)
      if (from === undefined) return yield* refuse('The worker’s commit transfer does not match its checkout.')
      if (patchSize === 0 && incoming.tree !== from) return yield* refuse('The worker reported a new tree without a patch.')
      const patch = patchSize === 0 ? undefined : yield* received('files.diff', incoming.patch)
      if (patch !== undefined) {
        // Verify the proposed tree in a private index before writing any workspace files.
        const projected = yield* untouched(
          worktree,
          Effect.gen(function* () {
            yield* git(worktree, 'read-tree', from)
            yield* gitWithin(APPLY_TIMEOUT_MS, worktree, 'apply', '--cached', '--whitespace=nowarn', '--', patch)
            return yield* git(worktree, 'write-tree')
          }),
        )
        if (projected !== incoming.tree) return yield* refuse('The worker’s patch does not match its reported checkout.')
      }
      // What it changed that the workspace ignores: the workspace's own copy of each (a canvas it put there, say) gives way to the
      // worker's, so the patch lands on what it was made from.
      const changed = (yield* gitExactly(worktree, 'diff-tree', '-r', '--no-renames', '--name-only', '-z', base.tree, incoming.tree))
        .split('\0')
        .filter((path) => path !== '')
      const ignored = yield* ignoredAmong(worktree, changed)
      if (ownsRun?.() === false) return yield* refuse(lost)
      landing?.()
      if (ignored.length > 0) {
        const known = (yield* gitWithInput(worktree, ignored.map((path) => `${base.tree}:${path}\n`).join(''), 'cat-file', '--batch-check'))
          .split('\n')
          .map((line) => !line.endsWith(' missing'))
        const before = ignored.filter((_, at) => known[at] === true)
        for (const path of ignored.filter((_, at) => known[at] !== true)) yield* Effect.ignore(removeFully(join(worktree, path)))
        if (before.length > 0)
          yield* untouched(
            worktree,
            Effect.gen(function* () {
              yield* git(worktree, 'read-tree', base.tree)
              yield* gitWithInput(worktree, before.map((path) => path + '\0').join(''), 'checkout-index', '-f', '-z', '--stdin')
            }),
          )
      }
      if (incoming.tree !== base.tree) {
        // Two of its names that differ only by case can't both be files on a disk that doesn't tell cases apart, as a Mac's:
        // refused before anything is written, saying which, so the worker's work stays whole there until one is renamed.
        const foldsCase = (yield* git(worktree, 'config', '--bool', 'core.ignorecase').pipe(Effect.orElseSucceed(() => 'false'))) === 'true'
        if (foldsCase) {
          const seen = new Map<string, string>()
          for (const path of (yield* gitExactly(worktree, 'ls-tree', '-r', '--name-only', '-z', incoming.tree)).split('\0')) {
            if (path === '') continue
            const other = seen.get(path.toLowerCase())
            if (other !== undefined)
              return yield* refuse(
                `The worker’s work has two files whose names differ only by case, ${other} and ${path}, and this computer’s disk can’t keep them apart. Rename one of them on the worker: its work comes back once it has.`,
              )
            seen.set(path.toLowerCase(), path)
          }
        }
        // The worker's files, written as Git checks out a tree: from the base to the worker's tree, which the patch was proven
        // to make above, in a private index, so the workspace's own staging stays as it was. Git checks every file first, against
        // an edit made on the workspace since the base was read, and then writes: all of them or none. Never the patch on the
        // files themselves: on a disk that doesn't tell cases apart, as a Mac's, it refuses a rename that changes only a
        // name's case ("already exists"), and a checkout doesn't.
        const wrote = yield* Effect.exit(
          untouched(
            worktree,
            Effect.gen(function* () {
              // Kept where it matches, the index's own record of each file spares reading them all again.
              yield* git(worktree, 'read-tree', '-m', base.tree).pipe(Effect.catch(() => git(worktree, 'read-tree', base.tree)))
              yield* Effect.ignore(git(worktree, 'update-index', '-q', '--refresh'))
              yield* gitWithin(APPLY_TIMEOUT_MS, worktree, 'read-tree', '-m', '-u', base.tree, incoming.tree)
            }),
          ),
        )
        if (wrote._tag === 'Failure') {
          const after = yield* treeOf(worktree)
          if (after !== workspaceBase)
            return yield* refuse(
              `This task’s checkout changed on the workspace${yield* filesBetween(worktree, workspaceBase, after)}. The worker’s changes are still on the worker.`,
            )
          return yield* Effect.failCause(wrote.cause)
        }
      }
      if (incoming.head !== base.head) {
        // Import the worker's original commits, with the worker's author and
        // object IDs intact. Setting the index alone keeps its remaining edits.
        yield* git(worktree, 'update-ref', 'HEAD', incoming.head, base.head)
        yield* git(worktree, 'read-tree', incoming.head)
      }
      // The workspace's own tree: the worker's, without what the workspace ignores.
      const expected =
        ignored.length === 0
          ? incoming.tree
          : yield* untouched(
              worktree,
              Effect.gen(function* () {
                yield* git(worktree, 'read-tree', incoming.tree)
                yield* gitWithInput(
                  worktree,
                  ignored.map((path) => path + '\0').join(''),
                  'update-index',
                  '--force-remove',
                  '-z',
                  '--stdin',
                )
                return yield* git(worktree, 'write-tree')
              }),
            )
      const landed = yield* treeOf(worktree)
      // Landed, but not as the worker has it (an edit on the workspace in the moment between): what landed is kept as the workspace's,
      // so the next checkpoint goes on from there, and this one says what differs.
      if (landed !== expected)
        yield* Effect.logWarning(
          `The workspace’s copy of a worker task landed unlike the worker’s${yield* filesBetween(worktree, expected, landed)}`,
        )
      return landed
    }),
  )

/**
 * Takes a worker's commits into the workspace's objects, fetched from their bundle as `refspec` says, and says the tree its
 * patch is against: its head's, where it says so, or the base's. Its head is the base's, or a commit after it, which it
 * sent or the workspace holds already (`heldCommits`); undefined where it is neither, as a worker that rewrote the history
 * the workspace had.
 */
const commitsIn = (
  worktree: string,
  base: WorkerGitState,
  incoming: WorkerSent,
  received: (filename: string, bytes: WorkerBytes) => Effect.Effect<string, GitFailed>,
  refspec: string,
) =>
  Effect.gen(function* () {
    if (sizeOfBytes(incoming.commits) > 0) {
      const archive = yield* received('commits.bundle', incoming.commits)
      if ((yield* git(worktree, 'bundle', 'list-heads', archive)) !== incoming.head + ' ' + COMMITS_REF)
        return yield* failed(worktree, ['bundle'], 'The worker sent a different commit than the one it reported.')
      yield* gitWithin(
        APPLY_TIMEOUT_MS,
        worktree,
        '-c',
        'protocol.file.allow=always',
        'fetch',
        '--no-write-fetch-head',
        '--no-tags',
        '--no-recurse-submodules',
        archive,
        refspec,
      )
    }
    if (incoming.head !== base.head) {
      // None sent: the workspace holds it, on a branch of its own, as `heldCommits` reads them.
      if (sizeOfBytes(incoming.commits) === 0) {
        const held = yield* gitOutcome(
          worktree,
          'for-each-ref',
          '--count=1',
          '--format=%(refname)',
          '--contains',
          incoming.head,
          'refs/remotes/',
          'refs/heads/',
        )
        if (held.code !== 0 || held.stdout === '') return undefined
      }
      const after = yield* gitOutcome(worktree, 'merge-base', '--is-ancestor', base.head, incoming.head)
      if (after.code !== 0) return undefined
    }
    return incoming.fromHead === true ? yield* git(worktree, 'rev-parse', '--verify', `${incoming.head}^{tree}`) : base.tree
  })

/**
 * Whether a worker's changes from tree `from` to tree `to` are in a checkout here, whose tree is `now`: each path they
 * change, but what the workspace ignores, as `to` has it. How far a landing a restart cut short got, told from the checkout
 * itself: an edit here since, or a landing that never began, isn't taken for it.
 */
export const changesIn = (worktree: string, from: string, to: string, now: string) =>
  Effect.gen(function* () {
    const paths = (listed: string) => listed.split('\0').filter((path) => path !== '')
    const changed = paths(yield* gitExactly(worktree, 'diff-tree', '-r', '--no-renames', '--name-only', '-z', from, to))
    if (changed.length === 0) return true
    const differ = new Set(paths(yield* gitExactly(worktree, 'diff-tree', '-r', '--no-renames', '--name-only', '-z', now, to)))
    const ignored = new Set(yield* ignoredAmong(worktree, changed))
    return changed.every((path) => ignored.has(path) || !differ.has(path))
  })

/**
 * Keeps a worker's changes beside a task's checkout, in its repository, where they can't land in it because it moved on
 * from where they start: its commits, and on them a commit of its other changes, at `ref`. The checkout stays as it is.
 * Fails where what came doesn't hold together, as `acceptWorkerPatch` checks it.
 */
export const keepWorkerPatchAside = (worktree: string, base: WorkerGitState, incoming: WorkerSent, ref: string) =>
  Effect.scoped(
    Effect.gen(function* () {
      const refuse = (reason: string) => failed(worktree, ['update-ref', ref], reason)
      const patchSize = sizeOfBytes(incoming.patch)
      const commitsSize = sizeOfBytes(incoming.commits)
      if (incoming.head === base.head && commitsSize > 0) return yield* refuse('The worker’s commit transfer does not match its checkout.')
      const folder = yield* Effect.acquireRelease(
        Effect.tryPromise({
          try: () => mkdtemp(join(tmpdir(), 'althar-worker-aside-')),
          catch: () => refuse('Could not make a private folder for the worker’s changes.'),
        }),
        (path) => cleanUp(path, 'the worker changes kept aside'),
      )
      const received = (filename: string, bytes: WorkerBytes) =>
        bytes instanceof Uint8Array
          ? Effect.tryPromise({
              try: async () => {
                const path = join(folder, filename)
                await writeFile(path, bytes, { mode: 0o600 })
                return path
              },
              catch: () => refuse('Could not save the worker’s changes.'),
            })
          : Effect.succeed(bytes.file)
      const from = yield* commitsIn(worktree, base, incoming, received, `+${COMMITS_REF}:${ref}`)
      if (from === undefined) return yield* refuse('The worker’s commit transfer does not match its checkout.')
      if (patchSize === 0 && incoming.tree !== from) return yield* refuse('The worker reported a new tree without a patch.')
      if (patchSize > 0) {
        const patch = yield* received('files.diff', incoming.patch)
        // Its tree made in a private index, from where its changes start: nothing of the checkout's own index or files moves.
        const projected = yield* untouched(
          worktree,
          Effect.gen(function* () {
            yield* git(worktree, 'read-tree', from)
            yield* gitWithin(APPLY_TIMEOUT_MS, worktree, 'apply', '--cached', '--whitespace=nowarn', '--', patch)
            return yield* git(worktree, 'write-tree')
          }),
        )
        if (projected !== incoming.tree) return yield* refuse('The worker’s patch does not match its reported checkout.')
      }
      const headTree = yield* git(worktree, 'rev-parse', '--verify', `${incoming.head}^{tree}`)
      const kept =
        headTree === incoming.tree
          ? incoming.head
          : yield* commitTree(worktree, incoming.tree, incoming.head, 'The task’s last changes on its worker, kept beside its checkout')
      yield* git(worktree, 'update-ref', ref, kept)
      return ref
    }),
  )
