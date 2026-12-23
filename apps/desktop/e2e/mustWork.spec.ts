import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, appKind, expect, launch } from './driver/driver'
import { terminalKeys } from './driver/edges'
import { openFirstProject, pastTheTour, say, shown, startTask, toConversation } from './driver/flows'
import { doubleClickByPointer, frameOf, pressByKeyboard } from './driver/frame'
import { settingsPortal } from './driver/settingsPortal'

/*
 * What a person would notice at once if the shell got it wrong, in the running app: how big the window opens, its bar and its
 * zoom, a link, a paste into a terminal, the desktop going dark, a test notification, computer use left with nothing behind
 * it, a damaged file of preferences, and quitting with no runtime.
 */

const opened = async (env: Record<string, string> = {}) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  return { home, app: await launch(home, env) }
}

/** Runs `act` on the app, and closes it however that ends. */
const closing = async (app: App, act: () => Promise<void>) => {
  try {
    await act()
  } finally {
    await app.close()
  }
}

const preferences = (home: string) => join(home, 'profile', 'desktop.json')

test('opens 1280 by 840, and goes no smaller than 880 by 600', async () => {
  test.skip(process.platform !== 'linux', 'a smaller screen’s own room bounds it, and the native app’s least size is read from X')
  const { app } = await opened()
  await closing(app, async () => {
    expect(await frameOf(app)).toEqual({ size: [1280, 840], smallest: [880, 600] })
  })
})

test('a double-click on the bar maximizes the window, and another restores it', async () => {
  test.skip(appKind() === 'electron', 'Chromium hands it to the window manager, which a test’s display has none of')
  test.skip(process.platform !== 'linux', 'by the X display’s own pointer')
  const { app, home } = await opened()
  await closing(app, async () => {
    await openFirstProject(app, repository(home))
    const page = app.window
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await page.still()
    await app.catchButtons()
    const strip = page.getByRole('banner').filter({ has: page.getByRole('button', { name: 'Close the window' }) })
    const bar = await strip.boundingBox()
    const last = await strip.getByRole('button', { name: 'New project' }).boundingBox()
    if (bar === null || last === null) throw new Error('No bar')
    // On the bar's empty part, after its tabs.
    const [x, y] = [last.x + last.width + 120, bar.y + bar.height / 2]
    doubleClickByPointer(app, x, y)
    await expect.poll(() => app.buttons()).toEqual(['maximize'])
    await expect(page.getByRole('button', { name: 'Restore the window' })).toBeVisible()
    // Elsewhere on the bar: at the same place its clicks could be the third and the fourth of the first.
    doubleClickByPointer(app, x + 80, y)
    await expect.poll(() => app.buttons()).toEqual(['maximize', 'unmaximize'])
  })
})

test('zooms its text by the keys, and opens again zoomed as it was left', async () => {
  test.skip(appKind() === 'electron', 'the View menu’s own keys, which are Electron’s to hear')
  test.skip(process.platform !== 'linux', 'by the X display’s own keyboard')
  const { app, home } = await opened()
  /** The window is laid out in its own width over its zoom, so its bar says how far it is zoomed. */
  const zoom = async (one: App) => {
    const close = one.window.getByRole('button', { name: 'Close the window' })
    const bar = await one.window.getByRole('banner').filter({ has: close }).boundingBox()
    return 1280 / (bar?.width ?? 0)
  }
  await closing(app, async () => {
    await openFirstProject(app, repository(home))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await app.window.still()
    expect(await zoom(app)).toBeCloseTo(1, 2)
    // Chromium's steps: 110%, then 125%.
    pressByKeyboard(app, 'ctrl+shift+equal')
    pressByKeyboard(app, 'ctrl+shift+equal')
    await expect.poll(() => zoom(app)).toBeCloseTo(1.25, 2)
    await app.window.screenshot({ path: 'test-results/must-work-zoomed.png' })
    pressByKeyboard(app, 'ctrl+minus')
    await expect.poll(() => zoom(app)).toBeCloseTo(1.1, 2)
  })
  const again = await launch(home)
  await closing(again, async () => {
    await again.window.still()
    await expect.poll(() => zoom(again)).toBeCloseTo(1.1, 2)
    pressByKeyboard(again, 'ctrl+0')
    await expect.poll(() => zoom(again)).toBeCloseTo(1, 2)
  })
})

test('a link in the conversation opens in the browser, whichever web page it is', async () => {
  const { app, home } = await opened()
  await closing(app, async () => {
    await openFirstProject(app, repository(home))
    await app.catchOutside()
    await say(app.window, 'Read https://example.test/runbook?of=kestrel and http://example.test/plain first')
    for (const address of ['https://example.test/runbook?of=kestrel', 'http://example.test/plain']) {
      await app.window.getByRole('link', { name: address }).first().click()
      await expect.poll(() => app.outside()).toEqual([address])
    }
    // The app stays where it was, and opened no window for it.
    expect(await app.windows()).toHaveLength(1)
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  })
})

test('a link to this computer opens beside the conversation, as Settings › Browser starts', async () => {
  const served = createServer((_, response) => response.setHeader('content-type', 'text/html').end('<title>Served here</title>Here'))
  await new Promise<void>((done) => served.listen(0, '127.0.0.1', () => done()))
  const { app, home } = await opened()
  await closing(app, async () => {
    const page = app.window
    await openFirstProject(app, repository(home))
    await app.catchOutside()
    const address = `http://localhost:${(served.address() as AddressInfo).port}/`
    await say(page, `See ${address} first`)
    await page.getByRole('link', { name: address }).first().click()
    const field = page.getByRole('complementary', { name: 'Page' }).getByRole('textbox', { name: 'Address' })
    await expect(field).toHaveValue(address.replace(/^http:\/\/|\/$/g, ''))
    expect(await app.outside()).toEqual([])
  }).finally(() => served.close())
})

test('pastes into a terminal by the key a terminal there has', async () => {
  test.skip(process.platform === 'darwin', 'a Mac pastes by its Edit menu')
  const { app, home } = await opened()
  await closing(app, async () => {
    const page = app.window
    const repo = repository(home)
    await openFirstProject(app, repo)
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await box.click()
    await box.fill('echo pasted > pasted.txt')
    await page.keyboard.press('ControlOrMeta+A')
    await page.keyboard.press('ControlOrMeta+X')
    await expect.poll(() => app.clipboardText()).toBe('echo pasted > pasted.txt')
    const line = page.getByLabel('Runs and terminals', { exact: true })
    await line.getByRole('button', { name: /^New terminal/ }).click()
    const keys = terminalKeys(app, page.getByRole('region', { name: 'Runs and terminals drawer' }))
    await expect(keys).toBeFocused()
    await page.keyboard.press(process.platform === 'win32' ? 'Control+V' : 'Control+Shift+V')
    await page.keyboard.press('Enter')
    await expect.poll(() => existsSync(join(repo, 'pasted.txt'))).toBe(true)
    await expect.poll(() => readFileSync(join(repo, 'pasted.txt'), 'utf8').trim()).toBe('pasted')
  })
})

test('goes light and dark with the desktop while it is as the system is, and opens as the desktop last was', async () => {
  test.skip(process.platform !== 'linux', 'a Linux desktop says it through its Settings portal')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(preferences(home), JSON.stringify({ appearance: 'system' }))
  const desktop = await settingsPortal('dark')
  try {
    const app = await launch(home, desktop.env, { scheme: 'system' })
    await closing(app, async () => {
      await expect.poll(() => app.window.appearance()).toBe('dark')
      desktop.say('light')
      await expect.poll(() => app.window.appearance()).toBe('light')
      desktop.say('dark')
      await expect.poll(() => app.window.appearance()).toBe('dark')
      await app.window.still()
      await app.window.screenshot({ path: 'test-results/must-work-desktop-dark.png' })
      // The desktop first, as at a logout: Electron leaves what follows it running as it goes, which would hold the spec.
      desktop.close()
    })
  } finally {
    desktop.close()
  }
  // With no desktop to say it any more, as it last was.
  const again = await launch(home, { DBUS_SESSION_BUS_ADDRESS: `unix:path=${join(home, 'nobody')}` }, { scheme: 'system' })
  await closing(again, async () => {
    expect(await again.window.appearance()).toBe('dark')
  })
})

test('Settings sends a test notification, though the window is in front', async () => {
  test.skip(process.platform === 'linux', 'the row is there where the system has a setting of its own for them')
  const { app, home } = await opened()
  await closing(app, async () => {
    const page = app.window
    await openFirstProject(app, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await app.attention.catch()
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Notifications' }).click()
    await page.getByRole('main').getByRole('button', { name: 'Send a test' }).click()
    const one = { title: 'Notifications are on', body: 'This is how Althar tells you something needs you.' }
    await expect.poll(() => app.attention.notifications()).toMatchObject([one])
    await page.getByRole('main').getByRole('button', { name: 'Send another' }).click()
    await expect.poll(() => app.attention.notifications()).toMatchObject([one, one])
  })
})

test('a runtime that goes leaves nothing using the computer', async () => {
  const { app, home } = await opened({ ALTHAR_TEST_COMPUTER: '1' })
  await closing(app, async () => {
    const page = app.window
    await openFirstProject(app, repository(home))
    await startTask(page, 'Read my planner')
    await expect(shown(page, 'Ready', { exact: true }).first()).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, '[lead:computer-launch] What’s on my Planner today?')
    await expect(page.getByRole('region', { name: 'Computer use' }).getByRole('button', { name: 'Allow for this turn' })).toBeVisible()
    expect(await app.usingComputer()).toBe(1)
    await app.crashRuntime()
    await expect.poll(() => app.usingComputer()).toBe(0)
    // Nothing is asked of the person any more.
    await expect(page.getByRole('button', { name: 'Allow for this turn' })).toHaveCount(0)
  })
})

test('opens on a damaged file of preferences, sending nothing the person may have turned off', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(preferences(home), '{ "appearance": "dark", "usageDa')
  const app = await launch(home)
  await closing(app, async () => {
    await pastTheTour(app.window)
    await expect.poll(() => JSON.parse(readFileSync(preferences(home), 'utf8'))).toMatchObject({ usageData: false })
  })
})

test('quits at once with no runtime running', async () => {
  const { app } = await opened({ ALTHAR_NO_RUNTIME: '1', ALTHAR_QUIT_WITHOUT_ASKING: '0' })
  await closing(app, async () => {
    expect(await app.runtimePid()).toBeUndefined()
    await app.pressMenu('quit')
    await app.ended()
  })
})
