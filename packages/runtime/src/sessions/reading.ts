import { open, readFile, stat } from 'node:fs/promises'
import { extname, isAbsolute, join, normalize, relative, sep } from 'node:path'

import { TABLE_PAGE, type TablePage, type TablePlace } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Artifacts } from '../store/artifacts/artifacts'
import { DocumentRefused, NotFound, TableRefused } from '../kit/errors/errors'
import { markOf, rowsIn, separatorOf } from '@althar/contracts/delimited'
import { gitExactly } from '../kit/git/git'
import { countLines, inside } from '../store/artifacts/handed'

/*
 * What the window reads of what an agent handed back, past what an item
 * keeps: a command's output from the artifact store, a markdown document an
 * agent wrote, and a CSV or TSV a page at a time, from the task's worktree
 * as it is now. None is kept in a row; each is read when the person opens it.
 */

/** The largest document read for the window: a long one fits; past it, the editor is the place. */
export const DOCUMENT_READ = 1024 * 1024

const MARKDOWN = new Set(['.md', '.markdown', '.mdx'])

/** What a command in a thread printed, as kept when it ended. */
export const outputText = (threadId: string, itemId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ sha256: string | null; dropped: number | null }>`
      SELECT json_extract(content, '$.output.sha256') AS sha256, json_extract(content, '$.output.dropped') AS dropped
      FROM thread_items WHERE id = ${itemId} AND thread_id = ${threadId} AND kind = 'tool_call'`
    if (row === undefined || row.sha256 === null) return yield* new NotFound({ kind: 'output', id: itemId })
    const bytes = yield* (yield* Artifacts).read(row.sha256)
    if (bytes === null) return yield* new NotFound({ kind: 'output', id: itemId })
    return { text: new TextDecoder().decode(bytes), dropped: row.dropped ?? 0 }
  })

/**
 * A markdown document an agent wrote, from the task's worktrees as they are
 * now: by its whole path, or from the first worktree's root, as the window
 * names a file. One path is one file: a file that has gone is not found,
 * never another of the same name in another repository. Only a markdown
 * file inside the worktrees, links followed, and no larger than
 * DOCUMENT_READ.
 */
export const documentText = (path: string, worktrees: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    if (!MARKDOWN.has(extname(path).toLowerCase())) return yield* new DocumentRefused({ path, reason: 'not_markdown' })
    const [first] = worktrees
    const whole = isAbsolute(path) ? path : first === undefined ? null : join(first, path)
    const found = whole === null ? null : yield* Effect.promise(() => stat(whole).catch(() => null))
    if (whole === null || found === null) return yield* new NotFound({ kind: 'document', id: path })
    const real = yield* inside(whole, worktrees)
    if (real === null) return yield* new DocumentRefused({ path, reason: 'outside' })
    if (!found.isFile()) return yield* new NotFound({ kind: 'document', id: path })
    if (found.size > DOCUMENT_READ) return yield* new DocumentRefused({ path, reason: 'too_large' })
    const body = yield* Effect.promise(() => readFile(real, 'utf8'))
    return { path, body, bytes: found.size, lines: countLines(body) }
  })

/** Where a task's file is, its folder removed (ADR-056): `head`, the commit kept as it went, in its repository at `root`. */
export interface Kept {
  readonly root: string
  readonly head: string
  /** Where its worktree was, which a whole path is from. */
  readonly worktree: string
}

/**
 * A file of a task whose folder was removed, as the commit kept as it went holds it, by its path in the worktree that
 * was there: its object, and its size; null where the commit hasn't it, and `outside` where the path climbs out of it.
 */
const keptObject = (path: string, kept: Kept) =>
  Effect.gen(function* () {
    const within = isAbsolute(path) ? relative(kept.worktree, path) : path
    // By this system's separators, which on Windows take / as well as \.
    const parts = within === '' ? [] : normalize(within).split(sep)
    if (parts.length === 0 || isAbsolute(within) || parts.includes('..')) return 'outside' as const
    const object = `${kept.head}:${parts.join('/')}`
    const bytes = yield* gitExactly(kept.root, 'cat-file', '-s', object).pipe(
      Effect.map((size) => Number(size.trim())),
      Effect.orElseSucceed(() => null),
    )
    return bytes === null ? null : { object, bytes }
  })

/**
 * A markdown document an agent wrote, for a task whose folder was removed
 * (ADR-056): from `head`, the commit kept as its folder went, in its
 * repository at `root`, by its path in the worktree that was at `worktree`.
 * One it committed still reads; one it never committed went with the folder.
 */
export const documentKept = (path: string, kept: Kept) =>
  Effect.gen(function* () {
    if (!MARKDOWN.has(extname(path).toLowerCase())) return yield* new DocumentRefused({ path, reason: 'not_markdown' })
    const found = yield* keptObject(path, kept)
    if (found === 'outside') return yield* new DocumentRefused({ path, reason: 'outside' })
    if (found === null) return yield* new NotFound({ kind: 'document', id: path })
    if (found.bytes > DOCUMENT_READ) return yield* new DocumentRefused({ path, reason: 'too_large' })
    const body = yield* gitExactly(kept.root, 'cat-file', 'blob', found.object).pipe(
      Effect.mapError(() => new NotFound({ kind: 'document', id: path })),
    )
    return { path, body, bytes: found.bytes, lines: countLines(body) }
  })

/** The largest CSV or TSV read as a table: a page never reads it whole, but a count does. Past it, the editor is the place. */
export const TABLE_READ = 16 * 1024 * 1024

/** How far past where it starts a page of a table reads, at most: past it, a page ends at the next row's end, however few. */
const PAGE_BYTES = 256 * 1024

/** How much of a table is read at a time: never so much that its rows hold the runtime's thread. */
const CHUNK = 64 * 1024

/** A table's bytes, as they are read: a file's a piece at a time, or a blob's, kept whole. */
export interface TableBytes {
  readonly size: number
  readonly read: (at: number, length: number) => Promise<Uint8Array>
}

/** What reading a table's rows found: its rows, how many, and where the next starts; or the line it stopped reading as one. */
type Read =
  | { readonly rows: ReadonlyArray<ReadonlyArray<string>>; readonly count: number; readonly next: TablePlace | null }
  | { readonly broken: number }

const joined = (held: Uint8Array, chunk: Uint8Array): Uint8Array => {
  if (held.length === 0) return chunk
  const both = new Uint8Array(held.length + chunk.length)
  both.set(held)
  both.set(chunk, held.length)
  return both
}

/**
 * A table's rows from `from`, a row's start, a piece at a time: up to `most`, and no more than `budget` bytes past it but
 * a whole row; with `keep` false, only counted. It reads only as far as they take.
 */
const rowsFrom = async (
  bytes: TableBytes,
  from: TablePlace,
  separator: number,
  most: number,
  budget: number,
  keep: boolean,
): Promise<Read> => {
  const rows: Array<ReadonlyArray<string>> = []
  let count = 0
  let at = from.byte
  let line = from.line
  let read = from.byte
  let held: Uint8Array = new Uint8Array(0)
  for (;;) {
    // A piece, or as much again as is held where a row runs on past it, so a long row is scanned a few times, never once a piece.
    const asked = Math.max(0, Math.min(Math.max(CHUNK, held.length), bytes.size - read))
    const chunk = asked === 0 ? new Uint8Array(0) : await bytes.read(read, asked)
    read += chunk.length
    // Its end, or the file cut shorter since it was measured.
    const last = chunk.length < asked || read >= bytes.size
    held = joined(held, chunk)
    const got = rowsIn(held, line, separator, most - count, last, keep)
    if (got.broken !== null) return { broken: got.broken }
    for (const row of got.rows) rows.push(row)
    count += got.count
    at += got.used
    line = got.line
    held = held.subarray(got.used)
    if (last && held.length === 0) return { rows, count, next: null }
    if (count >= most || (count > 0 && at - from.byte >= budget)) return { rows, count, next: { byte: at, line } }
  }
}

/** Where a table's first row starts: past a byte order mark, on its first line. */
const startOf = async (bytes: TableBytes): Promise<TablePlace> => ({ byte: markOf(await bytes.read(0, Math.min(3, bytes.size))), line: 1 })

/**
 * A page of a table: its head, its first row, and up to TABLE_PAGE rows after `after`, or after its head; where a row
 * it reads doesn't read as one, the line it starts on.
 */
export const pageIn = async (bytes: TableBytes, separator: number, after: TablePlace | undefined) => {
  const start = await startOf(bytes)
  if (after === undefined) {
    const read = await rowsFrom(bytes, start, separator, TABLE_PAGE + 1, PAGE_BYTES, true)
    return 'broken' in read ? read : { head: read.rows[0] ?? [], rows: read.rows.slice(1), next: read.next }
  }
  const head = await rowsFrom(bytes, start, separator, 1, Number.POSITIVE_INFINITY, true)
  if ('broken' in head) return head
  const read = await rowsFrom(bytes, after, separator, TABLE_PAGE, PAGE_BYTES, true)
  return 'broken' in read ? read : { head: head.rows[0] ?? [], rows: read.rows, next: read.next }
}

/** How many rows a table has past its head, read to its end a piece at a time; or the line it stops reading as one. */
export const countIn = async (bytes: TableBytes, separator: number) => {
  const read = await rowsFrom(bytes, await startOf(bytes), separator, Number.POSITIVE_INFINITY, Number.POSITIVE_INFINITY, false)
  return 'broken' in read ? read : { rows: Math.max(0, read.count - 1) }
}

/**
 * A file's bytes, read a piece at a time while `reading` reads them, then let go: read no further once the read is given
 * up, as a panel closed while it counts; not found where it went, or can't be read, since it was found.
 */
const fileBytes = <A>(path: string, size: number, reading: (bytes: TableBytes) => Promise<A>) =>
  Effect.tryPromise({
    try: async (signal) => {
      const handle = await open(path, 'r')
      try {
        return await reading({
          size,
          read: async (at, length) => {
            signal.throwIfAborted()
            const buffer = new Uint8Array(length)
            const { bytesRead } = await handle.read(buffer, 0, length, at)
            return buffer.subarray(0, bytesRead)
          },
        })
      } finally {
        await handle.close()
      }
    },
    catch: () => new NotFound({ kind: 'file', id: path }),
  })

/**
 * A blob's bytes, held whole, while `reading` reads them: each piece after a wait, as a file's come, so reading them never
 * holds the thread; read no further once the read is given up.
 */
const keptBytes = <A>(held: Uint8Array, reading: (bytes: TableBytes) => Promise<A>) =>
  Effect.promise((signal) =>
    reading({
      size: held.length,
      read: (at, length) =>
        new Promise((done, fail) => {
          setImmediate(() => (signal.aborted ? fail(signal.reason) : done(held.subarray(at, at + length))))
        }),
    }),
  )

/** What a read of a table found, as the window is told it: a row that doesn't read as one refuses it, at its line. */
const unbroken = <A extends object>(path: string, read: A | { readonly broken: number }) =>
  'broken' in read ? Effect.fail(new TableRefused({ path, reason: 'broken', line: read.broken })) : Effect.succeed(read)

/**
 * Where a table is in a task's worktrees as they are now, as a document is (`documentText`): by its whole path, or from
 * the first worktree's root. Only a CSV or TSV inside them, links followed, and no larger than TABLE_READ.
 */
const tableIn = (path: string, worktrees: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const separator = separatorOf(path)
    if (separator === null) return yield* new TableRefused({ path, reason: 'not_table' })
    const [first] = worktrees
    const whole = isAbsolute(path) ? path : first === undefined ? null : join(first, path)
    const found = whole === null ? null : yield* Effect.promise(() => stat(whole).catch(() => null))
    if (whole === null || found === null) return yield* new NotFound({ kind: 'file', id: path })
    const real = yield* inside(whole, worktrees)
    if (real === null) return yield* new TableRefused({ path, reason: 'outside' })
    if (!found.isFile()) return yield* new NotFound({ kind: 'file', id: path })
    if (found.size > TABLE_READ) return yield* new TableRefused({ path, reason: 'too_large' })
    return { real, size: found.size, separator }
  })

/** A table as the commit kept as a task's folder went holds it: whole, as git gives it, no larger than TABLE_READ. */
const tableKeptIn = (path: string, kept: Kept) =>
  Effect.gen(function* () {
    const separator = separatorOf(path)
    if (separator === null) return yield* new TableRefused({ path, reason: 'not_table' })
    const found = yield* keptObject(path, kept)
    if (found === 'outside') return yield* new TableRefused({ path, reason: 'outside' })
    if (found === null) return yield* new NotFound({ kind: 'file', id: path })
    if (found.bytes > TABLE_READ) return yield* new TableRefused({ path, reason: 'too_large' })
    const text = yield* gitExactly(kept.root, 'cat-file', 'blob', found.object).pipe(
      Effect.mapError(() => new NotFound({ kind: 'file', id: path })),
    )
    return { held: new TextEncoder().encode(text), size: found.bytes, separator }
  })

/**
 * A page of a CSV or TSV an agent handed back, from the task's worktrees as they are now (`tableIn`): from its start, or
 * from `after`, where the last page said the next starts. It reads as far as its page, never the rest.
 */
export const tablePage = (path: string, worktrees: ReadonlyArray<string>, after?: TablePlace) =>
  Effect.gen(function* () {
    const found = yield* tableIn(path, worktrees)
    const page = yield* unbroken(path, yield* fileBytes(found.real, found.size, (bytes) => pageIn(bytes, found.separator, after)))
    return { path, bytes: found.size, ...page } satisfies TablePage
  })

/** How many rows a CSV or TSV in the task's worktrees has past its head, read to its end a piece at a time. */
export const tableRows = (path: string, worktrees: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const found = yield* tableIn(path, worktrees)
    return yield* unbroken(path, yield* fileBytes(found.real, found.size, (bytes) => countIn(bytes, found.separator)))
  })

/** A page of a table, for a task whose folder was removed (ADR-056): from the commit kept as it went, as `documentKept` reads. */
export const tablePageKept = (path: string, kept: Kept, after?: TablePlace) =>
  Effect.gen(function* () {
    const found = yield* tableKeptIn(path, kept)
    const page = yield* unbroken(path, yield* keptBytes(found.held, (bytes) => pageIn(bytes, found.separator, after)))
    return { path, bytes: found.size, ...page } satisfies TablePage
  })

/** How many rows a table has past its head, for a task whose folder was removed, from the commit kept as it went. */
export const tableRowsKept = (path: string, kept: Kept) =>
  Effect.gen(function* () {
    const found = yield* tableKeptIn(path, kept)
    return yield* unbroken(path, yield* keptBytes(found.held, (bytes) => countIn(bytes, found.separator)))
  })
