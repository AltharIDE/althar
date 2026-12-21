import { expect, type Locator, type Page } from '@playwright/test'

import { chooseFolder, launch, sizeWindow, still } from '../support'
import type { App, AriaAttribute, Expectations, LaunchOptions, Loc, RoleOptions, Scope, TextOptions, Win } from './app'

/* The driver on Electron's app: Playwright, as the specs drive it without one (e2e/support.ts), each call passed on. */

const expectations = (locator: Locator): Expectations => ({
  toBeVisible: (options) => expect(locator).toBeVisible(options),
  toBeHidden: (options) => expect(locator).toBeHidden(options),
  toHaveCount: (count, options) => expect(locator).toHaveCount(count, options),
  toHaveText: (text, options) => expect(locator).toHaveText(text, options),
  toContainText: (text, options) => expect(locator).toContainText(text, options),
  toHaveAttribute: (name, value, options) => expect(locator).toHaveAttribute(name, value, options),
  toBeChecked: (options) => expect(locator).toBeChecked(options),
})

const scope = (on: Page | Locator): Scope => ({
  getByRole: (role, options?: RoleOptions) => loc(on.getByRole(role, options)),
  getByText: (text, options?: TextOptions) => loc(on.getByText(text, options)),
})

/** Kept with each of the driver's locators, for `or`. */
const LOCATORS = new WeakMap<Loc, Locator>()

const loc = (locator: Locator): Loc => {
  const made: Loc = {
    ...scope(locator),
    first: () => loc(locator.first()),
    last: () => loc(locator.last()),
    nth: (index) => loc(locator.nth(index)),
    filter: (options) => loc(locator.filter(options)),
    or: (other) => {
      const theirs = LOCATORS.get(other)
      if (theirs === undefined) throw new Error('`or` takes a locator of the same app')
      return loc(locator.or(theirs))
    },
    click: () => locator.click(),
    fill: (text) => locator.fill(text),
    press: (chord) => locator.press(chord),
    count: () => locator.count(),
    isVisible: () => locator.isVisible(),
    textContent: () => locator.textContent(),
    getAttribute: (name: AriaAttribute) => locator.getAttribute(name),
    screenshot: ({ path, animations }) => locator.screenshot({ path, scale: 'css', ...(animations ? { animations } : {}) }).then(() => {}),
    expected: expectations(locator),
  }
  LOCATORS.set(made, locator)
  return made
}

/** Electron's app on `home`, launched as the specs launch it (support.ts, `launch`). */
export const launchElectron = async (home: string, env: Record<string, string>, options: LaunchOptions): Promise<App> => {
  const { electronApp, page } = await launch(home, env, options)
  const window: Win = {
    ...scope(page),
    keyboard: { press: (chord) => page.keyboard.press(chord), type: (text) => page.keyboard.type(text) },
    setSize: (width, height) => sizeWindow(electronApp, page, width, height),
    emulate: (media) => page.emulateMedia(media),
    appearance: async () => ((await page.locator('html').getAttribute('data-theme')) === 'dark' ? 'dark' : 'light'),
    still: () => still(page).then(() => {}),
    screenshot: ({ path, animations }) => page.screenshot({ path, scale: 'css', ...(animations ? { animations } : {}) }).then(() => {}),
    reload: () => page.reload().then(() => {}),
  }
  return { kind: 'electron', window, chooseFolder: (path) => chooseFolder(electronApp, path), close: () => electronApp.close() }
}
