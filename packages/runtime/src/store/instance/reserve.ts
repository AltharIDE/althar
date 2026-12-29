import { randomBytes } from 'node:crypto'
import { existsSync, unlinkSync } from 'node:fs'
import { statfs, unlink, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'

import { Context, Deferred, Duration, Effect, Layer } from 'effect'

import { outOfRoom } from '../../kit/errors/diskFull'
import { Background } from '../../kit/background/background'
import { RuntimeConfig } from './config'

/*
 * Room kept for saying that there is none. With its disk full the store takes nothing: not that a turn ended, nor that an
 * agent couldn't start, and what the record doesn't say no window hears, so a conversation would be "Thinking" until Althar
 * is opened again. So a few megabytes are kept beside the store in a file of no use, and let go the first time a write finds
 * no room: what is written then says what happened, at once and through the record, as anything else is said. Kept again
 * once the disk has plenty.
 *
 * Where that room is gone too, as with a build beside Althar taking all there is, what must be written is held here and tried
 * again until it is (`kept`); Althar opened again before then finds it as it finds any turn left open (reconcile.ts), as it
 * does what had no room as it quit, which waits for none.
 */

/** How much is kept: what says how the turns under way ended, many times over. */
const KEPT = 4 * 1024 * 1024
/** Kept only where the disk has as much free as this: it is no help to be what fills it. */
const PLENTY = 256 * 1024 * 1024
const LOOK_EVERY = Duration.minutes(1)
const TRY_EVERY = Duration.seconds(1)

/** What the person reads of it. */
export const FULL_WORDS = {
  title: 'This computer’s disk is full.',
  start: 'Althar couldn’t save what it needs to start. Free some space, then try again.',
  turn: 'Althar couldn’t save all of this answer. Free some space, then try again.',
}

export class Reserve extends Context.Service<
  Reserve,
  {
    /** Runs a write, and once more with the room kept for it where there was none. */
    readonly written: <A, E, R>(write: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>
    /** The same for what can't be left unwritten: tried again while there is no room, until it is. */
    readonly kept: <A, E, R>(write: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>
    /** Althar quits: what waits for room, and what would, is tried once more and no longer waited for. */
    readonly leaving: Effect.Effect<void>
    /** Lets the room go after a write that isn't run again, for those that come after it. */
    readonly letGo: Effect.Effect<void>
  }
>()('@althar/runtime/Reserve') {
  /** Beside the store's file, `database`; one in memory has none, and nothing kept. */
  static readonly layer = (database: string) =>
    Layer.effect(
      Reserve,
      Effect.gen(function* () {
        const { reserve } = yield* RuntimeConfig
        const file = database === ':memory:' ? undefined : join(dirname(database), 'kept-room')
        const every = reserve?.every ?? TRY_EVERY
        const take = Effect.tryPromise(async () => {
          if (file === undefined || existsSync(file)) return
          const disk = await statfs(dirname(file))
          if (disk.bavail * disk.bsize < PLENTY) return
          // Nothing a disk could keep in less: it is the room that is wanted.
          await writeFile(file, randomBytes(KEPT)).catch(async (error: unknown) => {
            await unlink(file).catch(() => undefined)
            throw error
          })
        }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep room beside the store', cause)))
        yield* (yield* Background).every('Reserve.take', LOOK_EVERY, take, { first: 'now' })

        /** Lets the room go; whether there was any. */
        const freed = Effect.suspend(() => {
          if (file === undefined || !existsSync(file)) return Effect.succeed(false)
          unlinkSync(file)
          return Effect.as(Effect.logWarning('The disk is full: the room kept beside the store is let go'), true)
        })
        const written = <A, E, R>(write: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> =>
          Effect.catchCause(write, (cause) =>
            outOfRoom(cause) ? Effect.flatMap(freed, (room) => (room ? write : Effect.failCause(cause))) : Effect.failCause(cause),
          )
        const left = yield* Deferred.make<void>()
        const kept = <A, E, R>(write: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> =>
          Effect.catchCause(written(write), (cause) =>
            Effect.gen(function* () {
              if (!outOfRoom(cause) || (yield* Deferred.isDone(left))) return yield* Effect.failCause(cause)
              yield* Effect.race(Effect.sleep(every), Deferred.await(left))
              return yield* kept(write)
            }),
          )
        return Reserve.of({ written, kept, leaving: Effect.asVoid(Deferred.succeed(left, undefined)), letGo: Effect.asVoid(freed) })
      }),
    )
}
