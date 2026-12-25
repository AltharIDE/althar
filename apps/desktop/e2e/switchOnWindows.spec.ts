import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { appKind, expect } from './driver/driver'
import { type Glimpse, watchGap } from './driver/gap'
import { endOpened, inPlace, installElectron, installerGone, logOf, NATIVES, NEWER, openElectron, serveRelease } from './driver/packages'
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

test('from Restart in the Electron app until the native one is on the screen', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-updates-'))
  await installElectron(home)
  const release = await serveRelease(NATIVES)
  const watcher = watchGap('switch')
  let from = 0
  try {
    const app = await openElectron(home, release.url, ownKeyring())
    await expect.poll(async () => (await app.update())?.ready, { timeout: budget.large }).toBe(NEWER)
    from = Date.now()
    await app.page.evaluate('window.althar.update.restart()').catch(() => undefined)
    await app.gone()
    await expect.poll(() => inPlace(home), { timeout: budget.large }).toBe('native')
    await installerGone()
    await endOpened(home)
  } finally {
    release.close()
    const saw = await watcher.saw()
    for (const line of phases(saw, from)) console.warn('GAP', line)
    console.warn(
      'GAP',
      logOf(home)
        .split('\n')
        .filter((line) => /Althar (started|quitting|quit)|Runtime exited|Update ready/.test(line))
        .join('\nGAP '),
    )
  }
})
