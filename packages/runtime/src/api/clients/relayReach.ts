import { type ApiError, codedError, type RelayMissed, type RelayReach } from '@althar/contracts'
import { Context, Effect, Layer, Semaphore } from 'effect'

import { ClientIdentities } from './identities'

/*
 * Reach this computer from anywhere, as the workspace keeps it for its windows: whether it is wanted, how it stands, and the
 * last paired device that couldn't reach the workspace away from its network. The host that runs the relay (the desktop's
 * own workspace) gives it a control to switch it and tells it how it stands as that changes; a workspace with no such host can't
 * be switched from a window, and says so. A device that couldn't reach the workspace is remembered only while the relay
 * isn't on, as the one line that says why it would help.
 */

/** How the relay stands, as the host that runs it says. */
export type RelayStanding = Pick<RelayReach, 'on' | 'state' | 'why' | 'problem'>

/** What the host that runs the relay does when a window asks: keeps and acts on the switch, or makes a new relay key. */
export interface RelayControl {
  readonly set: (on: boolean) => Effect.Effect<void, ApiError>
  readonly newKey: Effect.Effect<void, ApiError>
}

const OFF: RelayStanding = { on: false, state: 'off' }

export class RelayReaches extends Context.Service<
  RelayReaches,
  {
    read(): Effect.Effect<RelayReach>
    /**
     * A window's switch, made once the switches before it are; `allowed` is asked again then, just before the host is
     * told, and where it says no the switch is refused as one no host takes (the Accounts flag gone off meanwhile, say).
     */
    set(on: boolean, allowed?: Effect.Effect<boolean>): Effect.Effect<RelayReach, ApiError>
    newKey(allowed?: Effect.Effect<boolean>): Effect.Effect<RelayReach, ApiError>
    /** A paired device back on the workspace's network couldn't reach it from away at `at`, with no relay to try. */
    missed(deviceId: string, at: number): Effect.Effect<void, ApiError>
    /** The host that runs the relay lets a window switch it, standing as given. */
    switchable(control: RelayControl, standing: RelayStanding): Effect.Effect<void>
    /** The host says how the relay stands now. */
    stands(standing: RelayStanding): Effect.Effect<void>
  }
>()('@althar/runtime/RelayReaches') {
  static readonly layer = Layer.effect(
    RelayReaches,
    Effect.gen(function* () {
      const identities = yield* ClientIdentities
      const lock = yield* Semaphore.make(1)
      let control: RelayControl | null = null
      let standing: RelayStanding = OFF
      let missed: RelayMissed | null = null
      const stand = (next: RelayStanding) => {
        standing = next
        // On, a device's try from away is answered: it reaches the workspace now.
        if (next.state === 'on') missed = null
      }
      const read = () =>
        Effect.sync((): RelayReach => ({
          switchable: control !== null,
          ...standing,
          ...(missed === null || standing.state === 'on' ? {} : { missed }),
        }))
      const controlled = (
        act: (given: RelayControl) => Effect.Effect<void, ApiError>,
        allowed: Effect.Effect<boolean> = Effect.succeed(true),
      ) =>
        Effect.gen(function* () {
          if (control === null || !(yield* allowed)) return yield* codedError({ _tag: 'Forbidden', why: 'network' })
          yield* act(control)
          return yield* read()
        }).pipe((effect) => lock.withPermit(effect))
      return RelayReaches.of({
        read,
        set: (on, allowed) => controlled((given) => given.set(on), allowed),
        newKey: (allowed) => controlled((given) => given.newKey, allowed),
        missed: (deviceId, at) =>
          Effect.gen(function* () {
            if (standing.state === 'on') return
            const device = yield* identities.lookup(deviceId)
            if (device === undefined || device.revokedAt !== null) return
            // The latest try is the one said: an older one, told late, doesn't take its place.
            if (missed !== null && missed.at >= at) return
            missed = { deviceId, name: device.name, at }
          }),
        switchable: (given, initially) =>
          Effect.sync(() => {
            control = given
            stand(initially)
          }),
        stands: (next) => Effect.sync(() => stand(next)),
      })
    }),
  )
}
