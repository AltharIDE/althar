/*
 * Finding an artifact as you type, fuzzily: the letters typed, in order, anywhere in its title, those that start a word
 * or run on from the one before counting most ("lpop" finds Load popover), or a word of its name or of who made it
 * that begins with what was typed ("usage" finds the Usage lobby's lead's). Each word typed must be found.
 */

export interface Found {
  /** How well it matched: higher is better. */
  readonly score: number
  /** Where in the title the letters typed are, in order. */
  readonly hits: ReadonlyArray<number>
}

/** The words of what was typed. */
const tokensOf = (words: string): ReadonlyArray<string> => words.toLowerCase().split(/\s+/).filter(Boolean)

const startsWord = (text: string, at: number) => at === 0 || /[\s\-:/’'(]/.test(text[at - 1] ?? '')

/** The best place for `token`'s letters in order, trying each place its first letter is. */
const placeIn = (token: string, text: string, reach: boolean): Found | null => {
  const lower = text.toLowerCase()
  const first = token[0] ?? ''
  let best: Found | null = null
  for (let from = lower.indexOf(first); from !== -1; from = lower.indexOf(first, from + 1)) {
    const hits = [from]
    let at = from
    for (const letter of token.slice(1)) {
      const next = lower.indexOf(letter, at + 1)
      if (next === -1) break
      // A letter that starts a word soon after is worth reaching for, past one that doesn't.
      let pick = next
      if (reach && next !== at + 1)
        for (let k = next; k !== -1 && k < next + 12; k = lower.indexOf(letter, k + 1))
          if (startsWord(text, k)) {
            pick = k
            break
          }
      hits.push(pick)
      at = pick
    }
    if (hits.length !== token.length) continue
    let score = from === 0 ? 4 : 0
    hits.forEach((hit, i) => {
      score += startsWord(text, hit) ? 10 : 1
      const before = hits[i - 1]
      if (before === undefined) return
      if (hit === before + 1) score += 6
      score -= Math.min(hit - before - 1, 6) * 0.5
    })
    if (best === null || score > best.score) best = { score, hits }
  }
  return best
}

/** The best place in `text` for `token`'s letters in order, reaching for word starts or not; null where they aren't. */
const bestIn = (token: string, text: string): Found | null => {
  const reaching = placeIn(token, text, true)
  const plain = placeIn(token, text, false)
  return reaching === null || (plain !== null && plain.score > reaching.score) ? plain : reaching
}

/** A token's place in a title, where it is close enough to count: letters strewn far apart aren't a match. */
const inTitleOf = (token: string, title: string): Found | null => {
  const found = bestIn(token, title)
  return found !== null && found.score >= token.length * 2.5 ? found : null
}

/** How a row matches what was typed, or null where it doesn't. Nothing typed matches everything, at no score. */
export const fuzzy = (words: string, row: { readonly title: string; readonly name: string; readonly by: string }): Found | null => {
  let score = 0
  const hits: number[] = []
  for (const token of tokensOf(words)) {
    const inTitle = inTitleOf(token, row.title)
    if (inTitle !== null) {
      score += inTitle.score
      hits.push(...inTitle.hits)
      continue
    }
    const elsewhere = `${row.name} ${row.by}`
      .toLowerCase()
      .split(/[\s\-:’']+/)
      .some((word) => word.startsWith(token))
    if (!elsewhere) return null
    score += 3
  }
  return { score, hits: [...new Set(hits)].toSorted((a, b) => a - b) }
}

/** Where in a title the letters typed are, to mark them. */
export const hitsIn = (words: string, title: string): ReadonlySet<number> =>
  new Set(tokensOf(words).flatMap((token) => inTitleOf(token, title)?.hits ?? []))
