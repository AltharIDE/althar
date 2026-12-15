/*
 * English with every word marked and its vowels accented, so what still reads plain on screen comes from no locale
 * file, or was copied out of one before the language was chosen. Not a locale a person can choose: a build with the
 * tests' hooks takes it from ALTHAR_LOCALE=pseudo, and Storybook from ?althar-locale=pseudo.
 */

const ACCENTED: Record<string, string> = { a: 'á', e: 'é', i: 'í', o: 'ó', u: 'ú', A: 'Á', E: 'É', I: 'Í', O: 'Ó', U: 'Ú' }

const mark = (text: string) => (text.trim() === '' ? text : `⟦${text.replace(/[aeiou]/gi, (vowel) => ACCENTED[vowel] ?? vowel)}⟧`)

/** A locale's words as the pseudo-locale says them. Its `tag` stays: it names a locale to Intl, and isn't shown. */
export const pseudoOf = <T>(value: T): T => {
  if (typeof value === 'string') return mark(value) as T
  if (typeof value === 'function')
    return ((...args: Array<unknown>) => pseudoOf((value as (...a: Array<unknown>) => unknown)(...args))) as T
  if (Array.isArray(value)) return value.map(pseudoOf) as T
  if (typeof value !== 'object' || value === null || Object.getPrototypeOf(value) !== Object.prototype) return value
  // An element a sentence was given (React's, marked `$$typeof`) is what is shown inside it, not a table of words.
  if ('$$typeof' in value) return value
  return Object.fromEntries(Object.entries(value).map(([key, each]) => [key, key === 'tag' ? each : pseudoOf(each)])) as T
}
