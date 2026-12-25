import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { repository } from '../tests/repository'
import { type App, expect } from './driver/driver'
import { ELECTRON } from './driver/electron'
import { connectGitHub, openFirstProject, projectSettings, shown, startTask } from './driver/flows'

/* What a person has as they move from the Electron app to the native one, made in the one and looked for in the other. */

export const DRAFT = 'Look at the checkout next'

/** What both are launched with, so a repository of GitHub's is a folder here. */
export const movingEnv = (home: string): Record<string, string> => {
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', remote])
  return { ALTHAR_FAKE_REMOTE: remote }
}

/**
 * Whether what Electron's window keeps holds the words on the disk: Chromium writes it some seconds behind, and loses what it hasn't
 * written as Althar quits. On Windows it holds some of its files from others, which are passed over.
 */
export const written = (home: string, words: string) => {
  const kept = join(home, 'profile', 'window', 'Local Storage', 'leveldb')
  if (!existsSync(kept)) return false
  return readdirSync(kept).some((name) => {
    try {
      return readFileSync(join(kept, name)).includes(words)
    } catch {
      return false
    }
  })
}

/** A project, a sign-in to GitHub, a finished chat, a notification turned off, dark, a zoom and a draft. */
export const fillElectron = async (app: App, home: string) => {
  const page = app.window
  const repo = repository(home)
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  await openFirstProject(app, repo)
  await connectGitHub(page)
  await startTask(page, 'Read my planner')
  await expect(shown(page, 'Ready', { exact: true }).first()).toBeVisible()
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  const sections = page.getByRole('navigation', { name: 'Settings' })
  await sections.getByRole('button', { name: 'Notifications' }).click()
  await page.getByRole('main').getByRole('switch', { name: 'A task is ready for you' }).click()
  await sections.getByRole('button', { name: 'Appearance' }).click()
  await page.getByRole('main').getByRole('radio', { name: 'Dark' }).click()
  await expect.poll(() => page.appearance()).toBe('dark')
  await page
    .getByRole('navigation', { name: 'Projects' })
    .getByRole('button', { name: /^kestrel/ })
    .click()
  await page.getByRole('textbox', { name: /^Tell .* something/ }).fill(DRAFT)
  const electron = ELECTRON.get(app)
  if (electron === undefined) throw new Error('Not Electron')
  const window = await electron.electronApp.browserWindow(electron.page)
  await window.evaluate((one) => one.webContents.setZoomLevel(1))
  await page.screenshot({ path: 'test-results/moves-electron.png' })
  await expect.poll(() => written(home, DRAFT)).toBe(true)
}

/** All of it, as the native app has it. */
export const isThere = async (app: App, home: string) => {
  const page = app.window
  await page.still()
  // The first screen is Home, as at any launch: no tour, and its tabs as they were.
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  await expect(tabs.getByRole('button', { name: /^Settings/ })).toBeVisible()
  await page.screenshot({ path: 'test-results/moves-native.png' })
  // As it was left there, at 120%. That it is drawn so is mustWork.spec.ts's.
  expect(await page.kept('althar.zoom')).toBe('1.2')
  // As it was made again: the driver's pointer goes by the window's own pixels.
  await page.keyboard.press('ControlOrMeta+0')
  await tabs.getByRole('button', { name: /^kestrel/ }).click()
  await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  expect(await page.appearance()).toBe('dark')
  await expect(page.getByRole('textbox', { name: /^Tell .* something/ })).toHaveValue(DRAFT)
  await expect(shown(page, 'Ready', { exact: true }).first()).toBeVisible()
  expect(JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8'))).toMatchObject({ notifyReady: false })
  await projectSettings(page, 'Code and issues')
  await expect(page.getByRole('region', { name: 'GitHub' }).getByRole('button', { name: 'Connect GitHub' })).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'GitHub' })).toContainText('Connected as you')
  await page.screenshot({ path: 'test-results/moves-native-code.png' })
}

/**
 * What an app is launched with to seal by the system's own keyring, as a package does, which has no stand-in for it. Electron asks a
 * Linux desktop it knows for one, and a Mac's is found by the person's home. And Windows' installer, which the app starts, finds the
 * folder it leaves word in by the person's own (`wordOfInstaller`).
 */
export const ownKeyring = (): Record<string, string> => ({
  ALTHAR_NATIVE_KEYRING: '1',
  ...(process.platform === 'linux' ? { XDG_CURRENT_DESKTOP: 'GNOME' } : {}),
  ...(process.platform === 'darwin' && process.env.HOME !== undefined ? { HOME: process.env.HOME } : {}),
  ...(process.platform === 'win32' && process.env.USERPROFILE !== undefined ? { USERPROFILE: process.env.USERPROFILE } : {}),
})

/**
 * The sign-in's token, sealed by the system's keyring as Electron's main seals one for its runtime, whose stand-in for GitHub keeps
 * it in memory alone.
 */
export const sealToken = async (app: App, home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  const { ref } = store.prepare('select credential_ref as ref from connections').get() as { readonly ref: string }
  store.close()
  const token = JSON.stringify({ kind: 'token', token: 'github_pat_e2e', user: null })
  const sealed = await ELECTRON.get(app)?.electronApp.evaluate(
    ({ safeStorage }, value) => safeStorage.encryptString(value).toString('base64'),
    token,
  )
  if (sealed === undefined) throw new Error('Not Electron')
  // By a key the keyring holds: Chromium's own fixed one, where there is no keyring, says v10.
  if (process.platform === 'linux') expect(Buffer.from(sealed, 'base64').subarray(0, 3).toString()).toBe('v11')
  mkdirSync(join(home, 'profile', 'secrets'), { recursive: true, mode: 0o700 })
  writeFileSync(join(home, 'profile', 'secrets', ref), sealed, { mode: 0o600 })
}

/** Whether every app that asked for the token had it: one that hasn't, or can't open it, has the person sign in again. */
export const signedIn = (home: string) => {
  expect(readFileSync(join(home, 'profile', 'logs', 'runtime.log'), 'utf8')).not.toContain('needs signing in again')
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  expect(store.prepare('select state from connections').all()).toEqual([{ state: 'ready' }])
  store.close()
}
