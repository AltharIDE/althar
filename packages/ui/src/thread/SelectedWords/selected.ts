/*
 * What an agent said, as the person selected it in a conversation: the words
 * of its turns the selection holds, as Markdown a reply can quote. Only its
 * words count: what a turn did (its tools, its line of work), its name, its
 * buttons and what the person said are left out, and a selection that
 * reaches out of the conversation counts for nothing. A selection over
 * several of its messages, or several turns, holds each one's words, a blank
 * line apart. A block of code stays one, fenced; code in a line keeps its
 * backticks; a list's items and a table's rows keep a line each. What is
 * there only for a screen reader (where a link opens) isn't said, nor what is
 * folded away (thinking, or a round's work, opened once and folded again).
 */

/** How much of what is selected is kept: past it, the words are cut, with an ellipsis. */
export const SELECTED_LENGTH = 600

/** An agent's turn, as the thread draws it (Turn, Round). */
const TURN = '[data-turn]'
/** What it said in it: its messages (Markdown, Prose). */
const WORDS = '[data-thread-preview]'

/** Blocks a blank line apart from what is beside them. */
const BLOCKS = new Set(['P', 'DIV', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'UL', 'OL', 'TABLE', 'BLOCKQUOTE', 'FIGURE', 'HR', 'SECTION'])
/** Blocks a line apart. */
const LINES = new Set(['LI', 'TR', 'THEAD', 'TBODY', 'TFOOT', 'DT', 'DD'])

/** What a part comes to: its words, and how far it stands from what is beside it (0 in the line, 1 a line, 2 a blank line). */
interface Piece {
  readonly text: string
  readonly apart: 0 | 1 | 2
}

const NONE: Piece = { text: '', apart: 0 }

/** Parts one after another: in the line, or as far apart as the further of each two asks. */
const joined = (pieces: ReadonlyArray<Piece>): Piece => {
  let text = ''
  let last: Piece['apart'] = 0
  let apart: Piece['apart'] = 0
  for (const piece of pieces) {
    if (apart < piece.apart) apart = piece.apart
    const words = piece.apart === 0 ? piece.text : piece.text.replace(/^\n+|\n+$/g, '')
    if (words === '') continue
    const gap = Math.max(last, piece.apart)
    text = text === '' ? words : gap === 0 ? `${text}${words}` : `${text.replace(/[ \t]+$/, '')}${'\n'.repeat(gap)}${words}`
    last = piece.apart
  }
  return { text, apart }
}

/** What is folded away, kept on the page as it folded: no one sees it, though a selection over it holds it. */
const FOLDED = '[inert], [hidden]'

/** Text there only for a screen reader, or for no one: a visually hidden note, what is hidden from both, or folded away. */
const unread = (element: Element) =>
  element.getAttribute('aria-hidden') === 'true' ||
  element.matches(FOLDED) ||
  (element instanceof HTMLElement && element.style.position === 'absolute' && element.style.clip.startsWith('rect(0'))

/** The text of `node` the range holds, as it stands: code's own lines. */
const raw = (node: Node, range: Range): string => {
  if (!range.intersectsNode(node)) return ''
  if (node instanceof Text) {
    const from = node === range.startContainer ? range.startOffset : 0
    const to = node === range.endContainer ? range.endOffset : node.data.length
    return node.data.slice(from, to)
  }
  if (node instanceof Element && unread(node)) return ''
  return [...node.childNodes].map((child) => raw(child, range)).join('')
}

/** Code as Markdown fences it, with a fence longer than any run of backticks starting one of its lines. */
const fenced = (code: string) => {
  const longest = Math.max(2, ...[...code.matchAll(/^`+/gm)].map((run) => run[0].length))
  const fence = '`'.repeat(longest + 1)
  return `${fence}\n${code.replace(/\n+$/, '')}\n${fence}`
}

/** Code in a line, in backticks: two, with a space inside, where it has one of its own. */
const ticked = (code: string) => (code.includes('`') ? `\`\` ${code} \`\`` : `\`${code}\``)

/** Each line after a prefix, the first after `first`. */
const prefixed = (text: string, first: string, rest: string) =>
  text
    .split('\n')
    .map((line, i) => (i === 0 ? first : line === '' ? rest.trimEnd() : rest) + line)
    .join('\n')

/** What starts a list's item: its number in a numbered list, else a dash. */
const marker = (item: Element) => {
  const list = item.parentElement
  if (list?.tagName !== 'OL') return '- '
  const start = Number(list.getAttribute('start') ?? '1')
  const index = [...list.children].filter((child) => child.tagName === 'LI').indexOf(item)
  return `${(Number.isFinite(start) ? start : 1) + index}. `
}

/** The words of `node` the range holds, as Markdown. */
const said = (node: Node, range: Range): Piece => {
  if (!range.intersectsNode(node)) return NONE
  if (node instanceof Text) return { text: raw(node, range), apart: 0 }
  if (!(node instanceof Element) || unread(node)) return NONE
  const tag = node.tagName
  if (tag === 'BR') return { text: '\n', apart: 0 }
  if (tag === 'PRE') {
    const code = raw(node, range)
    return code.trim() === '' ? NONE : { text: fenced(code), apart: 2 }
  }
  if (tag === 'CODE') {
    const code = raw(node, range)
    return code === '' ? NONE : { text: ticked(code), apart: 0 }
  }
  if (tag === 'TR') {
    const cells = [...node.children].map((cell) => joined([...cell.childNodes].map((child) => said(child, range))).text.trim())
    return { text: cells.filter((cell) => cell !== '').join(' | '), apart: 1 }
  }
  const inside = joined([...node.childNodes].map((child) => said(child, range)))
  // An item or a quote the words are all inside is no item or quote of theirs: only one they reach past is marked.
  const marked = inside.text !== '' && !node.contains(range.commonAncestorContainer)
  if (tag === 'LI') {
    // What is under an item's first line stands as far in as its marker is wide, as Markdown nests it.
    const first = marker(node)
    return { text: marked ? prefixed(inside.text, first, ' '.repeat(first.length)) : inside.text, apart: 1 }
  }
  if (tag === 'BLOCKQUOTE') return { text: marked ? prefixed(inside.text, '> ', '> ') : inside.text, apart: 2 }
  // A list inside a list's item stands a line under it.
  if ((tag === 'UL' || tag === 'OL') && node.parentElement?.tagName === 'LI') return { text: inside.text, apart: 1 }
  if (BLOCKS.has(tag)) return { text: inside.text, apart: 2 }
  if (LINES.has(tag)) return { text: inside.text, apart: Math.max(1, inside.apart) as Piece['apart'] }
  return inside
}

/** Cut at the length kept, with an ellipsis, and a fence left open by the cut closed again. */
const cut = (words: string) => {
  if (words.length <= SELECTED_LENGTH) return words
  const kept = `${words.slice(0, SELECTED_LENGTH).trimEnd()}…`
  const fences = kept.match(/^`{3,}/gm) ?? []
  return fences.length % 2 === 1 ? `${kept}\n${fences.at(-1)}` : kept
}

/**
 * The messages of an agent's turns in `within` that a range holds, outermost: a message inside another is in its words.
 * One folded away isn't.
 */
const messagesIn = (range: Range, within: Element): Element[] => {
  const common = range.commonAncestorContainer
  const around = (common instanceof Element ? common : common.parentElement)?.closest(WORDS)
  const turn = around?.closest(TURN)
  if (around != null && turn != null && within.contains(turn)) return around.closest(FOLDED) === null ? [around] : []
  const scope = common instanceof Element ? common : (common.parentElement ?? within)
  return [...scope.querySelectorAll(`${TURN} ${WORDS}`)].filter(
    (words) =>
      within.contains(words) &&
      range.intersectsNode(words) &&
      words.parentElement?.closest(WORDS) == null &&
      words.closest(FOLDED) === null,
  )
}

/**
 * What an agent said in the selection, in the conversation `within`, as Markdown cut to SELECTED_LENGTH: null where
 * nothing is selected, the selection reaches out of the conversation, or it holds none of an agent's words.
 */
export const wordsSelected = (selection: Selection | null, within: Element | null): string | null => {
  if (selection === null || within === null || selection.rangeCount === 0 || selection.isCollapsed) return null
  const range = selection.getRangeAt(0)
  if (!within.contains(range.commonAncestorContainer)) return null
  const parts = messagesIn(range, within)
    .map((words) => joined([said(words, range)]).text.trim())
    .filter((words) => words !== '')
  return parts.length === 0 ? null : cut(parts.join('\n\n'))
}
