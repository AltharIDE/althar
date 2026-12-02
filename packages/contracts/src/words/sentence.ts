/*
 * What every area's words for an error share: a sentence's full stop, and a few names of many.
 */

/** A sentence, with its full stop. */
export const sentence = (words: string): string => (/[.!?…]$/.test(words) ? words : `${words}.`)

/** Three names at most, the rest counted: a, b, c and 2 more. */
export const firstThree = (names: ReadonlyArray<string>): string =>
  `${names.slice(0, 3).join(', ')}${names.length > 3 ? ` and ${names.length - 3} more` : ''}`
