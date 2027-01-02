import { spend } from './effort'

/*
 * What a pattern with wildcards matches: a project's command rule, or a file's name as a shell expands it. Read along
 * every way it could be at once, so `a*a*a*…` takes no longer than the text's length for each of its pieces, where a
 * regular expression would go back over the text for each `*`.
 */

/** Anything on one line. */
export const ANYTHING = Symbol('anything')

/** A space and anything after it on one line, or nothing. */
export const WORDS = Symbol('words')

/** A piece of a pattern: this text, one character of these, anything on one line, or any words, or none. */
export type Piece = { readonly text: string } | { readonly one: RegExp } | typeof ANYTHING | typeof WORDS

/** Each place, and every one after it on the same line. */
const onward = (places: ReadonlySet<number>, text: string): ReadonlySet<number> => {
  const after = new Set<number>()
  for (const place of places)
    for (let at = place; !after.has(at); at += 1) {
      after.add(at)
      if (at === text.length || /[\n\r\u2028\u2029]/.test(text[at]!)) break
    }
  return after
}

/** Whether a whole text is one a pattern's pieces say. */
export const meets = (pieces: ReadonlyArray<Piece>, text: string): boolean => {
  spend((text.length + 1) * (pieces.length + 1))
  const past = (places: ReadonlySet<number>, next: string) =>
    new Set([...places].filter((at) => text.startsWith(next, at)).map((at) => at + next.length))
  // Where in the text what was read so far may end.
  let places: ReadonlySet<number> = new Set([0])
  for (const piece of pieces) {
    if (piece === ANYTHING) places = onward(places, text)
    else if (piece === WORDS) places = new Set([...places, ...onward(past(places, ' '), text)])
    else if ('text' in piece) places = past(places, piece.text)
    else places = new Set([...places].filter((at) => at < text.length && piece.one.test(text[at]!)).map((at) => at + 1))
    if (places.size === 0) return false
  }
  return places.has(text.length)
}
