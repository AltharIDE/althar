import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { chooseLocale, locale, setLocale } from '@althar/words'
import { app } from 'electron'

/*
 * The language Althar's words are in: the person's setting, else the first of the system's languages there is a locale
 * for. The main process chooses it as it starts, before any module that says something loads (boot.ts), so the setting
 * is read from the profile's desktop.json at once; the windows and the other processes are told which it chose.
 */

/** The setting as desktop.json keeps it, read at once; `system` where it says nothing. */
export const savedLanguage = (profile: string): string => {
  try {
    const kept: unknown = JSON.parse(readFileSync(join(profile, 'desktop.json'), 'utf8'))
    const language = (kept as { language?: unknown } | null)?.language
    return typeof language === 'string' ? language : 'system'
  } catch {
    return 'system'
  }
}

/**
 * Puts the words of a setting in use and says which locale that is. A build with the tests' hooks takes
 * ALTHAR_LOCALE over it, a locale or `pseudo`, to see a screen in one (packages/words/README.md).
 */
export const putLanguageInUse = (setting: string): string => {
  const forced = __ALTHAR_TEST_HOOKS__ ? process.env.ALTHAR_LOCALE : undefined
  setLocale(forced === undefined || forced === '' ? chooseLocale(setting, app.getPreferredSystemLanguages()) : forced)
  return locale
}
