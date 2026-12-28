import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { delimiter, dirname, join } from 'node:path'

import type { ChangeTarget } from '@althar/domain'
import { Cause, Clock, Duration, Effect, Exit, Option } from 'effect'

import { codeOf } from '../../../../src/kit/errors/errorCodes'
import { GitFailed } from '../../../../src/kit/errors/errors'
import * as identity from '../../../../src/kit/git/commitIdentity'
import { forgetTold, tell } from '../../../../src/kit/git/forks'
import * as git from '../../../../src/kit/git/git'
import { gitFields } from '../../../../src/kit/git/gitSaid'
import * as content from '../../../../src/kit/git/sameContent'
import { reachedRemote, sshConfigSays, sshHostName } from '../../../../src/kit/git/sshHosts'
import type { Command, Ended, Started } from '../../../../src/kit/machine/spawner'
import { Foreground } from '../../../../src/kit/machine/spawner'
import { wellFormed } from './hostile'

/*
 * Every function of kit/git that runs git, called by name with arguments that are JSON, so the same case runs through
 * the Rust (apps/runtime/crates/git/tests/git/vectors): against a `git` on the PATH that records what it was started
 * with and answers as the case says (`commandVectors.test.ts`), or with git's answers handed over without a process
 * (`answerVectors.test.ts`). A path in a case is under `<root>`, the case's own folder.
 */

/** What git answers one command with: nothing, and well, unless said. */
export interface Said {
  readonly out?: string
  /** Its output where it isn't text: base64. */
  readonly bytes?: string
  readonly err?: string
  readonly code?: number
  /** The signal it ends by. */
  readonly signal?: 'TERM' | 'KILL'
  /** It printed more than Althar reads (only where no process runs). */
  readonly over?: true
  /** It never answers (only where no process runs). */
  readonly hangs?: true
  /** It couldn't start, and why (only where no process runs). */
  readonly unstarted?: { readonly message: string; readonly code: string | null }
}

export interface Case {
  readonly fn: string
  readonly args: ReadonlyArray<unknown>
  /** Git's answers, in the order it is asked; by its last argument where it is asked several things at once. */
  readonly said?: ReadonlyArray<Said> | Readonly<Record<string, Said>>
  /** Althar's own environment: what of git's, ssh's and the locale's it carries, and where it runs. */
  readonly env?: Readonly<Record<string, string>>
  /** What is on the disk, by its path under the case's folder. */
  readonly files?: Readonly<Record<string, string>>
  /** No git on the PATH. */
  readonly noGit?: true
}

/** What one command was started with, as the runner was asked for it. */
interface Asked {
  readonly args: ReadonlyArray<string>
  readonly max: number
  readonly first: boolean
  readonly network: boolean
  readonly base64: boolean
  readonly detached: boolean
}

/** What a case came to: the commands as the runner was asked for them, as they ran, how long each could take, and the answer. */
export interface Told {
  readonly asked: ReadonlyArray<Asked>
  readonly ran?: ReadonlyArray<unknown>
  readonly within: ReadonlyArray<number>
  readonly answer: unknown
}

/** The variables a command is compared by: git's, ssh's, the locale's and Git Credential Manager's. */
const OURS = /^(GIT_|SSH_|LC_|GCM_|LANG|FLATPAK_ID)/

/** The environment of a case that says nothing of its own: askers, a locale and settings of the person's to be held off. */
export const PERSONS: Readonly<Record<string, string>> = {
  GCM_INTERACTIVE: 'always',
  GIT_ASKPASS: '/usr/bin/ask',
  GIT_CONFIG_COUNT: '1',
  GIT_CONFIG_KEY_0: 'core.fsmonitor',
  GIT_CONFIG_VALUE_0: '/usr/bin/watch',
  GIT_SSH_COMMAND: 'ssh -i key',
  GIT_TERMINAL_PROMPT: '1',
  LC_ALL: 'hu_HU.UTF-8',
  SSH_ASKPASS: '/usr/bin/ask',
  SSH_ASKPASS_REQUIRE: 'force',
}

/** The disk of a case that says nothing of its own: a repository on `main` with an index. */
const REPOSITORY = {
  'repo/.git/HEAD': 'ref: refs/heads/main\n',
  'repo/.git/index': 'its index',
  'repo/.git/refs/heads/main': `${'a'.repeat(40)}\n`,
}

/** The `git` that writes down how it was started and answers as the case says: the one the Rust runs too. */
const RECORDER = readFileSync(new URL('../../../../../../apps/runtime/crates/git/tests/vectors/recorder.sh', import.meta.url), 'utf8')

const write = (path: string, text: string | Buffer) => {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, text)
}

/** What a command's start is answered with, where the case runs no process. */
type Answering = { next: (args: ReadonlyArray<string>) => Said; hanging: boolean; readonly asked: Array<Asked> }

const ended = (said: Said): Ended => ({
  code: said.unstarted !== undefined || said.over === true || said.signal !== undefined ? null : (said.code ?? 0),
  signal: said.over === true ? 'SIGTERM' : said.signal === undefined ? null : `SIG${said.signal}`,
  error: said.unstarted ?? null,
  stdout: said.out ?? '',
  stderr: said.err ?? '',
  over: said.over === true,
})

/** What was started and how it is answered, for the runner a test puts in the real one's place. */
const answering: Answering = { next: () => ({}), hanging: false, asked: [] }

/** Keeps how the runner was asked for a command. */
export const keepAsked = (command: Command) =>
  answering.asked.push({
    args: command.args,
    max: command.max,
    first: command.first === true,
    network: command.network === true,
    base64: command.base64 === true,
    detached: command.detached,
  })

/** The runner where no process runs: the case's next answer, at once. */
export const answered = (command: Command): Started => {
  keepAsked(command)
  const said = answering.next(command.args)
  answering.hanging = said.hangs === true
  return { result: said.hangs === true ? new Promise(() => {}) : Promise.resolve(ended(said)), stop: () => {} }
}

type Target = { readonly url: string; readonly header: string | null }
type Refs = ReadonlyArray<{ readonly from: string; readonly into: string }>

const nothing = Effect.map(() => null)
const orNull = Effect.map((value: string | undefined) => value ?? null)

/** Every function that runs git, or ssh, by name. Each takes a case's arguments, which are its own. */
export const FUNCTIONS: Readonly<Record<string, (...args: ReadonlyArray<never>) => Effect.Effect<unknown, unknown>>> = {
  git: (cwd: string, args: ReadonlyArray<string>) => git.git(cwd, ...args),
  foreground: (cwd: string, args: ReadonlyArray<string>) => Effect.provideService(git.git(cwd, ...args), Foreground, true),
  gitWithin: (timeout: number, cwd: string, args: ReadonlyArray<string>) => git.gitWithin(timeout, cwd, ...args),
  gitOutcome: (cwd: string, args: ReadonlyArray<string>) => git.gitOutcome(cwd, ...args),
  gitWith: (env: Record<string, string>, cwd: string, args: ReadonlyArray<string>) => git.gitWith(env, cwd, ...args),
  gitOutcomeWith: (env: Record<string, string>, cwd: string, args: ReadonlyArray<string>) => git.gitOutcomeWith(env, cwd, ...args),
  gitExactly: (cwd: string, args: ReadonlyArray<string>) => git.gitExactly(cwd, ...args),
  gitWithInput: (cwd: string, input: string, args: ReadonlyArray<string>) => git.gitWithInput(cwd, input, ...args),
  looking: (cwd: string, args: ReadonlyArray<string>) => git.looking(git.git(cwd, ...args)),
  untouched: (cwd: string, args: ReadonlyArray<string>) => git.untouched(cwd, git.git(cwd, ...args)),
  /** A command where a mender of the folder says whether it mended it: the command's answer, and the folders it was asked of. */
  mending: (cwd: string, within: string, mends: boolean, args: ReadonlyArray<string>) =>
    Effect.scoped(
      Effect.gen(function* () {
        const asked: Array<string> = []
        yield* git.mendingUnder(within, (at) => Effect.sync(() => (asked.push(at), mends)))
        const said = yield* Effect.orElseSucceed(git.git(cwd, ...args), () => null)
        return { said, asked }
      }),
    ),
  blobBase64: git.blobBase64,
  patchIdsOf: (cwd: string, commits: ReadonlyArray<string>) => Effect.map(git.patchIdsOf(cwd, commits), Object.fromEntries),
  repairWorktree: git.repairWorktree,
  ignoredAmong: git.ignoredAmong,
  treeOf: git.treeOf,
  workTreeOf: git.workTreeOf,
  sameWork: git.sameWork,
  commitTree: git.commitTree,
  commitRecord: git.commitRecord,
  signsCommits: git.signsCommits,
  recommit: git.recommit,
  gitSignInFor: git.gitSignInFor,
  remoteTip: git.remoteTip,
  askedRemoteTip: git.askedRemoteTip,
  remoteHasRefs: git.remoteHasRefs,
  fetchedInto: git.fetchedInto,
  fetchInto: git.fetchInto,
  fetchedRefs: (cwd: string, target: Target, refs: Refs) => nothing(git.fetchedRefs(cwd, target, refs)),
  remoteHeads: git.remoteHeads,
  branchOn: (cwd: string, target: Target, branch: string) =>
    Effect.map(git.branchOn(cwd, target, branch), (at) => (at === undefined ? 'unasked' : at === null ? 'not there' : { at })),
  fetchSpecs: git.fetchSpecs,
  topLevel: git.topLevel,
  commitOf: git.commitOf,
  commitsOf: git.commitsOf,
  startRepository: (path: string) => nothing(git.startRepository(path)),
  commitFirst: (path: string) => nothing(git.commitFirst(path)),
  cloneInto: git.cloneInto,
  branchExists: git.branchExists,
  currentBranch: (cwd: string) => orNull(git.currentBranch(cwd)),
  defaultBranch: git.defaultBranch,
  fetchBranch: git.fetchBranch,
  fetchRemote: git.fetchRemote,
  remoteUrls: git.remoteUrls,
  /** Where a task's branch goes, with what a host said of its origin, if anything. */
  branchRemoteIn: (cwd: string, base: string, target: ChangeTarget | null, said: { url: string; parent: Array<string> } | null) => {
    if (said !== null) tell(said.url, { path: said.parent }, 1)
    return git.branchRemoteIn(cwd, base, target)
  },
  namedRemotes: git.namedRemotes,
  addWorktree: git.addWorktree,
  addDetachedWorktree: git.addDetachedWorktree,
  restoreWorktree: git.restoreWorktree,
  restoreDetachedWorktree: git.restoreDetachedWorktree,
  trackedStatus: git.trackedStatus,
  addReadCopy: (repository: string, path: string, commit: string, refs: ReadonlyArray<readonly [string, string]>) =>
    nothing(git.addReadCopy(repository, path, commit, Object.fromEntries(refs))),
  changedFiles: git.changedFiles,
  untrackedFiles: git.untrackedFiles,
  uncommittedFiles: git.uncommittedFiles,
  isUnder: git.isUnder,
  inBranchOrItsRemote: git.inBranchOrItsRemote,
  countBetween: git.countBetween,
  logBetween: git.logBetween,
  commitsAhead: git.commitsAhead,
  onHead: git.onHead,
  pushTo: (cwd: string, target: Target, branch: string, commit: string, lease: string | null, onto: string) =>
    git.pushTo(cwd, target, branch, commit, lease ?? undefined, onto),
  remoteOf: git.remoteOf,
  remoteBranches: git.remoteBranches,
  sameWorkOn: content.sameWorkOn,
  madeOnto: content.madeOnto,
  madeAgainOn: content.madeAgainOn,
  sameTree: content.sameTree,
  committerIdentity: (path: string) => identity.committerIdentity(path),
  identityIn: (path: string) => identity.identityIn(path),
  sshHostName,
  /** A remote as it is reached, where Althar knows these hosts. */
  reachedRemote: (url: string, known: ReadonlyArray<string>) => reachedRemote(url, (host) => known.includes(host)),
} as Readonly<Record<string, (...args: ReadonlyArray<never>) => Effect.Effect<unknown, unknown>>>

/** A failure as a client and the log are told it. */
const failure = (failed: unknown) => {
  if (!(failed instanceof GitFailed)) throw failed instanceof Error ? failed : new Error(String(failed))
  const { _tag: _, ...fields } = failed
  // Which system a computer without git runs is this one's.
  const system = (value: string) => value.replaceAll(/"(linux|macos)"/g, '"<system>"')
  return {
    failed: JSON.parse(system(JSON.stringify(fields))) as unknown,
    message: failed.message,
    logged: gitFields(Cause.fail(failed)),
    code: JSON.parse(system(JSON.stringify(codeOf(failed)))) as unknown,
  }
}

const read = (at: string, name: string) => readFileSync(join(at, name), 'utf8')

/** What the recorder wrote down of each command, in the order they started; of ssh, not where it ran, which is where Althar does. */
const recorded = (stage: string) =>
  readdirSync(join(stage, 'ran'))
    .toSorted((a, b) => Number(a) - Number(b))
    .map((number) => {
      const at = join(stage, 'ran', number)
      const [program, ...args] = read(at, 'args').split('\0').slice(0, -1)
      const env = read(at, 'env')
        .split('\n')
        .filter((line) => OURS.test(line))
        .toSorted()
      return program === 'ssh' ? { program, args, env } : { program, args, env, cwd: read(at, 'cwd').trimEnd(), input: read(at, 'input') }
    })

/**
 * Runs a case in a folder of its own: with a git that records, or with its answers handed over, and what came of it, its folder
 * written `<root>` and a copy of an index's `<index>`.
 */
export const runCase = async (one: Case, how: 'recorded' | 'handed over'): Promise<Told> => {
  // Never in a long folder of the computer's own, as macOS' is, which could look like a secret in what is logged.
  const root = realpathSync(mkdtempSync('/tmp/althar-git-'))
  const before = { ...process.env }
  try {
    const stage = join(root, 'stage')
    for (const folder of ['stage/ran', 'home', 'tmp', 'repo']) mkdirSync(join(root, folder), { recursive: true })
    for (const [path, text] of Object.entries({ ...REPOSITORY, ...one.files })) write(join(root, path), text.replaceAll('<root>', root))
    const inPlace = <T>(value: T) => JSON.parse(JSON.stringify(value).replaceAll('<root>', root)) as T
    const said = inPlace(one.said ?? [])
    for (const program of one.noGit === true ? [] : ['git', 'ssh']) {
      write(join(stage, 'bin', program), RECORDER)
      chmodSync(join(stage, 'bin', program), 0o755)
    }
    for (const [name, answer] of Object.entries(said)) {
      const at = join(stage, 'said', Array.isArray(said) ? String(Number(name) + 1) : name.replaceAll(/[^A-Za-z0-9]/g, '_'))
      write(join(at, 'out'), answer.bytes === undefined ? (answer.out ?? '') : Buffer.from(answer.bytes, 'base64'))
      write(join(at, 'err'), answer.err ?? '')
      if (answer.code !== undefined) write(join(at, 'code'), String(answer.code))
      if (answer.signal !== undefined) write(join(at, 'signal'), answer.signal)
    }
    if (!Array.isArray(said)) write(join(stage, 'said', 'by-last'), '')
    for (const name of Object.keys(process.env)) if (OURS.test(name)) delete process.env[name]
    Object.assign(process.env, one.env ?? PERSONS, {
      ALTHAR_STAGE: stage,
      HOME: join(root, 'home'),
      TMPDIR: join(root, 'tmp'),
      PATH: one.noGit === true ? join(root, 'nowhere') : [join(stage, 'bin'), '/usr/bin', '/bin'].join(delimiter),
    })
    const waiting = Array.isArray(said) ? [...(said as ReadonlyArray<Said>)] : undefined
    const byLast = said as Readonly<Record<string, Said>>
    answering.next = (args) => (waiting === undefined ? byLast[args.at(-1) ?? ''] : waiting.shift()) ?? {}
    answering.hanging = false
    answering.asked.length = 0
    forgetTold()
    sshConfigSays(undefined)

    const within: Array<number> = []
    const clock = Effect.runSync(Clock.Clock)
    // No time goes by but where git never answers, whose time is then up at once.
    const timed: Clock.Clock = {
      currentTimeMillisUnsafe: () => 1_000_000,
      currentTimeMillis: Effect.succeed(1_000_000),
      currentTimeNanosUnsafe: () => clock.currentTimeNanosUnsafe(),
      currentTimeNanos: clock.currentTimeNanos,
      monotonicTimeNanosUnsafe: () => clock.monotonicTimeNanosUnsafe(),
      monotonicTimeNanos: clock.monotonicTimeNanos,
      sleep: (duration) =>
        Effect.suspend(() => {
          within.push(Duration.toMillis(duration))
          return answering.hanging ? Effect.sync(() => void (answering.hanging = false)) : Effect.never
        }),
    }
    const call = FUNCTIONS[one.fn]
    if (call === undefined) throw new Error(`No function is named ${one.fn}.`)
    const exit = await Effect.runPromiseExit(
      Effect.provideService(call(...(inPlace(one.args) as ReadonlyArray<never>)), Clock.Clock, timed),
    )
    const answer = Exit.isSuccess(exit)
      ? { ok: exit.value ?? null }
      : failure(Option.getOrElse(Cause.findErrorOption(exit.cause), () => Cause.squash(exit.cause)))
    const ran = how === 'recorded' ? recorded(stage) : undefined
    const asked = [...answering.asked]
    const sorted = <T>(list: ReadonlyArray<T>) =>
      Array.isArray(said) ? list : list.toSorted((a, b) => (JSON.stringify(a) < JSON.stringify(b) ? -1 : 1))
    if (one.fn === 'untouched' && existsSync(join(root, 'tmp')) && readdirSync(join(root, 'tmp')).length > 0)
      throw new Error('A copy of an index is left behind.')
    const told: Told = { asked: sorted(asked), ...(ran === undefined ? {} : { ran: sorted(ran) }), within, answer }
    return JSON.parse(
      JSON.stringify(told, (_, value: unknown) => (typeof value === 'string' ? wellFormed(value) : value))
        .replaceAll(root, '<root>')
        .replaceAll(/<root>\/tmp\/althar-index-\w+/g, '<index>'),
    ) as Told
  } finally {
    for (const name of Object.keys(process.env)) if (!(name in before)) delete process.env[name]
    Object.assign(process.env, before)
    rmSync(root, { recursive: true, force: true })
  }
}
