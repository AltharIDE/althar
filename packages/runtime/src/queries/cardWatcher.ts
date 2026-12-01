import type { BoardSnapshot } from '@althar/contracts'
import { Cause, Deferred, Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import { Database, Ledger } from '@althar/persistence-sqlite'

import { Background } from '../Background'
import { putProjection } from '../boardProjections'
import { callsIn } from './calls'
import { type Cards, onHome } from './cards'
import { AT_ONCE, type QueriesKit, type Store } from './kit'

/** How long changes are gathered before the cards they moved are worked out again: a burst works each out once. */
const CARDS_GATHER = Duration.millis(50)

/*
 * The board keeps up (feed.ts): as a change of a task is recorded, whatever it changed, the task's card is worked
 * out again as its board shows it, with the calls it waits on, and where that came out different from the last time
 * the feed said `card` changes once. A window reads its boards, the home and the coordinator's cards again on that
 * alone, so no kind of change a card reads can be missed, and what is said in a thread, most of what is recorded,
 * reads one card here rather than every board there. What was kept of a settled card goes as its task changes.
 * The one write of the screens' reads: a card that came out different is written for the board's cached reads
 * (board_card_views), in the transaction that says so, on the writer. It reads on the store's readers, where the
 * screens read: the ledger wakes it once what it heard of is committed, so a reader has it, and a screen's read that
 * wants a card it is working out, or the feed it is reading up to, waits for it, so it never waits behind the writer.
 */
export const watchCards = (
  { run, onReaders, cursor, readUpTo, feed, movedAt, projectMovedAt, settledCards, shownCards, projections, standing, primed }: QueriesKit,
  { cardOnBoard, homeTasks }: Cards,
) =>
  Effect.gen(function* () {
    const read = <A, E>(effect: Effect.Effect<A, E, Store>) =>
      run(onReaders(effect)).pipe(Effect.provideService(Database.ReadPriority, 'interactive'))
    let cardRevision = 0
    const keep = (taskId: string, projectId: string, read: ReadonlyArray<BoardSnapshot['tasks'][number]>) => {
      const [card] = read
      if (card !== undefined && onHome(card)) standing.set(taskId, { ...card, projectId })
      else standing.delete(taskId)
    }
    const cardShown = (taskId: string, calls: (projectId: string) => ReturnType<typeof callsIn>, changed: boolean) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [row] = yield* sql<{ id: string; projectId: string; state: string; createdAt: string; settledAt: string | null }>`
          SELECT id, project_id, state, created_at, settled_at FROM tasks WHERE id = ${taskId}`
        if (row === undefined) {
          standing.delete(taskId)
          projections.forget(taskId)
          return 'gone'
        }
        if (changed) for (const key of settledCards.keys()) if (key.startsWith(`${taskId}:`)) settledCards.delete(key)
        const shown = yield* cardOnBoard(row)
        keep(taskId, row.projectId, shown.read)
        const its = (yield* calls(row.projectId)).filter((one) => one.call.taskId === taskId).map((one) => one.call)
        return { whole: `${shown.json}\n${JSON.stringify(its)}`, card: shown.json, projectId: row.projectId }
      })
    // What of a project's board is no task's: the questions its coordinator asks the person, which wait in Needs you.
    const shownCalls = new Map<string, string>()
    const cardsMoved = (ledger: Ledger['Service'], after: number) =>
      Effect.gen(function* () {
        // Every change up to where the feed stands, read for what it moved (`readUpTo`), by this or a read ahead of it.
        yield* readUpTo(yield* cursor)
        const to = feed.readTo
        // Each task a change was of, by its project: the change's own, so a task removed is still said of its board.
        const tasks = new Map<string, string | undefined>(
          [...movedAt].filter(([, moved]) => moved.cursor > after).map(([id, moved]) => [id, moved.projectId]),
        )
        for (const id of projections.pending(AT_ONCE)) if (!tasks.has(id)) tasks.set(id, undefined)
        // And each project a change of no task was in, whose own calls it may have moved: not what this said of a card.
        const projects = [...projectMovedAt].filter(([, cursor]) => cursor > after).map(([projectId]) => projectId)
        // Each project's calls are read once, however many of its cards are worked out.
        const read = new Map<string, ReturnType<typeof callsIn>>()
        const calls = (projectId: string) =>
          Effect.gen(function* () {
            const found = read.get(projectId)
            if (found !== undefined) return yield* found
            const once = yield* Effect.cached(callsIn(projectId))
            read.set(projectId, once)
            return yield* once
          })
        yield* Effect.forEach(
          tasks,
          ([taskId, projectId]) =>
            Effect.gen(function* () {
              const shown = yield* cardShown(taskId, calls, projectId !== undefined)
              if (shown !== 'gone' && shownCards.get(taskId)?.whole === shown.whole) return yield* projections.checked(taskId)
              const sql = yield* SqlClient.SqlClient
              const owner = shown === 'gone' ? projectId : shown.projectId
              if (owner === undefined) return yield* projections.checked(taskId)
              yield* sql.withTransaction(
                Effect.gen(function* () {
                  if (shown !== 'gone') yield* putProjection(taskId, shown.card)
                  cardRevision += 1
                  yield* ledger.notify({
                    projectId: owner as never,
                    aggregateType: 'card',
                    aggregateId: taskId,
                    aggregateRevision: cardRevision,
                  })
                }),
              )
              if (shown === 'gone') shownCards.delete(taskId)
              else shownCards.set(taskId, shown)
              yield* projections.checked(taskId)
            }),
          { concurrency: AT_ONCE, discard: true },
        )
        // A project's own calls came out different: said as its card, of the project, so its board and the home read again.
        yield* Effect.forEach(
          projects,
          (projectId) =>
            Effect.gen(function* () {
              const shown = JSON.stringify((yield* calls(projectId)).filter((one) => one.call.taskId === null).map((one) => one.call))
              // Not yet worked out since Althar started, it is said changed: a window may hold calls read before, which a
              // change now may have answered.
              if (shownCalls.get(projectId) === shown) return
              shownCalls.set(projectId, shown)
              cardRevision += 1
              yield* ledger.notify({
                projectId: projectId as never,
                aggregateType: 'card',
                aggregateId: projectId,
                aggregateRevision: cardRevision,
              })
            }),
          { concurrency: AT_ONCE, discard: true },
        )
        return to
      })
    const ledger = yield* Ledger
    // Listening, and where the record stands, as Queries is made, not as the fiber first runs: what is recorded in between
    // (an answer given the moment Althar is up) would be past where it starts, and never looked at.
    const grown = yield* ledger.listen
    let at = yield* Effect.orElseSucceed(read(cursor), () => 0)
    // What moved before is no kept card's: none was kept yet.
    feed.readTo = at
    yield* (yield* Background).run('Queries.cards', (loop) =>
      Effect.gen(function* () {
        // Where each task stands, read whole once before any change is worked out: what counts what waits waits for it.
        yield* read(Effect.map(homeTasks(true), (home) => home.tasks.forEach((task) => standing.set(task.taskId, task)))).pipe(
          loop.round,
          Effect.catchCause((cause) =>
            Cause.hasInterruptsOnly(cause) ? Effect.interrupt : Effect.logWarning('Could not read where the tasks stand', cause),
          ),
        )
        yield* Deferred.succeed(primed, undefined)
        // Changes are gathered for a moment, so a burst works each card out once: from the change that woke it, its round.
        const round = Effect.gen(function* () {
          yield* projections.wait(grown)
          at = yield* loop.round(
            Effect.andThen(
              loop.sleep(CARDS_GATHER),
              Effect.suspend(() => read(cardsMoved(ledger, at))),
            ),
          )
        })
        yield* Effect.forever(
          round.pipe(
            Effect.catchCause((cause) =>
              Cause.hasInterruptsOnly(cause) ? Effect.interrupt : Effect.logWarning('Could not work out the cards that changed', cause),
            ),
          ),
        )
      }),
    )
  })
