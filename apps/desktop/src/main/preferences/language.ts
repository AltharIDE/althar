import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { chooseLocale, locale, locales, setLocale } from '@althar/words'
import { app, BrowserWindow, type WebContents } from 'electron'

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
 * The languages the person can choose in Settings: each locale there is. A build with the tests' hooks offers the
 * pseudo-locale too where ALTHAR_OFFER_PSEUDO is set, so a test chooses a second language as a person would, sees it
 * kept after a relaunch and reads the menu in it (e2e/language.spec.ts); a release never offers it.
 */
export const languagesOffered = (): ReadonlyArray<string> =>
  __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_OFFER_PSEUDO === '1' ? [...locales, 'pseudo'] : locales

/**
 * Puts the words of a setting in use and says which locale that is. A build with the tests' hooks takes
 * ALTHAR_LOCALE over it, a locale or `pseudo`, to see a screen in one (packages/words/README.md).
 */
export const putLanguageInUse = (setting: string): string => {
  const forced = __ALTHAR_TEST_HOOKS__ ? process.env.ALTHAR_LOCALE : undefined
  const chosen = setting === 'pseudo' && languagesOffered().includes('pseudo') ? 'pseudo' : undefined
  setLocale(forced !== undefined && forced !== '' ? forced : (chosen ?? chooseLocale(setting, app.getPreferredSystemLanguages())))
  return locale
}

/* A shot, a canvas export or a worker's preview draws off to the side. Reloading it throws away the page it is drawing. */
const spared = new WeakSet<WebContents>()
/* An owning window's next navigation, so its preview can tell a language change from the person leaving the page. */
const reloading = new WeakSet<WebContents>()

/** Leaves this document where it is when the language changes: a shot, a canvas export, a worker's preview. */
export const spareFromLanguageReload = (contents: WebContents): void => {
  spared.add(contents)
}

/** Whether this document's current navigation is the window loading again for a language change. */
export const reloadingForLanguage = (contents: WebContents): boolean => reloading.has(contents)

/**
 * Loads each window again in the language now in use. One spared stays as it is. An owning window is marked before it
 * reloads, and unmarked once that navigation starts, so a preview of it hears the mark and stays open.
 */
export const reloadWindowsForLanguage = (): void => {
  for (const window of BrowserWindow.getAllWindows()) {
    if (window.isDestroyed()) continue
    const contents = window.webContents
    if (contents.isDestroyed() || spared.has(contents)) continue
    reloading.add(contents)
    contents.once('did-start-navigation', () => {
      reloading.delete(contents)
    })
    contents.reload()
  }
}
