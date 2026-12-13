/*
 * Which locale a person gets: the one their setting names, where there is one for it, else the first of the system's
 * languages there is one for, else English. A system's tag matches a locale written the same way (zh-Hans-CN is
 * zh-CN, en-GB is en), never one in another script (zh-TW isn't zh-CN).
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
