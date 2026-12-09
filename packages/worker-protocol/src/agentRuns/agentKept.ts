import { create } from '@bufbuild/protobuf'
import { AgentManagedExitSchema, AgentRunOutcome, type AgentManagedExit, type AgentRunExit } from '../gen/althar/worker/v1/control_pb.ts'
import type { AgentRunAssignment, WorkerAgentProcess } from './agentRuns.ts'
import { deferred, type Deferred } from './deferred.ts'

/** What of what the home sent a kept helper it keeps after sending it, for a worker whose stream lost the last of it. */
export const RESENDABLE_INPUT = 8 * 1024 * 1024
const MAX_CHUNK = 2_048

/** How a kept helper reaches its worker on the stream that has its run now. */
export interface HelperStream {
  /** Sends one piece of what the home writes to it, at most a frame's worth. */
  readonly send: (data: Uint8Array) => Promise<void>
  /** Asks the worker to stop it: its exit comes back on that stream. */
  readonly stop: () => void
}

/**
 * A helper agent of a run its worker keeps through a dropped connection (its lead, say): its conversation, which outlives
 * each stream its run is on. What it said is counted as it comes, for the worker to say again what came after once the run
 * is taken up again; what it is sent is kept a while, for the home to send again what the worker didn't take. Its exit is
 * its own, settled once the worker says how it ended, or once it is lost for good.
 */
export interface KeptHelper {
  readonly id: string
  /** It has a checkout of its own on the worker. */
  readonly checkout: boolean
  /** All it said that came to the home. */
  readonly received: () => number
  readonly deliver: (bytes: Uint8Array) => void
  readonly write: (bytes: Uint8Array) => Promise<void>
  readonly exit: Promise<AgentManagedExit>
  /** Stops it: on its stream, where it has one; else it is let go, for the worker to stop as its run is taken up. */
  readonly stop: () => Promise<void>
  /** Taken up on a stream, the worker having taken `inputReceived` of what it was sent: false where the rest isn't kept. */
  readonly bind: (stream: HelperStream, inputReceived: number) => boolean
  /** Its stream ended: what it is sent is kept for the next. */
  readonly unbind: () => void
  readonly end: (exit: AgentManagedExit) => void
  readonly lose: (error: Error) => void
  /** Ended, lost or let go: it isn't taken up again. */
  readonly settled: () => boolean
}

export const makeKeptHelper = (id: string, checkout: boolean, output: (bytes: Uint8Array) => void): KeptHelper => {
  let received = 0
  /** What it was sent, kept from `keptFrom`, and how far of it went to the stream it has now. */
  const kept: Array<Uint8Array> = []
  let keptFrom = 0
  let written = 0
  let sentTo = 0
  let stream: HelperStream | undefined
  let settled = false
  let stopping = false
  let pumping: Promise<void> = Promise.resolve()
  const exit: Deferred<AgentManagedExit> = deferred()
  void exit.promise.catch(() => undefined)

  /** What it was sent from `from`, a frame's worth at most. */
  const pieceFrom = (from: number): Uint8Array | undefined => {
    let at = keptFrom
    for (const chunk of kept) {
      if (from < at + chunk.byteLength) return chunk.subarray(from - at, Math.min(chunk.byteLength, from - at + MAX_CHUNK))
      at += chunk.byteLength
    }
    return undefined
  }
  /** Sends what the stream it has hasn't had yet, a frame at a time; one that fails waits for the next stream. */
  const pump = (): Promise<void> => {
    pumping = pumping.then(async () => {
      for (;;) {
        const to = stream
        const piece = to === undefined ? undefined : pieceFrom(sentTo)
        if (to === undefined || piece === undefined) return
        try {
          await to.send(piece)
        } catch {
          return
        }
        if (stream === to) sentTo += piece.byteLength
      }
    })
    return pumping
  }
  const forget = () => {
    while (kept.length > 1 && keptFrom + kept[0]!.byteLength <= written - RESENDABLE_INPUT) keptFrom += kept.shift()!.byteLength
  }

  return {
    id,
    checkout,
    received: () => received,
    deliver: (bytes) => {
      received += bytes.byteLength
      output(bytes)
    },
    write: (bytes) => {
      if (settled || stopping) return Promise.reject(new Error('The worker helper has stopped.'))
      if (bytes.byteLength === 0) return Promise.resolve()
      kept.push(bytes.slice())
      written += bytes.byteLength
      forget()
      return pump()
    },
    exit: exit.promise,
    stop: async () => {
      if (!settled && !stopping) {
        stopping = true
        if (stream === undefined) {
          // No stream has it: the worker stops it as its run is taken up again without it.
          settled = true
          exit.resolve(create(AgentManagedExitSchema, { outcome: AgentRunOutcome.UNCONFIRMED }))
        } else stream.stop()
      }
      const result = await exit.promise
      if (result.outcome === AgentRunOutcome.UNCONFIRMED) throw new Error('The worker could not confirm that the command stopped.')
    },
    bind: (to, inputReceived) => {
      if (settled || inputReceived < keptFrom || inputReceived > written) return false
      stream = to
      sentTo = inputReceived
      void pump()
      return true
    },
    unbind: () => {
      stream = undefined
    },
    end: (result) => {
      settled = true
      stream = undefined
      exit.resolve(result)
    },
    lose: (error) => {
      if (settled) return
      settled = true
      stream = undefined
      exit.reject(error)
    },
    settled: () => settled,
  }
}

/** Why a run kept through a dropped connection ended: its worker came back without it, as after it restarted. */
export const KEPT_RUN_GONE = 'The worker came back without the task’s folder it kept, as after it restarted: what ran there stopped.'
/** Why a helper of a kept run ended as the run was taken up again: its worker no longer had it, or not what it said since. */
export const HELPER_GONE = 'The worker came back without this agent, or without what it said while it was away.'

/** What a kept run's process says while no stream has it. */
export const AWAY = 'The worker isn’t connected now. The task carries on there, and the home takes it up again once it’s back.'

/**
 * A task's folder its worker keeps through a dropped connection, with the helpers at work in it (its lead among them), as
 * the home holds it across its streams: the process the home was given of it (`given`), the same through every stream,
 * which reaches the worker through the stream that has it now (`process`) and waits while none does; and its end, once the
 * worker says it ended, or it is lost for good.
 */
export interface KeptRun {
  readonly workerId: string
  readonly assignment: AgentRunAssignment
  readonly toolPort: number | undefined
  readonly repositories: ReadonlyArray<string>
  readonly helpers: Map<string, KeptHelper>
  readonly exit: Deferred<AgentRunExit>
  process?: WorkerAgentProcess
  given?: WorkerAgentProcess
}

export const makeKeptRun = (
  workerId: string,
  assignment: AgentRunAssignment,
  toolPort: number | undefined,
  repositories: ReadonlyArray<string>,
): KeptRun => {
  const exit = deferred<AgentRunExit>()
  void exit.promise.catch(() => undefined)
  return { workerId, assignment, toolPort, repositories, helpers: new Map(), exit }
}

/** Ends a kept run for good, its helpers with it, as its worker said or as it was lost. */
export const settleKeptRun = (run: KeptRun, how: { readonly exit: AgentRunExit } | { readonly error: Error }): void => {
  delete run.process
  for (const helper of run.helpers.values()) helper.lose('error' in how ? how.error : new Error('The worker workspace ended.'))
  run.helpers.clear()
  if ('exit' in how) {
    if (run.given !== undefined && !run.given.output.writableEnded) run.given.output.end()
    run.exit.resolve(how.exit)
  } else {
    run.given?.output.destroy(how.error)
    run.exit.reject(how.error)
  }
}

/**
 * The process the home is given of a kept run, from its first stream's (`first`): each call goes to the stream that has it
 * now, and fails as away while none does; its output, exit and stop are the run's own.
 */
export const keptProcessOf = (run: KeptRun, first: WorkerAgentProcess, stop: () => Promise<AgentRunExit>): WorkerAgentProcess => {
  const now = (): WorkerAgentProcess => {
    const process = run.process
    if (process === undefined) throw new Error(AWAY)
    return process
  }
  const away = <A>(call: (process: WorkerAgentProcess) => Promise<A>): Promise<A> => {
    try {
      return call(now())
    } catch (error) {
      return Promise.reject(error instanceof Error ? error : new Error(AWAY))
    }
  }
  const { startHelper, startTerminal, listFiles, readFile, writeFile, bringRefs } = first
  return {
    runId: first.runId,
    ...(first.copiesStaging === undefined ? {} : { copiesStaging: first.copiesStaging }),
    workspacePath: first.workspacePath,
    ...(first.toolPort === undefined ? {} : { toolPort: first.toolPort }),
    ...(first.setup === undefined ? {} : { setup: first.setup }),
    ...(first.skillsPath === undefined ? {} : { skillsPath: first.skillsPath }),
    ...(first.localMcp === undefined ? {} : { localMcp: first.localMcp }),
    startCommand: (input) => away((process) => process.startCommand(input)),
    ...(startHelper === undefined ? {} : { startHelper: (input) => away((process) => process.startHelper!(input)) }),
    ...(startTerminal === undefined ? {} : { startTerminal: (input) => away((process) => process.startTerminal!(input)) }),
    ...(listFiles === undefined ? {} : { listFiles: (path, workspaceId) => away((process) => process.listFiles!(path, workspaceId)) }),
    ...(readFile === undefined ? {} : { readFile: (path, workspaceId) => away((process) => process.readFile!(path, workspaceId)) }),
    ...(writeFile === undefined
      ? {}
      : { writeFile: (path, bytes, workspaceId) => away((process) => process.writeFile!(path, bytes, workspaceId)) }),
    ...(bringRefs === undefined
      ? {}
      : { bringRefs: (refs, bundle, workspaceId) => away((process) => process.bringRefs!(refs, bundle, workspaceId)) }),
    readPatch: (baseTree, baseHead, workspaceId, captureIndex) =>
      away((process) => process.readPatch(baseTree, baseHead, workspaceId, captureIndex)),
    output: first.output,
    exit: run.exit.promise,
    // Its own agent is none: what it is sent goes nowhere while no stream has it.
    write: (chunk) => (run.process === undefined ? Promise.resolve() : run.process.write(chunk)),
    stop,
    ownsRun: () => run.process?.ownsRun() === true,
    away: () => run.process === undefined,
    release: () => run.process?.release?.(),
  }
}
