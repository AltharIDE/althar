import { describe, expect, it } from 'vitest'

import { createComposerHistory, type ComposerWords } from '../../../src/composer/Composer/history'
import { asQuote, quoteInto, withQuote } from '../../../src/composer/Composer/quote'

/*
 * Words an agent said, quoted in a composer: Markdown's quote on lines of its
 * own ahead of the caret, a blank line from the person's words around it, the
 * caret under it; put in from outside the field, a step Undo takes back whole.
 */

const caret = (text: string, at = text.length): ComposerWords => ({ text, start: at, end: at })

describe('a quote in a composer’s words', () => {
  it('puts each line after a quote mark, an empty one a bare mark', () => {
    expect(asQuote('One.\n\nTwo.')).toBe('> One.\n>\n> Two.')
    expect(asQuote('```\ncode\n```')).toBe('> ```\n> code\n> ```')
  })

  it('stands alone in an empty composer, the caret on the line under it', () => {
    expect(withQuote(caret(''), 'It retries twice.')).toEqual(caret('> It retries twice.\n\n'))
  })

  it('goes a blank line after the words before the caret, and before those after it, whatever the line ended in', () => {
    expect(withQuote(caret('Thanks.'), 'It retries.')).toEqual(caret('Thanks.\n\n> It retries.\n\n'))
    expect(withQuote(caret('Thanks. '), 'It retries.').text).toBe('Thanks.\n\n> It retries.\n\n')
    expect(withQuote(caret('Thanks.\n'), 'It retries.').text).toBe('Thanks.\n\n> It retries.\n\n')
    expect(withQuote(caret('Thanks.\n\n'), 'It retries.').text).toBe('Thanks.\n\n> It retries.\n\n')
    const head = 'Thanks.\n\n> It retries.\n\n'
    expect(withQuote(caret('Thanks. Yes, do.', 8), 'It retries.')).toEqual({
      text: `${head}Yes, do.`,
      start: head.length,
      end: head.length,
    })
  })

  it('stands under a quote taken before it, each its own', () => {
    const first = withQuote(caret(''), 'One.')
    expect(withQuote(first, 'Two.').text).toBe('> One.\n\n> Two.\n\n')
  })

  it('goes ahead of words selected in the field, keeping them', () => {
    const put = withQuote({ text: 'Keep this.', start: 0, end: 4 }, 'It retries.')
    expect(put).toEqual({ text: '> It retries.\n\nKeep this.', start: 15, end: 15 })
  })
})

describe('a quote put in from outside the field', () => {
  it('goes where the caret last was in the words, and Undo takes it back whole, the caret where it was', () => {
    const history = createComposerHistory()
    history.wrote(caret(''), caret('Yes. Do it.'), 'insert')
    // The field left with its caret after "Yes."
    history.wrote(caret('Yes. Do it.', 4), caret('Yes. Do it.', 4))
    const put = quoteInto(history, 'Yes. Do it.', 'It retries.')
    expect(put.text).toBe('Yes.\n\n> It retries.\n\nDo it.')
    expect(history.known()).toEqual(put)
    let now: ComposerWords | undefined
    expect(history.undo((words) => (now = words))).toBe(true)
    expect(now).toEqual(caret('Yes. Do it.', 4))
    expect(history.redo((words) => (now = words))).toBe(true)
    expect(now).toEqual(put)
  })

  it('goes after the words where the history knows other words, or none', () => {
    const fresh = createComposerHistory()
    expect(quoteInto(fresh, 'Changed elsewhere.', 'It retries.').text).toBe('Changed elsewhere.\n\n> It retries.\n\n')
    const stale = createComposerHistory()
    stale.wrote(caret(''), caret('Before', 2), 'insert')
    expect(quoteInto(stale, 'Before, and after', 'It retries.').text).toBe('Before, and after\n\n> It retries.\n\n')
  })
})
