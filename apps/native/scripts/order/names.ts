/**
 * A function's name in a program, without what changes with each build of it.
 *
 * Rust's names (its v0 mangling) carry a hash of each crate they go through, `Cs…_`, made from its version, its features and
 * those of all it depends on, and point back into themselves by position, which a hash of another length moves. A
 * name is kept here without the hashes, its positions counted as if they weren't there.
 */
import { createHash } from 'node:crypto'

const DIGITS = '0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ'

/** A number as Rust's names write one: `_` for 0, `0_` for 1. */
const numberOf = (digits: string) => (digits === '' ? 0 : digits.split('').reduce((sum, digit) => sum * 62 + DIGITS.indexOf(digit), 0) + 1)

export const nameless = (name: string): string => {
  if (!name.startsWith('_R')) return name
  const body = name.slice(2)
  const parts: Array<string> = []
  /** Where each hash taken out ended, and how much was out by there. */
  const cuts: Array<{ readonly end: number; readonly out: number }> = []
  let out = 0
  let at = 0
  while (at < body.length) {
    const rest = body.slice(at)
    const crate = /^Cs[0-9a-zA-Z]*_/.exec(rest)
    if (crate !== null) {
      out += crate[0].length - 1
      at += crate[0].length
      cuts.push({ end: at, out })
      parts.push('C')
      continue
    }
    const back = /^B([0-9a-zA-Z]*)_/.exec(rest)
    if (back !== null) {
      const to = numberOf(back[1] ?? '')
      parts.push(`B${to - (cuts.findLast((cut) => cut.end <= to)?.out ?? 0)}_`)
      at += back[0].length
      continue
    }
    // A constant (`j3_` is a usize of 3), a disambiguator (`s1_`) or a lifetime (`L0_`): digits that count no letters.
    const digits = /^(?:[a-z]n?[0-9a-f]+_(?!_)|[sGL][0-9a-zA-Z]{0,3}_)/.exec(rest)
    if (digits !== null) {
      parts.push(digits[0])
      at += digits[0].length
      continue
    }
    const word = /^(\d+)_?/.exec(rest)
    const length = word === null ? 1 : word[0].length + Number(word[1])
    parts.push(rest.slice(0, length))
    at += length
  }
  return `_R${parts.join('')}`
}

/** How the list (functions.txt) says a function: short, as it names thousands. */
export const keyOf = (name: string) => createHash('sha256').update(nameless(name)).digest('hex').slice(0, 10)
