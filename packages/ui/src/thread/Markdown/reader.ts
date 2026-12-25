import { getDefaults, Lexer, type Token, Tokenizer, type Tokens } from 'marked'

/*
 * marked, kept to what somebody means by a text. Read as it comes, two thousand bytes could take the window with them: a
 * list in a list a thousand deep is more than the page can lay out, a quote as deep more than the reader's stack holds; a
 * table's short rows are filled out to its header, so three thousand narrow ones under a wide one are nine million cells; and
 * marks that never close are matched against all that follow them, time growing with the square of a paragraph. So past a
 * depth nobody writes to, and a table nobody reads, the text is shown as it was written, and a paragraph of many thousands
 * of letters is matched a stretch at a time. The native app reads by the same bounds (kit-reads/src/markdown).
 */

/** How deep quotes and lists nest, and marks within marks; deeper, their text shows as written. */
export const DEEPEST = 32
/** How many cells a table has, its short rows filled out; past it, its text shows as written. */
export const MOST_CELLS = 20_000
/** How much of a paragraph is matched at once, in characters: cut after a line, or else a word. */
const STRETCH = 4_096
/** The longest run of one mark that is matched. */
const LONG_RUN = /([*_])\1{255}/
/** A picture carried whole, which is as long as it is. */
const CARRIED = /\(<?data:[\w/+.-]+;base64,[A-Za-z0-9+/=]*>?/g

class KeptTokenizer extends Tokenizer {
  override table(src: string): Tokens.Table | undefined {
    const whole = this.rules.block.table.exec(src)?.[0]
    if (whole === undefined) return undefined
    const columns = whole.slice(0, whole.indexOf('\n')).split('|').length
    return columns * whole.split('\n').length > MOST_CELLS ? undefined : super.table(src)
  }
}

/** Where a stretch of the text from `at` ends: after its last line that fits, or its last word, or where it is full. */
const endOf = (src: string, at: number): number => {
  if (src.length - at <= STRETCH) return src.length
  const part = src.slice(at, at + STRETCH)
  const line = part.lastIndexOf('\n')
  const cut = line > 0 ? line : part.lastIndexOf(' ')
  if (cut > 0) return at + cut + 1
  // A word as long as that is cut where it is full, never within a letter of two halves.
  const last = src.charCodeAt(at + STRETCH - 1)
  return at + STRETCH - (last >= 0xd800 && last < 0xdc00 ? 1 : 0)
}

class KeptLexer extends Lexer {
  private depth: number

  constructor(depth = 0) {
    super({ ...getDefaults(), tokenizer: new KeptTokenizer() })
    this.depth = depth
  }

  private written(src: string, tokens: Token[]): Token[] {
    if (src !== '') tokens.push({ type: 'text', raw: src, text: src, escaped: false } satisfies Tokens.Text)
    return tokens
  }

  // oxlint-disable-next-line typescript/no-explicit-any -- marked types its two ways of calling it apart
  override blockTokens(src: string, tokens: any = [], lastParagraphClipped = false): any {
    if (this.depth > DEEPEST) return this.written(src, tokens as Token[])
    this.depth += 1
    try {
      const read = super.blockTokens(src, tokens as Token[], lastParagraphClipped)
      for (const token of read) if (token.type === 'blockquote') depths.set(token, this.depth)
      return read
    } finally {
      this.depth -= 1
    }
  }

  override inlineTokens(src: string, tokens: Token[] = []): Token[] {
    if (this.depth > DEEPEST || LONG_RUN.test(src)) return this.written(src, tokens)
    this.depth += 1
    try {
      if (src.length <= STRETCH || src.replace(CARRIED, '').length <= STRETCH) return super.inlineTokens(src, tokens)
      for (let at = 0; at < src.length;) {
        const end = endOf(src, at)
        super.inlineTokens(src.slice(at, end), tokens)
        at = end
      }
      return tokens
    } finally {
      this.depth -= 1
    }
  }
}

/** How deep what is in a quote is, for a reader of its text alone (an alert's, without its first line). */
const depths = new WeakMap<Token, number>()
export const depthIn = (quote: Token): number => depths.get(quote) ?? 0

/** A reader of a text, or of what stands `depth` deep in one. */
export const reader = (depth = 0): Lexer => new KeptLexer(depth)
