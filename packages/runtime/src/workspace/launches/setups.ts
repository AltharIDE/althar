import { existsSync } from 'node:fs'
import { basename, dirname, isAbsolute, join, normalize, sep } from 'node:path'

import { workerName, workerNameOf } from '@althar/contracts'
import { type ActorId, Ids, newId, type ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { type LaunchSpec, type Question, type QuestionAnswer, spawnOwned, withoutTrailingSlashes } from '@althar/provider-adapters'
import { bumpRevision } from '@althar/persistence-sqlite'
import { Cause, Context, Deferred, Duration, Effect, Exit, Fiber, Layer, Option, Scope } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { redact } from '../../store/artifacts/diagnostics'
import { RuntimeConfig } from '../../store/instance/config'
import { coordinatorFolderAt } from '../worktrees/coordinatorFolder'
import { Background } from '../../kit/background/background'
import { Instance } from '../../store/instance/instance'
import { clonePackages, copyInto } from './fromCheckout'
import { printedMore, uncoloured } from './leftRunning'
import { type Recorded, recordedOf } from './recordedSetup'
import { isStoppingSetup, settingUp } from './settingUp'
import { change, fact, timestamp } from '../../store/records/records'
import { composeEnvOf } from '../../kit/machine/machine'
import { installIn } from '../../kit/machine/runCommand'
import { tearsDown } from '../../policy/rules/rules'
import { ASIDE_BUILDS, becomeTask, buildsAs } from '../tasks/scratch'
import { addItem, updateItem } from '../../store/threads/threads'
import { Questions } from '../../policy/permissions/questions'
import { defineTool, POOL } from '../../store/tools/toolDefinition'
import { type ToolAccess, ToolServer } from '../../agents/tools/toolServer'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { taskWorker, type WorkerSetupOutcome } from '../../store/plans/workerExecution'
import type { WorkerSetupCommands } from '@althar/worker-protocol/agent-runs'

/*
 * A task's worktree set up by Althar itself, outside any agent's sandbox,
 * before its lead starts (ADR-023): the setup a lead recorded for its
 * repository, else the setup kept for it with set_run_command, else the
 * install its lockfile names, run whatever `node_modules` holds, which never
 * changes the lockfile.
 *
 * Nobody writes a setup. Where none is recorded, the lead is asked to get
 * its folder ready (its dependencies, what its tools download, the ignored
 * files it needs from the person's checkout, such as `.env`) and to record
 * what worked with record_setup: the files to copy and the commands, which
 * Althar keeps on the repository and replays in every later task's
 * worktree, copying the files and running the commands one after another,
 * each from the repository's folder, until one fails. Where the replay
 * fails, the lead starts all the same, told what failed, and records the
 * setup that works, which replaces the old one. The person reads it in the
 * project's settings, and can change it there.
 *
 * It starts as the worktree is made, and the lead's turns wait for it.
 * Never in a copy a task only reads, such as the pull request a review reads:
 * nothing of someone else's code runs there. Nor in an aside's, on Scratch
 * (docs/decisions/tasks.md, "Asides"): an aside never installs or builds,
 * and is set up only once it is made a task.
 * It runs once per worktree: how it went is kept on the folder, so a lead
 * that resumes doesn't set it up again, and a worktree made again (a reopened
 * task's whose folder went) is. It runs in the person's login shell, so it
 * finds their tools as their terminal would, as Althar's own process (purpose
 * `setup`) in a process group of its own, for ten minutes at most. The task's
 * thread shows it as it goes, and the end of what it printed if it failed;
 * the lead is told how it went. A setup that fails never holds the task up:
 * the lead starts all the same, told what failed.
 *
 * The lead can have it run again, as it ran then, with install_dependencies:
 * where its sandbox refuses an install (a lock in `.git`, the package
 * manager's cache), or something it changed needs installing. Only the setup
 * runs, never a command the lead names, and it is kept on the folder as
 * the first was.
 */

/** How a worktree's setup went, as its folder keeps it. */
export interface SetUp {
  /** When it ended. */
  readonly at: string
  /** What ran; null for nothing to run. */
  readonly command: string | null
  /** Its exit code, 0 for done; null where it didn't end by itself, or couldn't start. */
  readonly code: number | null
  /** It ran out of time, and was stopped. */
  readonly timedOut: boolean
  /** What it copied and the end of what it printed; null for nothing. */
  readonly last: string | null
  /** The files a recorded setup copies that it couldn't; absent for none. */
  readonly missing?: ReadonlyArray<string>
  /**
   * It is under way, or was cut short, as Althar or it was stopped; or what it did is being undone (teardowns.ts). So the
   * folder is set up again when next wanted, and torn down as it goes, for what was started. Absent once it ended.
   */
  readonly unfinished?: true
}

/** How a folder was set up, as it keeps it; null where it isn't yet, or not whole. */
export const setUpOf = (kept: string | null): SetUp | null => {
  if (kept === null) return null
  const setUp = JSON.parse(kept) as SetUp
  return setUp.unfinished === true ? null : setUp
}

/** How a recorded setup's commands run as one line: each on its own, in order, stopping at the first that fails. */
export const lineOf = (commands: ReadonlyArray<string>, platform: NodeJS.Platform): string =>
  platform === 'win32'
    ? commands.map((command) => `(${command})`).join(' && ')
    : commands.map((command) => `(\n${command}\n) || exit $?`).join('\n')

/** What a recorded setup shows as what ran: its commands, a line each, or the files it copies where it runs none. */
export const shownOf = (recorded: Pick<Recorded, 'copy' | 'commands'>): string =>
  recorded.commands.length > 0 ? recorded.commands.join('\n') : `Copy ${recorded.copy.join(', ')}`

/** A path a setup copies: from the repository's root, inside it, and never in its `.git`. */
export const copyablePath = (path: string): string | null => {
  const tidy = withoutTrailingSlashes(normalize(path.trim()).replaceAll('\\', '/'))
  if (tidy === '' || tidy === '.' || isAbsolute(tidy) || /^[a-z]:/i.test(tidy)) return null
  const parts = tidy.split('/')
  return parts.includes('..') || parts[0] === '.git' ? null : tidy
}

/** A setup failed: something ran, and didn't end with 0, or a file it copies couldn't be. */
export const failedSetUp = (setUp: SetUp) => setUp.command !== null && (setUp.code !== 0 || (setUp.missing?.length ?? 0) > 0)

/** At most how many commands a recorded setup runs, and how long each may be. */
const MOST_COMMANDS = 20
const LONGEST_COMMAND = 2_000

/** A setup as Althar keeps it: the files it copies, the commands that get a folder ready, and those that undo them. */
export interface Tidy {
  readonly copy: ReadonlyArray<string>
  readonly commands: ReadonlyArray<string>
  readonly teardown: ReadonlyArray<string>
}

/** Lines as given, each trimmed, blank ones dropped. */
const linesIn = (given: ReadonlyArray<string>) => given.map((one) => one.trim()).filter((one) => one !== '')

/**
 * A setup as a lead or the person gave it, tidied: its commands and its
 * teardown without blank lines, its files from the repository's root, once
 * each; or, where it can't be kept, why, in words for whoever gave it. A
 * teardown runs with nobody asked as a folder goes, so it undoes only what is
 * on this computer: one that tears down, deletes or publishes what reaches
 * past it, which always asks (policy/rules/rules.ts), is refused.
 */
export const setupOf = (given: {
  readonly copy: ReadonlyArray<string>
  readonly commands: ReadonlyArray<string>
  readonly teardown?: ReadonlyArray<string>
}): Tidy | { readonly refused: string } => {
  const commands = linesIn(given.commands)
  const teardown = linesIn(given.teardown ?? [])
  const named = linesIn(given.copy)
  const outside = named.filter((one) => copyablePath(one) === null)
  if (outside.length > 0)
    return { refused: `Name each file to copy from the repository's root, inside it and not in .git: ${outside.join(', ')}.` }
  for (const lines of [commands, teardown])
    if (lines.length > MOST_COMMANDS || lines.some((one) => one.length > LONGEST_COMMAND))
      return {
        refused: `Give at most ${MOST_COMMANDS} commands, each under ${LONGEST_COMMAND} characters: put a longer one in a script of the repository's.`,
      }
  const reaching = teardown.filter(tearsDown)
  if (reaching.length > 0)
    return {
      refused: `A teardown undoes only what the setup made on this computer, as it runs with nobody asked; tearing down, deleting or publishing what reaches past it always asks: ${reaching.join('; ')}.`,
    }
  return { copy: [...new Set(named.map(copyablePath).filter((one) => one !== null))], commands, teardown }
}

/** A tool's input as an object, whatever it was given: its fields are read as leniently as a lead sends them. */
const recordOf = (input: unknown): Readonly<Record<string, unknown>> =>
  typeof input === 'object' && input !== null ? (input as Readonly<Record<string, unknown>>) : {}

/** The words in a list a tool was given, whatever else is in it, or none where it isn't a list. */
const stringsIn = (value: unknown): ReadonlyArray<string> =>
  Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : []

/** The repository a tool's input names, where it names one by a word. */
const namedIn = (input: unknown): string | undefined => {
  const { repository } = recordOf(input)
  return typeof repository === 'string' && repository.trim() !== '' ? repository : undefined
}

/** How long a setup may run, unless a test says otherwise. */
const WITHIN = Duration.minutes(10)
/** How many of the last lines a failed setup printed are kept, and at most how much of them. */
const LAST_LINES = 20
const LAST_CHARACTERS = 4_000

/** Shells a line can be given to as it is, with a login shell's flags. */
const POSIX = new Set(['sh', 'bash', 'zsh', 'dash', 'ksh'])

/**
 * How a line runs in the person's login shell, interactive, so it reads what
 * puts their tools on their PATH (Homebrew's, Bun's, nvm's) as a terminal
 * would, with nothing to read from the person, and what it writes to stderr
 * in the same stream as the rest. The line runs in a subshell of its own, so
 * an `exit` in it ends only that, and a login shell doesn't say "logout". Its
 * jobs aren't controlled: a bash as old as a Mac's own does so of an
 * interactive one even with no terminal, and puts the line in a process group
 * of its own, which stopping the shell's wouldn't reach. A shell that isn't a
 * POSIX one, such as fish, gives way to zsh on a Mac, else sh. On Windows, cmd.
 */
export const shellFor = (line: string, platform: NodeJS.Platform, shell: string | undefined): LaunchSpec => {
  if (platform === 'win32') return { command: 'cmd.exe', args: ['/d', '/s', '/c', `"(${line}) 2>&1"`], verbatim: true }
  const own = shell !== undefined && isAbsolute(shell) && POSIX.has(basename(shell)) ? shell : undefined
  return { command: own ?? (platform === 'darwin' ? '/bin/zsh' : '/bin/sh'), args: ['-i', '-l', '-c', `exec 2>&1\nset +m\n(\n${line}\n)`] }
}

/** The last lines of what a command printed, without its colours or the lines a progress bar rewrote, nor what looks like a credential. */
export const lastLinesOf = (printed: string) => {
  // Taken out before it is cut, so none is left half there at a cut.
  const lines = redact(uncoloured(printed))
    .split(/\r?\n/)
    .map((line) => line.split('\r').at(-1) ?? '')
    .map((line) => line.trimEnd())
  while (lines.length > 0 && lines.at(-1) === '') lines.pop()
  const last = lines.slice(-LAST_LINES).join('\n')
  return last.length > LAST_CHARACTERS ? `…${last.slice(-LAST_CHARACTERS)}` : last
}

/**
 * Runs a line in a folder, in the person's login shell (`shellFor`), told `env` beside what it inherits, recorded as
 * Althar's own process (purpose `setup`, as a teardown's is too) in a process group of its own, until it ends or
 * `within` is up: then it is stopped. How it ended, and the end of what it printed, both streams; that only where it
 * failed as `last`. Interrupted, it is stopped too: said on record then where `stopped` says it alone was, not Althar, whose
 * next launch says it.
 */
export const runLine = (input: {
  readonly projectId: ProjectId
  readonly folder: string
  readonly line: string
  readonly within: Duration.Duration
  readonly shell: string | undefined
  readonly env?: Readonly<Record<string, string>>
  readonly stopped?: () => boolean
}) => Effect.flatMap(newId(Ids.process), (id) => Effect.onInterrupt(running(input, id), () => killed(id, input.stopped)))

/** Says on record a line's process was killed, where it alone was stopped, before its end was known. */
const killed = (id: string, stopped: (() => boolean) | undefined) =>
  Effect.gen(function* () {
    if (stopped?.() !== true) return
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ id: string }>`SELECT id FROM processes WHERE id = ${id} AND ended_at IS NULL`
    if (row !== undefined) yield* change('processes', id, { state: 'killed', endedAt: yield* timestamp })
  }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not say a setup was stopped', cause)))

const running = (input: Parameters<typeof runLine>[0], id: string) =>
  Effect.scoped(
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const { projectId, folder, within } = input
      const spec = { ...shellFor(input.line, process.platform, input.shell), ...(input.env === undefined ? {} : { env: input.env }) }
      // Recorded before it is spawned, so a crash in between leaves a trace to reconcile.
      yield* sql`INSERT INTO processes ${sql.insert({
        id,
        projectId,
        deviceId: instance.deviceId,
        runtimeInstanceId: instance.id,
        purpose: 'setup',
        executable: spec.command,
        argsRedacted: JSON.stringify(spec.args.map(redact)),
        controllerGeneration: 1,
        state: 'launching',
        launchedAt: yield* timestamp,
      })}`
      // A worktree's setup is agents' work, an install or a build: in the background, as its lead runs (process.ts).
      const spawned = yield* Effect.exit(spawnOwned(spec, folder, { background: true }))
      if (Exit.isFailure(spawned)) {
        yield* change('processes', id, { state: 'unknown', endedAt: yield* timestamp })
        const reason = Option.match(Cause.findErrorOption(spawned.cause), {
          onNone: () => Cause.pretty(spawned.cause),
          onSome: (error) => error.reason,
        })
        const last = `Althar couldn't start it: ${reason}`
        return { code: null, timedOut: false, started: false, last, printed: last }
      }
      const owned = spawned.value
      yield* change('processes', id, {
        pid: owned.pid,
        processGroupId: owned.pid,
        osStartedAt: owned.osStartedAt ?? null,
        environmentDigest: owned.environmentDigest,
        state: 'running',
      })
      // Nothing in it waits on the person: what it would read ends at once.
      yield* Effect.promise(() => owned.stdin.close().catch(() => undefined))
      // What it prints is read as it comes, so it never waits on a full pipe.
      let printed = ''
      const reading = yield* Effect.forkScoped(
        Effect.promise(async () => {
          const reader = owned.stdout.getReader()
          const decoder = new TextDecoder()
          for (;;) {
            const { done, value } = await reader.read().catch(() => ({ done: true, value: undefined }))
            if (done || value === undefined) return
            printed = printedMore(printed, decoder.decode(value, { stream: true }))
          }
        }),
      )
      const exit = yield* Deferred.await(owned.exited).pipe(Effect.timeoutOption(within))
      // Ended, what it printed last is read before it is kept; something it left holding the pipe isn't waited on.
      if (Option.isSome(exit)) yield* Fiber.await(reading).pipe(Effect.timeoutOption(Duration.seconds(2)))
      const at = yield* timestamp
      yield* change(
        'processes',
        id,
        Option.isSome(exit)
          ? { state: 'exited', exitCode: exit.value.code, signal: exit.value.signal, endedAt: at }
          : { state: 'killed', endedAt: at },
      )
      const code = Option.isSome(exit) ? exit.value.code : null
      // What the line printed, both streams; what the shell said on its own before it, such as an interactive sh's
      // "no job control", isn't the setup's. Kept only where it failed; the lead that asked for it reads it either way.
      const last = lastLinesOf(printed)
      return { code, timedOut: Option.isNone(exit), started: true, last: code === 0 || last === '' ? null : last, printed: last }
    }),
  )

/** What a setup's item in the thread says: the repository, what runs, what it took from the checkout, and how it ended. */
interface Shown {
  readonly repository: string
  readonly command: string
  readonly kept: boolean
  readonly startedAt: string
  /** What it cloned from the person's checkout before it ran, and what it copied byte by byte; absent for none. */
  readonly cloned?: ReadonlyArray<string>
  readonly copied?: ReadonlyArray<string>
  readonly ended: {
    readonly at: string
    readonly code: number | null
    readonly timedOut: boolean
    /** Althar quit as it ran. */
    readonly stopped: boolean
    readonly last: string | null
    readonly missing?: ReadonlyArray<string>
  } | null
}

/** A worktree still to set up, with where its task's thread is. */
interface Unset {
  readonly id: string
  readonly projectId: ProjectId
  readonly threadId: string
  readonly worktree: string
  readonly within: string | null
  readonly name: string
  readonly kept: string | null
  /** The setup a lead recorded for its repository, as its column keeps it. */
  readonly recorded: string | null
  /** The person's checkout of it on this computer, which a recorded setup copies from and its installed packages are cloned from. */
  readonly checkout: string | null
}

interface WorkerSetupPlan {
  readonly spec?: WorkerSetupCommands
  /** What undoes what it starts outside the folder, run on the worker just before the folder goes (ADR-023): none where none is recorded. */
  readonly teardown?: WorkerSetupCommands
  /** Said as its folder opens there, its setup with it: its item in the thread, under way. None where nothing runs. */
  readonly begin?: Effect.Effect<void>
  readonly record: (result: WorkerSetupOutcome | undefined) => Effect.Effect<void>
  /** Its folder didn't open after all, as when a stop cut its start short: its item says it stopped. */
  readonly unfinished?: Effect.Effect<void>
}

type Store = SqlClient.SqlClient | Ledger | SecureRandom.SecureRandom | Instance | RuntimeConfig

/** A worktree of the task's, set up already or not, to set up again. */
interface Again extends Unset {
  readonly bindingSlug: string
  readonly bindingId: string
  /** The setup a lead recorded on a worker, which every worker runs in its place (ADR-103); none until one is. */
  readonly worker?: string | null
  /** A Local task's folder: the person's own checkout, set up again only when its lead asks, with nothing kept of it. */
  readonly local?: number
}

export class Setups extends Context.Service<
  Setups,
  {
    /**
     * Sets up each of the task's worktrees that isn't yet, without waiting: as they are made, or as an aside becomes a task. An
     * aside's copy, on Scratch, is never set up.
     */
    begin(taskId: string): Effect.Effect<void>
    /**
     * Waits until each of the task's worktrees is set up, setting up any that
     * isn't yet: before its lead's first turn. Never fails; one that doesn't
     * set up says so in the thread, and to the lead. An aside's copy, on
     * Scratch, is never set up: an aside answers from what it reads.
     */
    ready(taskId: string): Effect.Effect<void>
    /** What the task's lead is told of how its worktrees were set up; null where nothing ran. */
    told(taskId: string): Effect.Effect<string | null>
    workerPlan(taskId: string, folderId: string): Effect.Effect<WorkerSetupPlan | undefined, unknown>
  }
>()('@althar/runtime/Setups') {
  static readonly layer: Layer.Layer<Setups, never, Store | ToolServer | Questions> = Layer.effect(
    Setups,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const questions = yield* Questions
      const background = yield* Background
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      const instance = yield* Instance
      const options = (yield* RuntimeConfig).setups ?? {}
      const within = options.within ?? WITHIN
      // Every setup runs in this scope: closed, as Althar stops, each one's process group is stopped.
      const setupsScope = yield* Scope.fork(yield* Effect.scope, 'sequential')

      // A setup an earlier launch left going was stopped with it: its item says so, and its worktree is set up again when next wanted.
      yield* provide(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const open = yield* sql<{ id: string; projectId: ProjectId; content: string }>`
            SELECT id, project_id, content FROM thread_items WHERE kind = 'setup' AND json_extract(content, '$.ended') IS NULL`
          const at = yield* timestamp
          for (const item of open)
            yield* updateItem(item.projectId, item.id, 'setup', {
              ...(JSON.parse(item.content) as Record<string, unknown>),
              ended: { at, code: null, timedOut: false, stopped: true, last: null },
            })
        }),
      ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not close the setups of an earlier launch', cause)))

      /** Keeps how a worktree's setup went on its folder, as a fact of its own. */
      const kept = (unset: Unset, setUp: SetUp) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const revision = yield* change('folders', unset.id, { setup: JSON.stringify(setUp) })
              yield* fact({
                projectId: unset.projectId,
                aggregateType: 'folder',
                aggregateId: unset.id,
                revision,
                type: 'folder.set_up',
                payload: { command: setUp.command, code: setUp.code, timedOut: setUp.timedOut },
                actorId: instance.systemId,
              })
            }),
          )
        })

      /** Runs a setup in a folder, recorded as Althar's own process, until it ends or its time is up. */
      const run = (unset: Unset, folder: string, command: string, env: Readonly<Record<string, string>> = {}) =>
        runLine({
          projectId: unset.projectId,
          folder,
          line: command,
          within,
          shell: options.shell ?? process.env.SHELL,
          env,
          stopped: () => isStoppingSetup(unset.id),
        })

      /** Says on a worktree's folder that its setup began: cut short, it is set up again, and torn down for what it started. */
      const begun = (unset: Unset, at: string, command: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const setup: SetUp = { at, command, code: null, timedOut: false, last: null, unfinished: true }
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const revision = yield* change('folders', unset.id, { setup: JSON.stringify(setup) })
              yield* fact({
                projectId: unset.projectId,
                aggregateType: 'folder',
                aggregateId: unset.id,
                revision,
                type: 'folder.setting_up',
                payload: { command },
                actorId: instance.systemId,
              })
            }),
          )
        })

      /** What `setUp` does once its item is in the thread. */
      const settingItUp = (doing: {
        readonly unset: Unset
        readonly record: boolean
        readonly folder: string
        readonly recorded: Recorded | null
        readonly command: string
        readonly item: string
        /** What its item shows, as it goes. */
        showing: Shown
      }) =>
        Effect.gen(function* () {
          const { unset, record, folder, recorded, command, item } = doing
          const files =
            recorded === null
              ? { said: [], cloned: [], copied: [], missing: [] }
              : yield* copyInto(unset.checkout, unset.worktree, recorded.copy)
          const { missing } = files
          // Before what installs, the checkout's packages where its lockfile is the same, for the install to find and check:
          // the lockfile's install, or a recorded setup's commands. Not a line kept for runs, which skips its install where
          // `node_modules` is there, so nothing would check them.
          const packages = (recorded === null ? unset.kept === null : recorded.commands.length > 0)
            ? yield* clonePackages(unset.checkout, unset.worktree, folder)
            : { said: [], cloned: [] }
          const copies = [...files.said, ...packages.said]
          // The thread says what it cloned and copied as soon as it has, before the install, so a slow one says why.
          const cloned = [...files.cloned, ...packages.cloned]
          const taken: Shown = {
            ...doing.showing,
            ...(cloned.length === 0 ? {} : { cloned }),
            ...(files.copied.length === 0 ? {} : { copied: files.copied }),
          }
          doing.showing = taken
          if (cloned.length > 0 || files.copied.length > 0) yield* updateItem(unset.projectId, item, 'setup', taken)
          const { printed: output, ...ran } =
            recorded !== null && recorded.commands.length === 0
              ? { code: 0, timedOut: false, last: null, printed: '' }
              : yield* run(
                  unset,
                  folder,
                  recorded === null ? command : lineOf(recorded.commands, process.platform),
                  // A task's own folder names its stack, as its runs and agents have it; the coordinator's copies and the
                  // person's checkout keep Compose's own name.
                  record ? composeEnvOf(dirname(unset.worktree)) : {},
                )
          const printed = [...copies, ...(output === '' ? [] : [output])].join('\n')
          // What it copied, then the end of what it printed, kept either way: the thread shows it folded.
          const last = printed === '' ? null : printed
          const done: SetUp = { at: yield* timestamp, command, ...ran, last, ...(missing.length === 0 ? {} : { missing }) }
          if (record) yield* kept(unset, done)
          yield* updateItem(unset.projectId, item, 'setup', {
            ...taken,
            ended: {
              at: done.at,
              code: done.code,
              timedOut: done.timedOut,
              stopped: false,
              last: done.last,
              ...(missing.length === 0 ? {} : { missing }),
            },
          } satisfies Shown)
          return { setUp: done, printed }
        })

      /**
       * Sets up a worktree that isn't yet: its item in the thread first, then the setup, kept, then the item saying how it
       * ended. A copy of the coordinator's has no worktree's record to keep it in (`record` false): its copies are made again
       * for each of its turns. Stopped as the folder goes, its item says so.
       */
      const setUp = (unset: Unset, record = true) =>
        Effect.gen(function* () {
          const folder = unset.within === null ? unset.worktree : join(unset.worktree, unset.within)
          const recorded = recordedOf(unset.recorded)
          // The install itself, not one that skips a `node_modules` there already: one an install cut short left isn't set up.
          // A recorded setup with nothing in it says the repository needs nothing.
          const command =
            recorded !== null
              ? recorded.commands.length === 0 && recorded.copy.length === 0
                ? null
                : shownOf(recorded)
              : (unset.kept ?? installIn(folder, unset.worktree))
          if (command === null) {
            if (record) yield* kept(unset, { at: yield* timestamp, command: null, code: null, timedOut: false, last: null })
            return undefined
          }
          // A recorded setup installs what the repository needs, as the lockfile's would: the card says so, as for that.
          const shown: Shown = {
            repository: unset.name,
            command,
            kept: recorded === null && unset.kept !== null,
            startedAt: yield* timestamp,
            ended: null,
          }
          if (record) yield* begun(unset, shown.startedAt, command)
          const item = yield* addItem({ projectId: unset.projectId, threadId: unset.threadId }, 'setup', shown)
          const doing = { unset, record, folder, recorded, command, item, showing: shown }
          return yield* settingItUp(doing).pipe(
            // Althar stopping, the next launch says so.
            Effect.onInterrupt(() =>
              isStoppingSetup(unset.id)
                ? Effect.gen(function* () {
                    const ended = { at: yield* timestamp, code: null, timedOut: false, stopped: true, last: null }
                    yield* updateItem(unset.projectId, item, 'setup', { ...doing.showing, ended } satisfies Shown)
                  }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not say a setup was stopped', cause)))
                : Effect.void,
            ),
          )
        })

      // One setup of a worktree at a time: a second asking waits for the first, then finds it set up. What isn't set up is read
      // once it is its turn.
      const settle = (folderId: string) =>
        settingUp(
          folderId,
          provide(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              // Not for an abandoned task, but one whose folder came back once it was removed (ADR-056); nor one whose project was removed.
              const [unset] = yield* sql<Unset & { readonly setup: string | null }>`
                  SELECT w.id, w.project_id, w.setup, t.id AS thread_id, w.path AS worktree, b.folder AS within, b.display_name AS name,
                    b.run_setup AS kept, b.recorded_setup AS recorded,
                    (SELECT l.path FROM repository_locations l WHERE l.binding_id = b.id AND l.device_id = ${instance.deviceId}) AS checkout
                  FROM folders w
                  JOIN repository_bindings b ON b.id = w.binding_id
                  JOIN tasks k ON k.id = w.task_id AND (k.state <> 'abandoned' OR w.cleaned_at IS NOT NULL)
                  JOIN projects p ON p.id = w.project_id AND p.archived_at IS NULL
                  JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
                  WHERE w.id = ${folderId} AND w.state = 'ready' AND (w.access = 'write' OR w.trust = 'full') AND w.kind IS NULL`
              if (unset !== undefined && setUpOf(unset.setup) === null) yield* setUp(unset)
            }),
          ),
        ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not set up a task’s worktree', cause)))

      const ready = (taskId: string) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            if ((yield* taskWorker(taskId)) !== null) return
            // An aside's copy, on Scratch, is never set up (docs/decisions/tasks.md, "Asides"): it never installs, builds or runs
            // the setup before it answers, nor after. Made a task, by the person or its lead's work, it is set up as any task's.
            const folders = yield* sql<{ id: string; setup: string | null }>`
              SELECT w.id, w.setup FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
              WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.state = 'ready' AND (w.access = 'write' OR w.trust = 'full') AND w.kind IS NULL
                AND coalesce((SELECT k.shelf FROM tasks k WHERE k.id = w.task_id), '') <> 'scratch'
              ORDER BY b.created_at, b.rowid`
            const unset = folders.filter((folder) => setUpOf(folder.setup) === null)
            // Each in a fiber of Althar's own, side by side: a lead that stops waiting doesn't stop its worktree's setup.
            const fibers = yield* Effect.forEach(unset, (folder) => background.fork('Setups.settle', settle(folder.id), setupsScope))
            yield* Effect.forEach(fibers, Fiber.await, { discard: true })
          }),
        ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not set up a task’s worktrees', cause)))

      const told = (taskId: string) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const rows = (yield* sql<{
              name: string
              projectId: string
              setup: string
              recorded: string | null
              worker: string | null
              checkout: string | null
            }>`
              SELECT b.display_name AS name, w.project_id, w.setup, b.recorded_setup AS recorded, b.worker_setup AS worker,
                (SELECT l.path FROM repository_locations l WHERE l.binding_id = b.id AND l.device_id = ${instance.deviceId}) AS checkout
              FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
              WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.state = 'ready' AND (w.access = 'write' OR w.trust = 'full') AND w.kind IS NULL
                AND w.setup IS NOT NULL
              ORDER BY b.created_at, b.rowid`).flatMap((row) => {
              const setUp = setUpOf(row.setup)
              return setUp === null ? [] : [{ ...row, setUp }]
            })
            if (rows.length === 0) return null
            // On a worker, its setup ran there: what its lead fixes, it fixes there and records for every worker.
            const workerId = yield* taskWorker(taskId)
            const config = yield* RuntimeConfig
            const listed =
              workerId === null ? undefined : config.workers?.list(rows[0]?.projectId ?? '').find((one) => one.workerId === workerId)
            const worker = workerId === null ? undefined : listed === undefined ? workerNameOf(workerId) : workerName(listed)
            return toldOf(
              rows.map((row) => ({
                name: row.name,
                setUp: row.setUp,
                recorded: worker === undefined ? recordedOf(row.recorded) !== null : recordedOf(row.worker ?? row.recorded) !== null,
                byPerson: worker === undefined && recordedOf(row.recorded)?.taskId === null,
                checkout: row.checkout,
                ...(worker === undefined ? {} : { worker }),
              })),
              rows.length > 1,
            )
          }),
        ).pipe(Effect.orElseSucceed(() => null))

      /* ---- What the lead can do about it ---- */

      /** The task's worktrees here a lead can set up again, the one named alone; set up already or not. */
      const againOf = (taskId: string, named: string | undefined) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const all = yield* sql<Again>`
            SELECT w.id, w.project_id, t.id AS thread_id, w.path AS worktree, b.folder AS within, b.display_name AS name,
              b.run_setup AS kept, b.recorded_setup AS recorded, b.worker_setup AS worker, b.slug AS binding_slug, b.id AS binding_id,
              (SELECT l.path FROM repository_locations l WHERE l.binding_id = b.id AND l.device_id = ${instance.deviceId}) AS checkout,
              w.kind IS 'checkout' AS local
            FROM folders w
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
            WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.state = 'ready' AND w.access = 'write'
              AND (w.kind IS NULL OR w.kind = 'checkout')
            ORDER BY b.created_at, b.rowid`
          if (named === undefined) return all
          const wanted = named.trim().toLowerCase()
          const found = all.filter((one) => one.name.toLowerCase() === wanted || one.bindingSlug === wanted)
          if (found.length === 0)
            return yield* new ToolRefused({
              message: `This task has no worktree of a repository called ${named}. Its repositories: ${all.map((one) => one.name).join(', ') || 'none'}.`,
            })
          return found
        })

      /**
       * The coordinator's copies of the project's repositories (ADR-058), to set up as a worktree is (ADR-097: it installs,
       * builds and runs tests in them). Where its folder keeps them; the copies themselves are made for each of its turns.
       */
      const copiesOf = (access: ToolAccess, named: string | undefined) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const config = yield* RuntimeConfig
          const [project] = yield* sql<{ slug: string }>`SELECT slug FROM projects WHERE id = ${access.projectId}`
          if (project === undefined) return []
          const folder = coordinatorFolderAt(config.worktreeRoot, project.slug)
          const all = (yield* sql<Omit<Again, 'worktree' | 'threadId' | 'projectId'>>`
            SELECT b.id, b.folder AS within, b.display_name AS name, b.run_setup AS kept, b.recorded_setup AS recorded,
              b.slug AS binding_slug, b.id AS binding_id,
              (SELECT l.path FROM repository_locations l WHERE l.binding_id = b.id AND l.device_id = ${instance.deviceId}) AS checkout
            FROM repository_bindings b WHERE b.project_id = ${access.projectId} AND b.detached_at IS NULL
            ORDER BY b.created_at, b.rowid`).map((one): Again => ({
            ...one,
            projectId: access.projectId as ProjectId,
            threadId: access.threadId,
            worktree: join(folder, one.bindingSlug),
          }))
          if (named === undefined) return all
          const wanted = named.trim().toLowerCase()
          const found = all.filter((one) => one.name.toLowerCase() === wanted || one.bindingSlug === wanted)
          if (found.length === 0)
            return yield* new ToolRefused({
              message: `The project has no repository called ${named}. Its repositories: ${all.map((one) => one.name).join(', ') || 'none'}.`,
            })
          return found
        })

      /** Keeps a repository's setup, replacing what was recorded (the person's own edit only where `replacing` is exactly what the person was shown and answered about); the project changes with it, so its settings read it again. */
      const record = (
        projectId: ProjectId,
        bindingId: string,
        name: string,
        recorded: Recorded,
        actorId: ActorId,
        replacing: string | null,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql.withTransaction(
            Effect.gen(function* () {
              // One statement decides and writes, so an edit the person saved meanwhile is never replaced without their agreement.
              const written = yield* sql<{
                id: string
              }>`UPDATE repository_bindings SET recorded_setup = ${JSON.stringify(recorded)}
                WHERE id = ${bindingId}
                  AND (recorded_setup = ${replacing} OR recorded_setup IS NULL OR json_extract(recorded_setup, '$.taskId') IS NOT NULL)
                RETURNING id`
              if (written.length === 0) return false
              const [project] = yield* sql<{ revision: number }>`SELECT revision FROM projects WHERE id = ${projectId}`
              const revision = yield* bumpRevision('projects', projectId, project?.revision ?? 1)
              yield* fact({
                projectId,
                aggregateType: 'project',
                aggregateId: projectId,
                revision,
                type: 'project.setup_recorded',
                payload: { repository: name, copy: recorded.copy, commands: recorded.commands, teardown: recorded.teardown ?? [] },
                actorId,
              })
              return true
            }),
          )
        })

      /**
       * Keeps a repository's setup for its workers, as a lead recorded it on one (ADR-103): every worker runs it in place of
       * the repository's own. The person's own setup on the workspace is never touched by it.
       */
      const recordForWorkers = (projectId: ProjectId, bindingId: string, name: string, recorded: Recorded, actorId: ActorId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql.withTransaction(
            Effect.gen(function* () {
              yield* sql`UPDATE repository_bindings SET worker_setup = ${JSON.stringify(recorded)} WHERE id = ${bindingId}`
              const [project] = yield* sql<{ revision: number }>`SELECT revision FROM projects WHERE id = ${projectId}`
              const revision = yield* bumpRevision('projects', projectId, project?.revision ?? 1)
              yield* fact({
                projectId,
                aggregateType: 'project',
                aggregateId: projectId,
                revision,
                type: 'project.worker_setup_recorded',
                payload: { repository: name, commands: recorded.commands, teardown: recorded.teardown ?? [] },
                actorId,
              })
              return true
            }),
          )
        })

      /** How a setup the lead asked for went, in words for it, with the end of what it printed either way. */
      const saidOf = (
        name: string,
        several: boolean,
        ran: { readonly setUp: SetUp; readonly printed: string } | undefined,
        folder = 'worktree',
      ) => {
        const where = several ? `${name}'s ${folder}` : `the ${folder}`
        if (ran === undefined || ran.setUp.command === null)
          return `${several ? name : 'The repository'} has no setup recorded, and nothing Althar can tell to install: there is no lockfile or manifest it knows.${folder === 'checkout' ? '' : ' If it needs one, get the folder ready yourself and record what worked with record_setup.'}`
        const { setUp, printed } = ran
        const ended = failedSetUp(setUp) ? howItFailed(setUp) : 'it went through'
        return [
          `Althar ran \`${setUp.command}\` in ${where}, outside your sandbox, and ${ended}.`,
          ...(printed === '' ? [] : [`The end of what it printed:\n\`\`\`\n${printed}\n\`\`\``]),
        ].join(' ')
      }

      const installTool = defineTool({
        name: 'install_dependencies',
        // Installing in one's own folder is in the shared set (ADR-097).
        roles: POOL,
        inHelper: true,
        description:
          "Runs the project's setup again in your folder, outside your sandbox, as Althar ran it when the folder was made: the setup kept for the repository (set_run_command keeps it), else the install its lockfile names, which never changes the lockfile. A task's lead sets up its worktree; the coordinator its copies of the project's repositories, to build or run tests there (they are made again for each of its turns). Use it where an install fails in your sandbox (a lock in .git, the package manager's cache or its temporary folders), or once what you changed needs installing, such as a dependency added to package.json with its lockfile. It runs only that setup, never a command you give, for ten minutes at most, and returns once it ends, with how it went and the end of what it printed; your thread shows it too. In a project of several repositories, repository names the one; without, each is set up.",
        input: { type: 'object', properties: { repository: { type: 'string' } } },
        // Whatever else it is given: a repository is named only by a word.
        decode: (input) => Effect.succeed(namedIn(input)),
        failed: 'Althar could not run the setup',
        call: (named, access) =>
          Effect.gen(function* () {
            const taskId = access.taskId
            // The coordinator's copies, set up as a worktree is, with nothing kept of it: they are made again each turn.
            if (access.role === 'coordinator') {
              const copies = yield* provide(copiesOf(access, named))
              if (copies.length === 0)
                return yield* new ToolRefused({ message: 'The project has no repository on this computer to set up.' })
              // Made as its turn starts: outside one, there is nothing to set up yet.
              const missing = copies.filter((one) => !existsSync(one.worktree))
              if (missing.length > 0)
                return yield* new ToolRefused({
                  message: `Your copy of ${missing.map((one) => one.name).join(' and ')} isn't on this computer: your copies are made as each of your turns starts.`,
                })
              const ran = yield* Effect.forEach(copies, (one) => settingUp(`copy:${one.worktree}`, provide(setUp(one, false))))
              return copies
                .map((one, at) => saidOf(one.name, copies.length > 1, Option.getOrUndefined(ran[at] ?? Option.none()), 'copy'))
                .join('\n\n')
            }
            if (taskId === null) return yield* new ToolRefused({ message: 'This tool is for a task’s lead or the coordinator.' })
            if ((yield* provide(buildsAs(taskId))) === 'never') return yield* new ToolRefused({ message: ASIDE_BUILDS })
            if ((yield* provide(taskWorker(taskId))) !== null)
              return yield* new ToolRefused({ message: 'This task’s setup runs on its worker before the agent starts.' })
            const again = yield* provide(againOf(taskId, named))
            if (again.length === 0)
              return yield* new ToolRefused({
                message: "The task's worktree isn't on this computer, so Althar can't set it up. Tell the person.",
              })
            yield* provide(becomeTask(taskId))
            // One at a time in a worktree: one being set up as it was made is waited for, then this runs after it. A Local
            // task's folder is the person's checkout, which Althar sets up only now, as asked, and keeps no record of.
            const ran: Array<Effect.Success<ReturnType<typeof setUp>>> = []
            for (const one of again) {
              const set = yield* settingUp(one.id, provide(setUp(one, one.local !== 1)))
              if (Option.isNone(set))
                return yield* new ToolRefused({ message: `${one.name}'s folder is going, so Althar stopped its setup. Tell the person.` })
              ran.push(set.value)
            }
            return again
              .map((one, at) => saidOf(one.name, again.length > 1, ran[at], one.local === 1 ? 'checkout' : 'worktree'))
              .join('\n\n')
          }),
      })
      const recordTool = defineTool({
        name: 'record_setup',
        // A repository's setup is recorded by a lead, from its worktree.
        roles: 'lead',
        description:
          "Records how your repository's folder gets ready to work in, for Althar to do the same in every later task's folder before its lead starts: copy, the ignored files and folders to copy from the person's checkout (such as `.env`, a local config), from the repository's root; commands, what installs what it needs, one after another from the repository's folder, each a line as you ran it (`bun install --frozen-lockfile`, `bunx playwright install chromium`); and teardown, where they start something outside the folder that outlives it (a container, a database), what undoes it, such as `docker compose down --volumes`, which Althar runs in each task's folder just before the folder goes. Each task's folder names its own Compose stack (COMPOSE_PROJECT_NAME), so a teardown acts on that task's alone, though tasks' stacks still share this computer's ports: publish no fixed host port, or take it from the environment. Leave teardown out where nothing needs undoing, and never put in it what reaches past this computer, such as `terraform destroy`, which always asks. Althar runs the commands itself, outside any agent's sandbox, and stops at the first that fails. Record only what worked here, the whole of it: it replaces the setup recorded before, and the person sees it in the project's settings. Where the person edited the setup themselves, it is theirs: Althar asks them whether to replace it, and this call waits for their answer; if they keep theirs, nothing is recorded. Where the folder needs nothing, record that, with no commands and no files. Althar copies the files into your folder now, so you have them. In a task of several repositories, repository names the one.",
        input: {
          type: 'object',
          properties: {
            copy: { type: 'array', items: { type: 'string' } },
            commands: { type: 'array', items: { type: 'string' } },
            teardown: { type: 'array', items: { type: 'string' } },
            repository: { type: 'string' },
          },
          required: ['commands'],
        },
        // Whatever else it is given: the words in each list, and a repository named by a word.
        decode: (input) => {
          const asked = recordOf(input)
          return Effect.succeed({
            copy: stringsIn(asked.copy),
            commands: stringsIn(asked.commands),
            teardown: stringsIn(asked.teardown),
            repository: namedIn(input),
          })
        },
        failed: 'Althar could not record the setup',
        call: (asked, access) =>
          Effect.gen(function* () {
            const taskId = access.taskId
            if (taskId === null) return yield* new ToolRefused({ message: 'This tool is for a task’s lead.' })
            const tidy = setupOf({ copy: asked.copy, commands: asked.commands, teardown: asked.teardown })
            if ('refused' in tidy) return yield* new ToolRefused({ message: tidy.refused })
            const { copy, commands, teardown } = tidy
            const { repository } = asked
            const found = yield* provide(againOf(taskId, repository))
            // Local, the person's checkout was ready before the task: what it needed isn't what a new worktree needs.
            const all = found.filter((each) => each.local !== 1)
            const [one] = all
            if (one === undefined)
              return yield* new ToolRefused({
                message:
                  found.length > 0
                    ? "The task works Local, in the person's own checkout, which they set up themselves: there is no setup to record from it."
                    : "The task's worktree isn't on this computer, so Althar can't record its setup. Tell the person.",
              })
            if (all.length > 1)
              return yield* new ToolRefused({
                message: `Say which repository it is for, as repository: ${all.map((each) => each.name).join(', ')}.`,
              })
            const recorded: Recorded = {
              copy: [...copy],
              commands: [...commands],
              ...(teardown.length === 0 ? {} : { teardown: [...teardown] }),
              at: yield* provide(timestamp),
              taskId,
            }
            // What it says of the teardown, where there is one: it runs as this task's folder goes too.
            const undone = teardown.length === 0 ? '' : TEARDOWN_KEPT
            // On a worker: kept as the project's setup for its workers, replayed on every one, the workspace's left as it is.
            const onWorker = yield* provide(taskWorker(taskId))
            if (onWorker !== null) {
              yield* provide(recordForWorkers(one.projectId, one.bindingId, one.name, { ...recorded, copy: [] }, instance.systemId))
              return commands.length === 0
                ? `Recorded that ${one.name} needs nothing more set up on a worker.${teardown.length === 0 ? '' : ` ${WORKER_TEARDOWN_KEPT}`}`
                : `Recorded ${one.name}'s setup for workers: every worker runs it before a later task's lead starts there. The setup on the workspace stays as it was.${teardown.length === 0 ? '' : ` ${WORKER_TEARDOWN_KEPT}`}${copy.length === 0 ? '' : ' Files to copy aren’t taken to a worker: record them on the workspace.'}`
            }
            // What the person edited is theirs: Althar asks them, and it is replaced only once they answer that it may be.
            const before = recordedOf(one.recorded)
            const theirs = before?.taskId === null ? before : undefined
            const replaces = theirs !== undefined
            if (theirs !== undefined) {
              const answer = yield* questions.ask(
                { projectId: access.projectId as ProjectId, threadId: access.threadId, taskId, sessionId: access.sessionId },
                replaceQuestion(one.name, theirs, recorded),
              )
              if (!agreedTo(answer)) return yield* new ToolRefused({ message: keptIt(one.name) })
            }
            const kept = yield* provide(
              record(one.projectId, one.bindingId, one.name, recorded, instance.systemId, replaces ? one.recorded : null),
            )
            if (!kept) return yield* new ToolRefused({ message: replaces ? changedWhileAsking(one.name) : keptIt(one.name) })
            // The person is told their setup was replaced, in the thread of the task whose lead did it.
            if (replaces)
              yield* provide(
                addItem({ projectId: one.projectId, threadId: access.threadId }, 'notice', {
                  source: 'runtime',
                  severity: 'info',
                  title: `Replaced your setup for ${one.name}, as you agreed. It now ${[recorded.commands.length === 0 ? null : `runs: ${recorded.commands.join('; ')}`, recorded.copy.length === 0 ? null : `copies: ${recorded.copy.join(', ')}`, teardown.length === 0 ? null : `tears down with: ${teardown.join('; ')}`].filter((part) => part !== null).join(' and ') || 'does nothing'}.`,
                }),
              )
            const copied = copy.length === 0 ? [] : (yield* copyInto(one.checkout, one.worktree, copy)).said
            if (commands.length === 0 && copy.length === 0)
              return `Recorded that ${one.name} needs nothing set up: later tasks' leads won't be asked again.${undone === '' ? '' : ` ${undone}`}`
            return [
              `Recorded ${one.name}'s setup: Althar gets every later task's folder ready with it before its lead starts.`,
              ...(undone === '' ? [] : [undone]),
              ...(copied.length === 0 ? [] : [`In your folder now: ${copied.join('; ')}.`]),
            ].join(' ')
          }),
      })
      yield* (yield* ToolServer).serve([installTool, recordTool])

      return Setups.of({
        begin: (taskId) => Effect.asVoid(background.fork('Setups.begin', ready(taskId), setupsScope)),
        ready,
        told,
        workerPlan: (taskId, folderId) =>
          provide(
            Effect.gen(function* () {
              const folders = yield* againOf(taskId, undefined)
              const folder = folders.find((one) => one.id === folderId)
              if (folder === undefined) return
              // On a worker, what a lead recorded on one, where one did; else the repository's own.
              const recorded = recordedOf(folder.worker ?? null) ?? recordedOf(folder.recorded)
              const inside = folder.within === null ? folder.worktree : join(folder.worktree, folder.within)
              const found = folder.kept ?? installIn(inside, folder.worktree)
              const setupPlan = recorded ?? (found === null ? undefined : { commands: [found], copy: [] })
              const directory = (folder.within ?? '').split(sep).join('/')
              // Its teardown goes with it, as recorded now: the worker keeps the latest it is sent.
              const undo = recorded?.teardown ?? []
              const teardown = undo.length === 0 ? {} : { teardown: { commands: undo, directory } }
              if (setupPlan === undefined || (setupPlan.commands.length === 0 && setupPlan.copy.length === 0))
                return undo.length === 0 ? undefined : { ...teardown, record: () => Effect.void }
              const { commands, copy: missing } = setupPlan
              const command = shownOf(setupPlan)
              let startedAt = yield* timestamp
              const ref = { projectId: folder.projectId, threadId: folder.threadId }
              const shown = (ended: Shown['ended']): Shown => ({
                repository: folder.name,
                command,
                kept: recorded === null && folder.kept !== null,
                startedAt,
                ended,
              })
              const logged = { task: taskId, folder: folder.id, repository: folder.name }
              /*
               * Its item in the thread, from as it starts there to how it ended: the task's card reads a setup under way from it,
               * so a lead that waits minutes for its worker's install says so, as one here does, rather than seeming to think.
               */
              let item: string | undefined
              let ended = false
              return {
                ...(commands.length === 0 ? {} : { spec: { commands, directory } }),
                ...teardown,
                begin: provide(
                  Effect.gen(function* () {
                    if (item !== undefined || ended) return
                    startedAt = yield* timestamp
                    item = yield* addItem(ref, 'setup', shown(null))
                    yield* Effect.logInfo('Setting up a task’s folder on its worker').pipe(Effect.annotateLogs(logged))
                  }),
                ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not say a worker setup began', cause))),
                record: (result) =>
                  provide(
                    Effect.gen(function* () {
                      ended = true
                      const last = result === undefined || result.output === '' ? null : lastLinesOf(result.output)
                      const at = yield* timestamp
                      const info = missing.length === 0 ? {} : { missing }
                      const setup: SetUp = { at, command, code: result?.code ?? null, timedOut: result?.timedOut ?? false, last, ...info }
                      yield* kept(folder, setup)
                      const done = shown({ at, code: setup.code, timedOut: setup.timedOut, stopped: false, last, ...info })
                      if (item === undefined) yield* addItem(ref, 'setup', done)
                      else yield* updateItem(folder.projectId, item, 'setup', done)
                      yield* Effect.logInfo('Set up a task’s folder on its worker').pipe(
                        Effect.annotateLogs({ ...logged, code: setup.code ?? 'none', timedOut: setup.timedOut }),
                      )
                    }),
                  ).pipe(
                    Effect.asVoid,
                    Effect.catchCause((cause) => Effect.logWarning('Could not keep the worker setup result', cause)),
                  ),
                unfinished: provide(
                  Effect.gen(function* () {
                    if (item === undefined || ended) return
                    ended = true
                    // Nothing kept on its folder: its next opening there sets it up again.
                    yield* updateItem(
                      folder.projectId,
                      item,
                      'setup',
                      shown({ at: yield* timestamp, code: null, timedOut: false, stopped: true, last: null }),
                    )
                    yield* Effect.logInfo('A task’s folder on its worker stopped opening as it was set up').pipe(
                      Effect.annotateLogs(logged),
                    )
                  }),
                ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not close a worker setup', cause))),
              }
            }),
          ),
      })
    }),
  )
}

/** What a lead hears of the teardown it recorded. */
const TEARDOWN_KEPT = "Its teardown runs in each task's folder, this one's too, just before the folder goes."
/** A worker keeps its teardown with its setup, though it doesn't run one yet: its folder there is the run's own. */
const WORKER_TEARDOWN_KEPT = "Its teardown is kept for workers, which don't run one yet."

const keptIt = (name: string) =>
  `The person edited ${name}'s setup themselves and Althar asked them: they kept theirs, so nothing was recorded. Carry on without recording it.`

const changedWhileAsking = (name: string) =>
  `The person changed ${name}'s setup while Althar was asking, so their answer was about an older one and nothing was recorded. Call record_setup again and Althar will ask about the current one.`

const REPLACE = 'replace'

/** Althar's question to the person before a lead replaces the setup they edited: theirs beside what the lead would record. */
const replaceQuestion = (name: string, theirs: Recorded, mine: Recorded): Question => {
  const lines = (r: Recorded) =>
    r.commands.length === 0 && r.copy.length === 0 && (r.teardown ?? []).length === 0
      ? '(nothing)'
      : [...r.copy.map((c) => `copy ${c}`), ...r.commands, ...(r.teardown ?? []).map((t) => `teardown: ${t}`)].join('\n')
  return {
    message: `A lead wants to replace the setup you edited for ${name}.\n\nYours:\n${lines(theirs)}\n\nThe lead would record:\n${lines(mine)}`,
    fields: [
      {
        id: REPLACE,
        question: `Replace your setup for ${name} with the one the lead worked out?`,
        header: 'Setup',
        type: 'choice',
        options: [
          { value: REPLACE, label: 'Replace it', note: 'New tasks run the lead’s setup; worktrees already made keep theirs.' },
          { value: 'keep', label: 'Keep mine' },
        ],
        multiple: false,
        required: true,
      },
    ],
  }
}

const agreedTo = (answer: QuestionAnswer) => answer.action === 'accept' && answer.content[REPLACE] === REPLACE

/** How a setup that failed ended, in words for the lead. */
const howItFailed = (setUp: SetUp) => {
  const ended = setUp.timedOut
    ? 'it ran out of time and was stopped'
    : setUp.code === null
      ? "it didn't finish"
      : setUp.code === 0
        ? null
        : `it failed with exit code ${setUp.code}`
  const missing = setUp.missing ?? []
  const copied = missing.length === 0 ? null : `couldn't copy ${missing.map((path) => `\`${path}\``).join(', ')}`
  return ended === null ? `it ${copied ?? 'went through'}` : copied === null ? ended : `${ended}, and ${copied}`
}

/**
 * What a lead on a worker is told of its setup there (ADR-103): what failed, with the end of what it printed; then to get it
 * ready there itself, installing what it lacks into its own folders, asking the person before anything as root, and to
 * record what worked, which every worker runs from then on. Files to copy from the person's checkout don't reach a worker.
 */
const toldOnWorker = ({
  where,
  how,
  setUp,
  worker,
  several,
  name,
}: {
  readonly where: string
  readonly how: string
  readonly setUp: SetUp
  readonly worker: string
  readonly several: boolean
  readonly name: string
}): ReadonlyArray<string> => {
  const fix = `Install what it lacks into your own folders there (~/.local/bin, ~/.bun, ~/.cargo, or where a tool's own installer puts it, with no root), and ask the person before running anything as root on ${worker}: Althar asks them for you as you run it.`
  const keep = `Then record what worked with record_setup: it's kept as ${several ? `${name}'s` : "the repository's"} setup for workers, which every worker runs before a later task's lead starts there; the setup on the workspace stays as it is.`
  if (setUp.command === null) return [`No setup ran in ${where}. Get it ready to work in before anything else. ${fix} ${keep}`]
  if (!failedSetUp(setUp))
    return [`When ${where} was made, it was set up with ${how}, and that went through: what it installs is there, so don't run it again.`]
  return [
    [
      `When ${where} was made, it was set up with ${how}, and ${howItFailed(setUp)}.`,
      ...(setUp.last === null ? [] : [`What it did, and the end of what it printed:\n\`\`\`\n${setUp.last}\n\`\`\``]),
    ].join(' '),
    `See why first, then get ${where} ready yourself. ${fix} ${keep}`,
  ]
}

/** What a lead is told of how its task's worktrees were set up, each by name where there are several. */
export const toldOf = (
  each: ReadonlyArray<{
    readonly name: string
    readonly setUp: SetUp
    /** It ran the setup a lead recorded for the repository. */
    readonly recorded: boolean
    /** That recorded setup is the person's own edit, not a lead's. */
    readonly byPerson?: boolean
    readonly checkout: string | null
    /** The worker it ran on, by name, where it did. */
    readonly worker?: string
  }>,
  several: boolean,
) =>
  each
    .flatMap(({ name, setUp, recorded, byPerson = false, checkout, worker }) => {
      const where = `${several ? `${name}'s worktree` : 'the worktree'}${worker === undefined ? '' : ` on ${worker}`}`
      const how = recorded ? "the repository's recorded setup" : `\`${setUp.command}\``
      if (worker !== undefined) return toldOnWorker({ where, how, setUp, worker, several, name })
      const ran =
        setUp.command === null
          ? null
          : !failedSetUp(setUp)
            ? `When ${where} was made, Althar set it up with ${how}, and that went through: what it installs and copies is there, so don't run it again.`
            : [
                `When ${where} was made, Althar set it up with ${how}, and ${howItFailed(setUp)}.`,
                ...(setUp.last === null ? [] : [`What it did, and the end of what it printed:\n\`\`\`\n${setUp.last}\n\`\`\``]),
              ].join(' ')
      const from = checkout === null ? "the person's checkout" : `the person's checkout at ${checkout}`
      const asked = recorded
        ? failedSetUp(setUp)
          ? byPerson
            ? `See why first, then get ${where} ready yourself. The person edited this setup themselves, so Althar asks them before record_setup replaces it: record the setup that works with record_setup, and wait for their answer.`
            : `See why first, then get ${where} ready yourself, and record the setup that works with record_setup: it replaces the one that failed, for every later task.`
          : null
        : `No setup is recorded for ${several ? name : 'the repository'} yet, so get ${where} ready to work in before anything else: install what it needs, its dependencies and what its tools download (Electron's build, Playwright's browsers), and copy the ignored files it needs from ${from}, such as \`.env\`, by naming them to record_setup. Then record what worked with record_setup, or that it needs nothing, so Althar gets every later task's folder ready the same way before its lead starts; where it starts something outside the folder, such as a Compose stack, record what undoes it as its teardown.`
      return [ran, asked].filter((said) => said !== null)
    })
    .join('\n\n')
