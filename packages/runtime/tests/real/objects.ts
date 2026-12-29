import { mkdtempSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setFlagsFromString } from 'node:v8'
import { runInNewContext } from 'node:vm'

import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Queries } from '../../src/read/queries/queries'
import { notesOf } from '../../src/store/threads/notes'

/*
 * A project as the objects a client would hold (docs/plans/shape.md, 0.5): its project, its tasks, each task's card, every
 * item of its threads, and its notes. Read once through today's queries, as rows shaped for screens are read now, and
 * written as encoded JSON objects by kind, id and revision to a store of their own, as the sync plan's client store
 * keeps them, and read back from there; each timed, and what they take in memory weighed. Run by the responsiveness
 * run once its store is made (`ALTHAR_OBJECTS=1`), with nothing at work.
 */

/** How many items a page of a thread reads: as many as a window's `GetThreadItems` reads at once. */
const PAGE = 500

/** The garbage collector, exposed for this process once it is asked for: what is weighed is what stays after it runs. */
const collector = () => {
  setFlagsFromString('--expose-gc')
  return runInNewContext('gc') as () => void
}

/** The heap in use after a collection, in bytes. */
const heap = (gc: () => void) => {
  gc()
  gc()
  return process.memoryUsage().heapUsed
}

/** What `make` holds once made, in bytes of the heap: the middle of three, each made afresh and let go. */
const weigh = (gc: () => void, make: () => unknown) => {
  const each: Array<number> = []
  // Held here while it is weighed, where the engine can't let it go early.
  const holding: Array<unknown> = []
  for (let index = 0; index < 3; index += 1) {
    const before = heap(gc)
    holding.push(make())
    each.push(heap(gc) - before)
    holding.length = 0
  }
  return each.sort((a, b) => a - b)[1] ?? 0
}

type Kind = 'project' | 'task' | 'card' | 'item' | 'note'

interface Held {
  readonly kind: Kind
  readonly id: string
  readonly value: unknown
}

/** The milliseconds since `from`, whole. */
const since = (from: number) => Math.round(performance.now() - from)

/** Reads a whole thread through today's paged reads, newest page first: its items, and how many pages it took. */
const wholeThread = (
  read: (
    before: number | undefined,
  ) => Effect.Effect<
    { readonly items: ReadonlyArray<{ readonly id: string; readonly sequence: number }>; readonly earlier: boolean },
    unknown
  >,
) =>
  Effect.gen(function* () {
    const items: Array<{ readonly id: string; readonly sequence: number }> = []
    let before: number | undefined
    let pages = 0
    for (;;) {
      const page = yield* read(before)
      pages += 1
      items.push(...page.items)
      const first = page.items[0]
      if (!page.earlier || first === undefined) break
      before = first.sequence
    }
    return { items, pages }
  })

/**
 * An item as a client store holds it. A coordinator's `task` item comes from its read with its task's whole card
 * (thread.ts `cardOf`); held, it names the task, and the card is one object among the cards.
 */
const referenced = (item: { readonly id: string; readonly sequence: number }): unknown => {
  const { kind, content, ...rest } = item as { readonly kind?: string; readonly content?: { readonly taskId?: string } }
  return kind === 'task' ? { ...rest, kind, taskId: content?.taskId } : item
}

/** Notes for the project, as the coordinator keeps them, where it has none: so many, of a sentence or two each. */
export const noted = (projectId: string, actorId: string, count: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [had] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM project_notes WHERE project_id = ${projectId}`
    if ((had?.n ?? 0) > 0) return
    yield* sql.withTransaction(
      Effect.forEach(
        Array.from({ length: count }, (_, index) => index),
        (index) =>
          sql`INSERT INTO project_notes (id, project_id, body, created_by_actor_id, created_at)
            VALUES (${`note_${(index + 1).toString(16).padStart(32, '0')}`}, ${projectId},
              ${`Retries in the checkout stay at one (${index + 1}): the payment provider counts a second as a new charge, so a retry waits for its answer.`},
              ${actorId}, '2026-10-01T09:00:00.000Z')`,
        { discard: true },
      ),
    )
  })

/** The project as objects, read through today's queries, then as encoded JSON from a store of their own: times, sizes and memory. */
export const objects = (projectId: string, coordinatorThread: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const sql = yield* SqlClient.SqlClient
    const gc = collector()

    // Through today's queries, kind by kind: what a client of today's API would read to hold the project whole.
    const took: Record<string, number> = {}
    const made: Array<Held> = []
    let began = performance.now()
    const listed = yield* queries.projects
    for (const project of listed.projects.filter((one) => one.id === projectId))
      made.push({ kind: 'project', id: project.id, value: project })
    took.project = since(began)
    began = performance.now()
    const tasks = (yield* queries.tasks(projectId)).tasks
    for (const task of tasks) made.push({ kind: 'task', id: task.id, value: task })
    took.task = since(began)
    began = performance.now()
    for (const task of tasks) {
      const card = yield* Effect.option(queries.card(task.id))
      if (card._tag === 'Some') made.push({ kind: 'card', id: task.id, value: card.value })
    }
    took.card = since(began)
    began = performance.now()
    const threads = yield* sql<{ threadId: string; n: number }>`
      SELECT thread_id, count(*) AS n FROM thread_items WHERE project_id = ${projectId} GROUP BY thread_id ORDER BY n DESC`
    let pages = 0
    /** Threads no screen's read reads whole (a review's, a helper's): their items, left out, by how many. */
    const unread: Array<{ readonly threadId: string; readonly items: number }> = []
    /** The coordinator's thread alone, whose read works out the card of each of its `task` items again. */
    let coordinatorMs = 0
    for (const { threadId, n } of threads) {
      const reading = performance.now()
      const whole = yield* Effect.option(
        wholeThread((before) =>
          threadId === coordinatorThread
            ? queries.coordinator(projectId, { ...(before === undefined ? {} : { before }), limit: PAGE })
            : queries.thread(threadId, { ...(before === undefined ? {} : { before }), limit: PAGE }),
        ),
      )
      if (whole._tag === 'None') {
        unread.push({ threadId, items: n })
        continue
      }
      if (threadId === coordinatorThread) coordinatorMs = since(reading)
      pages += whole.value.pages
      for (const item of whole.value.items) made.push({ kind: 'item', id: item.id, value: referenced(item) })
    }
    took.item = since(began)
    began = performance.now()
    for (const note of yield* notesOf(projectId)) made.push({ kind: 'note', id: note.id, value: note })
    took.note = since(began)
    const throughQueries = Object.values(took).reduce((all, one) => all + one, 0)

    // As encoded JSON objects, by kind, id and revision, in a store of their own, as the client store keeps them.
    const folder = mkdtempSync(join(tmpdir(), 'althar-objects-'))
    const file = join(folder, 'objects.sqlite')
    try {
      const writer = new DatabaseSync(file)
      writer.exec(`PRAGMA journal_mode = WAL;
        CREATE TABLE objects (kind TEXT NOT NULL, id TEXT NOT NULL, revision INTEGER NOT NULL, body TEXT NOT NULL, PRIMARY KEY (kind, id)) WITHOUT ROWID`)
      const put = writer.prepare('INSERT OR REPLACE INTO objects (kind, id, revision, body) VALUES (?, ?, 1, ?)')
      writer.exec('BEGIN')
      for (const one of made) put.run(one.kind, one.id, JSON.stringify(one.value))
      writer.exec('COMMIT')
      writer.exec('PRAGMA wal_checkpoint(TRUNCATE)')
      writer.close()

      /** Every object read back from that store, decoded, by kind and id. */
      const load = () => {
        const db = new DatabaseSync(file, { readOnly: true })
        const by = new Map<string, Map<string, unknown>>()
        for (const row of db.prepare('SELECT kind, id, body FROM objects').iterate() as Iterable<{
          kind: string
          id: string
          body: string
        }>) {
          const of = by.get(row.kind) ?? new Map<string, unknown>()
          of.set(row.id, JSON.parse(row.body))
          by.set(row.kind, of)
        }
        db.close()
        return by
      }
      const loads: Array<number> = []
      for (let index = 0; index < 5; index += 1) {
        const at = performance.now()
        load()
        loads.push(performance.now() - at)
      }
      loads.sort((a, b) => a - b)

      // What each kind is: how many, its JSON's bytes, and what holding it decoded takes, by kind and in all.
      const kinds = [...new Set(made.map((one) => one.kind))]
      const byKind = Object.fromEntries(
        kinds.map((kind) => {
          const of = made.filter((one) => one.kind === kind)
          const sizes = of.map((one) => Buffer.byteLength(JSON.stringify(one.value))).sort((a, b) => a - b)
          const json = of.map((one) => JSON.stringify(one.value))
          return [
            kind,
            {
              n: of.length,
              jsonBytes: sizes.reduce((all, one) => all + one, 0),
              meanBytes: Math.round(sizes.reduce((all, one) => all + one, 0) / Math.max(1, sizes.length)),
              maxBytes: sizes.at(-1) ?? 0,
              heapBytes: weigh(gc, () => json.map((one) => JSON.parse(one) as unknown)),
              readThroughQueriesMs: took[kind],
            },
          ]
        }),
      )
      return {
        objects: made.length,
        threads: threads.length,
        pages,
        unread,
        byKind,
        jsonBytes: made.reduce((all, one) => all + Buffer.byteLength(JSON.stringify(one.value)), 0),
        heapBytes: weigh(gc, load),
        storeBytes: statSync(file).size,
        throughQueriesMs: throughQueries,
        coordinatorMs,
        cardsInItems: made.filter((one) => one.kind === 'item' && (one.value as { kind?: string }).kind === 'task').length,
        fromObjectsMs: { p50: Math.round(loads[2] ?? 0), min: Math.round(loads[0] ?? 0), max: Math.round(loads.at(-1) ?? 0) },
      }
    } finally {
      rmSync(folder, { recursive: true, force: true })
    }
  })
