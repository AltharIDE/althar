/*
 * Finding an artifact as you type. What was typed, as it is, anywhere in its title, its name or who made it, always
 * counts, as it did before the search was fuzzy ("rdinator" finds the Coordinator's). Past that, fuzzily: the letters
 * typed, in order, in its title, those that start a word or run on from the one before counting most ("lpop" finds Load
 * popover), where they're close enough to count. Each word typed must be found. What was typed and what it is found in
 * are folded alike, a code point at a time (a final sigma as any sigma, İ as the two it lowers to), and the places found
 * are mapped back to the title's own code points, as `[...title]` has them, so what is marked is what matched.
 */

export interface Found {
  /** How well it matched: higher is better. */
  readonly score: number
  /** Where in the title the letters typed are, in order, as indices of `[...title]`. */
  readonly hits: ReadonlyArray<number>
}

/** A code point folded for matching: lowered on its own, into the one or more it lowers to, a final sigma as any sigma. */
const fold = (point: string): ReadonlyArray<string> => [...point.toLowerCase()].map((one) => (one === 'ς' ? 'σ' : one))

/** The words of what was typed, each folded. */
const tokensOf = (words: string): ReadonlyArray<ReadonlyArray<string>> =>
  words
    .split(/\s+/)
    .filter(Boolean)
    .map((token) => [...token].flatMap(fold))

/** A text folded as what was typed is, with the code point of the text each folded one came from. */
interface Folded {
  readonly points: ReadonlyArray<string>
  readonly from: ReadonlyArray<number>
}
const foldedOf = (text: string): Folded => {
  const points: string[] = []
  const from: number[] = []
  ;[...text].forEach((point, at) => {
    for (const one of fold(point)) {
      points.push(one)
      from.push(at)
    }
  })
  return { points, from }
}

/** Places in the folded text as the text's own code points, each once. */
const placesIn = (folded: Folded, hits: ReadonlyArray<number>) => [...new Set(hits.map((hit) => folded.from[hit] ?? hit))]

const startsWord = (points: ReadonlyArray<string>, at: number) => at === 0 || /[\s\-:/’'(]/.test(points[at - 1] ?? '')

const indexOf = (points: ReadonlyArray<string>, letter: string, from: number) => {
  for (let at = Math.max(0, from); at < points.length; at++) if (points[at] === letter) return at
  return -1
}

/** How well letters at these places match: word starts and runs count most, gaps count against. */
const scoreOf = (points: ReadonlyArray<string>, hits: ReadonlyArray<number>) => {
  let score = hits[0] === 0 ? 4 : 0
  hits.forEach((hit, i) => {
    score += startsWord(points, hit) ? 10 : 1
    const before = hits[i - 1]
    if (before === undefined) return
    if (hit === before + 1) score += 6
    score -= Math.min(hit - before - 1, 6) * 0.5
  })
  return score
}

/** The best place for the token as it is, a run of its letters together: a word's start before the middle of one. */
const literalIn = (token: ReadonlyArray<string>, points: ReadonlyArray<string>): Found | null => {
  let best: Found | null = null
  for (let from = indexOf(points, token[0] ?? '', 0); from !== -1; from = indexOf(points, token[0] ?? '', from + 1)) {
    if (!token.every((letter, i) => points[from + i] === letter)) continue
    const hits = token.map((_, i) => from + i)
    const score = scoreOf(points, hits)
    if (best === null || score > best.score) best = { score, hits }
  }
  return best
}

/** The best place for the token's letters in order, trying each place its first letter is. */
const placeIn = (token: ReadonlyArray<string>, points: ReadonlyArray<string>, reach: boolean): Found | null => {
  const first = token[0] ?? ''
  let best: Found | null = null
  for (let from = indexOf(points, first, 0); from !== -1; from = indexOf(points, first, from + 1)) {
    const hits = [from]
    let at = from
    for (const letter of token.slice(1)) {
      const next = indexOf(points, letter, at + 1)
      if (next === -1) break
      // A letter that starts a word soon after is worth reaching for, past one that doesn't.
      let pick = next
      if (reach && next !== at + 1)
        for (let k = next; k !== -1 && k < next + 12; k = indexOf(points, letter, k + 1))
          if (startsWord(points, k)) {
            pick = k
            break
          }
      hits.push(pick)
      at = pick
    }
    if (hits.length !== token.length) continue
    const score = scoreOf(points, hits)
    if (best === null || score > best.score) best = { score, hits }
  }
  return best
}

/**
 * A token's place in a title: as it is, wherever it is; else its letters in order, reaching for word starts or not,
 * where they're close enough to count (letters strewn far apart aren't a match).
 */
const inTitleOf = (token: ReadonlyArray<string>, points: ReadonlyArray<string>): Found | null => {
  const literal = literalIn(token, points)
  const reaching = placeIn(token, points, true)
  const plain = placeIn(token, points, false)
  const fuzzily = reaching === null || (plain !== null && plain.score > reaching.score) ? plain : reaching
  const close = fuzzily !== null && fuzzily.score >= token.length * 2.5 ? fuzzily : null
  return literal === null || (close !== null && close.score > literal.score) ? close : literal
}

/** How a row matches what was typed, or null where it doesn't. Nothing typed matches everything, at no score. */
export const fuzzy = (words: string, row: { readonly title: string; readonly name: string; readonly by: string }): Found | null => {
  const title = foldedOf(row.title)
  const elsewhere = foldedOf(`${row.name} ${row.by}`).points
  let score = 0
  const hits: number[] = []
  for (const token of tokensOf(words)) {
    const inTitle = inTitleOf(token, title.points)
    if (inTitle !== null) {
      score += inTitle.score
      hits.push(...placesIn(title, inTitle.hits))
      continue
    }
    // In its name or who made it, as it is: a word's start counts more than the middle of one.
    const found = literalIn(token, elsewhere)
    if (found === null) return null
    score += startsWord(elsewhere, found.hits[0] ?? 0) ? 3 : 2
  }
  return { score, hits: [...new Set(hits)].toSorted((a, b) => a - b) }
}

/** Where in a title the letters typed are, to mark them, as indices of `[...title]`. */
export const hitsIn = (words: string, title: string): ReadonlySet<number> => {
  const folded = foldedOf(title)
  return new Set(tokensOf(words).flatMap((token) => placesIn(folded, inTitleOf(token, folded.points)?.hits ?? [])))
}
