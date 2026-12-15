import type { Pages, TextSpan } from './pages'

/** Where a match starts or ends in a page's text: a span, and how far into it. */
export interface TextPoint {
  readonly span: number
  readonly offset: number
}

export interface Match {
  readonly page: number
  readonly from: TextPoint
  readonly to: TextPoint
}

const SEPARATOR = { br: '\n', tab: '\t' } as const

/** What is looked for: in any case, any run of spaces, tabs and line ends taken as one. */
const pattern = (query: string): RegExp | null => {
  const words = query.trim().split(/\s+/u)
  if (words[0] === undefined || words[0] === '') return null
  return new RegExp(words.map((word) => word.replace(/[\\^$.*+?()[\]{}|/-]/g, String.raw`\$&`)).join(String.raw`\s+`), 'giu')
}

/** The matches of one page's text. */
export const matchesIn = (page: number, spans: ReadonlyArray<TextSpan>, query: string): ReadonlyArray<Match> => {
  const looked = pattern(query)
  if (looked === null) return []
  const starts: Array<number> = []
  let text = ''
  for (const span of spans) {
    starts.push(text.length)
    text += span.text + (span.after === undefined ? '' : SEPARATOR[span.after])
  }
  const pointAt = (position: number, ending: boolean): TextPoint => {
    let low = 0
    let high = starts.length - 1
    while (low < high) {
      const middle = (low + high + 1) >> 1
      const start = starts[middle] ?? 0
      // An end between two spans belongs to the one before it, so a match never reaches into the next.
      if (ending ? start < position : start <= position) low = middle
      else high = middle - 1
    }
    return { span: low, offset: Math.min(position - (starts[low] ?? 0), spans[low]?.text.length ?? 0) }
  }
  return [...text.matchAll(looked)].map((found) => ({
    page,
    from: pointAt(found.index, false),
    to: pointAt(found.index + found[0].length, true),
  }))
}

/** The most matches kept: past them it stops, having said there are more, and one more letter narrows it. */
export const MOST_MATCHES = 5000

/**
 * Looks through a document page by page, saying what it has found as it goes, starting from the page on screen, since
 * that is where the person looks first.
 */
export const search = async (
  pages: Pages,
  query: string,
  start: number,
  signal: AbortSignal,
  onFound: (matches: ReadonlyArray<Match>, done: boolean, more: boolean) => void,
): Promise<void> => {
  const found = new Map<number, ReadonlyArray<Match>>()
  let kept = 0
  let more = false
  const said = (done: boolean) => {
    onFound(
      [...found.entries()].sort(([a], [b]) => a - b).flatMap(([, matches]) => matches),
      done,
      more,
    )
  }
  if (pattern(query) === null) return onFound([], true, false)
  let last = performance.now()
  // Pages laid out as it looks are looked through too.
  const seen = new Set<number>()
  for (;;) {
    const { sizes, whole } = pages.now()
    const next = [...sizes.keys()].map((index) => (index + start) % sizes.length).find((index) => !seen.has(index))
    if (next === undefined) {
      if (whole) break
      await new Promise<void>((resolve) => {
        const off = pages.onChange(() => {
          off()
          resolve()
        })
        signal.addEventListener('abort', () => resolve(), { once: true })
      })
      if (signal.aborted) return
      continue
    }
    seen.add(next)
    const all = matchesIn(next, await pages.text(next).catch(() => []), query)
    if (signal.aborted) return
    const matches = all.slice(0, MOST_MATCHES - kept)
    if (matches.length > 0) {
      found.set(next, matches)
      kept += matches.length
      more = kept === MOST_MATCHES
      if (more) break
      // The first is said at once, and the rest about as often as a person reads a count.
      if (kept === matches.length || performance.now() - last > 200) {
        last = performance.now()
        said(false)
      }
    }
  }
  said(true)
}
