import { readFile, stat } from 'node:fs/promises'
import { join, resolve } from 'node:path'

import { BoardTask } from '@althar/contracts'
import { Database } from '@althar/persistence-sqlite'
import { Clock, Effect, Option, Queue, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

export interface BoardRow {
  readonly id: string
  readonly state: string
  readonly createdAt: string
  readonly settledAt: string | null
  /** When the person kept it for later, which moves its card with its state and settling untouched; left out where not read. */
  readonly keptAt?: string | null
  readonly view?: string | null
}

/**
 * Whether a card kept for its task still stands for its row as the store has it now: its state and settling, and when it was
 * kept for later, as the store had it when the card was worked out (`keptAt`, whatever phase the card reads in), which Keep
 * for later and writing to it again move alone. Not checked where the row was read without it.
 */
export const standsFor = (card: Pick<BoardTask, 'state' | 'settledAt' | 'keptAt'>, row: BoardRow) =>
  card.state === row.state && card.settledAt === row.settledAt && (row.keptAt === undefined || (card.keptAt ?? null) === row.keptAt)

const decode = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Array(BoardTask)))
const KEEP = 1_000

export const boardProjections = Effect.gen(function* () {
  /** Those to look at again, by whether a screen shows them now, in the order they were asked for. */
  const requested = new Map<string, { onScreen: boolean }>()
  /** Those looked at since, that wait for the watcher's next round to say what came out. */
  const looked = new Set<string>()
  /** Those whose task moved, as the record says, after they were last written: not shown until they are looked at. */
  const behind = new Set<string>()
  const checked = new Map<string, number>()
  const decoded = new Map<string, { readonly json: string; readonly cards: ReadonlyArray<BoardTask> }>()
  const wake = yield* Queue.sliding<void>(1)
  const asks = yield* Queue.sliding<void>(1)
  const ask = (id: string, onScreen: boolean) => {
    const already = requested.get(id)
    if (already === undefined) requested.set(id, { onScreen })
    else if (onScreen) already.onScreen = true
  }

  return {
    /** A card as it was last written, or from the record, looked at again after: first where a screen shows it (`onScreen`). */
    read: <E, R>(row: BoardRow, fromFacts: Effect.Effect<ReadonlyArray<BoardTask>, E, R>, onScreen = false) =>
      Effect.gen(function* () {
        const now = yield* Clock.currentTimeMillis
        if (requested.has(row.id)) ask(row.id, onScreen)
        else if (!looked.has(row.id) && now - (checked.get(row.id) ?? -Infinity) >= 10_000) {
          ask(row.id, onScreen)
          yield* Queue.offer(asks, undefined)
        }
        if (row.view != null && !behind.has(row.id)) {
          const old = decoded.get(row.id)
          const cards = old?.json === row.view ? old.cards : Option.getOrUndefined(decode(row.view))
          if (cards !== undefined) {
            decoded.delete(row.id)
            decoded.set(row.id, { json: row.view, cards })
            const oldest = decoded.keys().next().value
            if (decoded.size > KEEP && oldest !== undefined) decoded.delete(oldest)
            if (cards.every((card) => standsFor(card, row))) return cards
          }
        }
        // A new profile or task, a card kept by another version that this one can't read, or one whose task moved since it was
        // kept, shows durable facts while the first Git read runs.
        return yield* fromFacts
      }),
    /** These cards were written before the last changes of their tasks: each is looked at again, and not shown as it was. */
    movedSince: (ids: Iterable<string>) =>
      Effect.gen(function* () {
        for (const id of ids) {
          behind.add(id)
          ask(id, false)
        }
        if (requested.size > 0) yield* Queue.offer(asks, undefined)
      }),
    pending: (maximum: number) => [...requested.keys()].slice(0, maximum),
    /** What a card asked for offers to, for who looks at them. */
    asks: asks as Queue.Dequeue<void>,
    /**
     * The next to look at, which `looks` has from then: one a screen shows of a task at work or waiting on the person
     * (`pressing`), then one that is either, then the rest, each in the order they were asked for. Where more wait it is
     * offered to `asks` again, so whoever else looks takes one too.
     */
    next: (pressing: (id: string) => boolean) => {
      let first: string | undefined
      let least = 3
      for (const [id, { onScreen }] of requested) {
        const rank = 2 - Number(onScreen) - Number(pressing(id))
        if (rank < least) [first, least] = [id, rank]
        if (rank === 0) break
      }
      if (first !== undefined) requested.delete(first)
      if (requested.size > 0) Queue.offerUnsafe(asks, undefined)
      return first
    },
    /** One was looked at: the watcher's next round says what came out. */
    lookedAt: (id: string) =>
      Effect.suspend(() => {
        looked.add(id)
        return Queue.offer(wake, undefined)
      }),
    /** Those looked at that no round has said yet. */
    looked: (): Iterable<string> => looked,
    /** What a card looked at wakes, besides the record growing. */
    wakes: wake as Queue.Dequeue<void>,
    /** Over at once while a card looked at waits; else as `woken` is. */
    wait: (woken: Effect.Effect<void>) => (looked.size === 0 ? woken : Effect.void),
    forget: (id: string) => decoded.delete(id),
    checked: (id: string) =>
      Effect.gen(function* () {
        requested.delete(id)
        looked.delete(id)
        behind.delete(id)
        checked.delete(id)
        checked.set(id, yield* Clock.currentTimeMillis)
        const oldest = checked.keys().next().value
        if (checked.size > KEEP && oldest !== undefined) checked.delete(oldest)
      }),
  }
})

export const putProjection = (taskId: string, json: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO board_card_views (task_id, view)
    SELECT id, ${json} FROM tasks WHERE id = ${taskId}
    ON CONFLICT (task_id) DO UPDATE SET view = excluded.view WHERE board_card_views.view != excluded.view`
  })

/** How far the record had been read for the cards as they are written; none where no runtime said it yet. */
export const cardsAsOf = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [row] = yield* sql<{ cursor: number }>`SELECT cursor FROM board_cards_as_of`
  return row?.cursor
})

export const putCardsAsOf = (cursor: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO board_cards_as_of (one, cursor) VALUES (1, ${cursor}) ON CONFLICT (one) DO UPDATE SET cursor = excluded.cursor`
  })

export const boardRows = (projectId: string, deviceId: string, settled: number, cached: boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const columns = cached ? sql`v.view` : sql`w.path AS worktree, w.base_ref, w.base_commit`
    const joins = cached
      ? sql`LEFT JOIN board_card_views v ON v.task_id = k.id`
      : sql`LEFT JOIN folders w ON w.id = (SELECT f.id FROM folders f JOIN repository_bindings fb ON fb.id = f.binding_id
          WHERE f.task_id = k.id AND f.device_id = ${deviceId} ORDER BY fb.created_at, fb.rowid LIMIT 1)`
    const read = sql<BoardRow>`
      SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, ${columns} FROM tasks k ${joins}
      WHERE k.project_id = ${projectId}
        -- An artifact's own chat is on the board only while it is open: the window shows it while it draws or asks (ADR-104).
        AND (k.artifact_chat = 0 OR k.state = 'open')
        AND (k.state NOT IN ('done', 'abandoned') OR k.id IN (
        SELECT id FROM tasks WHERE project_id = ${projectId} AND state IN ('done', 'abandoned') AND artifact_chat = 0
        ORDER BY settled_at DESC, id DESC LIMIT ${settled}))
      ORDER BY k.created_at, k.id`
    return yield* cached ? (yield* Database.ReadLane).read(read) : read
  })

/** The worktree where a person commits outside Althar can move without a feed event. */
export const committedAt = (path: string): Effect.Effect<string> =>
  path === ''
    ? Effect.succeed('')
    : Effect.promise(async () => {
        try {
          const dotGit = join(path, '.git')
          const pointer = (await stat(dotGit)).isFile() ? /^gitdir: (.+)$/m.exec(await readFile(dotGit, 'utf8'))?.[1] : undefined
          const gitDir = pointer === undefined ? dotGit : resolve(path, pointer.trim())
          return String((await stat(join(gitDir, 'logs', 'HEAD'))).mtimeMs)
        } catch {
          return ''
        }
      })
