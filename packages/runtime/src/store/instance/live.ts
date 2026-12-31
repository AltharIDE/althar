import type { LiveLaneEvent, PlanUsage as PlanUsageView, PresencePlace } from '@althar/contracts'
import type { SessionEvent } from '@althar/provider-adapters'

import type { Draft } from '../threads/drafts'
import type { ShownLaunch } from '../../workspace/launches/launches'
import type { ShownTerminal } from '../../workspace/launches/terminals'
import type { ShownLeftRunning } from '../../workspace/launches/leftRunning'
import { Context, Effect, Layer, Queue, type Scope, Stream } from 'effect'

import { listeners } from '../../kit/background/listeners'

/*
 * What is happening now, for clients that watch: every event an agent
 * streams, who is looking at what (store/instance/presence.ts), and the
 * runtime's own turns, sessions and questions for the person. It is not the
 * record, which is in the store; a client that missed something reads the
 * store and the change feed.
 */

/**
 * Who stops a turn or a session, as it says when it does (`Sessions.interrupt`, `Sessions.stop`): the person; a task's stop, by the coordinator or a
 * lead (`stop_task`); Althar for a stall, to tell the agent something now; Althar for a command repeated over and over;
 * Althar while the agent can't reach its service.
 */
export type TurnStopper = 'person' | 'task_stop' | 'stall' | 'loop' | 'connection'

/** Why a session was stopped: something stopped it, who said beside it; the runtime closes; it can't carry on, or its task settled; it was let go at rest. */
export type SessionStop = 'stopped' | 'shutdown' | 'settled' | 'idle'

export type LiveEvent =
  | { readonly _tag: 'Agent'; readonly threadId: string; readonly event: SessionEvent }
  /** A message or thought as far as it has streamed, whole each time, keyed by the thread item it will be. */
  | {
      readonly _tag: 'Streaming'
      readonly threadId: string
      readonly itemId: string
      /** Where the thread places it. */
      readonly sequence: number
      readonly kind: 'agent_message' | 'agent_thought'
      readonly agentId: string
      readonly text: string
    }
  /** A command's output as far as it has come, as its last lines, keyed by its tool call's item. */
  | { readonly _tag: 'Output'; readonly threadId: string; readonly itemId: string; readonly text: string; readonly dropped: number }
  /** What the session on a thread has left running, whole each time it changes (workspace/launches/leftRunning.ts). */
  | { readonly _tag: 'Background'; readonly threadId: string; readonly background: ReadonlyArray<ShownLeftRunning> }
  /** What Althar runs of a project itself, whole each time it changes (workspace/launches/launches.ts). */
  | { readonly _tag: 'Launches'; readonly projectId: string; readonly launches: ReadonlyArray<ShownLaunch> }
  /** A project's terminals, whole each time they change (workspace/launches/terminals.ts). */
  | { readonly _tag: 'Terminals'; readonly projectId: string; readonly terminals: ReadonlyArray<ShownTerminal> }
  /** The tasks a coordinator is drafting now, as far as written, whole each time they change (store/threads/drafts.ts). */
  | { readonly _tag: 'Drafting'; readonly threadId: string; readonly drafts: ReadonlyArray<Draft> }
  /** Every account's plan usage and the warnings not yet seen, whole each time either changes (agents/accounts/planUsage.ts). */
  | { readonly _tag: 'PlanUsage'; readonly usage: PlanUsageView }
  /** This computer's Althar account changed: who is signed in, or why they aren't (connections/cloudAccount.ts). Nothing of it. */
  | { readonly _tag: 'CloudAccount' }
  /** Where a connection's person is looking now, by the connection; null once it went (store/instance/presence.ts). */
  | {
      readonly _tag: 'Presence'
      readonly id: string
      readonly actorId: string
      readonly deviceId: string
      readonly at: PresencePlace | null
    }
  | {
      readonly _tag: 'SessionStarted'
      readonly threadId: string
      readonly sessionId: string
      readonly agentId: string
      readonly model?: string
    }
  | {
      readonly _tag: 'SessionEnded'
      readonly threadId: string
      readonly sessionId: string
      readonly state: string
      /** Why it was stopped, where it was: `stopped`, let go at rest or with its task settled. None in what an older release owed. */
      readonly reason?: SessionStop
      /** Who stopped it, where it was `stopped`, as whoever stopped it named itself; none where Althar did for work of its own. */
      readonly stoppedBy?: TurnStopper
    }
  /** The computer came online, or went offline, as the app says (`connections/connectivity.ts`). */
  | { readonly _tag: 'Connection'; readonly online: boolean }
  /**
   * The person's own message to a thread was accepted (from the window or a paired device), whichever way it is delivered:
   * into a turn running, queued behind one, kept for a place among the agents at work, or as the turn that starts its lead
   * again. It is the person's word at the moment they send it, not when a turn picks it up. What follows from it is owed
   * with the words (store/records/followUps.ts), by their input.
   */
  | { readonly _tag: 'PersonSaid'; readonly threadId: string; readonly inputId: string }
  /**
   * An aside made a task on the person's word while its lead waited only for that: by the call it had open for it, or null
   * between steps. `commandId` is the press's own. Its lead carries on (workflow/tasks/shelves.ts).
   */
  | { readonly _tag: 'AsideMade'; readonly threadId: string; readonly commandId: string; readonly attentionId: string | null }
  /**
   * A turn began; `byPerson` when it carries something shown in the thread, not only what Althar wrote, which the stall
   * watch starts its budget again for; `personsWord` when it carries words the person sent from a window or a paired
   * device, their word, which answers what waits on them. A socket's message is shown, and is none of their word.
   */
  | {
      readonly _tag: 'TurnStarted'
      readonly threadId: string
      readonly turnId: string
      readonly byPerson?: boolean
      readonly personsWord?: boolean
    }
  | {
      readonly _tag: 'TurnEnded'
      readonly compacting?: true
      readonly threadId: string
      readonly turnId: string
      readonly state: string
      readonly errorClass?: string
      /** What the agent said went wrong, where the turn failed. */
      readonly failure?: string
      /** Why the agent stopped, as it said: `max_tokens` when its output ran out, say. */
      readonly stopReason?: string
      /**
       * Who stopped a turn that was interrupted, as whoever stopped it named itself (`TurnStopper`), or the agent on its
       * own; none where nothing said, as in what an older release owed. `refused` is the refusal that ended the agent's
       * turn, where one did.
       */
      readonly stoppedBy?: TurnStopper | 'agent'
      readonly refused?: string
    }
  | {
      readonly _tag: 'AttentionNeeded'
      readonly threadId: string
      readonly attentionId: string
      readonly title: string
      readonly reason: string
    }
  | {
      readonly _tag: 'AttentionClosed'
      readonly threadId: string
      readonly attentionId: string
      readonly outcome: 'answered' | 'withdrawn'
      /** For a request its agent went on without: what it was, and the person's answer, for its lead to be told. */
      readonly setAside?: { readonly title: string; readonly decision: 'allow' | 'reject' }
    }

/** What a watch is sent of what happens now, beside the store's changes, which come by their places in the logs: the live lane. */
export type Watched = LiveLaneEvent

/**
 * What a client watching is sent of an event: an agent's message or thought
 * as far as it has streamed, a command's output, how full an agent's context
 * is, that its commands changed, who is looking at what, and what the runtime
 * sends whole as it changes. Nothing of the rest, which is the runtime's own.
 */
export const watchedOf = (event: LiveEvent): Watched | undefined => {
  switch (event._tag) {
    case 'Streaming':
      return {
        _tag: 'Streaming',
        threadId: event.threadId,
        itemId: event.itemId,
        sequence: event.sequence,
        kind: event.kind,
        agentId: event.agentId,
        text: event.text,
      }
    case 'Output':
      return { _tag: 'Output', threadId: event.threadId, itemId: event.itemId, text: event.text, dropped: event.dropped }
    case 'Agent':
      if (event.event._tag === 'CommandsSeen') return { _tag: 'Commands', threadId: event.threadId }
      return event.event._tag === 'ContextUsage'
        ? { _tag: 'Context', threadId: event.threadId, used: event.event.used, size: event.event.size }
        : undefined
    case 'Background':
      return { _tag: 'Background', threadId: event.threadId, background: event.background }
    case 'Launches':
      return { _tag: 'Launches', projectId: event.projectId, launches: event.launches }
    case 'Terminals':
      return { _tag: 'Terminals', projectId: event.projectId, terminals: event.terminals }
    case 'PlanUsage':
      return { _tag: 'PlanUsage', usage: event.usage }
    case 'CloudAccount':
      return { _tag: 'CloudAccount' }
    case 'Drafting':
      return { _tag: 'Drafting', threadId: event.threadId, drafts: event.drafts }
    case 'Presence':
      return { _tag: 'Presence', id: event.id, actorId: event.actorId, deviceId: event.deviceId, at: event.at }
    default:
      return undefined
  }
}

/** What a watched event is of: a newer one of the same thing says all it said, whole. */
export const watchedKey = (event: Watched): string => {
  switch (event._tag) {
    case 'Streaming':
    case 'Output':
      return `${event._tag}:${event.itemId}`
    case 'Launches':
    case 'Terminals':
      return `${event._tag}:${event.projectId}`
    case 'Presence':
      return `${event._tag}:${event.id}`
    case 'PlanUsage':
    case 'CloudAccount':
      return event._tag
    default:
      return `${event._tag}:${event.threadId}`
  }
}

/**
 * What a client is sent of events that are each whole, as fast as it takes
 * them: while it is behind, a newer event of the same thing (`keyOf`) takes
 * the place of the one before it. What waits for a client that stalled is
 * at most one of each thing, never every event since, and what it gets when
 * it catches up is each thing as it is now. The events are taken as they
 * come, whether the client takes them or not, until the scope closes.
 */
export const newestOf = <A>(events: Stream.Stream<A>, keyOf: (event: A) => string): Effect.Effect<Stream.Stream<A>, never, Scope.Scope> =>
  Effect.gen(function* () {
    // In the order each thing last changed: what changed longest ago goes first.
    const held = new Map<string, A>()
    const arrived = yield* Queue.sliding<void>(1)
    yield* Effect.forkScoped(
      Stream.runForEach(events, (event) =>
        Effect.sync(() => {
          const key = keyOf(event)
          held.delete(key)
          held.set(key, event)
          Queue.offerUnsafe(arrived, undefined)
        }),
      ),
    )
    // Everything held goes at once, as one message to the client: what changed longest ago first.
    const next: Effect.Effect<readonly [A, ...Array<A>]> = Effect.suspend(() => {
      const [first, ...rest] = held.values()
      if (first === undefined) return Effect.andThen(Queue.take(arrived), next)
      held.clear()
      return Effect.succeed([first, ...rest] as const)
    })
    return Stream.flattenArray(Stream.fromEffectRepeat(next))
  })

/** How many messages a watch remembers how much of it sent, the latest: one streamed again after them is sent whole, as the first time. */
export const SENT_KEPT = 64

/**
 * A message as it streams, for one watch that asked for deltas: what came
 * after what this watch sent of it, from its `offset`; whole the first time.
 * Nothing, where nothing came since. A message's text only grows, so what was
 * sent of it is how long it was.
 */
export const deltasFor = () => {
  const sent = new Map<string, number>()
  return (event: Watched): Watched | undefined => {
    if (event._tag !== 'Streaming') return event
    const before = sent.get(event.itemId)
    sent.delete(event.itemId)
    sent.set(event.itemId, event.text.length)
    const oldest = sent.keys().next()
    if (sent.size > SENT_KEPT && oldest.done !== true) sent.delete(oldest.value)
    if (before === event.text.length) return undefined
    const offset = before !== undefined && before < event.text.length ? before : 0
    return { ...event, text: event.text.slice(offset), offset }
  }
}

export class Live extends Context.Service<
  Live,
  {
    publish(event: LiveEvent): Effect.Effect<void>
    /** Events from the moment the stream is run. */
    readonly events: Stream.Stream<LiveEvent>
    /** Events from the moment this returns, for as long as the scope lasts: nothing published after it is missed. */
    readonly subscribe: Effect.Effect<Stream.Stream<LiveEvent>, never, Scope.Scope>
    /**
     * Events from the moment this returns, for as long as the scope lasts, in a queue of the listener's own, each offered
     * in the step that publishes it: for a loop, which takes them through the registry (`loop.stream`), so from the moment
     * one is published the loop isn't settled until it has handled it (kit/background/listeners.ts).
     */
    readonly listen: Effect.Effect<Queue.Dequeue<LiveEvent>, never, Scope.Scope>
    /**
     * What is being drafted now, each thread's latest `Drafting` that still has drafts: a window that starts watching in the
     * middle of a turn is told them at once, rather than only at the next change, which may be long in coming.
     */
    readonly drafting: Effect.Effect<ReadonlyArray<LiveEvent>>
  }
>()('@althar/runtime/Live') {
  static readonly layer: Layer.Layer<Live> = Layer.sync(Live, () => {
    // Unbounded: the runtime's own listeners must never miss a turn's end or a call for the person, and each takes what
    // comes as it comes. A client's watch, which may stall, takes from it as events come too, and holds the newest of each
    // thing for the client (`newestOf`), so a window that stops reading doesn't make this grow.
    const heard = listeners<LiveEvent>()
    const drafting = new Map<string, LiveEvent>()
    return Live.of({
      publish: (event) =>
        Effect.suspend(() => {
          if (event._tag === 'Drafting')
            if (event.drafts.length === 0) drafting.delete(event.threadId)
            else drafting.set(event.threadId, event)
          return heard.tell(event)
        }),
      drafting: Effect.sync(() => [...drafting.values()]),
      events: Stream.unwrap(Effect.map(heard.listen, Stream.fromQueue)),
      subscribe: Effect.map(heard.listen, Stream.fromQueue),
      listen: heard.listen,
    })
  })
}
