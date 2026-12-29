import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import { dirname, join } from 'node:path'

import { Cause, Effect, Exit, Option } from 'effect'

import { codeOf } from '../../../../src/kit/errors/errorCodes'
import * as baseAgain from '../../../../src/workspace/worktrees/baseAgain'
import * as checkouts from '../../../../src/workspace/worktrees/checkouts'
import * as code from '../../../../src/workspace/worktrees/code'
import * as diffs from '../../../../src/workspace/worktrees/diffs'
import * as fileBytes from '../../../../src/workspace/worktrees/fileBytes'
import { removeWorktree } from '../../../../src/workspace/worktrees/removal'
import { snapshotForReview } from '../../../../src/workspace/worktrees/reviewCopy'
import { filesOf } from '../../../../src/workspace/worktrees/room'
import { wellFormed } from '../../../kit/git/vectors/hostile'

/*
 * What workspace/worktrees does to real repositories, each made by the same steps every time, so the same case runs through
 * the Rust (apps/runtime/crates/place/tests/worktrees): the git it asks for, what it answers, and what is on the disk after.
 * A path in a case is under `<root>`, the case's own folder, and `<name>` is a commit a step kept.
 */

/** One step of making a case's folder: git as the person runs it, or a change to the disk. */
export type Step =
  | readonly ['git', cwd: string, ...args: ReadonlyArray<string>]
  /** Git, whose failure is what is wanted: a merge that stops at a conflict. */
  | readonly ['git fails', cwd: string, ...args: ReadonlyArray<string>]
  | readonly ['keep', name: string, cwd: string, revision: string]
  | readonly ['write', path: string, text: string]
  | readonly ['bytes', path: string, base64: string]
  /** So many lines, `line 1`, `line 2`…, with some of them another text. */
  | readonly ['lines', path: string, count: number, instead: Readonly<Record<number, string>>]
  | readonly ['link', path: string, target: string]
  | readonly ['folder' | 'gone' | 'runs', path: string]
  | readonly ['move', from: string, to: string]

/** A function by its name and what it is given. `look` says what is on the disk; `step` is another step, between two calls. */
export type Call = readonly [fn: string, ...args: ReadonlyArray<unknown>]

export interface Case {
  readonly steps: ReadonlyArray<Step>
  readonly calls: ReadonlyArray<Call>
}

/** Git's own settings for each run: no one's config, and one time for every commit, so a commit's id is always the same. */
export const ENVIRONMENT = {
  GIT_CONFIG_NOSYSTEM: '1',
  GIT_CONFIG_GLOBAL: '/dev/null',
  GIT_AUTHOR_NAME: 'Test',
  GIT_AUTHOR_EMAIL: 'test@althar.test',
  GIT_AUTHOR_DATE: '1760000000 +0200',
  GIT_COMMITTER_NAME: 'Test',
  GIT_COMMITTER_EMAIL: 'test@althar.test',
  GIT_COMMITTER_DATE: '1760000000 +0200',
}

const run = (cwd: string, args: ReadonlyArray<string>) =>
  execFileSync('git', args, { cwd, stdio: ['ignore', 'pipe', 'ignore'], env: { ...process.env, ...ENVIRONMENT }, encoding: 'utf8' }).trim()

const write = (path: string, text: string | Buffer) => {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, text)
}

const take = (step: Step, names: Map<string, string>) => {
  switch (step[0]) {
    case 'git':
      run(step[1], step.slice(2) as ReadonlyArray<string>)
      return
    case 'git fails': {
      let worked = true
      try {
        run(step[1], step.slice(2) as ReadonlyArray<string>)
      } catch {
        worked = false
      }
      if (worked) throw new Error(`git ${step.slice(2).join(' ')} was to fail.`)
      return
    }
    case 'keep':
      names.set(step[1], run(step[2], ['rev-parse', step[3]]))
      return
    case 'write':
      return write(step[1], step[2])
    case 'bytes':
      return write(step[1], Buffer.from(step[2], 'base64'))
    case 'lines':
      return write(step[1], Array.from({ length: step[2] }, (_, at) => step[3][at + 1] ?? `line ${at + 1}\n`).join(''))
    case 'link':
      mkdirSync(dirname(step[1]), { recursive: true })
      return symlinkSync(step[2], step[1])
    case 'folder':
      return void mkdirSync(step[1], { recursive: true })
    case 'gone':
      return rmSync(step[1], { recursive: true })
    case 'runs':
      return chmodSync(step[1], 0o755)
    case 'move':
      return renameSync(step[1], step[2])
  }
}

/** Every file under a folder but git's own, with its mode and what it holds, the case's own folder in it as `<root>`. */
const filesUnder = (folder: string, root: string, at = ''): ReadonlyArray<string> =>
  readdirSync(join(folder, at)).flatMap((name) => {
    const inside = at === '' ? name : `${at}/${name}`
    if (name === '.git') return []
    // A bare copy's own settings are said as git reads them, below.
    if (inside === 'config' && existsSync(join(folder, 'HEAD'))) return []
    const found = lstatSync(join(folder, inside))
    if (found.isDirectory()) return filesUnder(folder, root, inside)
    if (found.isSymbolicLink()) return [`link ${inside} ${readlinkSync(join(folder, inside))}`]
    const held = createHash('sha256')
      .update(Buffer.from(readFileSync(join(folder, inside), 'latin1').replaceAll(root, '<root>'), 'latin1'))
      .digest('hex')
    return [`${(found.mode & 0o111) === 0 ? 'file' : 'runs'} ${inside} ${held.slice(0, 12)}`]
  })

/** What git says of a folder, by line; null where it isn't in a repository. */
const says = (folder: string, ...args: ReadonlyArray<string>) => {
  try {
    return run(folder, args).split('\n')
  } catch {
    return null
  }
}

/** A repository's own settings, by name: which git writes first differs by its version. Not what macOS adds of its disks. */
const settings = (folder: string) =>
  says(folder, 'config', '--local', '--list')
    ?.filter((one) => !/^core\.(ignorecase|precomposeunicode)=/.test(one))
    .toSorted() ?? null

/** What is on the disk in a folder: a repository's worktrees, refs and own settings, and each file with what git says of it. */
const look = (folder: string, root: string) =>
  existsSync(folder)
    ? {
        worktrees: says(folder, 'worktree', 'list', '--porcelain'),
        refs: says(folder, 'for-each-ref', '--format=%(refname) %(objectname)'),
        config: settings(folder),
        status: says(folder, 'status', '--porcelain=v2', '--branch', '--untracked-files=all', '--ignored=matching'),
        files: filesUnder(folder, root).toSorted(),
      }
    : null

/** A value said whole in one text, its fields in the order of their names, whichever language reads it. */
const flat = (value: unknown): string =>
  Array.isArray(value)
    ? `[${value.map(flat).join()}]`
    : typeof value === 'object' && value !== null
      ? `{${Object.keys(value)
          .toSorted()
          .map((key) => `${key}:${flat((value as Readonly<Record<string, unknown>>)[key])}`)
          .join()}}`
      : String(value)
const digest = (text: string) => createHash('sha256').update(text).digest('hex').slice(0, 16)

/** A long text or list by its start, its end and a digest of the whole, as a diff of thousands of lines is kept. */
const shortened = (value: unknown): unknown => {
  if (typeof value === 'string' && value.length > 400)
    return { start: value.slice(0, 40), end: value.slice(-40), length: value.length, digest: digest(value) }
  if (Array.isArray(value))
    return value.length > 100
      ? { start: value.slice(0, 5).map(shortened), end: value.slice(-5).map(shortened), length: value.length, digest: digest(flat(value)) }
      : value.map(shortened)
  if (typeof value === 'object' && value !== null)
    return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, shortened(one)]))
  return value
}

/** A piece's version, but where it is the disk's, which is another each time. */
const versioned = <E>(piece: Effect.Effect<{ readonly version: string }, E>) =>
  Effect.map(piece, (piece) => ({ ...piece, version: /^[0-9a-f]{40}$/.test(piece.version) ? piece.version : 'of the disk' }))

/** The functions a case can name, but `look` and `step`. */
export type Functions = Readonly<Record<string, (...args: ReadonlyArray<never>) => Effect.Effect<unknown, unknown>>>

/** Those of a task's own folder. */
export const functions = (): Functions => {
  const held = fileBytes.heldFiles()
  return {
    readCheckout: checkouts.readCheckout,
    takeCheckout: checkouts.takeCheckout,
    giveBack: checkouts.giveBack,
    switchRefused: checkouts.switchRefused,
    removeWorktree: (repository: string, path: string) => Effect.as(removeWorktree(repository, path), null),
    filesOf,
    baseOf: diffs.baseOf,
    reviewBaseOf: diffs.reviewBaseOf,
    targetRefOf: diffs.targetRefOf,
    changedFiles: diffs.changedFiles,
    changedBetween: diffs.changedBetween,
    fileDiff: (worktree: string, base: string, path: string, head: string | null) =>
      diffs.fileDiff(worktree, base, path, head ?? undefined),
    unchangedFileDiff: diffs.unchangedFileDiff,
    baseFoundAgain: baseAgain.baseFoundAgain,
    snapshotForReview,
    findCode: code.findCode,
    readCode: (place: code.CodeRoots, path: string, commit: string | null, line: number | null) =>
      code.readCode(place, path, commit ?? undefined, line ?? undefined),
    readCodeImage: code.readCodeImage,
    namedIn: (place: code.CodeRoots, path: string) => Effect.sync(() => code.namedIn(place, path)),
    diskPiece: (path: string, folders: ReadonlyArray<string>, asked: fileBytes.PieceAsked) =>
      versioned(fileBytes.diskPiece(path, folders, asked)),
    blobPiece: (root: string, commit: string, path: string, asked: fileBytes.PieceAsked) =>
      versioned(fileBytes.blobPiece(held, root, commit, path, asked)),
  }
}

/** Runs a case in a folder of its own: for each call the git it asked for, each command once and in no order, and what it answered. */
export const runCase = async (
  one: Case,
  asked: Array<ReadonlyArray<string>>,
  made: Functions = functions(),
  /** Lets go of what the functions hold in the case's folder, before it goes. */
  ended: () => Promise<void> = () => Promise.resolve(),
): Promise<ReadonlyArray<unknown>> => {
  // Never in a long folder of the computer's own, as macOS' is, which could look like a secret in what is logged.
  const root = realpathSync(mkdtempSync('/tmp/althar-place-'))
  const before = { ...process.env }
  Object.assign(process.env, ENVIRONMENT)
  try {
    const names = new Map<string, string>()
    const inPlace = <T>(value: T): T => {
      let text = JSON.stringify(value).replaceAll('<root>', root)
      for (const [name, commit] of names) text = text.replaceAll(`<${name}>`, commit)
      return JSON.parse(text) as T
    }
    for (const step of one.steps) take(inPlace(step), names)
    const told: Array<unknown> = []
    for (const call of one.calls) {
      const [fn, ...args] = inPlace(call)
      if (fn === 'step') {
        take(args as unknown as Step, names)
        continue
      }
      if (fn === 'look') {
        told.push(look(args[0] as string, root))
        continue
      }
      const run = made[fn]
      if (run === undefined) throw new Error(`No function is named ${fn}.`)
      asked.length = 0
      const exit = await Effect.runPromiseExit(run(...(args as Array<unknown> as Array<never>)))
      const failed = Exit.isSuccess(exit) ? null : Option.getOrElse(Cause.findErrorOption(exit.cause), () => Cause.squash(exit.cause))
      told.push({
        // Each command once: how often one is asked again goes by which of those at once was answered first.
        git: [...new Set(asked.map((args) => JSON.stringify(args.slice(2))))].toSorted().map((args) => JSON.parse(args) as unknown),
        ...(Exit.isSuccess(exit) ? { answer: exit.value ?? null } : { failed: codeOf(failed as never) ?? null }),
      })
    }
    const text = JSON.stringify(told, (_, value: unknown) => (typeof value === 'string' ? wellFormed(value) : value))
    return shortened(JSON.parse(text.replaceAll(root, '<root>'))) as ReadonlyArray<unknown>
  } finally {
    for (const name of Object.keys(process.env)) if (!(name in before)) delete process.env[name]
    Object.assign(process.env, before)
    await ended()
    rmSync(root, { recursive: true, force: true })
  }
}
