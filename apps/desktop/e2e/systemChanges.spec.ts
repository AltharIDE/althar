import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, appKind, expect, launch, type Win } from './driver/driver'
import { openFirstProject, say, shown, startTask, toConversation } from './driver/flows'
import {
  clockHeld,
  clockMoves,
  isRunning,
  macWindow,
  networkGoes,
  processOf,
  scaleSteps,
  secondScreen,
  setScaleStep,
  textSize,
  windowsSleeps,
  windowsWindow,
} from './driver/system'
import { mayChange } from './driver/thisComputer'

/*
 * What happens to a computer while Althar is open on it, brought about in macOS and Windows themselves: its clock put off, its
 * network gone, asleep, its text larger, its screen at another scale, another one beside it. What is set on it, and Linux's, are
 * in thisComputer.spec.ts and docs/plans/native/shell.md.
 */

test.skip(!mayChange() || process.platform === 'linux', 'macOS’ and Windows’ own ways, on a computer thrown away after')
const MAC = process.platform === 'darwin'

const opened = async (env: Record<string, string> = {}) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, env)
  await openFirstProject(app, repository(home))
  return app
}
const shot = (page: Win, name: string) => page.screenshot({ path: `test-results/${name}-${appKind()}.png` })

/** Where a button at the window's right edge is, and how large: what a size or a scale of the system's would change. */
const run = async (page: Win) => {
  const box = await page.getByRole('button', { name: 'Run', exact: true }).first().boundingBox()
  if (box === null) throw new Error('No Run')
  return [box.x, box.y, box.width, box.height].map(Math.round)
}

/** The app goes on: Settings opens at a press, and the project comes back at another. */
const goesOn = async (app: App) => {
  const { window: page } = app
  const settings = page.getByRole('navigation', { name: 'Settings' })
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await expect(settings).toBeVisible()
  await page
    .getByRole('button', { name: /^kestrel/ })
    .first()
    .click()
  await expect(settings).toHaveCount(0)
}

test('says how long ago by the clock as it is now, put on and put back', async () => {
  const app = await opened()
  const { window: page } = app
  try {
    await say(page, 'Hello there.')
    await expect(shown(page, 'just now', { exact: true }).first()).toBeVisible()
    const later = page.getByText('3h ago', { exact: true }).filter({ visible: true })
    const back = MAC ? clockHeld(3) : (clockMoves(3), () => clockMoves(-3))
    try {
      // Said at once by the native app; Chromium reads Windows' clock again within the minute.
      await expect(later.first()).toBeVisible()
      await shot(page, 'clock-on')
    } finally {
      back()
    }
    await expect(later).toHaveCount(0)
    await goesOn(app)
  } finally {
    await app.close()
  }
})

test('says it is offline while the network is gone, and that it is back', async () => {
  test.skip(!MAC, 'a runner of Windows is heard through the one it has')
  const app = await opened()
  const offline = app.window.getByRole('status').filter({ hasText: /^Offline$/ })
  try {
    await expect(offline).toHaveCount(0)
    const back = networkGoes()
    try {
      await expect(offline).toBeVisible()
      await shot(app.window, 'network-gone')
    } finally {
      back()
    }
    await expect(offline).toHaveCount(0)
    await goesOn(app)
  } finally {
    await app.close()
  }
})

test('stops an agent using the computer as Windows says it goes to sleep, and goes on after', async () => {
  test.skip(MAC, 'only its kernel tells a Mac’s programs')
  const app = await opened({ ALTHAR_TEST_COMPUTER: '1' })
  const { window: page } = app
  const of = processOf(app)
  try {
    await startTask(page, 'Verify the desktop report')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, '[lead:computer] Verify the report using Writer and Reader.')
    await expect(page.getByRole('region', { name: 'Computer use' }).getByRole('button', { name: 'Allow for this turn' })).toBeVisible()
    expect(windowsSleeps(of, true)).not.toBe('')
    if (appKind() === 'electron') {
      // Chromium closes its connections as the computer sleeps, the driver's among them: only that the app lives on is seen.
      windowsSleeps(of, false)
      expect(isRunning(of)).toBe(true)
      return
    }
    await expect(page.getByText('The computer went to sleep.').first()).toBeVisible()
    windowsSleeps(of, false)
    await shot(page, 'slept')
    await goesOn(app)
  } finally {
    if (appKind() === 'electron' && isRunning(of)) process.kill(of)
    else if (appKind() === 'native') await app.close()
  }
})

test('keeps its own text size as Windows’ is made larger', async () => {
  test.skip(MAC, 'a Mac says it to each app alone')
  const app = await opened()
  try {
    const before = await run(app.window)
    textSize(150)
    try {
      await goesOn(app)
      expect(await run(app.window)).toEqual(before)
    } finally {
      textSize(100)
    }
  } finally {
    await app.close()
  }
})

test('is drawn at the screen’s scale as that changes, as large in it as before', async () => {
  test.skip(MAC, 'a runner’s own screen has one scale: the second screen’s test has another')
  const app = await opened()
  const { window: page } = app
  const [, now = 0, most = 0] = scaleSteps()
  test.skip(now >= most, 'this screen has one scale')
  try {
    const before = await run(page)
    const at = appKind() === 'native' ? windowsWindow(processOf(app)) : undefined
    const near = (other: ReadonlyArray<number>) => other.every((part, index) => Math.abs(part - (before[index] ?? 0)) <= 3)
    setScaleStep(now + 1)
    try {
      if (at !== undefined) await expect.poll(() => windowsWindow(processOf(app)).split(' ').at(-1)).toBe('120')
      await expect.poll(async () => near(await run(page))).toBe(true)
      await shot(page, 'scale')
      await goesOn(app)
    } finally {
      setScaleStep(now)
    }
    if (at !== undefined) await expect.poll(() => windowsWindow(processOf(app))).toBe(at)
    await expect.poll(async () => await run(page)).toEqual(before)
  } finally {
    await app.close()
  }
})

test('goes to a second screen, as sharp as that is, and back to the first as it is unplugged', async () => {
  test.skip(!MAC, 'Windows takes a driver for one')
  const app = await opened()
  const of = processOf(app)
  const where = () => macWindow(of).split(', ').map(Number)
  try {
    const second = await secondScreen()
    try {
      const [, , x = 0, y = 0] = second.at.split(' ').map(Number)
      macWindow(of, [x + 60, y + 110])
      await expect.poll(where).toEqual([x + 60, y + 110, 1280, 840])
      await shot(app.window, 'second-screen')
      await goesOn(app)
    } finally {
      second.unplug()
    }
    // Whole on the screen left, under its menu bar.
    await expect.poll(() => where().every((part, index) => part >= [0, 24, 1280, 840][index]!)).toBe(true)
    await shot(app.window, 'second-screen-gone')
    await goesOn(app)
  } finally {
    await app.close()
  }
})
