/*
 * What git, a repository or a person could write that a reader must hold up to: pieces of what each reader looks for, cut,
 * doubled and out of order, among characters that JavaScript and Rust could read otherwise. From a seeded generator, so the
 * vectors are the same every run.
 */

/** A small seeded generator (mulberry32): the same cases every run. */
export const seeded = (seed: number) => {
  const random = () => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
  }
  const below = (n: number) => Math.floor(random() * n)
  const pick = <T>(list: ReadonlyArray<T>): T => list[below(list.length)]!
  /** So many pieces, of the ones given and of what breaks readers, with a character of any kind now and again. */
  const text = (pieces: ReadonlyArray<string>, most = 12) =>
    Array.from({ length: below(most + 1) }, () => {
      const kind = below(10)
      return kind < 7 ? pick(pieces) : kind < 9 ? pick(ODD) : character(below)
    }).join('')
  /** A text as it should be, with up to three edits: a few characters gone, a piece put in, a line said twice or two swapped. */
  const bent = (whole: string, pieces: ReadonlyArray<string>) => {
    let characters = Array.from(whole)
    for (let edits = below(4); edits > 0; edits--) {
      const at = below(characters.length + 1)
      const kind = below(4)
      if (kind === 0) characters.splice(at, 1 + below(3))
      else if (kind === 1) characters.splice(at, 0, ...Array.from(text(pieces, 1)))
      else {
        const lines = characters.join('').split('\n')
        const [one, other] = [below(lines.length), below(lines.length)]
        if (kind === 2) lines.splice(other, 0, lines[one]!)
        else [lines[one], lines[other]] = [lines[other]!, lines[one]!]
        characters = Array.from(lines.join('\n'))
      }
    }
    return characters.join('')
  }
  return { below, pick, text, bent }
}

/** Any character at all, but half a surrogate pair, which JSON can't hold. */
const character = (below: (n: number) => number) => {
  const code = below(4) === 0 ? below(0x110000) : below(0x180)
  return code >= 0xd800 && code < 0xe000 ? '\ufffd' : String.fromCodePoint(code)
}

/** Spaces and line ends of every kind, some of which JavaScript counts as either and Rust doesn't, and characters whose case or length differ. */
const ODD = [
  '\n',
  '\n',
  '\n',
  '\0',
  '	',
  ' ',
  ' ',
  '\r',
  '\r\n',
  '\v',
  '\f',
  '',
  '\xA0',
  '\u2028',
  '\u2029',
  '﻿',
  '　',
  '�',
  'é',
  'İ',
  'ß',
  'ſ',
  'K',
  '😀',
  '“',
  '',
  '',
  '\\',
  '"',
  "'",
  '$',
  '%',
  '/',
  '//',
  ':',
  '@',
  '=',
  '<',
  '>',
  '^',
  '.',
  '-',
]

/** A text with each half of a surrogate pair that stands alone as U+FFFD, as Rust, whose text has none, writes it. */
export const wellFormed = (text: string) => text.replaceAll(/\p{Surrogate}/gu, '\ufffd')
