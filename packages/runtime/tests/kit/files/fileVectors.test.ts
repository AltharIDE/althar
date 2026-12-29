import { CELL_KEPT, markOf, rowsIn, separatorOf } from '@althar/contracts/delimited'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { copyName, mediaTypeOf } from '../../../src/kit/files/attachments'
import { placed } from '../../support/storeVectors'

/*
 * How the names of the person's files are read, and a CSV or TSV a row at a time, for the Rust to read them the same
 * (apps/runtime/crates/kit/tests/files.rs). `‹x×n›` says x n times.
 */

const FILE = new URL('../../../../../apps/runtime/crates/kit/tests/vectors/files.json', import.meta.url)
const { kept, vector } = vectors(FILE)
// The paths of the cases are Unix's: on Windows node reads them another way.
if (process.platform !== 'win32') afterAll(kept)

describe('a file’s name', () => {
  it('is one a copy can have', () => {
    const names = [
      'notes.md',
      'C:\\Users\\ada\\plan.pdf',
      '/home/ada/plan.pdf/',
      'a<b>:c?|"*.txt',
      'tab\there\u001f.txt',
      ' spaced \u00a0',
      '..',
      '...',
      '',
      '/',
      '.env',
      '‹x×300›.tar.gz',
      '‹x×300›.‹y×30›',
      '‹x×300›',
      '‹x×199›😀😀.txt',
      `‹é×200›`,
    ]
    for (const name of names) vector(`copy: ${name}`, { does: 'copy', name }, copyName(placed(name)))
  })

  it('says what it is, for the few kinds an agent reads differently', () => {
    const extensions =
      'pdf txt log md markdown csv tsv json jsonl yaml yml toml xml html htm css js ts tsx py sh sql diff patch zip gz tar png jpg jpeg gif webp svg docx xlsx pptx rs xyz'
    for (const one of extensions.split(' ')) vector(`kind: ${one}`, { does: 'kind', name: `a.${one}` }, mediaTypeOf(`a.${one}`))
    for (const name of ['Plan.PDF', '.md', '..md', 'pdfs', 'a.', '..', 'a.b.csv'])
      vector(`kind: ${name}`, { does: 'kind', name }, mediaTypeOf(name))
  })
})

describe('a table', () => {
  it('is known by its name', () => {
    for (const path of ['exports/refunds.csv', '/a/b/Usage.TSV', 'notes.md', 'csv', '.csv', 'a.csv.gz', 'a.csv1', 'a.tsv/b', 'a.csv\n'])
      vector(`separator: ${path}`, { does: 'separator', path }, separatorOf(path))
  })

  const COMMA = 0x2c
  const TAB = 0x09
  type Read = {
    readonly line?: number
    readonly separator?: number
    readonly most?: number
    readonly last?: boolean
    readonly keep?: boolean
  }
  /** The rows of a text, or of bytes. */
  const rows = (name: string, given: string | ReadonlyArray<number>, read: Read = {}) => {
    const bytes = typeof given === 'string' ? new TextEncoder().encode(placed(given)) : Uint8Array.from(given)
    const { line = 1, separator = COMMA, most = Number.POSITIVE_INFINITY, last = true, keep = true } = read
    const input = { does: 'rows', given, line, separator, most: Number.isFinite(most) ? most : null, last, keep }
    vector(`rows: ${name}`, input, { mark: markOf(bytes), ...rowsIn(bytes, line, separator, most, last, keep) })
  }

  it('is read a row at a time', () => {
    rows('nothing', '')
    rows('every line end, and no end', 'id,name\n1,Ada\r\n2,Grace\r3,Linus')
    rows('blank lines', 'a,b\n\n1,2\n\r\n\n')
    rows('blank lines first', '\n\r\na,b\n', { line: 4 })
    rows('empty cells', 'a,b,\n,,\n""\n')
    rows('a separator at the end', 'a,')
    rows('quoted cells', 'name,note\r\n"Ada, Countess","said ""hello""\r\nand left"\r\nGrace,"x"\n')
    rows('a CR alone in quotes', '"a\rb"\rc')
    rows('a quote inside a cell', 'size,5" floppy\n')
    rows('tabs', 'a\tb, c\t"d\te"\n', { separator: TAB })
    rows('more than ASCII', 'city,café\nZürich,☕\n')
    rows('what is no UTF-8', [0x61, 0x2c, 0xff, 0xe2, 0x98, 0x0a, 0x62])
    rows('a byte order mark', '\uFEFFa,b\n')
    rows('a byte order mark in a cell', 'a,\uFEFFb\n')
  })

  it('stops where it stops being one', () => {
    rows('a quote never closed', 'a,b\n1,2\n3,"four\nfive\n')
    rows('a quote never closed, more to come', 'a,b\n1,2\n3,"four\nfive\n', { last: false })
    rows('more after a quote', 'a,b\n"one"two,3\n')
    rows('a NUL', 'a,b\n1,\u0000\n')
    rows('a NUL in quotes', 'a,"b\u0000"\n')
    rows('quotes at each end', 'a,"b"\n"c",d')
    rows('a quote as its last byte', 'a,"b"')
    rows('a quote as its last byte, more to come', 'a,"b"', { last: false })
  })

  it('leaves a row its bytes end inside for the bytes after them', () => {
    const text = 'a,b\r\n1,"x\ny"\r\n2,z\r\n\r\r\n'
    for (let cut = 0; cut <= text.length; cut += 1) rows(`cut at ${cut}`, text.slice(0, cut), { last: false })
  })

  it('keeps no more of a long cell than a table shows', () => {
    rows('a long cell', `a,"‹x×${CELL_KEPT * 5}›",b\n`)
    rows('a long cell of quotes', `"‹""×${CELL_KEPT + 10}›"\n`)
    rows('a cell cut past a character', `‹x×${CELL_KEPT - 1}›‹☕×10›\n`)
    rows('a cell cut inside a character', `‹x×${CELL_KEPT - 1}›‹😀×10›\n`)
    rows('a cell just as long', `‹x×${CELL_KEPT}›\n`)
    rows('a cell of long characters', `‹😀×${CELL_KEPT * 2}›\n`)
  })

  it('is read only as far as asked, or counted', () => {
    rows('two of four', 'a\nb\nc\nd\n', { most: 2 })
    rows('two and the blank lines after', 'a\nb\n\r\n\rc\nd\n', { most: 2 })
    rows('none', 'a\nb\n', { most: 0 })
    rows('counted', 'a,b\n"1\n2",3\n4,5', { keep: false })
    rows('counted until it breaks', 'a,b\n"1\n2",3\n4,"5', { keep: false })
  })
})
