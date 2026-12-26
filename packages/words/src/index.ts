/*
 * Every word Althar shows, read from here. `words` is the locale in use: English until a process that shows words says
 * otherwise (`setLocale`), which the window and the main process do as they start, before anything reads them. It is a
 * live binding, all of it loaded with the app, so reading a word never waits. README.md says how to add a locale.
 */

import { en } from './en/index'
import { localeFor } from './locale'
import { pseudoOf } from './pseudo'

export type { Formats, PluralForms } from './formats'

/** The words of one locale: what English holds, key for key. `gapsIn` (locale.ts) is what fails an extra nested key or a sentence that drops a parameter. */
export type Words = typeof en

/** Every locale there is, by its tag. */
const LOCALES = { en } satisfies Record<string, Words>

export type Locale = keyof typeof LOCALES

/** Whether a tag is a locale's: one of its own, never what every object has (`toString`). */
const isLocale = (tag: string): tag is Locale => Object.hasOwn(LOCALES, tag)

/** The locales a person can choose between: the setting is shown once there are two. */
export const locales = Object.keys(LOCALES) as ReadonlyArray<Locale>

/** The locale a setting (`system`, or a locale's tag) and the system's languages give. */
export const chooseLocale = (setting: string, system: ReadonlyArray<string>): Locale => localeFor(locales, 'en', setting, system)

/** The words in use. */
export let words: Words = en

/** The locale in use: a locale's tag, or `pseudo`. */
export let locale: Locale | 'pseudo' = 'en'

/**
 * The locale dates and times are written in: the system's own while the words are English, so its regional formats
 * hold, else the words' locale.
 */
export let datesIn: string | undefined

/**
 * Reads in English whatever is in use, for what is compared with words another process said in English, as an older
 * workspace's refusal is. `read` must not wait on anything: the words are the in-use ones again as it returns.
 */
export const inEnglish = <T>(read: () => T): T => {
  const was = words
  words = en
  try {
    return read()
  } finally {
    words = was
  }
}

/** The words of one locale, whatever is in use: for a process that stays on English but says some things to a person. */
export const wordsIn = (tag: string): Words => (tag === 'pseudo' ? pseudoOf(en) : isLocale(tag) ? LOCALES[tag] : en)

/**
 * Puts a locale's words in use; `pseudo` is the pseudo-locale, and a tag there is no locale for is English. A process
 * calls it as it starts, before anything that reads a word, since what is read at a module's top level is read then.
 */
export const setLocale = (tag: string): void => {
  locale = tag === 'pseudo' || isLocale(tag) ? tag : 'en'
  words = locale === 'pseudo' ? pseudoOf(en) : LOCALES[locale]
  datesIn = locale === 'en' || locale === 'pseudo' ? undefined : locale
}
