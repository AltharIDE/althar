import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { blocksOf, lexAll } from '../../../src/thread/Markdown/lexed'
import { Markdown } from '../../../src/thread/Markdown/Markdown'
import { DEEPEST, MOST_CELLS } from '../../../src/thread/Markdown/reader'
import { streamable } from '../../../src/thread/Markdown/streaming'

/* Texts nobody means, which took the window with them or held it for seconds: each shows all it says, and soon. */

const drawn = (source: string, file = false) =>
  render(<Markdown source={source} {...(file ? { file: { folder: '' } } : {})} />).container.querySelector('[data-thread-preview]')!
const deep = (root: Element, tag: string): number => {
  const inner = root.querySelector(tag)
  return inner === null ? 0 : 1 + deep(inner, tag)
}

describe('a text nested without end', () => {
  it('nests as deep as anyone writes, then shows as written', () => {
    const list = drawn(`${'- '.repeat(1_000)}x`)
    expect(deep(list, 'ul')).toBeLessThanOrEqual(DEEPEST + 1)
    expect(list.textContent).toMatch(/^(- )+x$/)
    const quote = drawn(`${'>'.repeat(10_000)} deep`)
    expect(deep(quote, 'blockquote')).toBeLessThanOrEqual(DEEPEST + 1)
    expect(quote.textContent).toMatch(/> deep$/)
    expect(deep(drawn('> > > said'), 'blockquote')).toBe(3)
  })

  it('counts an alert among them, which is read again without its first line', () => {
    const lines = Array.from({ length: 80 }, (_, at) => `${'> '.repeat(at + 1)}[!NOTE]`)
    const alerts = drawn(lines.join('\n')).querySelectorAll('[data-alert]').length
    expect(alerts).toBeGreaterThan(1)
    expect(alerts).toBeLessThanOrEqual(DEEPEST + 1)
  })

  it('draws marks within marks as deep, and a file’s tags', () => {
    const marks = drawn(`${'**a '.repeat(500)}x${' b**'.repeat(500)}`)
    expect(deep(marks, 'strong')).toBeLessThanOrEqual(DEEPEST + 1)
    expect(marks.textContent).toContain('x')
    for (const [open, close] of [
      ['<b>', '</b>'],
      ['<div>', '</div>'],
    ] as const) {
      const tags = drawn(`${open.repeat(500)}words${close.repeat(500)}`, true)
      expect(deep(tags, open.slice(1, -1))).toBeLessThanOrEqual(DEEPEST + 2)
      expect(tags.textContent).toContain('words')
    }
  })
})

describe('a table', () => {
  const table = (columns: number, rows: number) => `|${'a|'.repeat(columns)}\n|${'-|'.repeat(columns)}\n${'|x|\n'.repeat(rows)}`
  it('is drawn with its short rows filled out, up to as many cells as anyone reads', () => {
    expect(drawn(table(10, 100)).querySelectorAll('[role="cell"], td')).toHaveLength(1_000)
    const wide = blocksOf(lexAll(table(3_000, 3_000)).tokens)
    expect(wide.map((token) => token.type)).toEqual(['paragraph'])
    expect(MOST_CELLS).toBeGreaterThanOrEqual(10_000)
  })

  it('in a file goes over as many cells as a page does, not a page’s worth for each', () => {
    const cells = drawn(`<table>${`<tr>${'<td colspan="60" rowspan="60">x</td>'.repeat(10)}</tr>`.repeat(3)}</table>`, true)
    const spans = [...cells.querySelectorAll('td')]
    expect(spans).toHaveLength(30)
    expect(spans[0]?.colSpan).toBe(60)
    expect(spans.filter((cell) => cell.colSpan > 1).length).toBe(1)
  })
})

describe('a paragraph of many thousands of letters', () => {
  it('is matched a stretch at a time, its marks read in each', () => {
    const line = 'Some **bold** words, `code` and a [link](https://althar.ai).\n'
    const { tokens } = lexAll(line.repeat(500))
    const [paragraph] = tokens
    const inner = paragraph !== undefined && 'tokens' in paragraph ? (paragraph.tokens ?? []) : []
    for (const type of ['strong', 'codespan', 'link']) expect(inner.filter((token) => token.type === type)).toHaveLength(500)
    expect(inner.map((token) => token.raw).join('')).toBe(line.repeat(500).trimEnd())
  })

  it('keeps a picture it carries whole, and a letter of two halves', () => {
    const picture = `![a](data:image/png;base64,${'iVBORw0KGgo'.repeat(2_000)})`
    const [paragraph] = lexAll(`Seen: ${picture}`).tokens
    expect(paragraph !== undefined && 'tokens' in paragraph ? paragraph.tokens?.at(-1)?.type : undefined).toBe('image')
    expect(drawn(`a${'👩'.repeat(5_000)}`).textContent).toBe(`a${'👩'.repeat(5_000)}`)
  })

  it('takes no time growing with its square, whole or as it is written', () => {
    const slow = [
      '*'.repeat(50_000),
      `${'a.'.repeat(50_000)}@`,
      `http://a${'&a;'.repeat(30_000)}`,
      '- - '.repeat(20_000),
      '*a* '.repeat(80_000),
    ]
    for (const text of slow) {
      const from = performance.now()
      lexAll(text)
      streamable(text)
      // Each took from four seconds to sixteen.
      expect(performance.now() - from, text.slice(0, 8)).toBeLessThan(2_000)
    }
  })
})
