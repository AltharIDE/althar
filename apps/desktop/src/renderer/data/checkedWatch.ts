import { ApiError, FeedPositions, type FeedPosition, type ProjectList, type WatchEvent, refusedAs } from '@althar/contracts'
import { Effect, Schema, Stream } from 'effect'

const snapshotRequired = () =>
  new ApiError({ reason: 'SnapshotRequired', message: 'This home’s history changed. Read a fresh snapshot before continuing.' })

/** Whether a place can be one of a log's: none before its first change, and a change's checkpoint at every other. */
const placed = (position: FeedPosition) => (position.sequence === 0) === (position.checkpoint === null)

/** Why places a read says aren't the window's to watch from: another home's, or one that can't be a log's. */
const refusal = (positions: FeedPositions, homeId: string): ApiError | undefined =>
  positions.homeId !== homeId
    ? new ApiError({ reason: 'HomeMismatch', message: 'This snapshot belongs to another home.' })
    : positions.logs.every(placed)
      ? undefined
      : snapshotRequired()

/** Where a read says each of the home's logs stood, checked as the window opens: this home's, each a place a log can have. */
export const checkedPositions = (value: unknown, homeId: string): FeedPositions => {
  const positions = Schema.decodeUnknownSync(FeedPositions)(value)
  const refused = refusal(positions, homeId)
  if (refused !== undefined) throw refused
  return positions
}

/**
 * Where the window stands in each of a home's logs, as it hears them: what it watches again from. A change goes on to
 * the window where it is the one after its log's place, and the one there again is passed over. Any other means the log
 * went on without the window or back under it, so the log is read again from that change, as the home says of a log
 * it can't go on with (`SnapshotRequired`), and the others go on. A log the window holds no place in begins where it
 * first hears it: one begun while it watches, which the home sends from its start, or an archived project's, which the
 * home only follows. A place the home says that no log can have fails the watch.
 */
export const keptPlaces = (from: FeedPositions) => {
  const places = new Map(from.logs.map((place) => [place.log, place]))
  return {
    positions: (): FeedPositions => ({ homeId: from.homeId, logs: [...places.values()] }),
    heard: (event: WatchEvent): Effect.Effect<WatchEvent | undefined, ApiError> => {
      if (event._tag === 'SnapshotRequired') {
        if (event.position === null) places.delete(event.log)
        else if (placed(event.position)) places.set(event.log, event.position)
        else return Effect.fail(snapshotRequired())
        return Effect.succeed(event)
      }
      if (event._tag !== 'Changed') return Effect.succeed(event)
      const held = places.get(event.log)
      const place = { log: event.log, sequence: event.sequence, checkpoint: event.checkpoint }
      places.set(event.log, place)
      if (held === undefined) return Effect.succeed(event)
      if (event.sequence === held.sequence && event.checkpoint === held.checkpoint) return Effect.succeed(undefined)
      if (event.sequence !== held.sequence + 1)
        return Effect.succeed({
          _tag: 'SnapshotRequired',
          log: event.log,
          why: event.sequence > held.sequence ? 'moved' : 'mismatch',
          position: place,
        })
      return Effect.succeed(event)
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
    let kept = keptPlaces(initial)
    let resnapshotted = false
    for (;;) {
      const result = yield* Stream.runForEach(
        Stream.onStart(
          api.watch(kept.positions()),
          Effect.sync(() => started?.()),
        ),
        (event) =>
          Effect.flatMap(kept.heard(event), (shown) =>
            Effect.try({
              try: () => {
                if (shown?._tag === 'Changed') resnapshotted = false
                if (shown !== undefined) listener(shown)
              },
              catch: (error) => (error instanceof ApiError ? error : snapshotRequired()),
            }),
          ),
      ).pipe(Effect.result)
      // The whole watch refused: places the home doesn't take as its own. Read afresh, once, and everything read again.
      if (result._tag === 'Failure' && refusedAs(result.failure, 'SnapshotRequired') && !resnapshotted) {
        resnapshotted = true
        const snapshot = yield* api.snapshot()
        const positions = yield* Schema.decodeUnknownEffect(FeedPositions)(snapshot.positions).pipe(Effect.mapError(snapshotRequired))
        const refused = refusal(positions, homeId)
        if (refused !== undefined) return yield* Effect.fail(refused)
        kept = keptPlaces(positions)
        yield* Effect.sync(() => reset?.())
      } else if (result._tag === 'Failure') return yield* Effect.fail(result.failure)
      else
        return yield* Effect.fail(
          new ApiError({ reason: 'ConnectionClosed', message: 'The home disconnected. Its work continues; reconnect to carry on.' }),
        )
    }
  })
