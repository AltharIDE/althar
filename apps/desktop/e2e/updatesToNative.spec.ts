import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { budget } from '@althar/testing/budget'
import { appKind, expect } from './driver/driver'
import { launchElectron } from './driver/electron'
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
import { fillElectron, isThere, movingEnv, ownKeyring, sealToken, signedIn } from './moved'

/*
 * The Electron app updating itself into the native one, both as they are packaged, on a profile a person has used: by its own
 * updater, from a release served here. It takes both packages, which nothing makes for the other specs, so it runs by hand
 * (ALTHAR_PACKAGED_MOVE=1; docs/plans/native/shell.md, "The move, tried whole").
 *
 * The profile is made, and looked at after, by the two apps as the specs drive them: a package has no stand-ins for agents or GitHub.
 */

test.skip(process.env.ALTHAR_PACKAGED_MOVE !== '1' || appKind() === 'electron', 'it takes both apps packaged')

const usedHome = async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-updates-'))
  const env = {
    ...movingEnv(home),
    ...ownKeyring(),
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
