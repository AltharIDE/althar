import { createHash } from 'node:crypto'
import { create } from '@bufbuild/protobuf'
import type { Duplex } from 'node:stream'
import {
  AgentHelperStartSchema,
  AgentManagedInputSchema,
  AgentManagedRefSchema,
  AgentManagedStartSchema,
  AgentRunOutcome,
  AgentTerminalFlowSchema,
  AgentTerminalSizeSchema,
  AgentTerminalStartSchema,
  type AgentHomeFrame,
  type AgentManagedExit,
  type AgentWorkerFrame,
} from '../gen/althar/worker/v1/control_pb.ts'
import { validWorkerProtocolId } from '../handshake/handshake.ts'
import { deferred, type Deferred } from './deferred.ts'
import { MAX_WORKER_BUNDLE_BYTES, sourceOf, transferMsOf, validCheckout, type WorkerCheckout } from './agentCheckout.ts'
import { workerSkillBundle, type WorkerSkillFile } from './agentSkillFiles.ts'
import { askedWhenFree } from './ledgerFrames.ts'
import { HELPER_GONE, makeKeptHelper, type HelperStream, type KeptHelper } from './agentKept.ts'

/** The most commands, helpers and terminals at once in a folder on a worker of an older release; a newer one runs as many as it has room for. */
export const OLDER_WORKER_COMMANDS = 8
const MAX_CHUNK = 2_048
/** The largest a terminal's side may be, in characters, as the worker keeps it. */
const MAX_SIDE = 4_096
// eslint-disable-next-line no-control-regex -- What runs in front of a terminal's shell is shown, by its name.
const FRONT_NAME = /^[^\x00-\x1f\x7f]{1,64}$/u
const COMMAND_TIMEOUT = 10_000
const HELPER_UPLOAD_TIMEOUT = 180_000
const SEND_FAILED = 'Could not send a command frame to the worker.'

export interface WorkerManagedCommand {
  readonly id: string
  readonly directory: string
  readonly command: string
  /** Bytes are delivered as they arrive, even if the process exits before start settles. */
  readonly output: (bytes: Uint8Array) => void
}

export interface WorkerHelperRequest extends Omit<WorkerManagedCommand, 'command'> {
  readonly providerId: string
  readonly skills?: ReadonlyArray<WorkerSkillFile>
  readonly checkout?: WorkerCheckout
}

/** A terminal in the folder: the person's shell in a pseudo-terminal of the size given, on the worker. */
export interface WorkerTerminalRequest {
  readonly id: string
  readonly directory: string
  readonly cols: number
  readonly rows: number
  readonly output: (bytes: Uint8Array) => void
  /** What runs in front of its shell, by name, each time it changes. */
  readonly front: (name: string) => void
}

export interface WorkerTerminalProcess {
  readonly exit: Promise<AgentManagedExit>
  readonly stop: () => Promise<void>
  readonly write: (bytes: Uint8Array) => Promise<void>
  readonly resize: (cols: number, rows: number) => void
  /** Holds what it prints while what shows it can't keep up (true), and lets it go again (false). */
  readonly hold: (held: boolean) => void
}

export interface WorkerManagedProcess {
  readonly exit: Promise<AgentManagedExit>
  readonly stop: () => Promise<void>
  readonly preview?: (port: number, signal?: AbortSignal) => Promise<Duplex>
  readonly write?: (bytes: Uint8Array) => Promise<void>
  readonly ownsProcess?: () => boolean
  readonly checkoutPath?: string
  readonly skillsPath?: string
}

type HomePayload = AgentHomeFrame['payload']
export type ManagedPayload = Extract<
  NonNullable<AgentWorkerFrame['payload']>,
  { case: 'managedReady' | 'managedOutput' | 'managedExit' | 'terminalFront' }
>

interface Command {
  readonly ready: Deferred<WorkerManagedProcess>
  readonly exit: Deferred<AgentManagedExit>
  readonly output: WorkerManagedCommand['output']
  readonly front?: (name: string) => void
  readonly stop: () => Promise<void>
  readonly write?: (bytes: Uint8Array) => Promise<void>
  readonly checkout: boolean
  readonly delivery: AbortController
  /** A helper of a run kept through a dropped connection: its conversation, which outlives this stream. */
  readonly kept?: KeptHelper
  phase: 'starting' | 'running' | 'stopping'
  timeout?: NodeJS.Timeout
}

export const makeManagedCommands = (
  runId: string,
  available: boolean,
  ownsRun: () => boolean,
  send: (payload: HomePayload) => Promise<void>,
  /** Ends the stream for what the worker did wrong, or, `cause` being a busy ledger, as busy. */
  invalid: (message: string, cause?: unknown) => void,
  /** Why the worker can't start a helper of this agent, with skills or a checkout: it hasn't the agent, or is too old; none where it can. */
  helperUnfit: (providerId: string, withSkills: boolean, withCheckout: boolean) => 'agent' | 'update' | undefined,
  previews?: {
    readonly open: (commandId: string, port: number, active: () => boolean, signal?: AbortSignal) => Promise<Duplex>
    readonly close: (commandId: string) => void
  },
  /** The most one checkout sent to it may be: more where the worker keeps the project's history (agentCheckout.ts). */
  checkoutLimit = MAX_WORKER_BUNDLE_BYTES,
  /**
   * What else its release takes: terminals; the most it runs at once in the folder, where it has a most, as an older
   * release does (OLDER_WORKER_COMMANDS); and whether it keeps its commands and terminals through a dropped connection, as
   * its helpers, where its run is kept (`keep`): a worker of version 2 does.
   */
  release: { readonly terminals?: boolean; readonly most?: number; readonly keepsAll?: boolean } = { most: OLDER_WORKER_COMMANDS },
  /** Whether `ownsRun` failed only because another connection held the home's worker ledger for a moment. */
  busy: (error: unknown) => boolean = () => false,
  /**
   * The helpers of a run its worker keeps through a dropped connection, by id, as they outlive each of its streams (its
   * commands and terminals too, where it keeps all): those started here join it once ready, and those taken up again here
   * are given back (`adopt`). None for any other run.
   */
  keep?: Map<string, KeptHelper>,
) => {
  const active = new Map<string, Command>()
  const expired = () => invalid('The worker did not confirm the managed command in time.')
  const post = (payload: HomePayload) => {
    void send(payload).catch(() => invalid(SEND_FAILED))
  }
  /** The ends of its commands said back to the worker so far, one after another. */
  let acknowledged = Promise.resolve()
  // Only one selected skill projection is uploaded at a time for a workspace lease.
  let uploads = Promise.resolve()
  /** Why one more can't start here: a release's most at once, or one by its id already. */
  const crowded = (id: string) =>
    active.has(id)
      ? 'This command is already running on the worker.'
      : release.most !== undefined && active.size >= release.most
        ? `Update this worker to run more than ${release.most} of a task’s commands, helpers and terminals at once: its release runs at most ${release.most}.`
        : undefined
  const start = async (input: WorkerManagedCommand | WorkerHelperRequest): Promise<WorkerManagedProcess> => {
    if (!ownsRun()) return Promise.reject(new Error('The worker no longer owns this checkout.'))
    const helper = 'providerId' in input
    const checkout = helper ? input.checkout : undefined
    const unfit = helper ? helperUnfit(input.providerId, input.skills !== undefined, checkout !== undefined) : undefined
    if (unfit === 'agent') return Promise.reject(new Error('This worker doesn’t have the helper’s agent for this project.'))
    if (unfit === 'update') return Promise.reject(new Error('Update this worker to start this helper on it.'))
    if (!helper && !available) return Promise.reject(new Error('Update this worker to start project commands.'))
    const full = crowded(input.id)
    if (full !== undefined) return Promise.reject(new Error(full))
    if (
      !validWorkerProtocolId(input.id, 'proc_') ||
      Buffer.byteLength(input.directory) > 1_024 ||
      (!helper && (Buffer.byteLength(input.command) > MAX_CHUNK || !input.command.trim() || input.command.includes('\0')))
    )
      return Promise.reject(new Error('This command is too large or has an invalid workspace folder.'))
    if (checkout !== undefined && !validCheckout(checkout, checkoutLimit))
      throw new Error('The helper’s checkout is too large or incomplete.')
    const assets = helper && input.skills !== undefined ? workerSkillBundle(input.skills) : undefined
    const transfer = checkout !== undefined || assets !== undefined
    const managed = create(AgentManagedRefSchema, { runId, commandId: input.id })
    const kept =
      keep !== undefined && (helper || release.keepsAll === true)
        ? makeKeptHelper(input.id, checkout !== undefined, input.output)
        : undefined
    const record: Command = {
      ready: deferred(),
      exit: deferred(),
      output: kept?.deliver ?? input.output,
      phase: 'starting',
      checkout: checkout !== undefined,
      delivery: new AbortController(),
      ...(kept === undefined ? {} : { kept }),
      ...(transfer ? {} : { timeout: setTimeout(expired, COMMAND_TIMEOUT).unref() }),
      stop: async () => {
        if (active.get(input.id) === record && record.phase !== 'stopping') {
          record.phase = 'stopping'
          record.delivery.abort()
          previews?.close(input.id)
          clearTimeout(record.timeout)
          record.timeout = setTimeout(expired, COMMAND_TIMEOUT).unref()
          post({ case: 'managedStop', value: managed })
        }
        const result = await record.exit.promise
        if (result.outcome === AgentRunOutcome.UNCONFIRMED) throw new Error('The worker could not confirm that the command stopped.')
      },
      ...(kept !== undefined && helper
        ? { write: kept.write }
        : helper
          ? {
              write: async (bytes: Uint8Array) => {
                for (let start = 0; start < bytes.byteLength; start += MAX_CHUNK) {
                  if (!ownsRun() || active.get(input.id) !== record || record.phase !== 'running')
                    throw new Error('The worker helper has stopped.')
                  await send({
                    case: 'helperInput',
                    value: create(AgentManagedInputSchema, { managed, data: bytes.subarray(start, start + MAX_CHUNK) }),
                  })
                }
              },
            }
          : {}),
    }
    void record.ready.promise.catch(() => undefined)
    void record.exit.promise.catch(() => undefined)
    active.set(input.id, record)
    if (helper && transfer) {
      // Asked between chunks: a busy ledger is asked again, as a frame is, never taken for the run's end.
      const uploading = () => askedWhenFree(() => ownsRun() && active.get(input.id) === record && record.phase === 'starting', busy)
      uploads = uploads
        .then(async () => {
          if (!(await uploading())) return
          record.timeout = setTimeout(expired, HELPER_UPLOAD_TIMEOUT + transferMsOf(checkout?.size ?? 0)).unref()
          await send({
            case: 'helperStart',
            value: create(AgentHelperStartSchema, {
              managed,
              directory: input.directory,
              providerId: input.providerId,
              ...(checkout === undefined ? {} : { checkout: sourceOf(checkout) }),
              ...(assets === undefined
                ? {}
                : { skills: { size: assets.byteLength, sha256: createHash('sha256').update(assets).digest() } }),
            }),
          })
          const deliver = async (bytes: Uint8Array, kind: 'helperCheckoutChunk' | 'helperSkillsChunk') => {
            for (let offset = 0; (await uploading()) && offset < bytes.byteLength; offset += MAX_CHUNK) {
              await send({
                case: kind,
                value: create(AgentManagedInputSchema, { managed, data: bytes.subarray(offset, offset + MAX_CHUNK) }),
              })
            }
          }
          if (checkout !== undefined) {
            let sent = 0
            for await (const bytes of checkout.contents(record.delivery.signal)) {
              if (!(await uploading())) return
              sent += bytes.byteLength
              if (sent > checkout.size) throw new Error('The helper checkout changed during transfer.')
              await deliver(bytes, 'helperCheckoutChunk')
            }
            if (sent !== checkout.size && (await uploading())) throw new Error('The helper checkout ended during transfer.')
          }
          if (assets !== undefined) await deliver(assets, 'helperSkillsChunk')
        })
        .catch((error: unknown) => {
          if (!record.delivery.signal.aborted) invalid('Could not send the checkout or selected skills to the worker helper.', error)
        })
    } else if (helper) {
      post({
        case: 'helperStart',
        value: create(AgentHelperStartSchema, { managed, directory: input.directory, providerId: input.providerId }),
      })
    } else {
      post({
        case: 'managedStart',
        value: create(AgentManagedStartSchema, { managed, directory: input.directory, command: input.command }),
      })
    }
    return record.ready.promise
  }
  /**
   * How a kept helper's, command's or terminal's record here reaches its worker: what it is sent, a frame at a time, its
   * stop, a terminal's shape and a command's previews.
   */
  const streamOf = (id: string, record: Command): HelperStream => {
    const managed = create(AgentManagedRefSchema, { runId, commandId: id })
    const running = () => ownsRun() && active.get(id) === record && record.phase === 'running'
    return {
      send: async (data: Uint8Array) => {
        if (!running()) throw new Error('The worker helper has stopped.')
        await send({ case: 'helperInput', value: create(AgentManagedInputSchema, { managed, data }) })
      },
      stop: () => {
        if (active.get(id) !== record || record.phase === 'stopping') return
        record.phase = 'stopping'
        clearTimeout(record.timeout)
        record.timeout = setTimeout(expired, COMMAND_TIMEOUT).unref()
        post({ case: 'managedStop', value: managed })
      },
      shape: ({ cols, rows, held }) => {
        if (!running()) return
        post({ case: 'terminalSize', value: create(AgentTerminalSizeSchema, { managed, cols, rows }) })
        post({ case: 'terminalFlow', value: create(AgentTerminalFlowSchema, { managed, paused: held }) })
      },
      ...(previews === undefined
        ? {}
        : {
            preview: (port: number, signal?: AbortSignal) =>
              !Number.isInteger(port) || port < 1 || port > 65_535
                ? Promise.reject(new Error('Choose a valid worker preview port.'))
                : previews.open(id, port, running, signal),
          }),
    }
  }
  /** A terminal in the folder: its shell's output as it comes, what is typed to it, its size, until it ends or is stopped. */
  const terminal = async (input: WorkerTerminalRequest): Promise<WorkerTerminalProcess> => {
    if (!ownsRun()) throw new Error('The worker no longer owns this checkout.')
    if (release.terminals !== true) throw new Error('Update this worker to open terminals in its task folders.')
    const full = crowded(input.id)
    if (full !== undefined) throw new Error(full)
    if (!validWorkerProtocolId(input.id, 'proc_') || Buffer.byteLength(input.directory) > 1_024)
      throw new Error('This terminal has an invalid workspace folder.')
    const side = (value: number) => Math.min(MAX_SIDE, Math.max(1, Math.floor(Number.isFinite(value) ? value : 1)))
    const managed = create(AgentManagedRefSchema, { runId, commandId: input.id })
    const running = () => ownsRun() && active.get(input.id) === record && record.phase === 'running'
    const opened = { cols: side(input.cols), rows: side(input.rows), held: false }
    // Kept through a dropped connection with its run, where its worker keeps all: what it prints and is typed, its own.
    const kept =
      keep !== undefined && release.keepsAll === true
        ? makeKeptHelper(input.id, false, input.output, { shape: opened, front: input.front })
        : undefined
    const record: Command = {
      ready: deferred(),
      exit: deferred(),
      output: kept?.deliver ?? input.output,
      front: kept?.front ?? input.front,
      ...(kept === undefined ? {} : { kept }),
      phase: 'starting',
      checkout: false,
      delivery: new AbortController(),
      timeout: setTimeout(expired, COMMAND_TIMEOUT).unref(),
      stop: async () => {
        if (active.get(input.id) === record && record.phase !== 'stopping') {
          record.phase = 'stopping'
          clearTimeout(record.timeout)
          record.timeout = setTimeout(expired, COMMAND_TIMEOUT).unref()
          post({ case: 'managedStop', value: managed })
        }
        const result = await record.exit.promise
        if (result.outcome === AgentRunOutcome.UNCONFIRMED) throw new Error('The worker could not confirm that the terminal closed.')
      },
      write: async (bytes: Uint8Array) => {
        for (let start = 0; start < bytes.byteLength; start += MAX_CHUNK) {
          if (!running()) throw new Error('The terminal has closed.')
          await send({
            case: 'helperInput',
            value: create(AgentManagedInputSchema, { managed, data: bytes.subarray(start, start + MAX_CHUNK) }),
          })
        }
      },
    }
    void record.ready.promise.catch(() => undefined)
    void record.exit.promise.catch(() => undefined)
    active.set(input.id, record)
    post({
      case: 'terminalStart',
      value: create(AgentTerminalStartSchema, { managed, directory: input.directory, cols: opened.cols, rows: opened.rows }),
    })
    await record.ready.promise
    if (kept !== undefined)
      return {
        exit: kept.exit,
        stop: kept.stop,
        write: kept.write,
        resize: (cols, rows) => kept.shape({ cols: side(cols), rows: side(rows) }),
        hold: (held) => kept.shape({ held }),
      }
    return {
      exit: record.exit.promise,
      stop: record.stop,
      write: record.write!,
      resize: (cols, rows) => {
        if (running())
          post({ case: 'terminalSize', value: create(AgentTerminalSizeSchema, { managed, cols: side(cols), rows: side(rows) }) })
      },
      hold: (held) => {
        if (running()) post({ case: 'terminalFlow', value: create(AgentTerminalFlowSchema, { managed, paused: held }) })
      },
    }
  }
  return {
    start,
    terminal,
    ownsCheckout: (id: string) => ownsRun() && active.get(id)?.checkout === true && active.get(id)?.phase === 'running',
    receive: (frame: ManagedPayload) => {
      const managed = frame.case === 'managedReady' ? frame.value : frame.value.managed
      const command = managed === undefined ? undefined : active.get(managed.commandId)
      if (!ownsRun() || managed?.runId !== runId || command === undefined) {
        // What runs in front of a terminal that closed in between is no one's now.
        if (frame.case === 'terminalFront' && managed?.runId === runId) return
        return invalid('The worker sent an unassigned managed command.')
      }
      if (frame.case === 'terminalFront') {
        if (command.front === undefined || command.phase === 'starting' || !FRONT_NAME.test(frame.value.name))
          return invalid('The worker sent what runs in a terminal that isn’t one.')
        command.front(frame.value.name)
        return
      }
      if (frame.case === 'managedReady') {
        if (command.phase !== 'starting') return invalid('The worker sent unexpected command readiness.')
        clearTimeout(command.timeout)
        command.phase = 'running'
        const commandId = managed.commandId
        const preview = (port: number, signal?: AbortSignal) => {
          if (previews === undefined || !Number.isInteger(port) || port < 1 || port > 65_535)
            return Promise.reject(new Error('Choose a valid worker preview port.'))
          return previews.open(commandId, port, () => ownsRun() && active.get(commandId) === command && command.phase === 'running', signal)
        }
        const kept = command.kept
        if (kept !== undefined && keep !== undefined) {
          // What it says outlives this stream: what it is sent and says, and its end, are its own (agentKept.ts).
          kept.bind(streamOf(commandId, command), 0)
          keep.set(commandId, kept)
          command.ready.resolve({
            exit: kept.exit,
            stop: kept.stop,
            ownsProcess: () => !kept.settled(),
            ...(command.write === undefined ? (previews === undefined ? {} : { preview: kept.preview }) : { write: kept.write }),
          })
          return
        }
        command.ready.resolve({
          exit: command.exit.promise,
          stop: command.stop,
          ownsProcess: () => ownsRun() && active.get(commandId) === command && command.phase === 'running',
          ...(command.write === undefined ? (previews === undefined ? {} : { preview }) : { write: command.write }),
        })
        return
      }
      if (frame.case === 'managedOutput') {
        const data = frame.value.data
        if (command.phase === 'starting' || data.byteLength === 0 || data.byteLength > MAX_CHUNK)
          return invalid('The worker sent invalid command output.')
        command.output(data)
        return
      }
      const { outcome, exitCode } = frame.value
      if (
        outcome === AgentRunOutcome.EXITED
          ? command.phase === 'starting' || exitCode === undefined || exitCode > 255
          : exitCode !== undefined ||
            (outcome !== AgentRunOutcome.START_FAILED && outcome !== AgentRunOutcome.STOPPED && outcome !== AgentRunOutcome.UNCONFIRMED)
      )
        return invalid('The worker sent an invalid command result.')
      clearTimeout(command.timeout)
      active.delete(managed.commandId)
      command.delivery.abort()
      previews?.close(managed.commandId)
      command.ready.reject(new Error('The worker could not start this command. Check its project folder and worker log.'))
      command.exit.resolve(frame.value)
      if (command.kept !== undefined) {
        keep?.delete(managed.commandId)
        command.kept.end(frame.value)
      }
      // A worker of version 2 keeps a command's end, and what it said before it, until it hears the home has them: said
      // again on its next stream where this one drops first. Each is said back once the last has gone, so that many ending
      // at once, as a folder's do as it stops, don't crowd a stream that ends where the worker leaves too much unread.
      if (release.keepsAll === true) {
        const ended = create(AgentManagedRefSchema, { runId, commandId: managed.commandId })
        acknowledged = acknowledged.then(() => send({ case: 'managedEnded', value: ended })).catch(() => invalid(SEND_FAILED))
      }
    },
    close: (error: Error) => {
      for (const [id, command] of active) {
        previews?.close(id)
        command.delivery.abort()
        clearTimeout(command.timeout)
        command.ready.reject(error)
        command.exit.reject(error)
        command.kept?.lose(error)
        keep?.delete(id)
      }
      active.clear()
    },
    /**
     * This stream ended and its run's worker keeps it: its helpers at work go on there (its commands and terminals too,
     * where it keeps all), kept for the next stream to take up (`adopt`); anything else of it ends here, as `close` ends it.
     */
    detach: (error: Error) => {
      for (const [id, command] of active) {
        const kept = command.kept
        if (kept !== undefined && command.phase === 'running') {
          clearTimeout(command.timeout)
          // Its previews were this stream's: one opened again goes through the next.
          previews?.close(id)
          kept.unbind()
          continue
        }
        previews?.close(id)
        command.delivery.abort()
        clearTimeout(command.timeout)
        command.ready.reject(error)
        command.exit.reject(error)
        kept?.lose(error)
        keep?.delete(id)
      }
      active.clear()
    },
    /**
     * A kept helper, command or terminal taken up again on this stream, its worker having taken `inputReceived` of what it
     * was sent: what comes of it arrives here, and what is sent to it goes from here, the rest of what it was sent first.
     * False where that rest isn't kept: it is stopped.
     */
    adopt: (kept: KeptHelper, inputReceived: number): boolean => {
      const record: Command = {
        ready: deferred(),
        exit: deferred(),
        output: kept.deliver,
        ...(kept.front === undefined ? {} : { front: kept.front }),
        phase: 'running',
        checkout: kept.checkout,
        delivery: new AbortController(),
        kept,
        stop: kept.stop,
        write: kept.write,
      }
      void record.ready.promise.catch(() => undefined)
      void record.exit.promise.catch(() => undefined)
      active.set(kept.id, record)
      if (kept.bind(streamOf(kept.id, record), inputReceived)) return true
      kept.lose(new Error(HELPER_GONE))
      keep?.delete(kept.id)
      streamOf(kept.id, record).stop()
      return false
    },
  }
}
