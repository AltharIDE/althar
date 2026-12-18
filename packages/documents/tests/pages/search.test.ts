import { waitFor } from '@althar/testing'
import { describe, expect, it, vi } from 'vite-plus/test'

import type { Pages, PagesNow, TextSpan } from '../../src/pages/pages'
import { matchesIn, MOST_MATCHES, search, type Match } from '../../src/pages/search'
import { unhurried } from '../support/app'

const span = (text: string, after?: TextSpan['after']): TextSpan => ({ text, left: 0, top: 0, size: 0.1, transform: '', dir: 'ltr', after })

/** What a match covers, read back from the spans it names. */
const found = (spans: ReadonlyArray<TextSpan>, query: string) =>
  matchesIn(0, spans, query).map(({ from, to }) =>
    spans
      .slice(from.span, to.span + 1)
      .map(({ text }, index) => {
        const start = index === 0 ? from.offset : 0
        const end = from.span + index === to.span ? to.offset : text.length
        return text.slice(start, end)
      })
      .join('|'),
  )

describe('what a search finds on a page', () => {
  it('is in any case, and every time it stands there', () => {
    expect(found([span('The cat and the Cat')], 'cat')).toEqual(['cat', 'Cat'])
    expect(found([span('ÁRVÍZTŰRŐ')], 'árvíztűrő')).toEqual(['ÁRVÍZTŰRŐ'])
  })

  it('runs across pieces of text, lines and tabs, however many spaces stand between', () => {
    const spans = [span('Quarterly re'), span('port', 'br'), span('of 2024', 'tab'), span('Total')]
    expect(found(spans, 'report')).toEqual(['re|port'])
    expect(found(spans, 'report  of')).toEqual(['re|port|of'])
    expect(found(spans, '2024 total')).toEqual(['2024|Total'])
    // A line's end stands between them: they are two words.
    expect(found(spans, 'portof')).toEqual([])
  })

  it('never reaches into the piece after the one it ends in', () => {
    const spans = [span('one'), span('two')]
    expect(matchesIn(3, spans, 'one')).toEqual([{ page: 3, from: { span: 0, offset: 0 }, to: { span: 0, offset: 3 } }])
    expect(matchesIn(3, spans, 'two')).toEqual([{ page: 3, from: { span: 1, offset: 0 }, to: { span: 1, offset: 3 } }])
  })

  it('takes signs as they are written', () => {
    expect(found([span('costs $5.00 (net) [a-b] 50% x/y')], '$5.00 (net)')).toEqual(['$5.00 (net)'])
    expect(found([span('axb a.b')], 'a.b')).toEqual(['a.b'])
    expect(found([span('a-b')], 'a-b')).toEqual(['a-b'])
    expect(found([span('x/y')], 'x/y')).toEqual(['x/y'])
  })

  it('is nothing where nothing is asked, or nothing is there', () => {
    expect(found([span('words')], '  ')).toEqual([])
    expect(found([], 'words')).toEqual([])
  })
})

/** A document of these pages, each one piece of text. */
const documentOf = (texts: ReadonlyArray<string>, whole = true) => {
  const size = { width: 100, height: 100 }
  const listeners = new Set<() => void>()
  const now: { value: PagesNow } = { value: { sizes: texts.map(() => size), versions: texts.map(() => 0), whole } }
  const read: Array<number> = []
  const all = [...texts]
  const pages: Pages = {
    now: () => now.value,
    onChange: (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    paint: () => Promise.resolve(null),
    text: (index) => {
      read.push(index)
      const text = all[index]
      return text === undefined || text === 'broken' ? Promise.reject(new Error('It broke')) : Promise.resolve([span(text)])
    },
    links: () => Promise.resolve([]),
    find: () => Promise.resolve(null),
    close: () => {},
  }
  const layOut = (more: ReadonlyArray<string>, isWhole: boolean) => {
    all.push(...more)
    now.value = { sizes: all.map(() => size), versions: all.map(() => 0), whole: isWhole }
    for (const listener of listeners) listener()
  }
  return { pages, read, layOut, listeners }
}

type Found = [ReadonlyArray<Match>, boolean, boolean]
const searched = async (pages: Pages, query: string, start = 0, signal = unhurried()) => {
  const said: Array<Found> = []
  await search(pages, query, start, signal, (...one) => said.push(one))
  return said
}

describe('a search through a document', () => {
  it('starts from the page on screen, and lists what it found in the order of the pages', async () => {
    const { pages, read } = documentOf(['a cat', 'none', 'a cat', 'cat cat'])
    const said = await searched(pages, 'cat', 2)
    expect(read).toEqual([2, 3, 0, 1])
    expect(said.at(-1)?.[0].map(({ page }) => page)).toEqual([0, 2, 3, 3])
    expect(said.at(-1)?.slice(1)).toEqual([true, false])
    // The first is said at once, before the rest is looked through.
    expect(said[0]?.[0].map(({ page }) => page)).toEqual([2])
    expect(said[0]?.[1]).toBe(false)
  })

  it('says what it has found about as often as a person reads a count', async () => {
    const { pages } = documentOf(['cat', 'cat', 'cat', 'cat'])
    const time = vi.spyOn(performance, 'now')
    for (const at of [0, 0, 100, 300, 300, 350]) time.mockReturnValueOnce(at)
    const said = await searched(pages, 'cat')
    time.mockRestore()
    expect(said.map(([matches, done]) => [matches.length, done])).toEqual([
      [1, false],
      [3, false],
      [4, true],
    ])
  })

  it('is done at once where nothing is asked', async () => {
    const { pages, read } = documentOf(['a cat'])
    expect(await searched(pages, ' ')).toEqual([[[], true, false]])
    expect(read).toEqual([])
  })

  it('passes over a page that does not read', async () => {
    const { pages } = documentOf(['cat', 'broken', 'cat'])
    expect((await searched(pages, 'cat')).at(-1)?.[0].map(({ page }) => page)).toEqual([0, 2])
  })

  it('goes on into pages laid out as it looks', async () => {
    const { pages, layOut, listeners } = documentOf(['cat'], false)
    const said = searched(pages, 'cat')
    await waitFor(() => listeners.size === 1)
    layOut(['a second cat'], false)
    await waitFor(() => listeners.size === 1)
    layOut(['a third cat'], true)
    expect((await said).at(-1)?.[0].map(({ page }) => page)).toEqual([0, 1, 2])
    expect(listeners.size).toBe(0)
  })

  it('stops where more is found than it keeps, saying there is more', async () => {
    const { pages, read } = documentOf(['a '.repeat(MOST_MATCHES - 1), 'a '.repeat(20), 'a'])
    const last = (await searched(pages, 'a')).at(-1)
    expect(last?.[0]).toHaveLength(MOST_MATCHES)
    expect(last?.slice(1)).toEqual([true, true])
    expect(read).toEqual([0, 1])
  })

  it('says nothing more once the person has typed on', async () => {
    const asked = new AbortController()
    const { pages, listeners } = documentOf(['cat'], false)
    const said: Array<Found> = []
    const looking = search(pages, 'cat', 0, asked.signal, (...one) => said.push(one))
    await waitFor(() => listeners.size === 1)
    asked.abort()
    await looking
    expect(said.map(([, done]) => done)).toEqual([false])
    expect(await searched(documentOf(['cat']).pages, 'cat', 0, AbortSignal.abort())).toEqual([])
  })
})
