import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { budget } from '@althar/testing/budget'
import { type App, appKind, expect } from './driver/driver'
import { ELECTRON, launchElectron } from './driver/electron'
import { launchNative } from './driver/native'
import {
  endOpened,
  FAILING,
  inPlace,
  installElectron,
  logOf,
  macSigner,
  NATIVES,
  NEWER,
  openElectron,
  serveRelease,
  throughNative,
  wordOfInstaller,
} from './driver/packages'
import { isThere, movingEnv, fillElectron } from './moved'

/*
 * The Electron app updating itself into the native one, both as they are packaged, on a profile a person has used: by its own
 * updater, from a release served here. It takes both packages, which nothing makes for the other specs, so it runs by hand
 * (ALTHAR_PACKAGED_MOVE=1; docs/plans/native/shell.md, "The move, tried whole").
 *
 * The profile is made, and looked at after, by the two apps as the specs drive them: a package has no stand-ins for agents or GitHub.
 */

test.skip(process.env.ALTHAR_PACKAGED_MOVE !== '1' || appKind() === 'electron', 'it takes both apps packaged')

/**
 * The sign-in's token, sealed by the system's keyring as Electron's main seals one for its runtime, whose stand-in for GitHub keeps
 * it in memory alone.
 */
const sealToken = async (app: App, home: string) => {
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
const signedIn = (home: string) => {
  expect(readFileSync(join(home, 'profile', 'logs', 'runtime.log'), 'utf8')).not.toContain('needs signing in again')
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  expect(store.prepare('select state from connections').all()).toEqual([{ state: 'ready' }])
  store.close()
}

const usedHome = async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-updates-'))
  const env = {
    ...movingEnv(home),
    // Sealed by the system's own keyring, as a package has no stand-in for it. Electron asks a Linux desktop it knows for one, and a
    // Mac's is found by the person's home.
    ALTHAR_NATIVE_KEYRING: '1',
    ...(process.platform === 'linux' ? { XDG_CURRENT_DESKTOP: 'GNOME' } : {}),
    ...(process.platform === 'darwin' && process.env.HOME !== undefined ? { HOME: process.env.HOME } : {}),
    // And Windows' installer, which the app starts, the folder it leaves word in: the person's own local one (`wordOfInstaller`).
    ...(process.platform === 'win32' && process.env.USERPROFILE !== undefined ? { USERPROFILE: process.env.USERPROFILE } : {}),
  }
  const first = await launchElectron(home, env, { scheme: 'system' })
  try {
    await fillElectron(first, home)
    await sealToken(first, home)
  } finally {
    await first.close()
  }
  await installElectron(home)
  return { home, env }
}

const lookAt = async (home: string, env: Record<string, string>) => {
  const after = await launchNative(home, env, { scheme: 'system' })
  try {
    await isThere(after, home)
  } finally {
    await after.close()
  }
}

test('the Electron app finds the native one, tries it, and restarts into it with all the person had', async () => {
  const { home, env } = await usedHome()
  test.skip(process.platform === 'darwin' && macSigner(home) === undefined, 'Squirrel takes only an app signed by the one it replaces')
  const release = await serveRelease(NATIVES)
  try {
    const app = await openElectron(home, release.url, env)
    await expect.poll(async () => (await app.update())?.ready, { timeout: budget.large }).toBe(NEWER)
    expect(release.asked[0]).toMatch(/^althar/)
    expect(inPlace(home)).toBe('electron')
    await app.page.screenshot({ path: 'test-results/updates-ready.png' })
    const from = logOf(home).length
    await app.page.getByRole('button', { name: /^Updates: / }).click()
    await app.page.getByRole('button', { name: 'Restart', exact: true }).click()
    await app.gone()
    await expect.poll(() => inPlace(home), { timeout: budget.medium }).toBe('native')
    release.reached.length = 0
    release.throughSystem()
    const native = await throughNative(home, release.url, from, env)
    // It opened the token: without one nothing is asked of GitHub.
    await expect.poll(() => release.reached, { timeout: budget.medium }).toContain('github.test:443')
    await native.quit()
    signedIn(home)
  } finally {
    release.close()
  }
  await lookAt(home, env)
})

test('a native app that can’t open here is left out: the Electron one stays, with all the person had', async () => {
  const linux = process.platform === 'linux'
  test.skip(!linux && FAILING === undefined, 'it takes a package built to fail its trial')
  const { home, env } = await usedHome()
  // No driver for Vulkan, which the native app draws by and Electron does without.
  const undrawn = linux ? { ...env, VK_DRIVER_FILES: '/nowhere', VK_ICD_FILENAMES: '/nowhere' } : env
  const release = await serveRelease(linux ? NATIVES : (FAILING ?? NATIVES))
  const left = () => logOf(home).includes('message="Update left out"')
  try {
    if (process.platform === 'win32') {
      // Its installer tries it, once Althar has gone, and opens the Electron app again.
      const app = await openElectron(home, release.url, env)
      await expect.poll(async () => (await app.update())?.ready, { timeout: budget.large }).toBe(NEWER)
      await app.page.evaluate('window.althar.update.restart()').catch(() => undefined)
      await app.gone()
      // Its trial goes by the app's name too, so only once it has given up on it is what runs the Electron app.
      await wordOfInstaller(FAILING ?? NATIVES)
      await endOpened(home)
    }
    const app = await openElectron(home, release.url, undrawn)
    await expect.poll(left, { timeout: budget.large }).toBe(true)
    // Nothing is offered, and quitting installs nothing.
    expect((await app.update())?.ready).toBeNull()
    await app.page.screenshot({ path: 'test-results/updates-left.png' })
    await app.quit()
    expect(inPlace(home)).toBe('electron')
    const again = await openElectron(home, release.url, undrawn)
    await expect(again.page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^kestrel/ })).toBeVisible()
    await again.quit()
    signedIn(home)
  } finally {
    release.close()
  }
})
