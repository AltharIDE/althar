import * as fs from 'node:fs/promises'
import { join } from 'node:path'

import type { Host } from '@althar/runtime/host'
import { Cause, Effect, Exit, Scope, Semaphore } from 'effect'

/*
 * The private local socket the command line reaches this computer's workspace on, as a window over SSH does where this
 * computer is someone's workspace (ADR-048). It is open while the person lets the command line in (Settings › Work on this
 * computer, `commandLine`), which it is unless they turned it off: the main process says which once it has read the
 * app's preferences, and again as they switch it. Each opening is a socket and a secret of its own, published only
 * once it listens (`listenLocal`); closing it ends every connection on it and takes both away. Shut, it leaves no
 * descriptor behind, one a launch that crashed left included, so a client is told nothing listens rather than trying
 * a socket that is gone. Only the runtime that holds the profile's store gets this far, so any descriptor it finds
 * while shut is stale. Anything running as the person reaches it while it is open, agents too, so it takes no call
 * whose rules say `admin` (`listenLocal`'s `admin`): pairing a device, the phone, the relay and adding a worker stay
 * with the person, in the window.
 */

/**
 * Opens and shuts the socket as the person's switch says, the latest said winning; it shuts as the runtime stops, and
 * stays shut after. A switch runs with the runtime's services, its log included, wherever it is run from.
 */
export const localSocket = (profile: string, host: Pick<Host, 'listenLocal'>) =>
  Effect.gen(function* () {
    const services = yield* Effect.context<never>()
    const lock = yield* Semaphore.make(1)
    let open: Scope.Closeable | undefined
    let wanted = false
    let stopped = false

    const shut = Effect.suspend(() => {
      const was = open
      open = undefined
      return was === undefined ? forgetStale(profile) : Scope.close(was, Exit.void)
    })
    const start = Effect.gen(function* () {
      const scope = yield* Scope.make()
      yield* host.listenLocal(profile, { admin: false }).pipe(
        Scope.provide(scope),
        Effect.tap(() =>
          Effect.sync(() => {
            open = scope
          }),
        ),
        Effect.catch((error) =>
          Scope.close(scope, Exit.void).pipe(
            Effect.andThen(forgetStale(profile)),
            Effect.andThen(Effect.logWarning('The command line’s socket could not open', error.message)),
          ),
        ),
      )
    })
    /* What was asked last is what holds: a switch made while the one before is still opening waits for it, then goes its own way. */
    const settle = lock.withPermit(
      Effect.suspend(() => (stopped ? Effect.void : wanted ? (open === undefined ? start : Effect.void) : shut)),
    )

    yield* Effect.addFinalizer(() =>
      lock.withPermit(
        Effect.suspend(() => {
          stopped = true
          return shut
        }),
      ),
    )
    return (on: boolean) =>
      Effect.suspend(() => {
        wanted = on
        return settle
      }).pipe(
        Effect.catchCause((cause) =>
          Cause.hasInterruptsOnly(cause) ? Effect.void : Effect.logWarning('The command line’s socket could not change', cause),
        ),
        Effect.provideContext(services),
      )
  })

/** A descriptor no socket of this runtime's is behind: taken away, where the profile's API folder is a folder of its own. */
const forgetStale = (profile: string) =>
  Effect.tryPromise(async () => {
    const folder = join(profile, 'api')
    const stat = await fs.lstat(folder).catch(() => null)
    if (stat === null || !stat.isDirectory() || stat.isSymbolicLink()) return
    await fs.rm(join(folder, 'endpoint.json'), { force: true })
  }).pipe(Effect.ignore)
