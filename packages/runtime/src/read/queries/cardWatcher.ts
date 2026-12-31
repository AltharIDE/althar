import type { BoardSnapshot } from '@althar/contracts'
import { Cause, Clock, Deferred, Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import { ChangeCause, Database, Ledger } from '@althar/persistence-sqlite'

import { Background } from '../../kit/background/background'
import { afterOpen } from '../../kit/background/startup'
import { settledDrafts } from '../../workspace/tasks/settledDrafts'
import { type BoardRow, cardsAsOf, putCardsAsOf, putProjection } from './boardProjections'
import { callsIn } from './calls'
import { type Cards, onHome } from './cards'
import { AT_ONCE, type QueriesKit, type Store } from './kit'
import { cardObject, type Objects } from './objects'

/** How long changes are gathered before the cards they moved are worked out again: a burst works each out once. */
const CARDS_GATHER = Duration.millis(50)

/**
 * How many cards are looked at again at once with nothing recorded that moved them, for a screen that showed them as last
 * written: each starts git, so few. On a loop of their own, so no card that moved waits for one, and those of a task at work,
 * waiting on the person or on a screen first: all are as they stand within seconds of Althar opening, though its agents work.
 */
const LOOKS_AT_ONCE = 3
/** How often it is written how far the cards are worked out: behind, it costs only cards worked out again as Althar opens. */
const AS_OF_APART = Duration.seconds(5)

/** How long a card that couldn't be worked out waits to be tried again, the first time: twice as long each time after. */
const FAILED_WAIT = Duration.seconds(1)
/** The longest it waits. */
const FAILED_WAIT_MOST = Duration.minutes(5)

/** What a card failed with: its error and what that came of, so one that fails the same way again says nothing. */
const failureOf = (cause: Cause.Cause<unknown>) => {
  const said: Array<string> = []
  for (let error = Cause.squash(cause); error instanceof Error && said.length < 4; error = error.cause) said.push(error.message)
  return said.length === 0 ? Cause.pretty(cause) : said.join(': ')
}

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
  {
    run,
    onReaders,
    cursor,
    readUpTo,
    feed,
    movedAt,
    projectMovedAt,
    causedBy,
    settledCards,
    shownCards,
    projections,
    standing,
    primed,
    instance,
  }: QueriesKit,
  { cardOnBoard, homeTasks, turnsAt }: Cards,
  objects: Pick<Objects, 'keep'>,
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
        const [row] = yield* sql<BoardRow & { readonly projectId: string }>`
          SELECT id, project_id, state, created_at, settled_at, kept_at FROM tasks WHERE id = ${taskId}`
        if (row === undefined) {
          standing.delete(taskId)
          projections.forget(taskId)
          return 'gone'
        }
        if (changed) for (const key of settledCards.keys()) if (key.startsWith(`${taskId}:`)) settledCards.delete(key)
        const shown = yield* cardOnBoard(row)
        keep(taskId, row.projectId, shown.read)
        const its = (yield* calls(row.projectId)).filter((one) => one.call.taskId === taskId).map((one) => one.call)
        return {
          whole: `${shown.json}\n${JSON.stringify(its)}`,
          card: shown.json,
          projectId: row.projectId,
          read: shown.read[0],
          calls: its,
        }
      })
    // What of a project's board is no task's: the questions its coordinator asks the person, which wait in Needs you.
    const shownCalls = new Map<string, string>()
    /**
     * The cards that couldn't be worked out, by task, each with its project as far as a change said it: passed by until it
     * is tried again (`at`), so one that keeps failing holds back no other's, its wait doubling each time it fails. Why is
     * said in the log once, and again only where it fails otherwise.
     */
    const failing = new Map<string, { projectId: string | undefined; readonly at: number; readonly wait: number; readonly why: string }>()
    const failed = (taskId: string, projectId: string | undefined, cause: Cause.Cause<unknown>) =>
      Effect.gen(function* () {
        const before = failing.get(taskId)
        const wait = before === undefined ? Duration.toMillis(FAILED_WAIT) : Math.min(before.wait * 2, Duration.toMillis(FAILED_WAIT_MOST))
        const why = failureOf(cause)
        failing.set(taskId, { projectId: projectId ?? before?.projectId, at: (yield* Clock.currentTimeMillis) + wait, wait, why })
        // A board that asked for it reads what was recorded meanwhile, and asks again in a while: not at every round.
        yield* projections.checked(taskId)
        if (before?.why !== why)
          yield* Effect.logWarning('Could not work out a task’s card: it is tried again in a while', cause).pipe(
            Effect.annotateLogs({ task: taskId }),
          )
      })
    /**
     * A card said changed, named as caused by the last command that moved it in this round's part of the feed, after the
     * last round's and up to where this one read it to, where one did (0124): the person's press, which their client lets
     * go of on it. One past there, read meanwhile by a window's read ahead of the watcher, may not be in the card this
     * round read, so it is the next round's to name. Else Althar's own, as the watcher's work is.
     */
    const causing = <A, E, R>(of: string, after: number, to: number, effect: Effect.Effect<A, E, R>) => {
      const cause = causedBy.get(of)?.findLast((one) => one.cursor > after && one.cursor <= to)
      return cause === undefined
        ? effect
        : Effect.provideService(effect, ChangeCause, { actorId: cause.actorId, commandId: cause.commandId })
    }
    /**
     * A card looked at again, git asked: kept as any card worked out is, so the round after it, which says it where it came
     * out other than it was last written, has it at once. One that fails here fails there too, where it is tried again.
     */
    const lookAt = (taskId: string) =>
      read(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<BoardRow>`SELECT id, state, created_at, settled_at, kept_at FROM tasks WHERE id = ${taskId}`
          if (row !== undefined) yield* cardOnBoard(row)
        }),
      ).pipe(
        Effect.catchCause((cause) => (Cause.hasInterruptsOnly(cause) ? Effect.interrupt : Effect.void)),
        Effect.andThen(projections.lookedAt(taskId)),
      )
    /** Looks at the most pressing card asked for: `next` wakes another look where more wait. */
    const lookAtNext = Effect.suspend(() => {
      const taskId = projections.next((id) => standing.has(id))
      return taskId === undefined ? Effect.void : lookAt(taskId)
    })
    /** When and how far it was last written that every card is worked out. */
    let writtenAt = -Infinity
    let writtenTo = 0
    const cardsMoved = (ledger: Ledger['Service'], after: number) =>
      Effect.gen(function* () {
        // Every change up to where the feed stands, read for what it moved (`readUpTo`), by this or a read ahead of it.
        yield* readUpTo(yield* cursor)
        const to = feed.readTo
        // Each task a change was of, by its project: the change's own, so a task removed is still said of its board.
        const tasks = new Map<string, string | undefined>(
          [...movedAt].filter(([, moved]) => moved.cursor > after).map(([id, moved]) => [id, moved.projectId]),
        )
        const now = yield* Clock.currentTimeMillis
        for (const id of projections.looked()) if (!tasks.has(id)) tasks.set(id, undefined)
        // One that failed is tried again once its wait is over, moved or not, and passed by until then, though it moved again.
        for (const [taskId, failure] of failing) {
          if (failure.at <= now) {
            if (!tasks.has(taskId)) tasks.set(taskId, failure.projectId)
          } else if (tasks.has(taskId)) {
            failure.projectId ??= tasks.get(taskId)
            tasks.delete(taskId)
            yield* projections.checked(taskId)
          }
        }
        // And each project a change of no task was in, whose own calls it may have moved: not what this said of a card.
        const projects = new Set([...projectMovedAt].filter(([, cursor]) => cursor > after).map(([projectId]) => projectId))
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
              const said = yield* sql.withTransaction(
                Effect.gen(function* () {
                  if (shown !== 'gone') yield* putProjection(taskId, shown.card)
                  cardRevision += 1
                  return yield* causing(
                    taskId,
                    after,
                    to,
                    ledger.notify({
                      projectId: owner as never,
                      aggregateType: 'card',
                      aggregateId: taskId,
                      aggregateRevision: cardRevision,
                    }),
                  )
                }),
              )
              // As the feed sends it with the change that says so, once committed, worked out once for every watch (objects.ts):
              // read after where this round read the feed to, which is all it says it shows, though the change is later.
              objects.keep(
                shown === 'gone'
                  ? { kind: 'gone', of: 'card', id: taskId, at: to }
                  : cardObject({
                      id: taskId,
                      projectId: shown.projectId,
                      at: to,
                      task: shown.read,
                      calls: shown.calls,
                      turnsAt: turnsAt(taskId),
                      deviceId: instance.deviceId,
                    }),
                said,
              )
              if (shown === 'gone') shownCards.delete(taskId)
              else shownCards.set(taskId, { whole: shown.whole, card: shown.card })
              // A card that changed may have settled, or filed or thrown away a draft it left: its project's own card lists them.
              projects.add(owner)
              yield* projections.checked(taskId)
            }).pipe(
              Effect.andThen(Effect.sync(() => void failing.delete(taskId))),
              Effect.catchCause((cause) => (Cause.hasInterruptsOnly(cause) ? Effect.failCause(cause) : failed(taskId, projectId, cause))),
            ),
          { concurrency: AT_ONCE, discard: true },
        )
        // A project's own calls came out different: said as its card, of the project, so its board and the home read again.
        yield* Effect.forEach(
          projects,
          (projectId) =>
            Effect.gen(function* () {
              const own = (yield* calls(projectId)).filter((one) => one.call.taskId === null).map((one) => one.call)
              const drafts = yield* settledDrafts(projectId)
              const shown = JSON.stringify([own, drafts])
              // Not yet worked out since Althar started, it is said changed: a window may hold calls read before, which a
              // change now may have answered.
              if (shownCalls.get(projectId) === shown) return
              shownCalls.set(projectId, shown)
              cardRevision += 1
              const said = yield* causing(
                projectId,
                after,
                to,
                ledger.notify({
                  projectId: projectId as never,
                  aggregateType: 'card',
                  aggregateId: projectId,
                  aggregateRevision: cardRevision,
                }),
              )
              objects.keep(
                cardObject({
                  id: projectId,
                  projectId,
                  at: to,
                  task: undefined,
                  calls: own,
                  turnsAt: null,
                  deviceId: instance.deviceId,
                  own: true,
                  drafts,
                }),
                said,
              )
            }),
          { concurrency: AT_ONCE, discard: true },
        )
        // What caused a card that came out the same moved nothing a client holds; what came after is the next round's.
        for (const [of, caused] of causedBy) {
          const later = caused.filter((one) => one.cursor > to)
          if (later.length === 0) causedBy.delete(of)
          else causedBy.set(of, later)
        }
        feed.shownTo = to
        if (to > writtenTo && now - writtenAt >= Duration.toMillis(AS_OF_APART)) {
          // A write of this lane goes in a transaction, as the cards' own do: outside one, it is on the readers.
          yield* Effect.flatMap(SqlClient.SqlClient, (sql) => sql.withTransaction(putCardsAsOf(to)))
          writtenTo = to
          writtenAt = now
        }
        return to
      })
    const ledger = yield* Ledger
    // Listening, and where the record stands, as Queries is made, not as the fiber first runs: what is recorded in between
    // (an answer given the moment Althar is up) would be past where it starts, and never looked at.
    const grown = yield* ledger.listen
    let at = yield* Effect.orElseSucceed(read(cursor), () => 0)
    // The cards as written stand for what the last run had read of the record: those whose tasks moved after it are looked at
    // again before they are shown. Any other that moved before now is no kept card's: none was kept yet.
    const asOf = yield* Effect.orElseSucceed(read(cardsAsOf), () => undefined)
    feed.readTo = Math.min(asOf ?? at, at)
    feed.shownTo = at
    writtenTo = feed.readTo
    yield* Effect.ignore(read(readUpTo(at)))
    feed.readTo = Math.max(feed.readTo, at)
    causedBy.clear()
    yield* projections.movedSince([...movedAt].flatMap(([id, moved]) => (moved.cursor <= at ? [id] : [])))
    const background = yield* Background
    const looking = background.run('Queries.looks', (loop) =>
      Effect.gen(function* () {
        // Asked for from the start, though which presses most is known only once where each task stands is read.
        yield* loop.claim(projections.asks)
        yield* Deferred.await(primed)
        // The first screen draws first: git beside it slows it, and it shows the cards as they were last written.
        yield* afterOpen(Effect.void)
        yield* Effect.forever(Effect.andThen(loop.take(projections.asks), loop.round(lookAtNext)))
      }),
    )
    for (let i = 0; i < LOOKS_AT_ONCE; i++) yield* looking
    yield* background.run('Queries.cards', (loop) =>
      Effect.gen(function* () {
        // What wakes it is its work from the start, though it reads every task first.
        yield* loop.claim(grown)
        yield* loop.claim(projections.wakes)
        // Where each task stands, read whole once before any change is worked out: what counts what waits waits for it.
        yield* read(Effect.map(homeTasks(true), (home) => home.tasks.forEach((task) => standing.set(task.taskId, task)))).pipe(
          loop.round,
          Effect.catchCause((cause) =>
            Cause.hasInterruptsOnly(cause) ? Effect.interrupt : Effect.logWarning('Could not read where the tasks stand', cause),
          ),
        )
        yield* Deferred.succeed(primed, undefined)
        // Changes are gathered for a moment, so a burst works each card out once: from the change that woke it, its round. A
        // card that failed wakes it too, once its wait is over, though nothing moved meanwhile.
        const due = Effect.gen(function* () {
          const at = Math.min(...[...failing.values()].map((failure) => failure.at))
          yield* loop.sleep(Duration.millis(Math.max(0, at - (yield* Clock.currentTimeMillis))))
        })
        // Woken by the record growing or a card asked for, each taken through the registry: the loop's work from then.
        const woken = Effect.raceFirst(loop.listen(grown), loop.take(projections.wakes))
        const round = Effect.gen(function* () {
          yield* failing.size === 0 ? projections.wait(woken) : Effect.raceFirst(projections.wait(woken), due)
          at = yield* loop.round(
            Effect.andThen(
              loop.sleep(CARDS_GATHER),
              Effect.suspend(() => read(cardsMoved(ledger, at))),
            ),
          )
        })
        // A round that fails before it reaches the cards, as where the feed can't be read, waits as a card that failed does,
        // so it never goes round again at once, though a card is due or a board asks for one.
        let stalled: number | undefined
        yield* Effect.forever(
          round.pipe(
            Effect.andThen(Effect.sync(() => void (stalled = undefined))),
            Effect.catchCause((cause) =>
              Cause.hasInterruptsOnly(cause)
                ? Effect.interrupt
                : Effect.gen(function* () {
                    stalled =
                      stalled === undefined ? Duration.toMillis(FAILED_WAIT) : Math.min(stalled * 2, Duration.toMillis(FAILED_WAIT_MOST))
                    yield* Effect.logWarning('Could not work out the cards that changed: they are tried again in a while', cause)
                    // A back-off: settled meanwhile, though the record grows, as nothing is under way until it is over.
                    yield* loop.rest(Duration.millis(stalled))
                  }),
            ),
          ),
        )
      }),
    )
  })
