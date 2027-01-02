import { Ids, newId, type ProjectId } from '@althar/domain'
import { Cause, Context, Deferred, Duration, Effect, Exit, type Fiber, Layer, Option, Schema, Scope } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'

import { Background } from '../../kit/background/background'
import { redact } from '../artifacts/diagnostics'
import { Instance } from '../instance/instance'
import type { LiveEvent } from '../instance/live'
import { change, refusedOr, timestamp } from './records'

/*
 * What follows from a change, owed in the transaction that makes it and done by name (docs/plans/refactor.md, 2.2; the
 * outbox of docs/architecture/07, "Transaction and effect pattern"). It is a work item, held by the launch that owes it.
 * Once the change is all done, each reaction to it is given it as work of its own by name, one at a time, in the order
 * they came. Once every reaction, and the work each handed on (`later`), is over, the work item is done. A launch that
 * stops before then leaves it owed, and the next gives it again once every reaction listens (`resume`), saying so
 * (`afterRestart`): a reaction does then what a restart still needs, and nothing it may have done already. Those go first,
 * in the order they were owed; nothing of the new launch's runs beside them. So a crash between a change and what follows
 * from it loses nothing, and a test waits for what follows by settling the registry, not by looking until it shows.
 * Everything here is known to the registry from the moment it is owed until it is done, and kept a week after, to read how
 * it went, then swept. Live stays what happens now, for the window and for what looks while work runs. So far: a turn's end,
 * a session's end, the person's answer to a call its agent set aside, the person's words, the start of a turn that carries
 * them, a task's pull request heard closed on its host, and what a lead is told of a draft of its.
 */

/** A turn's end, as Live says it and what follows from it is given it. */
export type TurnEnd = Extract<LiveEvent, { readonly _tag: 'TurnEnded' }>

/** A session's end, as Live says it. */
export type SessionEnd = Extract<LiveEvent, { readonly _tag: 'SessionEnded' }>

/**
 * A call for the person closed, as Live says it. Owed only where something follows from it: a call its agent set aside,
 * answered, whose answer its lead is told (workflow/tasks/situations.ts). The rest Live says, for what looks now.
 */
export type CallClosed = Extract<LiveEvent, { readonly _tag: 'AttentionClosed' }>

/** The person's words to a thread, accepted, as Live says it: what waits on them hears them as they send. */
export type PersonSaid = Extract<LiveEvent, { readonly _tag: 'PersonSaid' }>

/**
 * A turn's start, as Live says it. Owed only where the turn carries the person's word (`personsWord`): what waited on them
 * goes on with it (workflow/runs/runs.ts). The rest Live says, for what looks now.
 */
export type TurnStart = Extract<LiveEvent, { readonly _tag: 'TurnStarted' }>

/** An aside its lead waited only to have made a task, made one, as Live says it. */
export type AsideMade = Extract<LiveEvent, { readonly _tag: 'AsideMade' }>

/**
 * A task's pull request heard closed on its host, by its link (workflow/changes/listening.ts): where it was on the task's
 * fork, the task follows the one its branch went to in the repository the fork came from (workflow/changes/changes.ts).
 * Live doesn't say it: the task's card says it closed.
 */
export interface ChangeClosed {
  readonly _tag: 'ChangeClosed'
  readonly threadId: string
  readonly taskId: string
  readonly linkId: string
}

/**
 * What became of a draft of a lead's, an issue or changes to issues, in the words it is told (workflow/tasks/draftsTold.ts):
 * told by the command it keeps, so once. Live doesn't say it: the draft's card does.
 */
export interface DraftTold {
  readonly _tag: 'DraftTold'
  readonly threadId: string
  readonly about: 'issueDraft' | 'issueChanges'
  readonly draftId: string
  readonly commandId: string
  readonly words: string
}

/**
 * What something follows from: a turn's end, a session's, a call's, the person's words, the turn that carries them, a pull
 * request closed, an aside made a task, or what became of a lead's draft.
 */
export type End = TurnEnd | SessionEnd | CallClosed | PersonSaid | TurnStart | ChangeClosed | AsideMade | DraftTold

/** How a reaction is given an end. */
export interface Given {
  /** Owed by an earlier launch, which stopped before all that follows from it was done: some of it may be done already. */
  readonly afterRestart: boolean
}

/** What follows from an end, owed: for its maker to give once the end is all done, or let go. */
export interface Owed<Of extends End = End> {
  readonly id: string
  readonly end: Of
  /** Done as it is given or let go: until then, `settle` waits for it. */
  readonly given: Deferred.Deferred<void>
}

/** The kinds of work item an end owes, one for each. */
const TURN_ENDED = 'turn_ended'
const SESSION_ENDED = 'session_ended'
const CALL_CLOSED = 'call_closed'
const PERSON_SAID = 'person_said'
const TURN_STARTED = 'turn_started'
const ASIDE_MADE = 'aside_made'
const CHANGE_CLOSED = 'change_closed'
const DRAFT_TOLD = 'draft_told'
const KINDS = [TURN_ENDED, SESSION_ENDED, CALL_CLOSED, PERSON_SAID, TURN_STARTED, CHANGE_CLOSED, ASIDE_MADE, DRAFT_TOLD]

/** The kind of work item an end owes, by its tag: what reads the store for an end still owed names it so. */
export const kindOf = (tag: End['_tag']) =>
  ({
    TurnEnded: TURN_ENDED,
    SessionEnded: SESSION_ENDED,
    AttentionClosed: CALL_CLOSED,
    PersonSaid: PERSON_SAID,
    TurnStarted: TURN_STARTED,
    AsideMade: ASIDE_MADE,
    ChangeClosed: CHANGE_CLOSED,
    DraftTold: DRAFT_TOLD,
  })[tag]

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
  stoppedBy: Schema.optionalKey(Schema.Literals(['person', 'task_stop', 'stall', 'loop', 'connection', 'agent'])),
  refused: Schema.optionalKey(Schema.String),
})
const SessionKept = Schema.Struct({
  threadId: Schema.String,
  sessionId: Schema.String,
  state: Schema.String,
  reason: Schema.optionalKey(Schema.Literals(['stopped', 'shutdown', 'settled', 'idle'])),
  stoppedBy: Schema.optionalKey(Schema.Literals(['person', 'task_stop', 'stall', 'loop', 'connection'])),
})
const CallKept = Schema.Struct({
  threadId: Schema.String,
  attentionId: Schema.String,
  outcome: Schema.Literals(['answered', 'withdrawn']),
  setAside: Schema.optionalKey(Schema.Struct({ title: Schema.String, decision: Schema.Literals(['allow', 'reject']) })),
})
const PersonKept = Schema.Struct({ threadId: Schema.String, inputId: Schema.String })
const StartKept = Schema.Struct({
  threadId: Schema.String,
  turnId: Schema.String,
  byPerson: Schema.optionalKey(Schema.Boolean),
  personsWord: Schema.optionalKey(Schema.Boolean),
})
const AsideKept = Schema.Struct({ threadId: Schema.String, commandId: Schema.String, attentionId: Schema.NullOr(Schema.String) })
const ClosedKept = Schema.Struct({ threadId: Schema.String, taskId: Schema.String, linkId: Schema.String })
const ToldKept = Schema.Struct({
  threadId: Schema.String,
  about: Schema.Literals(['issueDraft', 'issueChanges']),
  draftId: Schema.String,
  commandId: Schema.String,
  words: Schema.String,
})
const decodeTurn = Schema.decodeUnknownEffect(Schema.fromJsonString(TurnKept))
const decodeSession = Schema.decodeUnknownEffect(Schema.fromJsonString(SessionKept))
const decodeCall = Schema.decodeUnknownEffect(Schema.fromJsonString(CallKept))
const decodePerson = Schema.decodeUnknownEffect(Schema.fromJsonString(PersonKept))
const decodeStart = Schema.decodeUnknownEffect(Schema.fromJsonString(StartKept))
const decodeAside = Schema.decodeUnknownEffect(Schema.fromJsonString(AsideKept))
const decodeClosed = Schema.decodeUnknownEffect(Schema.fromJsonString(ClosedKept))
const decodeTold = Schema.decodeUnknownEffect(Schema.fromJsonString(ToldKept))

/** The work item an end owes: its kind, and what it is of. */
const itemOf = (end: End) => {
  switch (end._tag) {
    case 'TurnEnded':
      return { kind: TURN_ENDED, subjectType: 'turn_delivery', subjectId: end.turnId }
    case 'SessionEnded':
      return { kind: SESSION_ENDED, subjectType: 'provider_session', subjectId: end.sessionId }
    case 'AttentionClosed':
      return { kind: CALL_CLOSED, subjectType: 'attention_request', subjectId: end.attentionId }
    case 'PersonSaid':
      return { kind: PERSON_SAID, subjectType: 'user_input', subjectId: end.inputId }
    case 'TurnStarted':
      return { kind: TURN_STARTED, subjectType: 'turn_delivery', subjectId: end.turnId }
    case 'AsideMade':
      return { kind: ASIDE_MADE, subjectType: 'thread', subjectId: end.threadId }
    case 'ChangeClosed':
      return { kind: CHANGE_CLOSED, subjectType: 'external_link', subjectId: end.linkId }
    case 'DraftTold':
      return { kind: DRAFT_TOLD, subjectType: 'thread', subjectId: end.threadId }
  }
}

/** An end as its work item keeps it, read by its kind. */
const keptOf = (kind: string, payload: string): Effect.Effect<End, Schema.SchemaError> => {
  switch (kind) {
    case TURN_ENDED:
      return Effect.map(decodeTurn(payload), (kept): End => ({ _tag: 'TurnEnded', ...kept }))
    case SESSION_ENDED:
      return Effect.map(decodeSession(payload), (kept): End => ({ _tag: 'SessionEnded', ...kept }))
    case PERSON_SAID:
      return Effect.map(decodePerson(payload), (kept): End => ({ _tag: 'PersonSaid', ...kept }))
    case TURN_STARTED:
      return Effect.map(decodeStart(payload), (kept): End => ({ _tag: 'TurnStarted', ...kept }))
    case ASIDE_MADE:
      return Effect.map(decodeAside(payload), (kept): End => ({ _tag: 'AsideMade', ...kept }))
    case CHANGE_CLOSED:
      return Effect.map(decodeClosed(payload), (kept): End => ({ _tag: 'ChangeClosed', ...kept }))
    case DRAFT_TOLD:
      return Effect.map(decodeTold(payload), (kept): End => ({ _tag: 'DraftTold', ...kept }))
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
  /** The ends it takes, by their tag: it is given only those. */
  readonly of: ReadonlySet<string>
  readonly react: (end: End, given: Given) => Effect.Effect<void, unknown>
  /** Its module's: what it is given stops with it. */
  readonly scope: Scope.Scope
  /** Done once the last end of this launch given it is over: the next waits for it. */
  last: Deferred.Deferred<void>
  /** Done once the last given again after a restart is over: the next of those waits for it, and all of this launch's for all. */
  lastAgain: Deferred.Deferred<void>
  /** Said in the log this launch that what an earlier launch owed it is taking long (`ready`): it is said once. */
  saidSlow: boolean
}

export class FollowUps extends Context.Service<
  FollowUps,
  {
    /**
     * In the transaction that makes the end: what follows from it is owed, as a work item this launch holds. Until it is
     * given (`release`) or let go (`drop`), `settle` waits for it, so one owed in a transaction that didn't commit is let go.
     */
    readonly owe: <Of extends End>(
      projectId: ProjectId,
      end: Of,
    ) => Effect.Effect<Owed<Of>, SqlError.SqlError, SqlClient.SqlClient | SecureRandom.SecureRandom>
    /** Once the end is all done: each reaction that takes it is given it, in one step with Live's saying it, where Live says it. */
    readonly release: (owed: Owed) => Effect.Effect<void>
    /** What an end owed, let go where it failed before it was said, or wasn't made: the next launch gives what was. */
    readonly drop: (owed: Owed) => Effect.Effect<void>
    /**
     * What an end owed, done with nothing given: where nothing follows from it after all, as a turn's start that Live won't
     * say, its turn over or stopped before it could be.
     */
    readonly forgo: (owed: Owed) => Effect.Effect<void>
    /**
     * An end said with nothing owed, as where its record failed: each reaction that takes it is given it all the same, as
     * `release` gives it, so what follows goes on as when Live alone gave it. With no work item, a restart loses it.
     */
    readonly unowed: (end: End) => Effect.Effect<void>
    /**
     * A reaction to every end of the kinds it takes (`of`), given each as work of its own by name (`fork`), in its module's
     * scope, one at a time in the order given: so it is a round of its own from the moment it is given, and `settle` waits
     * for it however long it waits for the one before it. One that fails is logged with the follow-up and kept on its work
     * item, so it is left to fail here rather than caught; the end is done with it as with one that went through. One
     * stopped, as the runtime closes, leaves it owed. What an earlier launch owed, given again at `resume`, goes before all
     * of this launch's, in the order it was owed: so a reaction given again never waits on what this launch gives it.
     */
    readonly after: <const Of extends ReadonlyArray<End['_tag']>>(
      name: string,
      of: Of,
      react: (end: Extract<End, { readonly _tag: Of[number] }>, given: Given) => Effect.Effect<void, unknown>,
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
     * those are over for a reaction, nothing of this launch's runs for it.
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
       * past `SLOW_AGAIN` is said once a launch, by the reaction's name, however many of its ends wait: what an earlier
       * launch owed is taking long, and what this launch gives it waits meanwhile.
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
                        `What an earlier launch owed ${reaction.name} is taking long: what this launch gives it waits until it is over`,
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
       * launch, it waits until those are all over, then for the one given before it.
       */
      const giveTo = (reaction: Reaction, end: End, left: Left, afterRestart: boolean) =>
        Effect.suspend(() => {
          const over = Deferred.makeUnsafe<void>()
          let itCame: Effect.Effect<void>
          if (afterRestart) {
            const again = reaction.lastAgain
            reaction.lastAgain = over
            itCame = Deferred.await(again)
          } else {
            const before = reaction.last
            reaction.last = over
            itCame = Effect.andThen(ready(reaction), Deferred.await(before))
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
          }).pipe(Effect.ensuring(Effect.sync(() => void Deferred.doneUnsafe(over, Exit.void))))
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
        forgo: (owed) =>
          Effect.suspend(() =>
            Deferred.isDoneUnsafe(owed.given)
              ? Effect.void
              : Effect.andThen(
                  done({ id: owed.id, count: 0, failed: [] }),
                  Effect.sync(() => void Deferred.doneUnsafe(owed.given, Exit.void)),
                ),
          ),
        unowed: (end) => give(end, undefined, false),
        after: (name, of, react) =>
          Effect.gen(function* () {
            const reaction: Reaction = {
              name,
              of: new Set(of),
              // What it is given is always of the kinds it takes.
              react: react as (end: End, given: Given) => Effect.Effect<void, unknown>,
              scope: yield* Scope.Scope,
              last: nothing(),
              lastAgain: nothing(),
              saidSlow: false,
            }
            reactions.add(reaction)
            yield* Effect.addFinalizer(() => Effect.sync(() => void reactions.delete(reaction)))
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
const saidOf = (end: End) => {
  switch (end._tag) {
    case 'TurnEnded':
      return 'a turn’s end'
    case 'SessionEnded':
      return 'a session’s end'
    case 'AttentionClosed':
      return 'a call closed'
    case 'PersonSaid':
      return 'the person’s words'
    case 'TurnStarted':
      return 'a turn’s start'
    case 'AsideMade':
      return 'an aside made a task'
    case 'ChangeClosed':
      return 'a pull request closed'
    case 'DraftTold':
      return 'what became of a draft'
  }
}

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
    ...of('PersonSaid', 'the person’s words', 'times the person’s words'),
    ...of('TurnStarted', 'a turn’s start', 'turns’ starts'),
    ...of('ChangeClosed', 'a pull request closed', 'pull requests closed'),
    ...of('DraftTold', 'what became of a draft', 'drafts whose lead is told'),
  ]
  return said.length < 2 ? said.join('') : `${said.slice(0, -1).join(', ')} and ${said.at(-1)}`
}

/** How much of what went wrong a work item keeps: a line to read, not a dump of what the error held. */
const KEPT = 500

/**
 * What a cause says went wrong, in a line: its error's message, else its tag and what it holds, as the runtime's own say it;
 * kept in the store, so with what looks like a credential taken out (store/artifacts/diagnostics.ts), and short.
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
