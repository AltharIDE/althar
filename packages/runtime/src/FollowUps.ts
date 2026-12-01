import { Ids, newId, type ProjectId } from '@althar/domain'
import { Cause, Context, type Crypto, Deferred, Effect, Exit, type Fiber, Layer, Option, Schema, Scope } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import { Background } from './Background'
import { Instance } from './Instance'
import type { LiveEvent } from './Live'
import { change, timestamp } from './records'

/*
 * What follows from a change, owed in the transaction that makes it and done by name (docs/plans/refactor.md, 2.2; the
 * outbox of docs/architecture/07, "Transaction and effect pattern"). It is a work item, held by the launch that owes it.
 * Once the change is all done, each reaction to it is given it as work of its own by name, one after another in the
 * order the changes came; once every reaction, and the work each handed on (`later`), is over, the work item is done. A
 * launch that stops before then leaves it owed, and the next gives it again, saying so (`afterRestart`): a reaction does
 * then what a restart still needs, and nothing it may have done already. So a crash between a change and what follows
 * from it loses nothing, and a test waits for what follows by settling the registry, not by looking until it shows.
 * Everything here is known to the registry from the moment it is owed until it is done. Live stays what happens now, for
 * the window and for what looks while work runs. First: a turn's end.
 */

/** A turn's end, as Live says it and what follows from it is given it. */
export type TurnEnd = Extract<LiveEvent, { readonly _tag: 'TurnEnded' }>

/** How a reaction is given a turn's end. */
export interface Given {
  /** Owed by an earlier launch, which stopped before all that follows from it was done: some of it may be done already. */
  readonly afterRestart: boolean
}

/** What follows from a turn's end, owed: for the turn to give once its end is all done, or let go. */
export interface Owed {
  readonly id: string
  readonly turn: TurnEnd
  /** Done as it is given or let go: until then, `settle` waits for it. */
  readonly given: Deferred.Deferred<void>
}

/** The kind of work item a turn's end owes. */
const TURN_ENDED = 'turn_ended'

/**
 * How long a launch holds what it owes, as outward's actions do: a lease nothing reads yet, as a launch's own is never
 * taken from it, and an earlier launch's is taken at the next (`resume`).
 */
const LEASE_MILLIS = 5 * 60_000

/** A turn's end as its work item keeps it. */
const Kept = Schema.Struct({
  threadId: Schema.String,
  turnId: Schema.String,
  state: Schema.String,
  compacting: Schema.optionalKey(Schema.Literal(true)),
  errorClass: Schema.optionalKey(Schema.String),
  failure: Schema.optionalKey(Schema.String),
  stopReason: Schema.optionalKey(Schema.String),
})
const decodeKept = Schema.decodeUnknownEffect(Schema.fromJsonString(Kept))

/** What of a follow-up is still to end: each reaction given it, and the work each handed on. Once none is, it is done. */
interface Left {
  readonly id: string
  count: number
}

/** The follow-up a reaction is at, so the work it hands on counts toward it. */
const Following = Context.Reference<Left | undefined>('@althar/runtime/FollowUps/Following', { defaultValue: () => undefined })

/** Where a reaction keeps its place among what its module hears on Live: for a turn's end of this launch. */
interface Place {
  /** Done as the module hears the turn's end there, after all it heard before. */
  readonly reached: Deferred.Deferred<void>
  /** Done as the reaction is over: what the module hears after it waits until then. */
  readonly handled: Deferred.Deferred<void>
}

interface Reaction {
  readonly name: string
  readonly react: (turn: TurnEnd, given: Given) => Effect.Effect<void>
  /** Its module's: what it is given stops with it. */
  readonly scope: Scope.Scope
  /** Done once the last turn's end it was given is over: the next waits for it. */
  last: Deferred.Deferred<void>
  /** By turn, kept only for a reaction in its place (`inPlace`). */
  readonly places: Map<string, Place> | undefined
}

export class FollowUps extends Context.Service<
  FollowUps,
  {
    /**
     * In the transaction that ends a turn: what follows from its end is owed, as a work item this launch holds. Until it
     * is given (`release`) or let go (`drop`), `settle` waits for it.
     */
    readonly turnEnded: (projectId: ProjectId, turn: TurnEnd) => Effect.Effect<Owed, SqlError.SqlError, SqlClient.SqlClient | Crypto.Crypto>
    /**
     * Once the turn's end is all done: each reaction is given it. Said just before Live says the turn ended, with nothing
     * between, so a reaction in its place never waits for a turn's end Live won't say.
     */
    readonly release: (owed: Owed) => Effect.Effect<void>
    /** What a turn's end owed, let go where the turn failed before it was said: the next launch gives it. */
    readonly drop: (owed: Owed) => Effect.Effect<void>
    /**
     * A reaction to every turn's end, given each as work of its own by name (`fork`), in its module's scope, once the one
     * before it is over: one at a time, in the order turns ended. One that fails is logged, and the turn's end is done
     * with it as with one that went through; one stopped, as the runtime closes, leaves it owed. A reaction `inPlace` is
     * for a module that still hears other events on Live: each turn's end of this launch waits for the module to hear it
     * there, and what the module hears after waits for the reaction, so the two keep the order things happened in. The
     * module calls what this gives with each event it hears, first.
     */
    readonly afterTurn: (
      name: string,
      react: (turn: TurnEnd, given: Given) => Effect.Effect<void>,
      options?: { readonly inPlace?: boolean },
    ) => Effect.Effect<(event: LiveEvent) => Effect.Effect<void>, never, Scope.Scope>
    /**
     * Work a reaction hands to a fiber of its own, forked by name in `scope` through the registry (`fork`): what follows
     * from the turn's end is done once it ends too. Outside a reaction, a fork by name and no more.
     */
    readonly later: <A, E>(name: string, effect: Effect.Effect<A, E>, scope: Scope.Scope) => Effect.Effect<Fiber.Fiber<A, E>>
    /** At launch, once every reaction listens: what an earlier launch owed and didn't finish, given again. */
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

      const held = (at: string) => ({
        claimedByInstanceId: instance.id,
        leaseExpiresAt: new Date(Date.parse(at) + LEASE_MILLIS).toISOString(),
      })

      /** Marked done, by name, as work of its own from the moment nothing of it is left. */
      const done = (id: string) =>
        Effect.asVoid(
          background.fork(
            'FollowUps.done',
            Effect.gen(function* () {
              yield* change('work_items', id, {
                state: 'done',
                claimedByInstanceId: null,
                leaseExpiresAt: null,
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

      const end = (left: Left) =>
        Effect.suspend(() => {
          left.count -= 1
          return left.count === 0 ? done(left.id) : Effect.void
        })

      /** Gives a turn's end to one reaction, after the last it was given. */
      const giveTo = (reaction: Reaction, turn: TurnEnd, left: Left, afterRestart: boolean) =>
        Effect.suspend(() => {
          const place =
            afterRestart || reaction.places === undefined
              ? undefined
              : { reached: Deferred.makeUnsafe<void>(), handled: Deferred.makeUnsafe<void>() }
          if (place !== undefined) reaction.places?.set(turn.turnId, place)
          const before = reaction.last
          const over = Deferred.makeUnsafe<void>()
          reaction.last = over
          const work = Effect.gen(function* () {
            yield* Deferred.await(before)
            if (place !== undefined) yield* Deferred.await(place.reached)
            yield* reaction.react(turn, { afterRestart }).pipe(
              Effect.catchCause((cause) =>
                Cause.hasInterruptsOnly(cause)
                  ? Effect.failCause(cause)
                  : Effect.logWarning(`Could not do what follows a turn's end (${reaction.name})`, cause),
              ),
              Effect.provideService(Following, left),
            )
            yield* end(left)
          }).pipe(
            Effect.ensuring(
              Effect.sync(() => {
                Deferred.doneUnsafe(over, Exit.void)
                if (place === undefined) return
                reaction.places?.delete(turn.turnId)
                Deferred.doneUnsafe(place.handled, Exit.void)
              }),
            ),
          )
          return Effect.asVoid(background.fork(reaction.name, work, reaction.scope))
        })

      /** Gives a turn's end to every reaction listening now. */
      const give = (turn: TurnEnd, id: string, afterRestart: boolean) =>
        Effect.suspend(() => {
          const left: Left = { id, count: reactions.size }
          if (left.count === 0) return done(id)
          return Effect.forEach(reactions, (reaction) => giveTo(reaction, turn, left, afterRestart), { discard: true })
        })

      return FollowUps.of({
        turnEnded: (projectId, turn) =>
          Effect.gen(function* () {
            // The caller's, in the transaction that ends the turn.
            const sql = yield* SqlClient.SqlClient
            const at = yield* timestamp
            const id = yield* newId(Ids.workItem)
            const { _tag, ...kept } = turn
            yield* sql`INSERT INTO work_items ${sql.insert({
              id,
              projectId,
              kind: TURN_ENDED,
              subjectType: 'turn_delivery',
              subjectId: turn.turnId,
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
            return { id, turn, given }
          }),
        release: (owed) =>
          Effect.suspend(() =>
            Deferred.isDoneUnsafe(owed.given)
              ? Effect.void
              : Effect.andThen(
                  give(owed.turn, owed.id, false),
                  Effect.sync(() => void Deferred.doneUnsafe(owed.given, Exit.void)),
                ),
          ),
        drop: (owed) => Effect.sync(() => void Deferred.doneUnsafe(owed.given, Exit.void)),
        afterTurn: (name, react, options = {}) =>
          Effect.gen(function* () {
            const reaction: Reaction = {
              name,
              react,
              scope: yield* Scope.Scope,
              last: Deferred.makeUnsafe(),
              places: options.inPlace === true ? new Map() : undefined,
            }
            Deferred.doneUnsafe(reaction.last, Exit.void)
            reactions.add(reaction)
            yield* Effect.addFinalizer(() => Effect.sync(() => void reactions.delete(reaction)))
            return (event: LiveEvent) =>
              Effect.suspend(() => {
                const place = event._tag === 'TurnEnded' ? reaction.places?.get(event.turnId) : undefined
                if (place === undefined) return Effect.void
                Deferred.doneUnsafe(place.reached, Exit.void)
                return Deferred.await(place.handled)
              })
          }),
        later: (name, effect, scope) =>
          Effect.gen(function* () {
            const left = yield* Following
            if (left === undefined) return yield* background.fork(name, effect, scope)
            left.count += 1
            // Stopped as the runtime closes, it leaves what follows owed, for the next launch.
            const counted = effect.pipe(
              Effect.onExit((exit) => (Exit.isFailure(exit) && Cause.hasInterruptsOnly(exit.cause) ? Effect.void : end(left))),
            )
            return yield* background.fork(name, counted, scope)
          }),
        resume: Effect.gen(function* () {
          const owed = yield* sql<{ id: string; payload: string; attempts: number }>`
            SELECT id, payload, attempts FROM work_items
            WHERE kind = ${TURN_ENDED} AND state = 'claimed' AND claimed_by_instance_id <> ${instance.id}
            ORDER BY created_at, rowid`
          for (const row of owed) {
            const at = yield* timestamp
            const kept = yield* Effect.option(decodeKept(row.payload))
            if (Option.isNone(kept)) {
              yield* change('work_items', row.id, {
                state: 'failed',
                claimedByInstanceId: null,
                leaseExpiresAt: null,
                lastError: 'What it keeps of its turn’s end couldn’t be read.',
                updatedAt: at,
              })
              continue
            }
            // This launch's now: one that stops before it is done leaves it to the next, which counts another attempt.
            yield* change('work_items', row.id, { ...held(at), attempts: row.attempts + 1, updatedAt: at })
            yield* give({ _tag: 'TurnEnded', ...kept.value }, row.id, true)
          }
        }).pipe(
          Effect.provideService(SqlClient.SqlClient, sql),
          Effect.catchCause((cause) => Effect.logWarning('Could not give again what an earlier launch owed', cause)),
        ),
      })
    }),
  )
}
