import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { test } from '@playwright/test'
import sharp from 'sharp'

import { repository } from '../tests/repository'
import { type App, appKind, expect, launch } from './driver/driver'
import { copyPicture } from './driver/clipboard'
import { terminalKeys } from './driver/edges'
import { launchWithFiles } from './driver/files'
import { openFirstProject, pastTheTour, say, shown, startTask, toConversation } from './driver/flows'
import { clicksWhileHeld, doubleClickByPointer, frameOf, pressByKeyboard } from './driver/frame'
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

test('a double-click is told by when it was made, however late the window hears of it', async () => {
  test.skip(appKind() === 'electron', 'Chromium hands it to the window manager, which a test’s display has none of')
  test.skip(process.platform !== 'linux' || process.env.ALTHAR_E2E_DESKTOP === 'wayland', 'by the X display’s own pointer')
  const { app, home } = await opened()
  await closing(app, async () => {
    await openFirstProject(app, repository(home))
    const page = app.window
    await page.still()
    await app.catchButtons()
    const last = await page.getByRole('button', { name: 'New project' }).boundingBox()
    if (last === null) throw new Error('No bar')
    const [x, y] = [last.x + last.width + 120, last.y + last.height / 2]
    // The second click is heard long after the first, though made soon after it.
    clicksWhileHeld(app, x, y, 200, false)
    await expect.poll(() => app.buttons()).toEqual(['maximize'])
    await expect(page.getByRole('button', { name: 'Restore the window' })).toBeVisible()
    // Two clicks heard one right after the other, though made apart: no double-click.
    clicksWhileHeld(app, x + 80, y, 700, true)
    await page.still()
    expect(await app.buttons()).toEqual(['maximize'])
  })
})

test('zooms its text by the keys, and opens again zoomed as it was left', async () => {
  test.skip(appKind() === 'electron', 'the View menu’s own keys, which are Electron’s to hear')
  test.skip(process.platform !== 'linux', 'by the X display’s own keyboard')
  const { app, home } = await opened()
  /** The bar is as wide as the window, in px that are larger the further it is zoomed. */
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
    // By half a level each, as Electron's View menu: 110%, then 120%.
    pressByKeyboard(app, 'ctrl+shift+equal')
    pressByKeyboard(app, 'ctrl+shift+equal')
    await expect.poll(() => zoom(app)).toBeCloseTo(1.2, 2)
    await app.window.screenshot({ path: 'test-results/must-work-zoomed.png' })
    pressByKeyboard(app, 'ctrl+minus')
    await expect.poll(() => zoom(app)).toBeCloseTo(1.2 ** 0.5, 2)
  })
  const again = await launch(home)
  await closing(again, async () => {
    await again.window.still()
    await expect.poll(() => zoom(again)).toBeCloseTo(1.2 ** 0.5, 2)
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

test('pastes into a terminal by the key a terminal there has', async () => {
  test.skip(process.platform === 'darwin', 'a Mac pastes by its Edit menu')
  const { app, home } = await opened()
  await closing(app, async () => {
    const page = app.window
    const repo = repository(home)
    await openFirstProject(app, repo)
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await box.click()
    await box.fill('mkdir pasted')
    await page.keyboard.press('ControlOrMeta+A')
    await page.keyboard.press('ControlOrMeta+X')
    await expect.poll(() => app.clipboardText()).toBe('mkdir pasted')
    const line = page.getByLabel('Runs and terminals', { exact: true })
    await line.getByRole('button', { name: /^New terminal/ }).click()
    const keys = terminalKeys(app, page.getByRole('region', { name: 'Runs and terminals drawer' }))
    await expect(keys).toBeFocused()
    await page.keyboard.press(process.platform === 'win32' ? 'Control+V' : 'Control+Shift+V')
    await page.keyboard.press('Enter')
    await expect.poll(() => existsSync(join(repo, 'pasted'))).toBe(true)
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

/** What the coordinator says it was sent, once the picture in its composer goes. */
const seenByCoordinator = async (app: App, kind: string) => {
  const page = app.window
  await expect(page.getByRole('list', { name: '1 attachment to send' }).getByRole('img').first()).toBeVisible()
  await say(page, 'What is off here?')
  await expect(page.getByText(new RegExp(`saw images: ${kind} \\d+ B`)).first()).toBeAttached()
}

const composer = (app: App) => app.window.getByRole('textbox', { name: /^Tell .* something/ })

test('a screenshot pasted from the clipboard, with no file behind it, goes as a picture', async () => {
  const { app, home } = await opened()
  await closing(app, async () => {
    await openFirstProject(app, repository(home))
    const picture = join(home, 'shot.png')
    await app.window.screenshot({ path: picture })
    await copyPicture(app, picture)
    await composer(app).click()
    await app.window.keyboard.press('ControlOrMeta+V')
    await seenByCoordinator(app, 'image/png')
  })
})

test('a picture’s file copied in the file manager goes as a picture, not as a file', async () => {
  const { app, home } = await opened()
  await closing(app, async () => {
    await openFirstProject(app, repository(home))
    const picture = join(home, 'shot.png')
    await app.window.screenshot({ path: picture })
    await app.pasteFile(composer(app), picture)
    await seenByCoordinator(app, 'image/png')
  })
})

/** Sends the file at `path` to the coordinator, and opens it from the message as soon as it can be; the panel it shows in. */
const openedFromMessage = async (app: App, path: string) => {
  const page = app.window
  const name = basename(path)
  await app.pasteFile(composer(app), path)
  await expect(page.getByRole('list', { name: '1 attachment to send' })).toBeVisible()
  // Answered a while after, so that the thread stays where the message is.
  await say(page, 'What is off here? [answers-after:10s]')
  await page.getByRole('button', { name: `Open ${name}` }).click()
  const shown = page.getByRole('complementary', { name })
  await expect(shown).toBeVisible()
  return shown
}

test('a file just sent opens from its message', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { app, files } = await launchWithFiles(home)
  await closing(app, async () => {
    await openFirstProject(app, repository(home))
    const table = join(home, 'refunds.csv')
    writeFileSync(table, 'day,refunds\nMonday,4\n')
    const shown = await openedFromMessage(app, table)
    await expect((await files.shownIn(shown)).getByText('Monday')).toBeVisible()
    await expect(shown.getByRole('button', { name: 'Try again' })).toHaveCount(0)
    await app.window.screenshot({ path: 'test-results/must-work-sent-file.png' })
    await files.close()
  })
})

test('an iPhone’s photo opens as a picture, from what was sent', async () => {
  test.skip(process.platform !== 'darwin', 'only a Mac’s own sips reads HEIC')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { app, files } = await launchWithFiles(home)
  await closing(app, async () => {
    const page = app.window
    await openFirstProject(app, repository(home))
    const [picture, photo] = [join(home, 'shot.png'), join(home, 'IMG_0001.HEIC')]
    await page.screenshot({ path: picture })
    execFileSync('sips', ['-s', 'format', 'heic', picture, '--out', photo])
    const shown = await openedFromMessage(app, photo)
    const drawn = (await files.shownIn(shown)).getByRole('img', { name: 'IMG_0001.HEIC' })
    await expect(drawn).toBeVisible()
    // Read as a picture, and not only a place for one.
    await expect.poll(() => drawn.evaluate((img) => (img as HTMLImageElement).naturalWidth)).toBeGreaterThan(0)
    await expect(shown.getByRole('button', { name: 'Try again' })).toHaveCount(0)
    await page.screenshot({ path: 'test-results/must-work-heic.png' })
    await files.close()
  })
})

/** How much of the window is drawn in reds, and in greens, well away from any grey. */
const reddened = async (app: App) => {
  const path = join(mkdtempSync(join(tmpdir(), 'althar-shot-')), 'window.png')
  await app.window.screenshot({ path })
  const { data } = await sharp(path).removeAlpha().raw().toBuffer({ resolveWithObject: true })
  let [red, green] = [0, 0]
  for (let at = 0; at < data.length; at += 3) {
    const [r = 0, g = 0, b = 0] = [data[at], data[at + 1], data[at + 2]]
    if (r > g + 90 && r > b + 90) red += 1
    if (g > r + 60 && g > b + 40) green += 1
  }
  return { red: red > 300, green: green > 300 }
}

test('takes the desktop’s accent, as Settings has it, and follows it as it changes', async () => {
  test.skip(process.platform !== 'linux', 'a Linux desktop says it through its Settings portal')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(preferences(home), JSON.stringify({ accent: 'system' }))
  const desktop = await settingsPortal('light', [0.85, 0.1, 0.1])
  try {
    const app = await launch(home, desktop.env)
    await closing(app, async () => {
      await app.window.still()
      await expect.poll(() => reddened(app)).toEqual({ red: true, green: false })
      desktop.colour([0.1, 0.6, 0.2])
      await expect.poll(() => reddened(app)).toEqual({ red: false, green: true })
      await app.window.screenshot({ path: 'test-results/must-work-accent.png' })
      desktop.close()
    })
  } finally {
    desktop.close()
  }
})

/** A sound of the system's: a Mac names each, elsewhere there is one. */
const SOUND = process.platform === 'darwin' ? 'Glass' : 'default'

test('a notification sounds as Settings has it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(preferences(home), JSON.stringify({ sound: SOUND }))
  const app = await launch(home)
  await closing(app, async () => {
    await openFirstProject(app, repository(home))
    await app.attention.catch()
    await app.attention.away(true)
    await startTask(app.window, 'Read my planner')
    await expect.poll(() => app.attention.notifications()).toMatchObject([{ title: 'Read my planner', silent: false }])
  })
})
