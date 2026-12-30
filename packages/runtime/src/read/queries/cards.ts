import { type BoardSnapshot, type TaskPhase, type TaskCard, type ThreadItem, blockerAbandoned } from '@althar/contracts'
import { Clock, Deferred, Duration, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { type BoardRow, committedAt } from './boardProjections'
import { homeRows, readHomeCards } from './readHomeCards'
import { holds, noteAll, type StandsOn, workedOut } from '../../kit/git/standsOn'
import { Changes } from '../../workflow/changes/changes'
import { parse, text } from '../../connections/codeHosts/changeSnapshot'
import { NotFound } from '../../kit/errors/errors'
import { Sessions } from '../../sessions/sessions'
import type { ItemRow } from './items'
import { AT_ONCE, type QueriesKit, ReadAt, SETTLED_SHOWN, type Shown, WorktreeDetails } from './kit'
import { standingReads } from './standing'

/*
 * Each task's card as the screens show it: in the coordinator's thread, on its board, on the home. Worked out where it
 * stands (standing.ts), kept until its task moves, and read whole with what its board adds from git.
 */

/**
 * How long a kept card is given out at most before it is worked out again whatever else holds: what moves it with nothing
 * that says so (Althar's own state no change followed, a write that told no one) shows within this, unless a test says.
 */
export const KEPT_FOR = Duration.seconds(10)

/** How many tasks' cards are kept: more than any screen shows. */
const KEPT_CARDS = 2_000

/** The phases the home shows a task in: running, stopped or waiting on a call, and ready to accept. */
const ON_HOME: ReadonlyArray<TaskPhase> = ['running', 'waiting', 'stopped', 'ready']
/** Whether the home shows a task: in a phase `ON_HOME` has, or a plan waiting for a task that was abandoned, the person's. */
export const onHome = (task: Pick<BoardSnapshot['tasks'][number], 'phase' | 'waitsFor'>) =>
  ON_HOME.includes(task.phase) || blockerAbandoned(task)

/** A task's card, kept until its task moves, and as its board and the home show it: what every screen with a card reads. */
export const cardReads = (kit: QueriesKit) => {
  const { run, onReaders, instance, config, feed, movedAt, projectMovedAt, readAt, gitOf, settledCards, shownCards, projections } = kit
  const { standingFor } = standingReads(kit)

  /**
   * A task as its board shows it, for a read that takes the cards as the watcher last wrote them (`cached`): its card
   * there, else worked out without asking git. Looked at again after, sooner where a screen shows it.
   */
  const getProjected = (row: BoardRow, onScreen = true) =>
    projections.read(
      row,
      Effect.provideService(
        Effect.gen(function* () {
          const found = yield* standingFor(row.id)
          return found === undefined ? [] : [yield* boardOf(row, found.card)]
        }),
        WorktreeDetails,
        false,
      ),
      onScreen,
    )

  /**
   * A task's card worked out as its board shows it, for a read: one that came out other than the watcher last said, moved
   * by what no change says (git, its agents, the time), is no longer what the watcher said, so it says it again.
   */
  const cardSeen = (row: BoardRow) =>
    Effect.tap(cardOnBoard(row), (shown) =>
      Effect.sync(() => {
        const watched = shownCards.get(row.id)
        if (watched !== undefined && watched.card !== shown.json) shownCards.delete(row.id)
      }),
    )

  /**
   * A task as its board shows it, for a read a screen opens on. As Althar has just opened, at once, with no word from git:
   * as its card was last written where nothing recorded since moved it, else from the record alone, and looked at again
   * after (`projections`), which the feed says where that came out otherwise. Once this run has worked it out it is read as
   * any card, which is kept while all it stands on holds: more than the record moves it.
   */
  const atOnce = (row: BoardRow) =>
    Effect.gen(function* () {
      if (workedOutOnce.has(row.id)) return yield* cardSeen(row)
      yield* readAt
      const moved = (movedAt.get(row.id)?.cursor ?? 0) > feed.shownTo
      const read = yield* getProjected(moved ? { ...row, view: null } : row)
      return { read, turnsAt: null }
    })

  /** A task as the board shows it: its card, and, ready, what it changed and what of it merges here. None where it has no card. */
  const onBoard = (row: BoardRow) => Effect.map(cardSeen(row), (shown) => shown.read)

  const cardOnBoard = (row: BoardRow) =>
    Effect.gen(function* () {
      // A settled task whose lead works on it again isn't as it settled (ADR-034).
      const settling = row.settledAt !== null && !(yield* (yield* Sessions).onTasks).some((session) => session.taskId === row.id)
      // What was seen of its pull requests and worktrees, read only for a settled task, which is kept by it.
      const [links] = settling
        ? yield* (yield* SqlClient.SqlClient)<{ seen: string | null; paths: string | null }>`
            SELECT (SELECT max(updated_at) FROM external_links WHERE task_id = ${row.id} AND kind = 'change') AS seen,
              (SELECT group_concat(path, char(10)) FROM folders
                WHERE task_id = ${row.id} AND device_id = ${instance.deviceId} AND state = 'ready') AS paths`
        : []
      const seen = `${links?.seen ?? ''} ${(yield* Effect.forEach((links?.paths ?? '').split('\n'), committedAt)).join(' ')}`
      const settled = settling ? settledCards.get(`${row.id}:${row.settledAt}`) : undefined
      if (settled !== undefined && settled.seen === seen) return settled.shown
      const shown = yield* keptBoard(row)
      if (settling && shown.read[0]?.phase === 'settled') settledCards.set(`${row.id}:${row.settledAt}`, { seen, shown })
      // Back at work, what was kept of it as it settled goes: settled again, at the same time, it may say more.
      else for (const key of settledCards.keys()) if (key.startsWith(`${row.id}:`)) settledCards.delete(key)
      return shown
    })

  /** A task as its board shows it, from its card: ready, what it changed and what of it merges here, from git. */
  const boardOf = (row: BoardRow, card: TaskCard) =>
    Effect.gen(function* () {
      const details = yield* WorktreeDetails
      // Ready, what merges here is read from git; without a pull request, so is its size: its branch's. A change at work
      // without one shows its branch's size so far.
      const atWork = (card.phase === 'running' || card.phase === 'stopped') && card.kind === 'change' && card.change === null
      // A plain task with no branch yet has nothing of its own in git to size.
      const said =
        details && (card.phase === 'ready' || atWork) && card.branch !== null
          ? yield* gitOf(row.id, { changed: card.change === null || card.change.state === 'closed', here: card.phase === 'ready' })
          : null
      const changed =
        said !== null && card.change === null
          ? {
              files: said.files.length,
              add: said.files.reduce((sum, file) => sum + file.add, 0),
              del: said.files.reduce((sum, file) => sum + file.del, 0),
            }
          : null
      // A change ready with nothing on its branch and no pull request open or merged: nothing to accept.
      const nothingBuilt =
        details &&
        card.phase === 'ready' &&
        card.kind === 'change' &&
        card.unshipped == null &&
        (card.change === null || card.change.state === 'closed') &&
        (said === null || (said.commits === 0 && said.files.length === 0)) &&
        // What Done would settle: the same reading, from git, so the card never offers what Done refuses.
        (yield* Effect.flatMap(Changes, (changes) => changes.nothingBuilt(row.id)).pipe(Effect.orElseSucceed(() => false)))
      return {
        ...card,
        ...(nothingBuilt ? { nothingBuilt } : {}),
        state: row.state,
        createdAt: row.createdAt,
        settledAt: row.settledAt,
        changed,
        here: said?.here ?? [],
      }
    })

  /*
   * Each task's card, as it was last worked out, kept until its task moves: a board, the workspace and the coordinator's
   * thread read every card on each change, and most are as they were. It is kept with where the feed stood as it was
   * worked out, so a change of its task, of its project's of no task, or of no project, after that works it out again;
   * with when, as it is worked out again `KEPT_FOR` after at the latest; with what it stands on besides the store (git,
   * the disk and the time it read: kit/git/standsOn.ts), which must all say the same; and with Althar's own state of its
   * agents, which moves with no change. The watcher works out each card whose task moved as it hears so, which keeps
   * them current; a read ahead of it reads the changes up to where it stands first. What can't be told so isn't kept:
   * a card that waits its turn, or offers to work Local, as other tasks move it.
   */
  interface Kept {
    readonly projectId: string
    readonly cursor: number
    readonly at: number
    readonly on: StandsOn
    readonly memory: string
    readonly card: TaskCard
    /** Its task's row as its card read it, by state and times: the board's row read otherwise, it moved with nothing recorded. */
    readonly row: string
    /** Its links as its card read them: those its thread read beside it otherwise, they moved after where that read stands. */
    readonly links: string
    /** It as its board shows it, once worked out. */
    readonly board?: Shown
  }
  const keptCards = new Map<string, Kept>()
  /** The tasks whose card this run has worked out, git asked: until then a screen opens on it as last written (`atOnce`). */
  const workedOutOnce = new Set<string>()
  /** The cards being worked out now, by task: a read that wants one meanwhile waits for it, and reads it as kept. */
  const workingOut = new Map<string, Deferred.Deferred<void>>()
  /**
   * How many cards have been worked out to their end. A read that found its card no longer held, and finds one worked
   * out since, as the watcher's while its look at git was under way, reads what that kept rather than work it out again.
   */
  let workedOutCount = 0
  const timeNow = Clock.clockWith((clock) => Effect.sync(() => clock.currentTimeMillisUnsafe()))
  const keptForMs = Duration.toMillis(config.keptFor ?? KEPT_FOR)

  /** Althar's own state of a task's agents, which a card reads and no change follows each move of: as one string. */
  const agentsOf = (taskId: string) =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const on = (yield* sessions.onTasks).filter((one) => one.taskId === taskId)
      const each = yield* Effect.forEach(on, (one) =>
        Effect.map(sessions.running(one.threadId), (running) => {
          const live = Option.getOrUndefined(running)
          return [
            one.threadId,
            one.turnRunning,
            one.acceptingTurns ?? null,
            one.background,
            live?.sessionId ?? null,
            live?.agentId ?? null,
            live?.accountId ?? null,
            live?.stopping ?? null,
            live?.nextLead ?? null,
          ]
        }),
      )
      return JSON.stringify([each, yield* (yield* Changes).openingNext(taskId)])
    })

  /** A task's card worked out, with what it stands on: a span of its own, which says whether it is kept, and why not. */
  const cardWorkedOut = <A, E, R>(taskId: string, effect: Effect.Effect<A, E, R>) =>
    workedOut(effect).pipe(
      Effect.tap(([, on]) => Effect.annotateCurrentSpan(on.unsure === null ? { kept: true } : { kept: false, unsure: on.unsure })),
      Effect.withSpan('Queries.card', { attributes: { taskId } }),
    )

  /** Whether a kept card would come out the same now. */
  const stillHolds = (taskId: string, kept: Kept) =>
    Effect.gen(function* () {
      if (feed.readTo < (yield* readAt)) return false
      if ((movedAt.get(taskId)?.cursor ?? 0) > kept.cursor) return false
      if ((projectMovedAt.get(kept.projectId) ?? 0) > kept.cursor || feed.anyMovedAt > kept.cursor) return false
      const now = yield* timeNow
      if (now >= kept.on.until || now - kept.at >= keptForMs) return false
      if ((yield* agentsOf(taskId)) !== kept.memory) return false
      return yield* holds(kept.on.looks, (yield* ReadAt)?.looked)
    })

  /** When the clock alone moves a card that stands on this: null for one that isn't kept, or that nothing it read turns. */
  const turnsOn = (on: StandsOn) => (keptForMs <= 0 || on.unsure !== null || !Number.isFinite(on.until) ? null : on.until)

  const keepCard = (taskId: string, kept: Kept) => {
    workedOutOnce.add(taskId)
    keptCards.delete(taskId)
    if (keptForMs <= 0 || kept.on.unsure !== null) return
    keptCards.set(taskId, kept)
    const oldest = keptCards.keys().next().value
    if (keptCards.size > KEPT_CARDS && oldest !== undefined) keptCards.delete(oldest)
  }

  /** A task's card as kept, where it still holds; what it stood on is noted in what is worked out from it. */
  const keptOf = (taskId: string) =>
    Effect.gen(function* () {
      const kept = keptCards.get(taskId)
      if (kept === undefined || !(yield* stillHolds(taskId, kept))) return undefined
      yield* noteAll(kept.on)
      return kept
    })

  /**
   * `effect`, its looks taken afresh rather than as this read first took them, and kept so for the rest of the read. For
   * a card another read worked out meanwhile: what that one read (a worktree's facts worked out again among it) says
   * now, which what this read took before it would refuse.
   */
  const lookingAgain = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
    Effect.gen(function* () {
      const read = yield* ReadAt
      if (read === null) return yield* effect
      const again: { at?: number; readonly looked: Map<string, Promise<string>> } = {
        ...(read.at === undefined ? {} : { at: read.at }),
        looked: new Map(),
      }
      const value = yield* Effect.provideService(effect, ReadAt, again)
      if (read.at === undefined && again.at !== undefined) read.at = again.at
      for (const [key, look] of again.looked) read.looked.set(key, look)
      return value
    })

  /**
   * A task's card as kept, where it still holds, else worked out once, whoever asks meanwhile: they wait for it, and
   * read it as kept. One worked out to its end while this looked whether its own still held is read as kept too.
   */
  const keptOrOnce = <A, E, R>(taskId: string, kept: Effect.Effect<A | undefined, E, R>, work: Effect.Effect<A, E, R>) =>
    Effect.gen(function* () {
      const since = workedOutCount
      const held = yield* kept
      if (held !== undefined) return held
      const under = workingOut.get(taskId)
      if (under !== undefined) yield* Deferred.await(under)
      if (under !== undefined || workedOutCount !== since) {
        const found = yield* lookingAgain(kept)
        if (found !== undefined) return found
      }
      const done = Deferred.makeUnsafe<void>()
      workingOut.set(taskId, done)
      return yield* work.pipe(
        Effect.ensuring(
          Effect.andThen(
            Effect.sync(() => {
              workedOutCount += 1
              if (workingOut.get(taskId) === done) workingOut.delete(taskId)
            }),
            Deferred.succeed(done, undefined),
          ),
        ),
      )
    })

  /**
   * A task's card, as kept where it still holds, else worked out and kept; with its links, where its caller read them
   * already, after where its read stands (`readAt`). Kept, it was worked out with the same links, so it says what they do:
   * where they moved after that, which the feed up to there doesn't say, it is worked out again with them.
   */
  const keptCard = (taskId: string, links?: Parameters<typeof standingFor>[1]) => {
    const served = Effect.map(keptOf(taskId), (kept): TaskCard | undefined =>
      kept === undefined || (links !== undefined && kept.links !== JSON.stringify(links)) ? undefined : kept.card,
    )
    return keptOrOnce(
      taskId,
      served,
      Effect.gen(function* () {
        const cursor = yield* readAt
        const memory = yield* agentsOf(taskId)
        const at = yield* timeNow
        const [found, on] = yield* cardWorkedOut(taskId, standingFor(taskId, links))
        if (found === undefined) keptCards.delete(taskId)
        else keepCard(taskId, { projectId: found.projectId, cursor, at, on, memory, card: found.card, row: found.row, links: found.links })
        const made: TaskCard | undefined = found?.card
        return made
      }),
    )
  }

  /** A task's row, as `standingFor` says the one its card read. */
  const rowOf = (row: BoardRow) => `${row.state} ${row.createdAt} ${row.settledAt} ${row.keptAt ?? null}`

  /** A task as its board shows it, as kept where it still holds, else worked out and kept. */
  const keptBoard = (row: BoardRow) => {
    const served = Effect.gen(function* () {
      const kept = yield* keptOf(row.id)
      // Its row moved with nothing recorded: worked out afresh, as the store says it now.
      if (kept === undefined || kept.row !== rowOf(row)) return undefined
      if (kept.board !== undefined) return kept.board
      // Its card kept as the coordinator's thread read it, what its board adds is worked out on it.
      const [read, on] = yield* cardWorkedOut(row.id, boardOf(row, kept.card))
      const both: StandsOn = {
        looks: [...kept.on.looks, ...on.looks],
        unsure: kept.on.unsure ?? on.unsure,
        until: Math.min(kept.on.until, on.until),
      }
      const board = { read: [read], json: JSON.stringify([read]), turnsAt: turnsOn(both) }
      keepCard(row.id, { ...kept, on: both, board })
      const shown: Shown | undefined = board
      return shown
    })
    return keptOrOnce(
      row.id,
      served,
      Effect.gen(function* () {
        const cursor = yield* readAt
        const memory = yield* agentsOf(row.id)
        const at = yield* timeNow
        const [found, on] = yield* cardWorkedOut(
          row.id,
          Effect.gen(function* () {
            const standing = yield* standingFor(row.id)
            return standing === undefined ? undefined : { ...standing, read: yield* boardOf(row, standing.card) }
          }),
        )
        if (found === undefined) {
          keptCards.delete(row.id)
          const none: Shown = { read: [], json: '[]', turnsAt: null }
          return none
        }
        const board = { read: [found.read], json: JSON.stringify([found.read]), turnsAt: turnsOn(on) }
        keepCard(row.id, {
          projectId: found.projectId,
          cursor,
          at,
          on,
          memory,
          card: found.card,
          row: found.row,
          links: found.links,
          // Not where the task moved between its board's read of its row and its card's: the board has the older row's.
          ...(found.row === rowOf(row) ? { board } : {}),
        })
        const shown: Shown = board
        return shown
      }),
    )
  }

  /**
   * The tasks the home shows, across every project, as their cards on
   * the board say them: open ones, and the merged ones a board still
   * shows, which can be ready again; each the home shows (`onHome`). What
   * the workspace, the edge, the Dock's badge and the notifications count is
   * read from these, so none can say a task waits where its card doesn't.
   */
  const homeTasks = (cached = false) =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const changes = yield* Changes
      const rows = yield* homeRows(instance.deviceId, SETTLED_SHOWN, cached, AT_ONCE)
      const active = new Set((yield* sessions.onTasks).map((one) => one.taskId))
      // Give other calls a turn between cards. Keep the original history window for pruning worktree facts.
      const tasks = yield* readHomeCards(rows, AT_ONCE, (row) =>
        Effect.gen(function* () {
          if (!row.candidate && !active.has(row.id) && !(yield* changes.openingNext(row.id))) return []
          const read = yield* cached ? getProjected(row, false) : onBoard(row)
          return read.flatMap((task) => (onHome(task) ? [{ ...task, projectId: row.projectId }] : []))
        }),
      )
      return { open: new Set(rows.map((row) => row.id)), tasks: tasks.flat() }
    })

  /** A task's item in the coordinator's thread, with its card: none where it has no card. */
  const taskItem = (row: ItemRow, content: TaskCard | undefined): ThreadItem | undefined =>
    content === undefined
      ? undefined
      : { id: row.id, sequence: row.sequence, agentId: null, createdAt: row.createdAt, kind: 'task', content }

  /** A task's card, as its item in the coordinator's thread shows it. */
  const cardOf = (row: ItemRow) => Effect.map(keptCard(text(parse(row.content), 'taskId')), (card) => taskItem(row, card))

  /** The same, for a read a screen opens on: as Althar has just opened, as its board has it at once (`atOnce`). */
  const cardOfAtOnce = (row: ItemRow) =>
    Effect.gen(function* () {
      if (workedOutOnce.has(text(parse(row.content), 'taskId'))) return yield* cardOf(row)
      const sql = yield* SqlClient.SqlClient
      const [task] = yield* sql<BoardRow>`
        SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, v.view FROM tasks k
        LEFT JOIN board_card_views v ON v.task_id = k.id
        WHERE k.id = ${text(parse(row.content), 'taskId')}`
      const [shown] = task === undefined ? [] : (yield* atOnce(task)).read
      if (shown === undefined) return undefined
      // What its board shows beside its card is no part of the item.
      const { state: _, createdAt: _c, settledAt: _s, changed: _ch, here: _h, nothingBuilt: _n, ...card } = shown
      return taskItem(row, card)
    })

  /**
   * When the clock alone moves a task's card next, as kept: a rule it read turns then (kit/git/standsOn.ts). Null where
   * none is kept, as one that can't be told so isn't, or nothing it read turns on the time.
   */
  const turnsAt = (taskId: string) => {
    const kept = keptCards.get(taskId)
    return kept === undefined ? null : turnsOn(kept.on)
  }

  return {
    /** A task's card, as its board shows it: where it stands and what it makes. */
    card: (taskId: string) =>
      run(
        onReaders(
          Effect.flatMap(keptCard(taskId), (found) =>
            found === undefined ? Effect.fail(new NotFound({ kind: 'task', id: taskId })) : Effect.succeed(found),
          ),
        ),
      ),
    keptCard,
    cardOf,
    cardOfAtOnce,
    cardOnBoard,
    cardSeen,
    onBoard,
    getProjected,
    atOnce,
    homeTasks,
    turnsAt,
  }
}

export type Cards = ReturnType<typeof cardReads>
