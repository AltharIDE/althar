import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { TABLE_PAGE } from '@althar/contracts'

import { DocumentRefused, NotFound, TableRefused } from '../../src/kit/errors/errors'
import { countIn, DOCUMENT_READ, documentText, pageIn, TABLE_READ, type TableBytes, tablePage, tableRows } from '../../src/sessions/reading'

/** Two worktrees, as a task of two repositories has, and a folder outside them. */
const folders = () => {
  const one = mkdtempSync(join(tmpdir(), 'althar-one-'))
  const two = mkdtempSync(join(tmpdir(), 'althar-two-'))
  const outside = mkdtempSync(join(tmpdir(), 'althar-outside-'))
  mkdirSync(join(two, 'docs'))
  writeFileSync(join(two, 'docs', 'plan.md'), '# Plan\n\nOne line.\n')
  writeFileSync(join(outside, 'secret.md'), '# Secret\n')
  symlinkSync(join(outside, 'secret.md'), join(one, 'leak.md'))
  writeFileSync(join(one, 'huge.md'), Buffer.alloc(DOCUMENT_READ + 1, 'a'))
  mkdirSync(join(one, 'folder.md'))
  return { one, two, outside, worktrees: [one, two] }
}

describe('reading a document an agent wrote', () => {
  it.effect('reads a markdown file inside a worktree, whole or from a worktree’s root', () =>
    Effect.gen(function* () {
      const { two, worktrees } = folders()
      const whole = yield* documentText(join(two, 'docs', 'plan.md'), worktrees)
      assert.deepStrictEqual(whole, { path: join(two, 'docs', 'plan.md'), body: '# Plan\n\nOne line.\n', bytes: 18, lines: 3 })
      // A path from a worktree's root names the first worktree's file, as the window names it.
      assert.instanceOf(yield* Effect.flip(documentText('docs/plan.md', worktrees)), NotFound)
    }),
  )

  it.effect('reads a document by the one path it names, and never another repository’s file of the same name', () =>
    Effect.gen(function* () {
      const { one, two, worktrees } = folders()
      mkdirSync(join(one, 'docs'))
      writeFileSync(join(one, 'docs', 'plan.md'), '# The first repository’s plan\n')
      assert.strictEqual((yield* documentText('docs/plan.md', worktrees)).body, '# The first repository’s plan\n')
      // Gone from the repository it was written in: not found, rather than the other's file of the same name.
      rmSync(join(one, 'docs', 'plan.md'))
      assert.instanceOf(yield* Effect.flip(documentText(join(one, 'docs', 'plan.md'), worktrees)), NotFound)
      assert.instanceOf(yield* Effect.flip(documentText('docs/plan.md', worktrees)), NotFound)
      assert.strictEqual((yield* documentText(join(two, 'docs', 'plan.md'), worktrees)).body, '# Plan\n\nOne line.\n')
    }),
  )

  it.effect('refuses what isn’t markdown, what is outside, links out included, and what is too large', () =>
    Effect.gen(function* () {
      const { outside, worktrees } = folders()
      const reason = (path: string) =>
        Effect.map(Effect.flip(documentText(path, worktrees)), (error) => (error instanceof DocumentRefused ? error.reason : error._tag))
      assert.strictEqual(yield* reason('docs/plan.txt'), 'not_markdown')
      assert.strictEqual(yield* reason(join(outside, 'secret.md')), 'outside')
      assert.strictEqual(yield* reason('leak.md'), 'outside')
      assert.strictEqual(yield* reason('huge.md'), 'too_large')
      assert.strictEqual(yield* reason('folder.md'), 'NotFound')
      assert.instanceOf(yield* Effect.flip(documentText('gone.md', worktrees)), NotFound)
    }),
  )
})

describe('reading a table an agent handed back', () => {
  /** A worktree with `files` in it, and a folder outside it. */
  const worktree = (files: Readonly<Record<string, string | Buffer>>) => {
    const one = mkdtempSync(join(tmpdir(), 'althar-table-'))
    const outside = mkdtempSync(join(tmpdir(), 'althar-outside-'))
    for (const [name, body] of Object.entries(files)) writeFileSync(join(one, name), body)
    writeFileSync(join(outside, 'secret.csv'), 'a,b\n')
    symlinkSync(join(outside, 'secret.csv'), join(one, 'leak.csv'))
    return { one, outside, worktrees: [one] }
  }

  it.effect('reads its head and its first rows, past a byte order mark, its quoted cells whole', () =>
    Effect.gen(function* () {
      const body = '﻿id,note\r\n1,"Ada, Countess"\r\n2,"two\r\nlines"\r\n'
      const { one, worktrees } = worktree({ 'people.csv': body, 'usage.tsv': 'day\tcost\nmon\t1.5\n' })
      assert.deepStrictEqual(yield* tablePage('people.csv', worktrees), {
        path: 'people.csv',
        bytes: Buffer.byteLength(body),
        head: ['id', 'note'],
        rows: [
          ['1', 'Ada, Countess'],
          ['2', 'two\r\nlines'],
        ],
        next: null,
      })
      assert.deepStrictEqual(yield* tableRows(join(one, 'people.csv'), worktrees), { rows: 2 })
      assert.deepStrictEqual((yield* tablePage('usage.tsv', worktrees)).rows, [['mon', '1.5']])
    }),
  )

  it.effect('reads a long one a page at a time, each from where the last said the next starts, never past its page', () =>
    Effect.gen(function* () {
      // Rows of a cell that runs over lines, so a page and a piece of it end inside one.
      const rows = Array.from({ length: 1000 }, (_, at) => `${at},"row ${at}\nis ${'long '.repeat(at % 40)}"`)
      const { worktrees } = worktree({ 'long.csv': ['n,text', ...rows].join('\n') })
      const first = yield* tablePage('long.csv', worktrees)
      assert.deepStrictEqual([first.head, first.rows.length, first.rows[0]], [['n', 'text'], TABLE_PAGE, ['0', 'row 0\nis ']])
      assert.deepStrictEqual(first.next?.line, 2 + TABLE_PAGE * 2)
      let read = [...first.rows]
      let next = first.next
      while (next !== null) {
        const page = yield* tablePage('long.csv', worktrees, next)
        assert.deepStrictEqual(page.head, ['n', 'text'])
        read = [...read, ...page.rows]
        next = page.next
      }
      assert.deepStrictEqual(
        read.map((row) => row[0]),
        rows.map((_, at) => String(at)),
      )
      assert.strictEqual(read[999]?.[1], `row 999\nis ${'long '.repeat(39)}`)
      assert.deepStrictEqual(yield* tableRows('long.csv', worktrees), { rows: 1000 })
    }),
  )

  it.effect('reads no further than a page’s bytes, however few rows they hold', () =>
    Effect.gen(function* () {
      const wide = 'x'.repeat(100 * 1024)
      const { worktrees } = worktree({ 'wide.csv': `a,b\n${Array.from({ length: 10 }, (_, at) => `${at},${wide}`).join('\n')}\n` })
      // A page ends at the row that takes it past its bytes, a quarter of a megabyte: here the third.
      const first = yield* tablePage('wide.csv', worktrees)
      assert.deepStrictEqual(
        first.rows.map((row) => row[0]),
        ['0', '1', '2'],
      )
      const second = yield* tablePage('wide.csv', worktrees, first.next ?? undefined)
      assert.deepStrictEqual(
        second.rows.map((row) => row[0]),
        ['3', '4', '5'],
      )
    }),
  )

  it.effect('reads a row longer than a piece in a few reads, as many again as it holds each time, never a piece at a time', () =>
    Effect.gen(function* () {
      const COMMA = 0x2c
      // A file of one row of four megabytes, and one whose quote at its second line never closes, its reads counted.
      const held = (text: string) => {
        const whole = new TextEncoder().encode(text)
        const reads: Array<number> = []
        const bytes: TableBytes = {
          size: whole.length,
          read: async (at, length) => {
            reads.push(length)
            return whole.subarray(at, at + length)
          },
        }
        return { bytes, reads }
      }
      const long = 'x'.repeat(4 * 1024 * 1024)
      const one = held(`a,${long}\n`)
      const page = yield* Effect.promise(() => pageIn(one.bytes, COMMA, undefined))
      assert.deepStrictEqual('head' in page ? [page.head[0], page.head[1]?.length, page.rows] : page, ['a', 4097, []])
      assert.isAtMost(one.reads.length, 10)
      const counted = held(`a,${long}\n`)
      assert.deepStrictEqual(yield* Effect.promise(() => countIn(counted.bytes, COMMA)), { rows: 0 })
      assert.isAtMost(counted.reads.length, 10)
      const unclosed = held(`a,b\n1,"12 in${long}\n`)
      assert.deepStrictEqual(yield* Effect.promise(() => countIn(unclosed.bytes, COMMA)), { broken: 2 })
      assert.isAtMost(unclosed.reads.length, 10)
    }),
  )

  it.effect('refuses what isn’t a table, what is outside, links out included, what is too large, and one that breaks', () =>
    Effect.gen(function* () {
      const { outside, worktrees } = worktree({
        'huge.csv': Buffer.alloc(TABLE_READ + 1, 'a'),
        'broken.csv': 'a,b\n1,2\n3,"four\n',
        'binary.tsv': 'a\tb\n\u0000\n',
      })
      const refused = (path: string) =>
        Effect.map(Effect.flip(tablePage(path, worktrees)), (error) =>
          error instanceof TableRefused ? [error.reason, error.line ?? null] : [error._tag, null],
        )
      assert.deepStrictEqual(yield* refused('notes.md'), ['not_table', null])
      assert.deepStrictEqual(yield* refused(join(outside, 'secret.csv')), ['outside', null])
      assert.deepStrictEqual(yield* refused('leak.csv'), ['outside', null])
      assert.deepStrictEqual(yield* refused('huge.csv'), ['too_large', null])
      assert.deepStrictEqual(yield* refused('broken.csv'), ['broken', 3])
      assert.deepStrictEqual(yield* refused('binary.tsv'), ['broken', 2])
      assert.deepStrictEqual(yield* refused('gone.csv'), ['NotFound', null])
      const counted = yield* Effect.flip(tableRows('broken.csv', worktrees))
      assert.deepStrictEqual(counted instanceof TableRefused ? [counted.reason, counted.line] : [], ['broken', 3])
    }),
  )

  it.effect('reads one with nothing in it as a table with no head and no rows', () =>
    Effect.gen(function* () {
      const { worktrees } = worktree({ 'empty.csv': '', 'blank.csv': '﻿\n\n' })
      for (const path of ['empty.csv', 'blank.csv']) {
        assert.deepInclude(yield* tablePage(path, worktrees), { head: [], rows: [], next: null })
        assert.deepStrictEqual(yield* tableRows(path, worktrees), { rows: 0 })
      }
    }),
  )
})
