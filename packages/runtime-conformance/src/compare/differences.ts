/** One place two runs differ in: where, and what each has there. */
export interface Difference {
  /** `answers › 4 GetBoard › tasks.0.title`, `database › tasks › task#1 › title`. */
  readonly at: string
  readonly one: string
  readonly other: string
}

const NOTHING = '(nothing)'
const MOST = 300

const shown = (value: unknown) => {
  if (value === undefined) return NOTHING
  const text = JSON.stringify(value)
  return text.length <= MOST ? text : `${text.slice(0, MOST)}… (${text.length} characters)`
}

/** Two long texts from a little before where they part, as a prompt of pages that differs in a word is shown. */
const parted = (one: string, other: string): readonly [string, string] => {
  let at = 0
  while (at < one.length && one[at] === other[at]) at++
  const from = at <= 60 ? 0 : at - 60
  const part = (text: string) => shown(`${from === 0 ? '' : '…'}${text.slice(from, from + 200)}${text.length > from + 200 ? '…' : ''}`)
  return [part(one), part(other)]
}

/** The places two values differ in, each as deep as they are alike above it. */
export const differencesIn = (one: unknown, other: unknown, at: string): ReadonlyArray<Difference> => {
  if (Object.is(one, other)) return []
  if (typeof one === 'string' && typeof other === 'string') {
    const [here, there] = parted(one, other)
    return [{ at, one: here, other: there }]
  }
  const both = typeof one === 'object' && typeof other === 'object' && one !== null && other !== null
  if (!both || Array.isArray(one) !== Array.isArray(other)) return [{ at, one: shown(one), other: shown(other) }]
  const [here, there] = [one as Readonly<Record<string, unknown>>, other as Readonly<Record<string, unknown>>]
  return [...new Set([...Object.keys(here), ...Object.keys(there)])].flatMap((key) =>
    differencesIn(here[key], there[key], at.endsWith('› ') ? `${at}${key}` : `${at}.${key}`),
  )
}
