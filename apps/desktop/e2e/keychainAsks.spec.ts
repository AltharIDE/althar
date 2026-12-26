import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { pictureScreen } from './driver/fileManager'
import { openFirstProject } from './driver/flows'
import { pairedHost } from './driver/pairedHost'
import { askForLessMotion, asksForLessMotion, leaveMotionAs } from './driver/systemMotion'

/*
 * A Mac's Keychain asks the person before a build of Althar reads what another build of it kept. The native app has a saved
 * workspace's key to open as it starts, so the question comes by itself: once, and only when the light the window opens under has
 * gone. When its dialog is on the screen, the window server says. On a keychain of the spec's own, with the pairing's beside it.
 */

test.skip(
  process.platform !== 'darwin' || appKind() === 'electron' || !process.env.ALTHAR_E2E_ISOLATED_KEYCHAIN,
  'the native app’s, on a Mac whose keychains are nobody’s (native-specs.yml)',
)

const security = (...args: ReadonlyArray<string>) => execFileSync('security', args, { encoding: 'utf8' })

/** Says each time the Keychain's dialog comes on the screen or goes. */
const WATCHES = `
  ObjC.import('CoreGraphics')
  let was = false
  for (;;) {
    const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID)))
    const now = all.some((one) => one.kCGWindowOwnerName === 'SecurityAgent')
    if (now !== was) console.log((now ? 'came ' : 'went ') + Date.now())
    was = now
    $.NSThread.sleepForTimeInterval(0.1)
  }`

const dialogs = () => {
  const watching = spawn('osascript', ['-l', 'JavaScript', '-e', WATCHES], { stdio: ['ignore', 'ignore', 'pipe'] })
  let said = ''
  watching.stderr.setEncoding('utf8').on('data', (more: string) => (said += more))
  return {
    /** When each came. */
    came: () => [...said.matchAll(/came (\d+)/g)].map((one) => Number(one[1])),
    said: () => said,
    stop: () => void watching.kill(),
  }
}

test('the Keychain’s question comes once the light has gone, and once', async () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-keychain-e2e-'))
  chmodSync(root, 0o700)
  // The one the host serves.
  repository(root, 'remote-project')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { start, invite } = await pairedHost(root)
  const host = await start()
  const before = process.env.ALTHAR_E2E_ISOLATED_KEYCHAIN ?? ''
  const keychain = join(home, 'asks.keychain-db')
  security('create-keychain', '-p', 'pw', keychain)
  security('set-keychain-settings', keychain)
  security('unlock-keychain', '-p', 'pw', keychain)
  const use = (one: string) => {
    security('list-keychains', '-d', 'user', '-s', one)
    security('default-keychain', '-d', 'user', '-s', one)
  }
  use(keychain)
  // A Mac's keychains are found by the person's home.
  const env = { ALTHAR_NATIVE_KEYRING: '1', HOME: process.env.HOME ?? '' }
  const less = asksForLessMotion()
  let watch: ReturnType<typeof dialogs> | undefined
  try {
    const first = await launch(home, env)
    await openFirstProject(first, repository(home))
    const page = first.window
    await page.getByRole('button', { name: 'Computers', exact: true }).click()
    await page.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
    await page.getByRole('dialog', { name: 'Your first workspace' }).getByRole('button', { name: 'Set one up' }).click()
    await page.getByRole('radio', { name: /^With a pairing code/ }).click()
    await page.getByRole('button', { name: 'Paste its code', exact: true }).click()
    await page.getByLabel('Pairing code', { exact: true }).fill(invite())
    await page.getByLabel('Name', { exact: true }).fill('My VPS')
    const remote = await first.opening(() => page.getByRole('button', { name: 'Pair and open', exact: true }).click())
    await expect(remote.getByRole('button', { name: 'My VPS, connected. Computers', exact: true })).toBeVisible()
    await first.close()

    // Kept by another now, which lets no one else read it: as a person's is, by the Althar they had.
    security('delete-generic-password', '-s', 'Althar Safe Storage', keychain)
    security('add-generic-password', '-a', 'Althar Key', '-s', 'Althar Safe Storage', '-w', 'another', '-T', '', keychain)
    // The light in full, as a person has it.
    askForLessMotion(false)
    watch = dialogs()
    const { came, said } = watch
    const from = Date.now()
    const app = await launch(home, { ...env, ALTHAR_LAUNCH: 'play' })
    // The first screen shows as itself, the light gone.
    const shown = Date.now()
    try {
      await expect.poll(() => came().length, { timeout: budget.medium }).toBe(1)
      pictureScreen('test-results/keychain-asks.png')
      process.stdout.write(
        `Launched 0, shown ${shown - from}, asked ${came()
          .map((at) => at - from)
          .join()}\n`,
      )
      expect(came()[0]).toBeGreaterThan(shown)
      // Turned down, it isn't put again for whatever else has a secret to open.
      execFileSync('sudo', ['pkill', '-x', 'SecurityAgent'])
      await expect.poll(said).toContain('went')
      // oxlint-disable-next-line althar/spec-time -- That nothing more comes has nothing to wait for.
      await new Promise((done) => setTimeout(done, 8000))
      expect(came()).toHaveLength(1)
    } finally {
      await app.close()
    }
  } finally {
    watch?.stop()
    leaveMotionAs(less)
    use(before)
    security('delete-keychain', keychain)
    await host.stop()
    for (const made of [root, home]) rmSync(made, { recursive: true, force: true })
  }
})
