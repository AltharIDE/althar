import { assert, describe, it } from '@effect/vitest'

import { CELL_KEPT, markOf, rowsIn, separatorOf } from '../../../src/kit/files/delimited'

const COMMA = 0x2c
const TAB = 0x09
const bytes = (text: string) => new TextEncoder().encode(text)

/** Every row in `text`, as the file's last bytes. */
const rows = (text: string, separator = COMMA) => rowsIn(bytes(text), 1, separator, Number.POSITIVE_INFINITY, true)

describe('a CSV or TSV read as a table', () => {
  it('knows a table by its name: a comma for CSV, a tab for TSV', () => {
    assert.strictEqual(separatorOf('exports/refunds.csv'), COMMA)
    assert.strictEqual(separatorOf('/a/b/Usage.TSV'), TAB)
    assert.isNull(separatorOf('notes.md'))
    assert.isNull(separatorOf('csv'))
  })

  it('reads rows of cells, at LF, CRLF or a CR alone, with no row for a blank line', () => {
    assert.deepStrictEqual(rows('id,name\n1,Ada\r\n2,Grace\r3,Linus'), {
      rows: [
        ['id', 'name'],
        ['1', 'Ada'],
        ['2', 'Grace'],
        ['3', 'Linus'],
      ],
      count: 4,
      used: 30,
      line: 4,
      broken: null,
    })
    const blank = rows('a,b\n\n1,2\n\r\n\n')
    assert.deepStrictEqual(
      [blank.rows, blank.line, blank.used],
      [
        [
          ['a', 'b'],
          ['1', '2'],
        ],
        6,
        12,
      ],
    )
    // A row of empty cells is a row; so is one quoted empty cell.
    assert.deepStrictEqual(rows('a,b,\n,,\n""\n').rows, [['a', 'b', ''], ['', '', ''], ['']])
  })

  it('reads quoted cells whole: separators, line ends and doubled quotes inside them', () => {
    const quoted = rows('name,note\r\n"Ada, Countess","said ""hello""\r\nand left"\r\nGrace,"x"\n')
    assert.deepStrictEqual(quoted.rows, [
      ['name', 'note'],
      ['Ada, Countess', 'said "hello"\r\nand left'],
      ['Grace', 'x'],
    ])
    // The quoted line end is a line of the file, as an editor numbers it.
    assert.strictEqual(quoted.line, 5)
    // A quote inside a cell that isn't quoted is a character, as spreadsheets read it.
    assert.deepStrictEqual(rows('size,5" floppy\n').rows, [['size', '5" floppy']])
    assert.deepStrictEqual(rows('a\tb, c\t"d\te"\n', TAB).rows, [['a', 'b, c', 'd\te']])
  })

  it('decodes each cell as UTF-8, and leaves a byte order mark to its reader', () => {
    assert.deepStrictEqual(rows('city,café\nZürich,☕\n').rows, [
      ['city', 'café'],
      ['Zürich', '☕'],
    ])
    assert.strictEqual(markOf(bytes('﻿a,b\n')), 3)
    assert.strictEqual(markOf(bytes('a,b\n')), 0)
  })

  it('stops where it stops being a table, at the line the row that breaks it starts on', () => {
    const unclosed = rows('a,b\n1,2\n3,"four\nfive\n')
    assert.deepStrictEqual([unclosed.count, unclosed.broken], [2, 3])
    assert.deepStrictEqual(rows('a,b\n"one"two,3\n').broken, 2)
    assert.deepStrictEqual(rows('a,b\n1,\u0000\n').broken, 2)
    assert.deepStrictEqual(rows('a,"b\u0000"\n').broken, 1)
    assert.isNull(rows('a,"b"\n"c",d').broken)
  })

  it('leaves a row the bytes end inside for the bytes after them, and goes on from its line', () => {
    const text = 'a,b\r\n1,"x\ny"\r\n2,z\r\n'
    // Cut anywhere, the first part's rows and the rest's are the whole file's.
    for (let cut = 0; cut <= text.length; cut += 1) {
      const all = bytes(text)
      const first = rowsIn(all.subarray(0, cut), 1, COMMA, Number.POSITIVE_INFINITY, false)
      const rest = rowsIn(all.subarray(first.used), first.line, COMMA, Number.POSITIVE_INFINITY, true)
      assert.deepStrictEqual([...first.rows, ...rest.rows], rows(text).rows, `cut at ${cut}`)
      assert.strictEqual(rest.line, 5, `cut at ${cut}`)
    }
  })

  it('keeps no more of a long cell than a table shows, cut short, and never half a character', () => {
    const long = 'x'.repeat(100 * 1024)
    const [row] = rows(`a,"${long}",b\n`).rows
    assert.deepStrictEqual([row?.[0], row?.[1]?.length, row?.[1]?.endsWith('x…'), row?.[2]], ['a', CELL_KEPT + 1, true, 'b'])
    // Doubled quotes are made one before it is cut; a character of two units is kept whole or left out.
    assert.strictEqual(rows(`"${'""'.repeat(CELL_KEPT + 10)}"\n`).rows[0]?.[0], `${'"'.repeat(CELL_KEPT)}…`)
    assert.strictEqual(rows(`${'x'.repeat(CELL_KEPT - 1)}${'☕'.repeat(10)}\n`).rows[0]?.[0], `${'x'.repeat(CELL_KEPT - 1)}☕…`)
    assert.strictEqual(rows(`${'x'.repeat(CELL_KEPT - 1)}${'😀'.repeat(10)}\n`).rows[0]?.[0], `${'x'.repeat(CELL_KEPT - 1)}…`)
    assert.strictEqual(rows(`${'x'.repeat(CELL_KEPT)}\n`).rows[0]?.[0], 'x'.repeat(CELL_KEPT))
  })

  it('reads at most as many rows as asked, and counts them without their cells', () => {
    const some = rowsIn(bytes('a\nb\nc\nd\n'), 1, COMMA, 2, true)
    assert.deepStrictEqual([some.rows, some.used, some.line], [[['a'], ['b']], 4, 3])
    const counted = rowsIn(bytes('a,b\n"1\n2",3\n4,5'), 1, COMMA, Number.POSITIVE_INFINITY, true, false)
    assert.deepStrictEqual([counted.rows, counted.count, counted.broken], [[], 3, null])
  })
})
