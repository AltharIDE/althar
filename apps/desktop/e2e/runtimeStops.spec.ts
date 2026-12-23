import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { appKind, expect, launch } from './driver/driver'

/*
 * A runtime that keeps stopping: Althar starts it again three times in a minute, then says so and quits, rather than stand
 * open with nothing behind it. Electron says it in the system's own box, which no test can press.
 */

test('a runtime that keeps stopping is said, and Althar quits', async () => {
  test.skip(appKind() === 'electron', 'the box is the system’s, and holds the app until somebody presses it')
  const app = await launch(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
  const page = app.window
  try {
    for (let times = 0; times < 3; times++) await app.crashRuntime()
    const pid = await app.runtimePid()
    if (pid === undefined) throw new Error('No runtime runs')
    process.kill(pid, 'SIGKILL')
    const said = page.getByRole('dialog', { name: 'Althar stopped' })
    await expect(said).toContainText('runtime keeps stopping')
    await page.screenshot({ path: 'test-results/runtime-stops.png' })
    await said.getByRole('button', { name: 'OK' }).click()
    await app.ended()
  } finally {
    await app.close()
  }
})

test('said with no window open, in one opened for it', async () => {
  test.skip(appKind() === 'electron', 'the box is the system’s, and holds the app until somebody presses it')
  const app = await launch(mkdtempSync(join(tmpdir(), 'althar-e2e-')), { ALTHAR_FAKE_TRAY: '1' })
  try {
    for (let times = 0; times < 3; times++) await app.crashRuntime()
    const pid = await app.runtimePid()
    if (pid === undefined) throw new Error('No runtime runs')
    await app.window.close()
    process.kill(pid, 'SIGKILL')
    const page = await app.windowAgain()
    const said = page.getByRole('dialog', { name: 'Althar stopped' })
    await expect(said).toContainText('runtime keeps stopping')
    await said.getByRole('button', { name: 'OK' }).click()
    await app.ended()
  } finally {
    await app.close()
  }
})
