import { PRESENCE_LASTS, type PresencePlace } from '@althar/contracts'
import { Clock, Context, Duration, Effect, Layer } from 'effect'

import { Background } from '../../kit/background/background'
import { Live, type LiveEvent } from './live'

/*
 * Who is looking at what (shape plan, 1.3, and "What screens show"): each connection's place, as its client last said
 * it (`SayPresence`), kept in memory and never in the store or a log. It is told on Live as it changes, so every watch
 * of what happens now hears it, and a watch that begins is told every one there is (`now`). A presence goes with its
 * connection (`leave`), or once it isn't said again within `PRESENCE_LASTS`: a client that stops without closing, as a
 * phone put away does, isn't said to be looking for long.
 */

/** How often presences not said again in time are let go: what one outlives its time by, at most. */
export const PRESENCE_SWEEP = Duration.seconds(5)

/** A connection's presence: whose, where it looks, and until when it lasts unless said again. */
interface Present {
  readonly actorId: string
  readonly deviceId: string
  readonly at: PresencePlace
  readonly until: number
}

type Told = Extract<LiveEvent, { readonly _tag: 'Presence' }>

export class Presence extends Context.Service<
  Presence,
  {
    /** A connection's person looks here now, for `PRESENCE_LASTS` from now: told only where it moved. */
    say(id: string, who: { readonly actorId: string; readonly deviceId: string }, at: PresencePlace): Effect.Effect<void>
    /** The connection closed: its presence goes, told where it had one. */
    leave(id: string): Effect.Effect<void>
    /** Every presence there is now, as a watch that begins is told them. */
    readonly now: Effect.Effect<ReadonlyArray<Told>>
  }
>()('@althar/runtime/Presence') {
  static readonly layer = Layer.effect(
    Presence,
    Effect.gen(function* () {
      const live = yield* Live
      const background = yield* Background
      const kept = new Map<string, Present>()
      const told = (id: string, present: Present, at: PresencePlace | null): Told => ({
        _tag: 'Presence',
        id,
        actorId: present.actorId,
        deviceId: present.deviceId,
        at,
      })
      const gone = (id: string) =>
        Effect.suspend(() => {
          const present = kept.get(id)
          if (present === undefined) return Effect.void
          kept.delete(id)
          return live.publish(told(id, present, null))
        })
      // Those not said again in time go, told as a closed connection's are.
      yield* background.every(
        'Presence.lapse',
        PRESENCE_SWEEP,
        Effect.gen(function* () {
          const now = yield* Clock.currentTimeMillis
          for (const [id, present] of kept) if (present.until <= now) yield* gone(id)
        }),
      )
      return Presence.of({
        say: (id, who, at) =>
          Effect.gen(function* () {
            const before = kept.get(id)
            const present = { ...who, at, until: (yield* Clock.currentTimeMillis) + PRESENCE_LASTS }
            kept.set(id, present)
            // Said again where it was, it only lasts longer: nobody is told what they know.
            const same =
              before !== undefined &&
              before.at.projectId === at.projectId &&
              before.at.threadId === at.threadId &&
              before.at.taskId === at.taskId
            if (!same) yield* live.publish(told(id, present, at))
          }),
        leave: gone,
        now: Effect.sync(() => [...kept].map(([id, present]) => told(id, present, present.at))),
      })
    }),
  )
}
