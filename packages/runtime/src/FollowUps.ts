import { Ids, newId, type ProjectId } from '@althar/domain'
import { Cause, Context, Deferred, Duration, Effect, Exit, type Fiber, Layer, Option, Schema, Scope, Stream } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'

import { Background } from './Background'
import { redact } from './diagnostics'
import { Instance } from './Instance'
import type { LiveEvent } from './Live'
import { change, refusedOr, timestamp } from './records'

/*
 * What follows from a change, owed in the transaction that makes it and done by name (docs/plans/refactor.md, 2.2; the
 * outbox of docs/architecture/07, "Transaction and effect pattern"). It is a work item, held by the launch that owes it.
 * Once the change is all done, each reaction to it is given it as work of its own by name, one at a time: in the order
 * its module hears the changes on Live where it still hears other things there, else in the order they came. Once every
 * reaction, and the work each handed on (`later`), is over, the work item is done. A launch that stops before then leaves
 * it owed, and the next gives it again once every reaction listens (`resume`), saying so (`afterRestart`): a reaction does
 * then what a restart still needs, and nothing it may have done already. Those go first, in the order they were owed;
 * nothing of the new launch's, nor what its module hears on Live, runs beside them. So a crash between a change and what follows
 * from it loses nothing, and a test waits for what follows by settling the registry, not by looking until it shows.
 * Everything here is known to the registry from the moment it is owed until it is done, and kept a week after, to read how
 * it went, then swept. Live stays what happens now, for the window and for what looks while work runs. So far: a turn's end,
 * a session's end, and the person's answer to a call its agent set aside.
 */

/** A turn's end, as Live says it and what follows from it is given it. */
export type TurnEnd = Extract<LiveEvent, { readonly _tag: 'TurnEnded' }>

/** A session's end, as Live says it. */
export type SessionEnd = Extract<LiveEvent, { readonly _tag: 'SessionEnded' }>

/**
 * A call for the person closed, as Live says it. Owed only where something follows from it: a call its agent set aside,
 * answered, whose answer its lead is told (Situations.ts). The rest Live says, for what looks now.
 */
export type CallClosed = Extract<LiveEvent, { readonly _tag: 'AttentionClosed' }>

/** What something follows from: a turn's end, a session's, or a call's. */
export type End = TurnEnd | SessionEnd | CallClosed

/** How a reaction is given an end. */
export interface Given {
  /** Owed by an earlier launch, which stopped before all that follows from it was done: some of it may be done already. */
  readonly afterRestart: boolean
}

/** What follows from an end, owed: for its maker to give once the end is all done, or let go. */
export interface Owed {
  readonly id: string
  readonly end: End
  /** Done as it is given or let go: until then, `settle` waits for it. */
  readonly given: Deferred.Deferred<void>
}

/** The kinds of work item an end owes, one for each. */
const TURN_ENDED = 'turn_ended'
const SESSION_ENDED = 'session_ended'
const CALL_CLOSED = 'call_closed'
const KINDS = [TURN_ENDED, SESSION_ENDED, CALL_CLOSED]

/**
 * How long a launch holds what it owes, as outward's actions do: a lease nothing reads yet, as a launch's own is never
 * taken from it, and an earlier launch's is taken at the next (`resume`).
 */
const LEASE_MILLIS = 5 * 60_000

/** How long what followed from an end is kept once it is done, before it is swept (`FollowUps.sweep`). */
export const KEPT_DONE = Duration.days(7)

/** How often what was done that long ago is swept. */
const SWEEP_EVERY = Duration.hours(1)

/** What each end's work item keeps of it: all but its tag, which the work item's kind says. */
const TurnKept = Schema.Struct({
  threadId: Schema.String,
  turnId: Schema.String,
  state: Schema.String,
  compacting: Schema.optionalKey(Schema.Literal(true)),
  errorClass: Schema.optionalKey(Schema.String),
  failure: Schema.optionalKey(Schema.String),
  stopReason: Schema.optionalKey(Schema.String),
})
const SessionKept = Schema.Struct({ threadId: Schema.String, sessionId: Schema.String, state: Schema.String })
const CallKept = Schema.Struct({
  threadId: Schema.String,
  attentionId: Schema.String,
  outcome: Schema.Literals(['answered', 'withdrawn']),
  setAside: Schema.optionalKey(Schema.Struct({ title: Schema.String, decision: Schema.Literals(['allow', 'reject']) })),
})
const decodeTurn = Schema.decodeUnknownEffect(Schema.fromJsonString(TurnKept))
const decodeSession = Schema.decodeUnknownEffect(Schema.fromJsonString(SessionKept))
const decodeCall = Schema.decodeUnknownEffect(Schema.fromJsonString(CallKept))

/** The work item an end owes: its kind, and what it is of. */
const itemOf = (end: End) => {
  switch (end._tag) {
    case 'TurnEnded':
      return { kind: TURN_ENDED, subjectType: 'turn_delivery', subjectId: end.turnId }
    case 'SessionEnded':
      return { kind: SESSION_ENDED, subjectType: 'provider_session', subjectId: end.sessionId }
    case 'AttentionClosed':
      return { kind: CALL_CLOSED, subjectType: 'attention_request', subjectId: end.attentionId }
  }
}

/** Which end it is, among all of every kind: where a reaction keeps its place for it. */
const keyOf = (end: End) => {
  const item = itemOf(end)
  return `${item.kind}:${item.subjectId}`
}

/** An end as its work item keeps it, read by its kind. */
const keptOf = (kind: string, payload: string): Effect.Effect<End, Schema.SchemaError> => {
  switch (kind) {
    case TURN_ENDED:
      return Effect.map(decodeTurn(payload), (kept): End => ({ _tag: 'TurnEnded', ...kept }))
    case SESSION_ENDED:
      return Effect.map(decodeSession(payload), (kept): End => ({ _tag: 'SessionEnded', ...kept }))
    default:
      return Effect.map(decodeCall(payload), (kept): End => ({ _tag: 'AttentionClosed', ...kept }))
  }
}

/** What of a follow-up is still to end: each reaction given it, and the work each handed on. Once none is, it is done. */
interface Left {
  /** Its work item; none for an end owed nothing (`unowed`). */
  readonly id: string | undefined
  count: number
  /** What of it failed, by name and why: kept on its work item as it is done, to read how it went. */
  readonly failed: Array<string>
}

/** The follow-up a reaction is at, with its end: the work it hands on counts toward it, and says what it was for. */
interface At {
  readonly left: Left
  readonly end: End
  readonly afterRestart: boolean
}
const Following = Context.Reference<At | undefined>('@althar/runtime/FollowUps/Following', { defaultValue: () => undefined })

/**
 * What a module still hears on Live besides the ends it reacts to, with its loop's name: FollowUps runs the loop, so each
 * end this launch gives the module's reaction runs as the loop hears it there, between what came before it and what after.
 */
export interface Among {
  readonly name: string
  readonly events: Stream.Stream<LiveEvent>
  /** What the module does with each event its reaction doesn't take, one at a time, as it did when it ran its loop itself. */
  readonly heard: (event: LiveEvent) => Effect.Effect<void>
}

/** Where a reaction keeps its place among what its module hears on Live: for an end of this launch. */
interface Place {
  /**
   * Done as the module hears the end there, with nothing to wait for; or, as its loop ends without it, with what to wait
   * for first: the one let go before it, or what ran as the loop ended.
   */
  readonly reached: Deferred.Deferred<Deferred.Deferred<void> | undefined>
  /** Done as the reaction is over: what the module hears after it waits until then. */
  readonly handled: Deferred.Deferred<void>
  /** Done once it is over, whether it ran in its place or was let go. */
  readonly over: Deferred.Deferred<void>
}

/** Over already: what the first of anything waits for. */
const nothing = (): Deferred.Deferred<void> => {
  const over = Deferred.makeUnsafe<void>()
  Deferred.doneUnsafe(over, Exit.void)
  return over
}

/** How long what an earlier launch owed a reaction may take before it is said in the log to be taking long. */
export const SLOW_AGAIN = Duration.minutes(1)

interface Reaction {
  readonly name: string
  /** The ends it takes, by their tag: it is given those, and its module's loop hears the rest. */
  readonly of: ReadonlySet<string>
  readonly react: (end: End, given: Given) => Effect.Effect<void, unknown>
  /** Its module's: what it is given stops with it. */
  readonly scope: Scope.Scope
  /**
   * Done once the last end of this launch given it is over: the next waits for it, where it keeps no place. As its
   * module's loop ends, the last of those it let go.
   */
  last: Deferred.Deferred<void>
  /** Done once the last given again after a restart is over: the next of those waits for it, and all of this launch's for all. */
  lastAgain: Deferred.Deferred<void>
  /** By end, while its module's loop hears Live; undefined once it doesn't, when each waits for the one before it instead. */
  places: Map<string, Place> | undefined
  /** Said in the log this launch that what an earlier launch owed it is taking long (`ready`): it is said once. */
  saidSlow: boolean
  /** What runs in its place now, as its module's loop heard it: what it lets go as the loop ends waits for it. */
  inPlace: Deferred.Deferred<void> | undefined
}

export class FollowUps extends Context.Service<
  FollowUps,
  {
    /**
     * In the transaction that makes the end: what follows from it is owed, as a work item this launch holds. Until it is
     * given (`release`) or let go (`drop`), `settle` waits for it, so one owed in a transaction that didn't commit is let go.
     */
    readonly owe: (
      projectId: ProjectId,
      end: End,
    ) => Effect.Effect<Owed, SqlError.SqlError, SqlClient.SqlClient | SecureRandom.SecureRandom>
    /**
     * Once the end is all done: each reaction that takes it is given it. Said in one step with Live's saying it, which
     * nothing interrupts between them, so a reaction in its place never waits for an end Live won't say. Other ends may be
     * given and said between the two: a reaction in its place goes by when its module hears each, not by when it was given.
     */
    readonly release: (owed: Owed) => Effect.Effect<void>
    /** What an end owed, let go where it failed before it was said, or wasn't made: the next launch gives what was. */
    readonly drop: (owed: Owed) => Effect.Effect<void>
    /**
     * An end said with nothing owed, as where its record failed: each reaction that takes it is given it all the same, as
     * `release` gives it, so what follows goes on as when Live alone gave it. With no work item, a restart loses it.
     */
    readonly unowed: (end: End) => Effect.Effect<void>
    /**
     * A reaction to every end of the kinds it takes (`of`), given each as work of its own by name (`fork`), in its module's
     * scope, one at a time. One that fails is logged with the follow-up and kept on its work item, so it is left to fail
     * here rather than caught; the end is done with it as with one that went through. One stopped, as the runtime closes,
     * leaves it owed. Given `among`, what its module still hears on Live, FollowUps runs that
     * loop by its name, and an end of this launch runs as the loop hears it, the loop waiting for it before what it hears
     * next: the two keep the order things happened in. Should the loop end, what waits for its place goes on in the order it
     * was given, and so does all given after. Without `among`, in the order given. What an earlier launch owed, given again
     * at `resume`, goes before all of this launch's, in the order it was owed, and the loop hears nothing until it is over:
     * so a reaction given again never waits on its own module's loop, nor on what this launch gives it, which would wait on it.
     */
    readonly after: <const Of extends ReadonlyArray<End['_tag']>>(
      name: string,
      of: Of,
      react: (end: Extract<End, { readonly _tag: Of[number] }>, given: Given) => Effect.Effect<void, unknown>,
      options?: { readonly among?: Among },
    ) => Effect.Effect<void, never, Scope.Scope>
    /**
     * Work a reaction hands to a fiber of its own, forked by name in `scope` through the registry (`fork`): what follows
     * from the end is done once it ends too. Outside a reaction, a fork by name and no more. Handed on from a fiber the
     * reaction forked otherwise, once all that follows from the end is done, a defect: it would mark it done again, with what
     * failed of it.
     */
    readonly later: <A, E>(name: string, effect: Effect.Effect<A, E>, scope: Scope.Scope) => Effect.Effect<Fiber.Fiber<A, E>>
    /**
     * At launch, once every reaction listens: what an earlier launch owed and didn't finish, given again. Until it has, and
     * those are over for a reaction, nothing of this launch's runs for it, nor does its module's loop hear anything.
     */
    readonly resume: Effect.Effect<void>
  }
>()('@althar/runtime/FollowUps') {
  static readonly layer: Layer.Layer<FollowUps, never, SqlClient.SqlClient | Instance> = Layer.effect(
    FollowUps,
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const background = yield* Background
      const scope = yield* Effect.scope
      const reactions = new Set<Reaction>()
      /** Done once `resume` has given again what an earlier launch owed. */
      const resumed = Deferred.makeUnsafe<void>()
      /**
       * Once what was given again is over for a reaction, and not before: what this launch gives it waits for that. A wait
       * past `SLOW_AGAIN` is said once a launch, by the reaction's name, however many of its ends and its module's loop wait:
       * what an earlier launch owed is taking long, and the module hears nothing meanwhile.
       */
      const ready = (reaction: Reaction) =>
        Effect.andThen(
          Deferred.await(resumed),
          Effect.suspend(() =>
            Deferred.await(reaction.lastAgain).pipe(
              Effect.timeoutOrElse({
                duration: SLOW_AGAIN,
                orElse: () =>
                  Effect.andThen(
                    Effect.suspend(() => {
                      if (reaction.saidSlow) return Effect.void
                      reaction.saidSlow = true
                      return Effect.logWarning(
                        `What an earlier launch owed ${reaction.name} is taking long: it hears nothing until it is over`,
                      )
                    }),
                    Deferred.await(reaction.lastAgain),
                  ),
              }),
            ),
          ),
        )

      const held = (at: string) => ({
        claimedByInstanceId: instance.id,
        leaseExpiresAt: new Date(Date.parse(at) + LEASE_MILLIS).toISOString(),
      })

      /** Marked done, by name, as work of its own from the moment nothing of it is left, with what of it failed. */
      const done = (left: Left) =>
        Effect.asVoid(
          background.fork(
            'FollowUps.done',
            Effect.gen(function* () {
              if (left.id === undefined) return
              yield* change('work_items', left.id, {
                state: 'done',
                claimedByInstanceId: null,
                leaseExpiresAt: null,
                lastError: left.failed.length === 0 ? null : left.failed.join('; '),
                updatedAt: yield* timestamp,
              })
            }).pipe(
              Effect.provideService(SqlClient.SqlClient, sql),
              Effect.catchCause((cause) =>
                Cause.hasInterruptsOnly(cause)
                  ? Effect.failCause(cause)
                  : Effect.logWarning('Could not mark what followed a change done', cause),
              ),
            ),
            scope,
          ),
        )

      const ended = (left: Left) =>
        Effect.suspend(() => {
          left.count -= 1
          return left.count === 0 ? done(left) : Effect.void
        })

      /**
       * A reaction, or the work it handed on, failed: said in the log with the follow-up and its thread, and kept on its work
       * item. The end is done with it all the same, so it isn't given again.
       */
      const failed = (left: Left, name: string, end: End, afterRestart: boolean, cause: Cause.Cause<unknown>) =>
        Effect.andThen(
          Effect.sync(() => void left.failed.push(`${name}: ${messageOf(cause)}`)),
          Effect.logWarning(`Could not do what follows ${saidOf(end)} (${name})`, cause).pipe(
            Effect.annotateLogs({
              ...(left.id === undefined ? {} : { followUp: left.id }),
              thread: end.threadId,
              ...(afterRestart ? { afterRestart: true } : {}),
            }),
          ),
        )

      /**
       * Gives an end to one reaction. Given again after a restart, it waits for the one given again before it. Of this
       * launch, it waits until those are all over, then, in its place, for its module to hear it, else for the one given
       * before it; let go by its module's loop as it ended, for the one let go before it.
       */
      const giveTo = (reaction: Reaction, end: End, left: Left, afterRestart: boolean) =>
        Effect.suspend(() => {
          const over = Deferred.makeUnsafe<void>()
          const key = keyOf(end)
          const place =
            afterRestart || reaction.places === undefined
              ? undefined
              : { reached: Deferred.makeUnsafe<Deferred.Deferred<void> | undefined>(), handled: Deferred.makeUnsafe<void>(), over }
          if (place !== undefined) reaction.places?.set(key, place)
          let itCame: Effect.Effect<void>
          if (afterRestart) {
            const again = reaction.lastAgain
            reaction.lastAgain = over
            itCame = Deferred.await(again)
          } else {
            const before = reaction.last
            reaction.last = over
            itCame = Effect.andThen(
              ready(reaction),
              place === undefined
                ? Deferred.await(before)
                : Effect.flatMap(Deferred.await(place.reached), (after) =>
                    after === undefined ? Effect.sync(() => void (reaction.inPlace = over)) : Deferred.await(after),
                  ),
            )
          }
          const work = Effect.gen(function* () {
            yield* itCame
            yield* reaction.react(end, { afterRestart }).pipe(
              Effect.catchCause((cause) =>
                Cause.hasInterruptsOnly(cause)
                  ? Effect.failCause(cause)
                  : // A move refused under the tests isn't a reaction's failure to keep: it fails the test.
                    refusedOr(cause, failed(left, reaction.name, end, afterRestart, cause)),
              ),
              Effect.provideService(Following, { left, end, afterRestart }),
            )
            yield* ended(left)
          }).pipe(
            Effect.ensuring(
              Effect.sync(() => {
                Deferred.doneUnsafe(over, Exit.void)
                if (reaction.inPlace === over) reaction.inPlace = undefined
                if (place === undefined) return
                reaction.places?.delete(key)
                Deferred.doneUnsafe(place.handled, Exit.void)
              }),
            ),
          )
          return Effect.asVoid(background.fork(reaction.name, work, reaction.scope))
        })

      /** Gives an end to every reaction listening now that takes it. */
      const give = (end: End, id: string | undefined, afterRestart: boolean) =>
        Effect.suspend(() => {
          const takers = [...reactions].filter((reaction) => reaction.of.has(end._tag))
          const left: Left = { id, count: takers.length, failed: [] }
          if (left.count === 0) return done(left)
          return Effect.forEach(takers, (reaction) => giveTo(reaction, end, left, afterRestart), { discard: true })
        })

      /**
       * What followed from an end, done longer ago than it is kept, goes. Nothing owed goes, an earlier launch's neither, nor
       * one that failed as its end couldn't be read, which says what went wrong. It reads the whole of `work_items`, once an
       * hour, without an index of its own: the table holds about a week of these, too few for one to pay for a migration.
       */
      const sweep = Effect.gen(function* () {
        const before = new Date(Date.parse(yield* timestamp) - Duration.toMillis(KEPT_DONE)).toISOString()
        yield* sql`DELETE FROM work_items WHERE kind IN ${sql.in(KINDS)} AND state = 'done' AND updated_at < ${before}`
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not sweep what followed changes long done', cause)))
      yield* background.every('FollowUps.sweep', SWEEP_EVERY, sweep)

      return FollowUps.of({
        owe: (projectId, end) =>
          Effect.gen(function* () {
            // The caller's, in the transaction that makes the end.
            const sql = yield* SqlClient.SqlClient
            const at = yield* timestamp
            const id = yield* newId(Ids.workItem)
            const { _tag, ...kept } = end
            yield* sql`INSERT INTO work_items ${sql.insert({
              id,
              projectId,
              ...itemOf(end),
              payload: JSON.stringify(kept),
              state: 'claimed',
              ...held(at),
              attempts: 1,
              availableAt: at,
              createdAt: at,
              updatedAt: at,
            })}`
            const given = Deferred.makeUnsafe<void>()
            yield* background.fork('FollowUps.owed', Deferred.await(given), scope)
            return { id, end, given }
          }),
        release: (owed) =>
          Effect.suspend(() =>
            Deferred.isDoneUnsafe(owed.given)
              ? Effect.void
              : Effect.andThen(
                  give(owed.end, owed.id, false),
                  Effect.sync(() => void Deferred.doneUnsafe(owed.given, Exit.void)),
                ),
          ),
        drop: (owed) => Effect.sync(() => void Deferred.doneUnsafe(owed.given, Exit.void)),
        unowed: (end) => give(end, undefined, false),
        after: (name, of, react, options = {}) =>
          Effect.gen(function* () {
            const { among } = options
            const reaction: Reaction = {
              name,
              of: new Set(of),
              // What it is given is always of the kinds it takes.
              react: react as (end: End, given: Given) => Effect.Effect<void, unknown>,
              scope: yield* Scope.Scope,
              last: nothing(),
              lastAgain: nothing(),
              places: among === undefined ? undefined : new Map(),
              inPlace: undefined,
              saidSlow: false,
            }
            reactions.add(reaction)
            yield* Effect.addFinalizer(() => Effect.sync(() => void reactions.delete(reaction)))
            if (among === undefined) return
            /** The end runs as the loop hears it, and the loop goes on once it is over. */
            const reach = (end: End) =>
              Effect.suspend(() => {
                const place = reaction.places?.get(keyOf(end))
                if (place === undefined) return Effect.void
                Deferred.doneUnsafe(place.reached, Exit.succeed(undefined))
                return Deferred.await(place.handled)
              })
            /**
             * The loop ended: what waits for its place goes on in the order given, each after the one before it, the first after
             * what ran in its place as the loop ended; what is given after waits for the last of them. Its scope closing, as the
             * runtime does, says nothing; any other end is a warning, an interrupt too, as Runs' loop ends on one.
             */
            const gone = (exit: Exit.Exit<unknown, unknown>) =>
              Effect.suspend(() => {
                const waiting = [...(reaction.places?.values() ?? [])].filter((place) => !Deferred.isDoneUnsafe(place.reached))
                reaction.places = undefined
                // What is given after waits for the last let go, said before any is let go: one let go may run at once, and
                // what it sets going may give another.
                const first = reaction.inPlace ?? nothing()
                reaction.last = waiting.at(-1)?.over ?? reaction.inPlace ?? reaction.last
                let after = first
                for (const place of waiting) {
                  Deferred.doneUnsafe(place.reached, Exit.succeed(after))
                  after = place.over
                }
                return reaction.scope.state._tag === 'Closed'
                  ? Effect.void
                  : Effect.logWarning(`${among.name} stopped hearing Live: what follows goes on in the order given`, exit)
              })
            // It hears nothing until what was given again after a restart is over for its module: what came meanwhile waits.
            yield* background.run(among.name, (loop) =>
              Effect.andThen(
                ready(reaction),
                Stream.runForEach(among.events, (event) =>
                  loop.round(reaction.of.has(event._tag) ? reach(event as End) : among.heard(event)),
                ),
              ).pipe(Effect.onExit(gone)),
            )
          }),
        later: (name, effect, scope) =>
          Effect.gen(function* () {
            const at = yield* Following
            if (at === undefined) return yield* background.fork(name, effect, scope)
            const { left } = at
            // A fiber the reaction forked of its own keeps where it was, after it too: once nothing of it is left, it is done.
            if (left.count === 0)
              return yield* Effect.die(
                new Error(`${name} was handed on once what follows ${saidOf(at.end)} was done: fork it by name, not with FollowUps.later`),
              )
            left.count += 1
            // Stopped as the runtime closes, it leaves what follows owed, for the next launch; failed, it is said as a reaction is.
            const counted = effect.pipe(
              Effect.onExit((exit) =>
                Exit.isSuccess(exit)
                  ? ended(left)
                  : Cause.hasInterruptsOnly(exit.cause)
                    ? Effect.void
                    : Effect.andThen(failed(left, name, at.end, at.afterRestart, exit.cause), ended(left)),
              ),
            )
            return yield* background.fork(name, counted, scope)
          }),
        resume: Effect.gen(function* () {
          const owed = yield* sql<{ id: string; kind: string; payload: string; attempts: number }>`
            SELECT id, kind, payload, attempts FROM work_items
            WHERE kind IN ${sql.in(KINDS)} AND state = 'claimed' AND claimed_by_instance_id <> ${instance.id}
            ORDER BY created_at, rowid`
          const again: Array<End> = []
          for (const row of owed) {
            const at = yield* timestamp
            const kept = yield* Effect.option(keptOf(row.kind, row.payload))
            if (Option.isNone(kept)) {
              yield* change('work_items', row.id, {
                state: 'failed',
                claimedByInstanceId: null,
                leaseExpiresAt: null,
                lastError: 'What it keeps of what ended couldn’t be read.',
                updatedAt: at,
              })
              yield* Effect.logWarning('What an earlier launch owed couldn’t be read: it is marked failed').pipe(
                Effect.annotateLogs({ followUp: row.id, kind: row.kind }),
              )
              continue
            }
            // This launch's now: one that stops before it is done leaves it to the next, which counts another attempt.
            yield* change('work_items', row.id, { ...held(at), attempts: row.attempts + 1, updatedAt: at })
            yield* give(kept.value, row.id, true)
            again.push(kept.value)
          }
          // Said once, so a log read after a crash says what of it was followed again.
          if (again.length > 0) yield* Effect.logInfo(`Given again what an earlier launch owed: ${countedOf(again)}`)
        }).pipe(
          Effect.provideService(SqlClient.SqlClient, sql),
          Effect.catchCause((cause) => Effect.logWarning('Could not give again what an earlier launch owed', cause)),
          // Given again or not, this launch's go on once it is over.
          Effect.ensuring(Effect.sync(() => void Deferred.doneUnsafe(resumed, Exit.void))),
        ),
      })
    }),
  )
}

/** An end, in the words of a line in the log. */
const saidOf = (end: End) => (end._tag === 'TurnEnded' ? 'a turn’s end' : end._tag === 'SessionEnded' ? 'a session’s end' : 'a call closed')

/** How many ends of each kind, in the words of a line in the log: `2 turns’ ends and a session’s end`. */
const countedOf = (ends: ReadonlyArray<End>) => {
  const of = (tag: End['_tag'], one: string, many: string) => {
    const count = ends.filter((end) => end._tag === tag).length
    return count === 0 ? [] : [count === 1 ? one : `${count} ${many}`]
  }
  const said = [
    ...of('TurnEnded', 'a turn’s end', 'turns’ ends'),
    ...of('SessionEnded', 'a session’s end', 'sessions’ ends'),
    ...of('AttentionClosed', 'a call closed', 'calls closed'),
  ]
  return said.length < 2 ? said.join('') : `${said.slice(0, -1).join(', ')} and ${said.at(-1)}`
}

/** How much of what went wrong a work item keeps: a line to read, not a dump of what the error held. */
const KEPT = 500

/**
 * What a cause says went wrong, in a line: its error's message, else its tag and what it holds, as the runtime's own say it;
 * kept in the store, so with what looks like a credential taken out (diagnostics.ts), and short.
 */
const messageOf = (cause: Cause.Cause<unknown>) => {
  const error = Cause.squash(cause)
  const said = !(error instanceof Error) ? String(error) : error.message !== '' ? error.message : heldBy(error)
  const line = redact(said)
  return line.length > KEPT ? `${line.slice(0, KEPT - 1)}…` : line
}

/** An error with no message, by its tag and what it holds. */
const heldBy = (error: Error) => {
  const tag = (error as { readonly _tag?: unknown })._tag
  const held = Object.fromEntries(Object.entries(error).filter(([key]) => key !== '_tag'))
  return `${typeof tag === 'string' ? tag : error.name} ${JSON.stringify(held)}`
}
