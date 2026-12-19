/*
 * Which locale a person gets: the one their setting names, where there is one for it, else the first of the system's
 * languages there is one for, else English. A system's tag matches a locale written the same way (zh-Hans-CN is
 * zh-CN, en-GB is en), never one in another script (zh-TW isn't zh-CN). And where a locale is not English's shape:
 * the type check misses an extra key inside an imported area, and a sentence that drops a parameter (README.md).
 */

/** A language and the script it is written in: `zh-Hans` for zh-CN, `zh-Hant` for zh-TW. */
const written = (tag: string): string | null => {
  try {
    const { language, script } = new Intl.Locale(tag).maximize()
    return `${language}-${script}`
  } catch {
    return null
  }
}

/** The locale of `known` for a setting (`system`, or a locale) and the system's languages, most preferred first. */
export const localeFor = <L extends string>(known: ReadonlyArray<L>, fallback: L, setting: string, system: ReadonlyArray<string>): L => {
  const set = known.find((each) => each === setting)
  if (set !== undefined) return set
  for (const tag of system) {
    const exact = known.find((each) => each.toLowerCase() === tag.toLowerCase())
    if (exact !== undefined) return exact
    const way = written(tag)
    const same = way === null ? undefined : known.find((each) => written(each) === way)
    if (same !== undefined) return same
  }
  return fallback
}

const at = (path: string, key: string): string => (path === '' ? key : `${path}.${key}`)

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value) && Object.getPrototypeOf(value) === Object.prototype

/**
 * Where `locale` differs from `english` in shape: a key only one of them has, a list of a different length, or a
 * sentence that takes fewer parameters. Empty where they match. It does not read the strings, so a sentence left in
 * English is still complete.
 */
export const gapsIn = (english: unknown, locale: unknown): readonly string[] => {
  const gaps: string[] = []
  const walk = (source: unknown, other: unknown, path: string): void => {
    const place = path === '' ? 'the locale' : path
    if (typeof source === 'function') {
      if (typeof other !== 'function') {
        gaps.push(`${place} is not a sentence`)
        return
      }
      if (other.length < source.length) gaps.push(`${place} takes ${other.length}, where English takes ${source.length}`)
      return
    }
    if (Array.isArray(source)) {
      if (!Array.isArray(other)) {
        gaps.push(`${place} is not a list`)
        return
      }
      const count = Math.max(source.length, other.length)
      for (let index = 0; index < count; index++) {
        const entry = `${path}[${index}]`
        if (index >= source.length) gaps.push(`${entry} is not in English`)
        else if (index >= other.length) gaps.push(`${entry} is missing`)
        else walk(source[index], other[index], entry)
      }
      return
    }
    if (isRecord(source)) {
      if (!isRecord(other)) {
        gaps.push(`${place} is not a group of words`)
        return
      }
      for (const key of Object.keys(other)) if (!Object.hasOwn(source, key)) gaps.push(`${at(path, key)} is not in English`)
      for (const key of Object.keys(source)) {
        const entry = at(path, key)
        if (!Object.hasOwn(other, key)) gaps.push(`${entry} is missing`)
        else walk(source[key], other[key], entry)
      }
      return
    }
    if (typeof source !== typeof other) gaps.push(`${place} is a ${typeof other}, where English is a ${typeof source}`)
  }
  walk(english, locale, '')
  return gaps
}
