import { ApiError, FeedPositions, type FeedPosition, type ProjectList, type WatchEvent, refusedAs } from '@althar/contracts'
import { Effect, Schema, Stream } from 'effect'

const snapshotRequired = () =>
  new ApiError({ reason: 'SnapshotRequired', message: 'This home’s history changed. Read a fresh snapshot before continuing.' })
const checked = (position: FeedPosition, homeId: string): FeedPosition => {
  if (position.homeId !== homeId) throw new ApiError({ reason: 'HomeMismatch', message: 'This snapshot belongs to another home.' })
  if ((position.sequence === 0) !== (position.checkpoint === null)) throw snapshotRequired()
  return position
}

/** Where a read says each of the home's logs stood, checked: every place of this home, with a change's checkpoint where it has one. */
export const checkedPositions = (value: unknown, homeId: string): FeedPositions =>
  Schema.decodeUnknownSync(FeedPositions)(value).map((position) => checked(position, homeId))

/**
 * Where the window stands in each of a home's logs, as it hears them: what it watches again from. A change goes on to
 * the window where it is the one after its log's place, and the one there again is passed over. Any other means the log
 * went on without the window or back under it, so the log is read again from that change, as the home says of a log
 * it can't go on with (`SnapshotRequired`), and the others go on. A project's own change, on the home's log and its
 * own, goes on once.
 */
export const keptPlaces = (homeId: string, from: FeedPositions) => {
  const places = new Map(from.map((place) => [place.log, place]))
  let last: number | undefined
  return {
    positions: (): FeedPositions => [...places.values()],
    heard: (event: WatchEvent): WatchEvent | undefined => {
      if (event._tag === 'SnapshotRequired') {
        if (event.position === null) places.delete(event.log)
        else places.set(event.log, checked(event.position, homeId))
        return event
      }
      if (event._tag !== 'Changed') return event
      const held = places.get(event.log) ?? { sequence: 0, checkpoint: null }
      if (event.sequence === held.sequence && event.checkpoint === held.checkpoint) return undefined
      const place = checked({ homeId, log: event.log, sequence: event.sequence, checkpoint: event.checkpoint }, homeId)
      places.set(event.log, place)
      if (event.sequence !== held.sequence + 1)
        return { _tag: 'SnapshotRequired', log: event.log, why: event.sequence > held.sequence ? 'moved' : 'mismatch', position: place }
      if (event.cursor === last) return undefined
      last = event.cursor
      return event
    },
  }
}

/**
 * Remote feeds never fall back to an unscoped numeric cursor or replay a command after a broken connection. Each log is
 * watched from the window's own place in it; one the home can't go on with is read again on its own (`keptPlaces`).
 */
export const checkedWatch = <E>(
  api: {
    readonly watch: (positions: FeedPositions) => Stream.Stream<WatchEvent, E>
    readonly snapshot: () => Effect.Effect<ProjectList, E>
  },
  homeId: string,
  initial: FeedPositions,
  listener: (event: WatchEvent) => void,
  started?: () => void,
  reset?: () => void,
) =>
  Effect.gen(function* () {
    let kept = keptPlaces(homeId, checkedPositions(initial, homeId))
    let resnapshotted = false
    for (;;) {
      const result = yield* Stream.runForEach(
        Stream.onStart(
          api.watch(kept.positions()),
          Effect.sync(() => started?.()),
        ),
        (event) =>
          Effect.try({
            try: () => {
              const shown = kept.heard(event)
              if (shown?._tag === 'Changed') resnapshotted = false
              if (shown !== undefined) listener(shown)
            },
            catch: (error) => (error instanceof ApiError ? error : snapshotRequired()),
          }),
      ).pipe(Effect.result)
      // The whole watch refused: places the home doesn't take as its own. Read afresh, once, and everything read again.
      if (result._tag === 'Failure' && refusedAs(result.failure, 'SnapshotRequired') && !resnapshotted) {
        resnapshotted = true
        const snapshot = yield* api.snapshot()
        kept = yield* Effect.try({
          try: () => keptPlaces(homeId, checkedPositions(snapshot.positions, homeId)),
          catch: (error) => (error instanceof ApiError ? error : snapshotRequired()),
        })
        yield* Effect.sync(() => reset?.())
      } else if (result._tag === 'Failure') return yield* Effect.fail(result.failure)
      else
        return yield* Effect.fail(
          new ApiError({ reason: 'ConnectionClosed', message: 'The home disconnected. Its work continues; reconnect to carry on.' }),
        )
    }
  })
