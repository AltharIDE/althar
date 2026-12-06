import { isValidElement } from 'react'
import { describe, expect, it } from 'vitest'

import { scriptTokens } from '../../../src/thread/CodeBlock/tokens'

/*
 * A line of TypeScript, coloured: each piece of it with its kind, and every
 * character of the line kept, however the line is broken off.
 */

/** Each piece of a coloured line, with its kind's class, or null where it is plain. */
const pieces = (line: string) =>
  scriptTokens(line).map((node) =>
    isValidElement<{ readonly className: string; readonly children: string }>(node)
      ? [node.props.className, node.props.children]
      : [null, node],
  )

describe('a line of script', () => {
  it('colours its keywords, strings, numbers, calls, keys and comments', () => {
    expect(pieces("const a = { b: f('c', 1) } // d")).toEqual([
      ['keyword', 'const'],
      [null, ' '],
      [null, 'a'],
      [null, ' '],
      ['punct', '='],
      [null, ' '],
      ['punct', '{'],
      [null, ' '],
      ['key', 'b'],
      ['punct', ':'],
      [null, ' '],
      ['fn', 'f'],
      ['punct', '('],
      ['string', "'c'"],
      ['punct', ','],
      [null, ' '],
      ['number', '1'],
      ['punct', ')'],
      [null, ' '],
      ['punct', '}'],
      [null, ' '],
      ['comment', '// d'],
    ])
  })

  it('keeps a quote that isn’t closed on its line, a string to the line’s end as an editor colours it', () => {
    expect(pieces("<p>Don't stop")).toEqual([
      ['punct', '<'],
      [null, 'p'],
      ['punct', '>'],
      [null, 'Don'],
      ['string', "'t stop"],
    ])
    expect(pieces('const s = "one')).toContainEqual(['string', '"one'])
    expect(pieces('a\\"b').map(([, text]) => text)).toEqual(['a', '\\', '"b'])
  })

  it('takes a comment to the line’s end, a carriage return and all', () => {
    expect(pieces('x // a comment\r')).toEqual([
      [null, 'x'],
      [null, ' '],
      ['comment', '// a comment\r'],
    ])
  })

  it('reads a long run of quotes or slashes that never close at once', () => {
    // Patterns that had to close were looked for again from each quote or slash: seconds for these.
    const quotes = `'${"\\'".repeat(25_000)}`
    expect(pieces(quotes)).toEqual([['string', quotes]])
    const slashes = `x${'//a'.repeat(17_000)}\r`
    expect(pieces(slashes)).toEqual([
      [null, 'x'],
      ['comment', slashes.slice(1)],
    ])
  })
})
