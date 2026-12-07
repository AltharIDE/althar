import type { ComposerHistory, ComposerWords } from './history'

/*
 * Words an agent said, quoted in a composer: Markdown's quote, each line
 * after `>`, on lines of their own ahead of the caret, a blank line between
 * them and the person's words, and the caret on a line after them, where
 * the answer goes. Several taken in turn stand one under the other. Put in
 * from outside the field, as a thread's Quote does, a quote is a step of
 * its own, which Undo takes back whole.
 */

/** Words as Markdown quotes them: each line after `> `, an empty one a bare `>`. */
export const asQuote = (words: string): string =>
  words
    .split('\n')
    .map((line) => (line.trim() === '' ? '>' : `> ${line}`))
    .join('\n')

/**
 * The words with a quote put in ahead of the caret, a blank line before it where words are, and the caret on the line
 * after it, before what followed. Words selected in the field stay, after it; spaces at the join go.
 */
export const withQuote = (words: ComposerWords, quote: string): ComposerWords => {
  const at = Math.min(words.start, words.end, words.text.length)
  const before = words.text.slice(0, at).replace(/[ \t]+$/, '')
  const after = words.text.slice(at).replace(/^[ \t]+/, '')
  const gap = before === '' || before.endsWith('\n\n') ? '' : before.endsWith('\n') ? '\n' : '\n\n'
  const head = `${before}${gap}${asQuote(quote)}\n\n`
  return { text: `${head}${after}`, start: head.length, end: head.length }
}

/**
 * A quote put in a composer's words from outside its field (`withQuote`): ahead of the caret where its history last knew
 * it in these words, else after them all, as a step of its own that Undo takes back whole. The words with it in, and the
 * caret after it.
 */
export const quoteInto = (history: ComposerHistory, text: string, quote: string): ComposerWords => {
  const known = history.known()
  const before = known !== undefined && known.text === text ? known : { text, start: text.length, end: text.length }
  const after = withQuote(before, quote)
  history.wrote(before, after)
  return after
}
