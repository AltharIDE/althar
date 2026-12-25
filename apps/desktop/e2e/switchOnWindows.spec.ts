import { spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { appKind, expect } from './driver/driver'
import { type Glimpse, watchGap } from './driver/gap'
import {
  endOpened,
  inPlace,
  installElectron,
  installerGone,
  installNative,
  logOf,
  NATIVES,
  NEWER,
  openElectron,
  pressIcon,
  serveRelease,
  throughNative,
} from './driver/packages'
import { ownKeyring } from './moved'

/*
 * What a person sees on Windows between Restart in the Electron app and the native one's window, whose installer unpacks and tries it
 * meanwhile (apps/native/scripts/package/installer.nsh).
 */

test.skip(
  process.env.ALTHAR_PACKAGED_MOVE !== '1' || process.platform !== 'win32' || appKind() === 'electron',
  'Windows’ own, and it takes both apps packaged',
)

/** What was at work, one line for each change, in seconds since `from`. */
const phases = (saw: ReadonlyArray<Glimpse>, from: number) => {
  let last = ''
  const said: Array<string> = []
  for (const { at, running, windows, there, scanner } of saw) {
    const now = JSON.stringify([running.map((one) => one.split(':')[0]).toSorted(), windows, there])
    if (now === last) continue
    last = now
    const names = [...new Set(running.map((one) => one.split(':')[0]))].join('+') || 'nothing runs'
    said.push(
      `${((at - from) / 1000).toFixed(1)} s: ${names}; on the disk ${there.join(' ') || 'nothing'}; shown ${windows.join(' | ') || 'NOTHING'}; scanner ${scanner} s`,
    )
  }
  return said
}

/** The longest the screen had nothing of Althar's from `from` until the last of what was seen, in milliseconds. */
const longestEmpty = (saw: ReadonlyArray<Glimpse>, from: number) => {
  let [longest, shown] = [0, from]
  for (const { at, windows } of saw.filter((one) => one.at >= from)) {
    longest = Math.max(longest, at - shown)
    if (windows.length > 0) shown = at
  }
  return longest
}

const beside = () => ['.new', '.old'].filter((one) => existsSync(join(process.env.LOCALAPPDATA ?? '', 'Programs', `althar${one}`)))
const installing = () => spawnSync('tasklist', { encoding: 'utf8' }).stdout.toLowerCase().includes('-setup')

/** The Electron app installed and open on a home of its own, with the native one brought down and ready. */
const updating = async (name: string) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-updates-'))
  await installElectron(home)
  const release = await serveRelease(NATIVES)
  const more = ownKeyring()
  const open = async () => {
    const app = await openElectron(home, release.url, more)
    await expect.poll(async () => (await app.update())?.ready, { timeout: budget.large }).toBe(NEWER)
    return app
  }
  const watcher = watchGap(name)
  return {
    home,
    open,
    press: () => pressIcon(home, release.url, more),
    /** Closes the feed and says what was seen since `from`. */
    end: async (from: number) => {
      release.close()
      const saw = await watcher.saw()
      for (const line of phases(saw, from)) console.warn('GAP', name, line)
      return saw
    },
  }
}

test('from Restart in the Electron app until the native one is on the screen, something of Althar’s is', async () => {
  const { home, open, end } = await updating('switch')
  let from = 0
  let saw: ReadonlyArray<Glimpse> = []
  try {
    const app = await open()
    from = Date.now()
    await app.page.evaluate('window.althar.update.restart()').catch(() => undefined)
    await app.gone()
    await expect.poll(() => inPlace(home), { timeout: budget.large }).toBe('native')
    await installerGone()
  } finally {
    saw = await end(from)
  }
  await endOpened(home)
  expect(beside()).toEqual([])
  // The old window goes, the installer starts, and its own is there; and the like as the new one opens.
  expect(longestEmpty(saw, from)).toBeLessThan(3000)
})

test('Althar opened over and over while it is updating, the update still goes in', async () => {
  const { home, open, press, end } = await updating('opened-meanwhile')
  let from = 0
  try {
    const app = await open()
    from = Date.now()
    await app.page.evaluate('window.althar.update.restart()').catch(() => undefined)
    await app.gone()
    await expect
      .poll(
        () => {
          press()
          return inPlace(home)
        },
        { timeout: budget.large, intervals: [1500] },
      )
      .toBe('native')
    await installerGone()
  } finally {
    await end(from)
  }
  await endOpened(home)
  expect([inPlace(home), ...beside()]).toEqual(['native'])
})

test('quit and opened again while the update goes in, Althar stays open, and the update goes in the next time', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-updates-'))
  await installNative(home)
  const place = join(process.env.LOCALAPPDATA ?? '', 'Programs', 'althar')
  // A folder of its own for each time it goes in.
  const put = () => statSync(place).birthtimeMs
  const before = put()
  const release = await serveRelease(NATIVES)
  const watcher = watchGap('quit-and-opened')
  const from = Date.now()
  const open = async () => {
    const at = logOf(home).length
    const app = await throughNative(home, release.url, at, ownKeyring(), false)
    await expect.poll(() => logOf(home).slice(at), { timeout: budget.large }).toContain('message="Update ready"')
    return app
  }
  try {
    await (await open()).quit(true)
    await expect.poll(installing).toBe(true)
    const again = await open()
    await installerGone()
    expect([inPlace(home), put(), ...beside()]).toEqual(['native', before])
    await again.quit(true)
    await expect.poll(put, { timeout: budget.large }).not.toBe(before)
    await installerGone()
  } finally {
    release.close()
    for (const line of phases(await watcher.saw(), from)) console.warn('GAP quit-and-opened', line)
  }
  expect(beside()).toEqual([])
})
