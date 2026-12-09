import { Deferred, Effect, Exit, Stream } from 'effect'

import type { FeedPositions } from '../workspaces/identities'
import type { HeardEvent, HeardLiveLaneEvent, WatchEvent } from '../api/workspace'

/*
 * What the cases share: a watch heard as it goes, waited on by what it hears rather than by the clock, and a case's
 * checks, which fail it saying what was seen. Nothing here sleeps: a wait is over when an event makes it so, and the
 * runner's own time for the case bounds it.
 */

/** A case's check that didn't hold, with what was seen. */
export class Unconformed extends Error {
  override readonly name = 'Unconformed'
}

/** Fails the case unless `holds`, saying what didn't and what was seen. */
export const ensure = (holds: boolean, what: string, seen?: unknown): Effect.Effect<void> =>
  holds ? Effect.void : Effect.die(new Unconformed(seen === undefined ? what : `${what}\nSeen: ${canonical(seen)}`))

/** As JSON with its keys in order, so two alike are the same text however each was put together. */
export const canonical = (value: unknown): string =>
  JSON.stringify(value, (_, one: unknown) =>
    one !== null && typeof one === 'object' && !Array.isArray(one)
      ? Object.fromEntries(Object.entries(one).sort(([a], [b]) => a.localeCompare(b)))
      : one,
  ) ?? 'undefined'

/** Fails the case unless the two are alike, field by field. */
export const same = (actual: unknown, expected: unknown, what: string): Effect.Effect<void> =>
  canonical(actual) === canonical(expected)
    ? Effect.void
    : Effect.die(new Unconformed(`${what}\nExpected: ${canonical(expected)}\nGot:      ${canonical(actual)}`))

/** The changes a watch heard, in the order it heard them. */
export const changesIn = (heard: ReadonlyArray<HeardEvent>) => heard.flatMap((event) => (event._tag === 'Changed' ? [event] : []))

type Changed = Extract<WatchEvent, { readonly _tag: 'Changed' }>
type Restart = Extract<WatchEvent, { readonly _tag: 'SnapshotRequired' }>

/** The logs to read again a watch heard, in order. */
export const restartsIn = (heard: ReadonlyArray<HeardEvent>): ReadonlyArray<Restart> =>
  heard.flatMap((event) => (event._tag === 'SnapshotRequired' ? [event] : []))

/**
 * Every event a stream gives, from now until the scope closes, as it gives them; `until`, over once what it heard
 * passes a check (failing the case where the stream ended first); and `upTo`, once it has heard each log as far as
 * `positions` say it stands, by a change there or a place it was told to go on from.
 */
export const hearing = <A extends HeardEvent | HeardLiveLaneEvent>(stream: Stream.Stream<A, unknown>) =>
  Effect.gen(function* () {
    const heard: Array<A> = []
    let ended: Exit.Exit<void, unknown> | undefined
    const waiting = new Set<() => void>()
    const wake = () => {
      for (const one of waiting) one()
    }
    yield* Effect.forkScoped(
      Stream.runForEach(stream, (event) =>
        Effect.sync(() => {
          heard.push(event)
          wake()
        }),
      ).pipe(
        Effect.onExit((exit) =>
          Effect.sync(() => {
            ended = exit
            wake()
          }),
        ),
      ),
    )
    const until = (check: (heard: ReadonlyArray<A>) => boolean, what: string) =>
      Effect.suspend(() => {
        if (check(heard)) return Effect.void
        const done = Deferred.makeUnsafe<void>()
        const look = () => {
          if (!check(heard) && ended === undefined) return
          waiting.delete(look)
          Deferred.doneUnsafe(done, Exit.void)
        }
        waiting.add(look)
        return Effect.andThen(
          Deferred.await(done),
          Effect.suspend(() => ensure(check(heard), `The watch ended before ${what}`, { ended: ended?._tag, heard })),
        )
      })
    /** Where it stands in each log: the last place heard of it, or told to go on from. */
    const reached = (log: string) => {
      let at = -1
      for (const event of heard as ReadonlyArray<HeardEvent>)
        if (event._tag === 'Changed' && event.log === log) at = Math.max(at, event.sequence)
        else if (event._tag === 'SnapshotRequired' && event.log === log) at = Math.max(at, event.position?.sequence ?? -1)
      return at
    }
    const upTo = (positions: FeedPositions, from?: FeedPositions) =>
      until(
        () =>
          positions.logs.every(
            ({ log, sequence }) => sequence <= (from?.logs.find((one) => one.log === log)?.sequence ?? 0) || reached(log) >= sequence,
          ),
        `it heard every log as far as ${canonical(positions.logs)}`,
      )
    return { heard: heard as ReadonlyArray<A>, until, upTo, reached }
  })

/** Where a client stands in each log after what it heard, from where it began: as a client keeps its places. */
export const keptAfter = (from: FeedPositions, heard: ReadonlyArray<HeardEvent>): FeedPositions => {
  const kept = new Map(from.logs.map((place) => [place.log, place]))
  for (const event of heard)
    if (event._tag === 'Changed')
      kept.set(event.log, { log: event.log, sequence: event.sequence, checkpoint: (event satisfies Changed).checkpoint })
    else if (event._tag === 'SnapshotRequired') {
      if (event.position === null) kept.delete(event.log)
      else kept.set(event.log, event.position)
    }
  return { workspaceId: from.workspaceId, logs: [...kept.values()] }
}
