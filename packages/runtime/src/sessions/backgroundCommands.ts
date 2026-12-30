import { AgentRequestFailed, type SessionEvent } from '@althar/provider-adapters'
import { Clock, Deferred, Effect, Option } from 'effect'

import { NotFound } from '../kit/errors/errors'
import { holding, portFor, type PortsPart, portsSeenBelow } from '../kit/machine/ports'
import { type Seen, stopProcesses, treeOfCommand } from '../kit/machine/stopping'
import { RuntimeConfig } from '../store/instance/config'
import { Live } from '../store/instance/live'
import { timestamp } from '../store/records/records'
import { toolItem } from '../store/threads/threads'
import {
  addressOf,
  commandOfCall,
  exitCodeIn,
  type LeftRunning,
  printedMore,
  servingAt,
  shownOf,
  tailOf,
  uncoloured,
} from '../workspace/launches/leftRunning'
import { outputText } from './reading'
import { BASELINE_WITHIN, PORTS_EVERY, type Running, SERVING_EVERY, SERVING_TRIES, type Store } from './state'

/**
 * The commands agents leave running past the call that started them, a session's while it has its thread (`threads`): kept
 * from what the agent says of them, shown to the windows, looked at for where each answers, and stopped, cleared and read as
 * the person asks.
 */
export const makeBackgroundCommands = (threads: ReadonlyMap<string, Running>) =>
  Effect.gen(function* () {
    const live = yield* Live
    const context = yield* Effect.context<Store>()
    const run = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
    // Told each look for where what an agent left running answers, where a test watches them.
    const looked = (yield* RuntimeConfig).serving ?? (() => undefined)

    /** Tells watching clients what a session has left running, whole. */
    const toldBackground = (running: Running) =>
      live.publish({ _tag: 'Background', threadId: running.thread.threadId, background: [...running.background.values()].map(shownOf) })

    /** What one has printed: its file, where the agent says, else what came on its tool call. */
    const printedBy = (left: LeftRunning) => (left.outputPath !== null ? tailOf(left.outputPath) : Effect.succeed(left.printed))

    /** What its tool call printed before the agent said it left it running: in the turn still, or kept when the turn ended. */
    const printedBefore = (running: Running, itemId: string | undefined) =>
      itemId === undefined
        ? Effect.succeed('')
        : Option.match(Option.fromNullishOr(running.recording?.outputOf(itemId)), {
            onSome: (soFar) => Effect.succeed(soFar.text),
            onNone: () =>
              outputText(running.thread.threadId, itemId).pipe(
                Effect.map((kept) => kept.text),
                Effect.orElseSucceed(() => ''),
              ),
          })

    /** The processes a command it left running runs as, with all they started, while it runs (kit/machine/stopping.ts). */
    const treeOfLeft = (running: Running, left: LeftRunning) =>
      left.ended === null ? treeOfCommand(left.outputPath, running.connection.process?.pid) : Effect.succeed([])

    /** Stops what a command it left running runs as; logs what wouldn't stop, and says whether all did. */
    const stopTree = (running: Running, tree: ReadonlyArray<Seen>) =>
      Effect.gen(function* () {
        const outlived = yield* stopProcesses(tree)
        if (outlived.length > 0)
          yield* Effect.logWarning('What an agent left running would not stop', { pids: outlived }).pipe(
            Effect.annotateLogs({ thread: running.thread.threadId }),
          )
        return outlived.length === 0
      })

    /**
     * The port one listens on, found from the processes it started: those
     * holding the file its output goes to (Claude Code), whose tree is its
     * own; else the agent's whole tree, where only one new port with no
     * other command left without an address is taken as it (`portFor`).
     * `known` is what the agent's tree listened on before the turn the
     * command began in, not when it was reported: Codex reports one after
     * the turn, by when a quiet server is already listening.
     */
    const listeningPort = (running: Running, left: LeftRunning, known: ReadonlySet<number>) =>
      Effect.gen(function* () {
        const held = left.outputPath === null ? [] : ((yield* holding(left.outputPath)) ?? [])
        const agent = running.connection.process?.pid
        const roots = held.length > 0 ? held : agent === undefined ? [] : [agent]
        const seen = yield* portsSeenBelow(roots)
        // Taken after the lookup, which others ran at the same time: a port is claimed by one only.
        const others = [...running.background.values()].filter((other) => other !== left)
        const claimed = new Set(others.flatMap((other) => (other.url === null ? [] : [Number(new URL(other.url).port)])))
        const rivals = others.filter((other) => other.ended === null && other.url === null).length
        const own = held.length > 0
        const port = portFor({ found: seen.ports, claimed, own, known, rivals })
        looked({
          kind: 'look',
          at: yield* Clock.currentTimeMillis,
          id: left.id,
          outputPath: left.outputPath,
          held,
          seen,
          known: [...known],
          claimed: [...claimed],
          rivals,
          own,
          port,
        })
        return port
      })

    /**
     * Reads where the agent's tree listens as its turn begins. The turn waits
     * for it, a moment, before the prompt goes: a server it starts must not
     * be in what listened before. Bounded, for a lookup that hangs.
     */
    const notingListening = (running: Running) =>
      Effect.gen(function* () {
        const agent = running.connection.process?.pid
        // Each listing as it is read, so one that runs out of time still says what it had.
        const parts: Array<PortsPart> = []
        const seen =
          agent === undefined
            ? Option.none()
            : yield* portsSeenBelow([agent], undefined, (part) => void parts.push(part)).pipe(Effect.timeoutOption(BASELINE_WITHIN))
        looked({
          kind: 'before',
          at: yield* Clock.currentTimeMillis,
          agent: agent ?? null,
          seen: Option.getOrNull(seen),
          parts,
        })
        const ports = Option.match(seen, { onNone: () => [], onSome: (one) => one.ports })
        const before = yield* Deferred.make<ReadonlySet<number>>()
        yield* Deferred.succeed(before, new Set(ports))
        running.listeningBefore = before
      })

    /**
     * Reads what one prints, now and then, and where its processes listen,
     * until what it prints says where it answers, it ends, or ten minutes
     * go by. An address from a port stands until its output says another.
     */
    const watchServing = (running: Running, id: string, before: Deferred.Deferred<ReadonlySet<number>>) =>
      Effect.gen(function* () {
        const known = yield* Deferred.await(before)
        // Why it stops looking, for whoever watches the looks (`RuntimeOptions.serving`).
        const stopped = (why: 'gone or ended' | 'found in its output' | 'out of tries') =>
          Effect.map(Clock.currentTimeMillis, (at) => looked({ kind: 'stopped', at, id, why }))
        for (let tries = 0; tries < SERVING_TRIES; tries += 1) {
          const left = running.background.get(id)
          if (left === undefined || left.ended !== null) return yield* stopped('gone or ended')
          const printed = yield* printedBy(left)
          const port =
            left.url === null && servingAt(printed) === null && tries % PORTS_EVERY === PORTS_EVERY - 1
              ? yield* listeningPort(running, left, known)
              : null
          const now = running.background.get(id)
          if (now === undefined || now.ended !== null) return yield* stopped('gone or ended')
          const found = addressOf(now, printed, port)
          if (found !== null) {
            now.url = found.url
            now.inferred = found.inferred
            yield* toldBackground(running)
            if (!found.inferred) return yield* stopped('found in its output')
          }
          yield* Effect.sleep(SERVING_EVERY)
        }
        yield* stopped('out of tries')
      })

    /** Keeps what the agent says of what it left running, from an event it streamed, in a turn or between. */
    const heardBackground = (running: Running, event: SessionEvent) =>
      run(
        Effect.gen(function* () {
          switch (event._tag) {
            case 'BackgroundStarted': {
              // The thread has its tool call already: the agent says what it left running once the call is made.
              const item = event.toolCallId === undefined ? undefined : yield* toolItem(running.sessionId, event.toolCallId)
              running.background.set(event.id, {
                id: event.id,
                command: commandOfCall(item?.content, event.name),
                name: event.name,
                toolCallId: event.toolCallId ?? null,
                outputPath: event.outputPath ?? null,
                printed: yield* printedBefore(running, item?.id),
                url: null,
                inferred: false,
                startedAt: yield* timestamp,
                ended: null,
              })
              // Left running, its call is no longer one the agent has open.
              if (event.toolCallId !== undefined) running.callsOpen.delete(event.toolCallId)
              yield* toldBackground(running)
              yield* Effect.forkIn(watchServing(running, event.id, running.listeningBefore), running.scope)
              return
            }
            case 'ToolCallUpdate': {
              const more = event.terminal?.output
              if (more === undefined) return
              for (const left of running.background.values())
                if (left.toolCallId === event.toolCallId) left.printed = printedMore(left.printed, more)
              return
            }
            case 'BackgroundOutput': {
              const left = running.background.get(event.id)
              if (left !== undefined) left.outputPath = event.outputPath
              return
            }
            case 'BackgroundEnded': {
              const left = running.background.get(event.id)
              if (left === undefined) return
              // Claude Code may start a turn of its own now (ADR-022).
              running.workedAt = yield* Clock.currentTimeMillis
              if (!running.turnRunning && event.end !== 'stopped') running.wakeAt = running.workedAt
              // Stopped, it goes, whoever stopped it. Ended by itself, it stays, to say how.
              if (event.end === 'stopped') running.background.delete(event.id)
              else {
                const code = exitCodeIn(yield* printedBy(left)) ?? (event.end === 'completed' ? 0 : null)
                left.ended = { at: yield* timestamp, code }
              }
              return yield* toldBackground(running)
            }
            default:
              return
          }
        }),
      ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep what an agent left running', cause)))

    /** Stops one, by the person or an agent of theirs: gone from what its session left running, whoever told it to. */
    const stopBackground = (threadId: string, id: string) =>
      Effect.gen(function* () {
        const running = threads.get(threadId)
        const left = running?.background.get(id)
        if (running === undefined || left === undefined) return
        // Ended by itself, there is nothing to stop. One the agent says it didn't stop stays in the list, unless it is known to have gone.
        // Stopped through the agent, which ends its shell only: what the shell started is stopped after it (kit/machine/stopping.ts).
        if (left.ended === null) {
          const tree = yield* treeOfLeft(running, left)
          let gone = false
          const stopping = tree === null ? Effect.void : Effect.map(stopTree(running, tree), (all) => void (gone = all))
          const stopped = yield* running.agent.stopBackground(id).pipe(Effect.ensuring(stopping))
          if (!stopped && !gone)
            return yield* new AgentRequestFailed({
              method: 'stop background work',
              failure: 'unknown',
              message: 'The agent didn’t stop it. It may still be running.',
            })
        }
        running.background.delete(id)
        yield* toldBackground(running)
      })

    /** Takes one that has ended off the list. */
    const clearBackground = (threadId: string, id: string) =>
      Effect.gen(function* () {
        const running = threads.get(threadId)
        if (running === undefined || running.background.get(id)?.ended == null) return
        running.background.delete(id)
        yield* toldBackground(running)
      })

    /** What one has printed so far, as text. */
    const backgroundOutput = (threadId: string, id: string) =>
      Effect.gen(function* () {
        const left = threads.get(threadId)?.background.get(id)
        if (left === undefined) return yield* Effect.fail(new NotFound({ kind: 'background command', id }))
        return { text: uncoloured(yield* printedBy(left)), dropped: 0 }
      })

    return { backgroundOutput, clearBackground, heardBackground, notingListening, stopBackground, stopTree, treeOfLeft }
  })
