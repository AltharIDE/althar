import type { LinkArea, Match, PageLink, TextSpan } from '@althar/documents'

/*
 * A page's text as elements over its picture: transparent, each where its words are painted, so they are selected,
 * copied and read out as words. Made by hand, not by React: a dense page has thousands of them, and they never change.
 */

export interface Layer {
  readonly root: HTMLElement
  /** The text node of each span, for a match to be marked in. */
  readonly nodes: ReadonlyArray<Text>
}

const follow = (element: HTMLAnchorElement, link: PageLink, onLink: (link: PageLink) => void) => {
  element.href = link.kind === 'external' ? link.url : '#'
  if (link.kind === 'external') element.title = link.url
  element.addEventListener('click', (event) => {
    event.preventDefault()
    onLink(link)
  })
}

export const textLayer = (spans: ReadonlyArray<TextSpan>, areas: ReadonlyArray<LinkArea>, onLink: (link: PageLink) => void): Layer => {
  const root = document.createElement('div')
  const nodes: Array<Text> = []
  for (const span of spans) {
    const element = document.createElement(span.link === undefined ? 'span' : 'a')
    const node = document.createTextNode(span.text)
    element.append(node)
    nodes.push(node)
    element.style.left = `${span.left * 100}%`
    element.style.top = `${span.top * 100}%`
    element.style.fontSize = `calc(var(--page-width) * ${span.size})`
    element.style.transform = span.transform
    if (span.dir === 'rtl') element.dir = 'rtl'
    if (span.title !== undefined) element.title = span.title
    if (span.link !== undefined) follow(element as HTMLAnchorElement, span.link, onLink)
    root.append(element)
    if (span.after === 'br') root.append(document.createElement('br'))
    else if (span.after === 'tab') root.append(document.createTextNode('\t'))
  }
  for (const area of areas) {
    const element = document.createElement('a')
    element.dataset['area'] = ''
    element.style.left = `${area.left * 100}%`
    element.style.top = `${area.top * 100}%`
    element.style.width = `${area.width * 100}%`
    element.style.height = `${area.height * 100}%`
    element.setAttribute('aria-label', area.link.kind === 'external' ? area.link.url : '')
    follow(element, area.link, onLink)
    root.append(element)
  }
  return { root, nodes }
}

/** The names its marks are drawn under (`::highlight()`, in the stylesheet): every match, and the one it is on. */
const MARKS = ['althar-found', 'althar-found-at'] as const

const markOf = (name: (typeof MARKS)[number]): Highlight | null => {
  if (typeof CSS === 'undefined' || !('highlights' in CSS)) return null
  const kept = CSS.highlights.get(name)
  if (kept !== undefined) return kept
  const made = new Highlight()
  if (name === 'althar-found-at') made.priority = 1
  CSS.highlights.set(name, made)
  return made
}

/** Marks the matches on one page, the one the person is on apart; what it answers takes the marks away. */
export const markMatches = (layer: Layer, matches: ReadonlyArray<Match>, chosen: Match | null): (() => void) => {
  const made: Array<[Highlight, Range]> = []
  for (const match of matches) {
    const from = layer.nodes[match.from.span]
    const to = layer.nodes[match.to.span]
    const mark = markOf(match === chosen ? 'althar-found-at' : 'althar-found')
    if (from === undefined || to === undefined || mark === null) continue
    const range = new Range()
    range.setStart(from, Math.min(match.from.offset, from.length))
    range.setEnd(to, Math.min(match.to.offset, to.length))
    mark.add(range)
    made.push([mark, range])
  }
  return () => {
    for (const [mark, range] of made) mark.delete(range)
  }
}
