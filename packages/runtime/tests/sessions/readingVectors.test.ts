import { join } from 'node:path'

import type { TablePage, TablePlace } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { codeOf } from '../../src/kit/errors/errorCodes'
import {
  countIn,
  documentKept,
  documentText,
  pageIn,
  type TableBytes,
  tablePage,
  tablePageKept,
  tableRows,
  tableRowsKept,
} from '../../src/sessions/reading'
import { committed, type Made, makeRepository } from '../support/sessionSeeds'
import { overStore, placed } from '../support/storeVectors'

/*
 * The documents and tables an agent handed back, read from a task's worktrees as they are, or from the commit kept as its
 * folder went, for the Rust to read them the same (apps/runtime/crates/sessions/tests/reading.rs).
 */

const FILE = new URL('../../../../apps/runtime/crates/sessions/tests/vectors/reading.json', import.meta.url)

/** A value with each long text said by how it starts and how long it is. */
const short = (value: unknown): unknown =>
  JSON.parse(
    JSON.stringify(value, (_, one: unknown) =>
      typeof one === 'string' && one.length > 200 ? `${one.slice(0, 20)}… (${one.length})` : one,
    ),
  )

/** What a read gives, or how it is refused, as a client is told. */
const told = <A, E, R>(read: Effect.Effect<A, E, R>) =>
  Effect.match(read, {
    onSuccess: (value) => short({ value }),
    onFailure: (error) => {
      const { _tag, kind, id } = error as { readonly _tag?: string; readonly kind?: string; readonly id?: string }
      return _tag === 'NotFound' ? { gone: [kind, id] } : { refused: codeOf(error) ?? String(error) }
    },
  })

const LONG = Array.from({ length: 1200 }, (_, n) => `${n},row ${n}`).join('\n')
/** A table whose rows run past a page's bytes long before its rows: each of 3,000 characters. */
const WIDE = `n,words\n${Array.from({ length: 220 }, (_, n) => `${n},‹w×3000›`).join('\n')}\n`

const APP: ReadonlyArray<Made> = [
  ['git', 'init', '-q', '-b', 'main'],
  ...committed('Start', {
    'docs/notes.md': '# Notes\n\nOne\n',
    'docs/Marked.MDX': '\uFEFF# Marked',
    'empty.markdown': '',
    'plain.txt': 'Words',
    'big.md': '‹x×1048577›',
    'just.md': '‹x×1048576›',
    'folder.md/inside.txt': 'x',
    'refunds.csv': '\uFEFFid,name\n1,"Ada, Countess"\r\n\n2,Grace\n',
    'usage.tsv': 'a\tb\n1\t2\n',
    'head.csv': 'only,head',
    'empty.csv': '',
    'blank.csv': '\n\n',
    'broken.csv': 'a,b\n1,2\n3,"four\n',
    'broken head.csv': '"a"b\n1\n',
    'long.csv': `n,words\n${LONG}\n`,
    'wide.csv': WIDE,
    'row.csv': 'a,b\n1,"‹y×300000›"\n2,z\n',
    'folder.csv/inside.txt': 'x',
  }),
]
const BESIDE: ReadonlyArray<Made> = [
  ['write', 'notes.md', 'Beside'],
  ['write', 'other.csv', 'x\n1\n'],
  ['sized', 'huge.csv', String(16 * 1024 * 1024 + 1)],
]
const LINKS: ReadonlyArray<Made> = [
  ['link', 'out.md', '$FOLDER/beside/notes.md'],
  ['link', 'out.csv', '$FOLDER/beside/other.csv'],
  ['link', 'in.md', 'docs/notes.md'],
]
const REPOSITORIES = { app: [...APP, ...LINKS], beside: BESIDE }
const WORKTREES = ['$FOLDER/app']

describe.skipIf(process.platform === 'win32')('what an agent handed back', () => {
  const { kept, vector } = vectors(FILE)
  afterAll(kept)
  vector('repositories', REPOSITORIES, null)

  interface Asked {
    readonly does: 'document' | 'page' | 'rows'
    readonly path: string
    readonly worktrees?: ReadonlyArray<string>
    readonly kept?: { readonly worktree: string; readonly head?: string }
    readonly after?: TablePlace
  }
  const read = (folder: string, given: Asked): Effect.Effect<unknown, unknown, never> => {
    const { does, path, worktrees = WORKTREES, kept, after } = placed(given, folder)
    if (kept !== undefined) {
      const from = { root: join(folder, 'app'), head: kept.head ?? 'main', worktree: kept.worktree }
      const read =
        does === 'document' ? documentKept(path, from) : does === 'page' ? tablePageKept(path, from, after) : tableRowsKept(path, from)
      return read as Effect.Effect<unknown, unknown, never>
    }
    const roots = placed(worktrees, folder)
    return does === 'document' ? documentText(path, roots) : does === 'page' ? tablePage(path, roots, after) : tableRows(path, roots)
  }
  const run = (cases: ReadonlyArray<readonly [name: string, given: Asked]>) =>
    overStore({ seed: [] }, (folder) => {
      for (const [name, steps] of Object.entries(REPOSITORIES)) makeRepository(join(folder, name), steps)
      return Effect.forEach(cases, ([, given]) => told(read(folder, given)))
    }).pipe(Effect.map((all) => cases.forEach(([name, given], index) => vector(name, given, all[index]))))

  const GONE = { worktree: '/work/app' }
  const DOCUMENTS: ReadonlyArray<string> = [
    'docs/notes.md',
    '$FOLDER/app/docs/notes.md',
    'docs/Marked.MDX',
    'empty.markdown',
    'plain.txt',
    'big.md',
    'just.md',
    'folder.md',
    'gone.md',
    '../beside/notes.md',
    'out.md',
    'in.md',
    '.md',
  ]
  it.effect('is read as a document', () =>
    run([
      ...DOCUMENTS.map((path) => [`document: ${path}`, { does: 'document', path }] as const),
      ['document: of no worktree', { does: 'document', path: 'docs/notes.md', worktrees: [] }],
      [
        'document: in the second worktree, whole',
        { does: 'document', path: '$FOLDER/beside/notes.md', worktrees: [...WORKTREES, '$FOLDER/beside'] },
      ],
      ['document: in the second worktree, by name', { does: 'document', path: 'notes.md', worktrees: [...WORKTREES, '$FOLDER/beside'] }],
    ]),
  )

  const TABLES: ReadonlyArray<string> = [
    'refunds.csv',
    '$FOLDER/app/usage.tsv',
    'head.csv',
    'empty.csv',
    'blank.csv',
    'broken.csv',
    'broken head.csv',
    'long.csv',
    'wide.csv',
    'row.csv',
    'folder.csv',
    'gone.csv',
    'docs/notes.md',
    '../beside/other.csv',
    'out.csv',
  ]
  it.effect('is read as a table', () =>
    run([
      ...TABLES.flatMap((path) => [[`page: ${path}`, { does: 'page', path }] as const, [`rows: ${path}`, { does: 'rows', path }] as const]),
      ['page: of no worktree', { does: 'page', path: 'refunds.csv', worktrees: [] }],
      ['page: too large', { does: 'page', path: 'huge.csv', worktrees: ['$FOLDER/beside'] }],
      ['page: after a place', { does: 'page', path: 'refunds.csv', after: { byte: 34, line: 4 } }],
      ['page: after a place, broken', { does: 'page', path: 'broken.csv', after: { byte: 8, line: 3 } }],
      ['page: after a place, its head broken', { does: 'page', path: 'broken head.csv', after: { byte: 5, line: 2 } }],
      ['page: after its end', { does: 'page', path: 'refunds.csv', after: { byte: 900, line: 9 } }],
      ['page: after its head, empty', { does: 'page', path: 'empty.csv', after: { byte: 0, line: 1 } }],
    ]),
  )

  it.effect('is read from the commit kept as its folder went', () =>
    run([
      ...[
        'docs/notes.md',
        '/work/app/docs/notes.md',
        'docs/../docs/notes.md',
        'plain.txt',
        'big.md',
        'gone.md',
        'folder.md',
        '../x.md',
        '/other/x.md',
      ].map((path) => [`kept document: ${path}`, { does: 'document', path, kept: GONE }] as const),
      ['kept document: of no commit', { does: 'document', path: 'docs/notes.md', kept: { ...GONE, head: 'nowhere' } }],
      ...['refunds.csv', '/work/app/usage.tsv', 'broken.csv', 'wide.csv', 'gone.csv', '../x.csv', 'docs/notes.md'].flatMap((path) => [
        [`kept page: ${path}`, { does: 'page', path, kept: GONE }] as const,
        [`kept rows: ${path}`, { does: 'rows', path, kept: GONE }] as const,
      ]),
      ['kept page: after a place', { does: 'page', path: 'refunds.csv', after: { byte: 34, line: 4 }, kept: GONE }],
    ]),
  )

  /** A table's bytes that notes each read of them. */
  const noted = (size: number, byte: (at: number) => number, cut = size) => {
    const reads: Array<readonly [number, number]> = []
    const bytes: TableBytes = {
      size,
      read: (at, length) => {
        reads.push([at, length])
        return Promise.resolve(Uint8Array.from({ length: Math.max(0, Math.min(length, cut - at)) }, (_, index) => byte(at + index)))
      },
    }
    return { bytes, reads }
  }
  const COMMA = 0x2c
  const TEXTS: Readonly<Record<string, string>> = {
    'short rows': '‹a,b\n×100000›',
    'a row longer than a piece': 'a,b\n"‹x×400000›",c\n1,2\n',
    'a cut file': 'a,b\n1,2\n3,4\n',
  }
  for (const [name, text] of Object.entries(TEXTS))
    it(`is read a piece at a time: ${name}`, async () => {
      const whole = new TextEncoder().encode(placed(text))
      const cut = name === 'a cut file' ? whole.length - 3 : whole.length
      const over = () => noted(whole.length, (at) => whole[at] ?? 0, cut)
      const page = over()
      const read = (await pageIn(page.bytes, COMMA, undefined)) as Pick<TablePage, 'rows' | 'next'>
      const count = over()
      const counted = await countIn(count.bytes, COMMA)
      vector(
        `pieces: ${name}`,
        { does: 'pieces', text, cut: whole.length - cut },
        { rows: read.rows.length, next: read.next, reads: page.reads, counted, countReads: count.reads },
      )
    })
})
