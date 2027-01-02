import { type ChildProcess, execFile } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { basename, join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { type ElectronApplication, expect, type Locator, type Page } from '@playwright/test'

import { budget } from '@althar/testing/budget'
import { canvasView, inCanvas, pressIn, shoot } from '../canvasViews'
import {
  COUNTDOWN,
  appEnv,
  chooseFolder,
  closeWindow,
  displaySwitches,
  holdRuntime,
  launch,
  mainWindow,
  quitAnyway,
  shownWindows,
  sizeWindow,
  still,
  windowIdOf,
} from '../support'
import { aloudInPage } from './aloud'
import { movedInPage } from './moved'
import { pressClose } from './pressClose'
import { keepsMotion, keepsSteps, step } from './steps'
import type {
  App,
  AppMenu,
  AriaAttribute,
  Attention,
  Canvas,
  Expectations,
  Expected,
  LaunchOptions,
  Loc,
  Notified,
  RoleOptions,
  Scope,
  TextOptions,
  Tray,
  Win,
} from './app'

/* The driver on Electron's app: Playwright, as the specs drive it without one (e2e/support.ts), each call passed on. */

const electronPath = createRequire(import.meta.url)('electron') as string
const app = join(import.meta.dirname, '..', '..')

/** What a process exits with. */
export const endOf = (child: ChildProcess) =>
  new Promise<number | null>((done, fail) => {
    child.once('error', fail)
    child.once('exit', done)
  })

type Checks = Pick<ReturnType<typeof expect<Locator>>, keyof Expectations>

const checks = (on: Checks): Expectations => ({
  toBeVisible: (options) => on.toBeVisible(options),
  toBeHidden: (options) => on.toBeHidden(options),
  toHaveCount: (count, options) => on.toHaveCount(count, options),
  toHaveText: (text, options) => on.toHaveText(typeof text === 'string' || text instanceof RegExp ? text : [...text], options),
  toContainText: (text, options) => on.toContainText(text, options),
  toHaveAttribute: (name, value, options) => on.toHaveAttribute(name, value, options),
  toBeChecked: (options) => on.toBeChecked(options),
  toBeAttached: (options) => on.toBeAttached(options),
  toBeDisabled: (options) => on.toBeDisabled(options),
  toBeEnabled: (options) => on.toBeEnabled(options),
  toBeEditable: (options) => on.toBeEditable(options),
  toBeFocused: (options) => on.toBeFocused(options),
  toBeInViewport: (options) => on.toBeInViewport(options),
  toHaveAccessibleDescription: (description, options) => on.toHaveAccessibleDescription(description, options),
  toHaveAccessibleName: (name, options) => on.toHaveAccessibleName(name, options),
  toHaveValue: (value, options) => on.toHaveValue(value, options),
})

const expectations = (locator: Locator): Expected => ({ ...checks(expect(locator)), not: checks(expect(locator).not) })

const scope = (on: Page | Locator): Scope => ({
  getByRole: (role, options?: RoleOptions) => loc(on.getByRole(role, options)),
  getByText: (text, options?: TextOptions) => loc(on.getByText(text, options)),
  getByLabel: (text, options?: TextOptions) => loc(on.getByLabel(text, options)),
  getByPlaceholder: (text, options?: TextOptions) => loc(on.getByPlaceholder(text, options)),
  marked: (name, value) => loc(on.locator(value === undefined ? `[${name}]` : `[${name}=${JSON.stringify(value)}]`)),
})

/** Kept with each of the driver's locators, for one that takes another (`or`, a filter's `has`). */
const LOCATORS = new WeakMap<Loc, Locator>()

export const locatorOf = (other: Loc): Locator => {
  const theirs = LOCATORS.get(other)
  if (theirs === undefined) throw new Error('A locator takes another of the same app')
  return theirs
}

/** Files on disk as a page holds them, by their paths: given to it through an input of its own. */
const held = async (page: Page, paths: ReadonlyArray<string>) => {
  const input = await page.evaluateHandle(() => {
    const element = document.createElement('input')
    element.type = 'file'
    element.multiple = true
    element.hidden = true
    document.body.append(element)
    return element
  })
  await input.setInputFiles([...paths])
  return page.evaluateHandle((element) => {
    const transfer = new DataTransfer()
    for (const file of element.files ?? []) transfer.items.add(file)
    element.remove()
    return transfer
  }, input)
}

/** A page's window kept as it is before `what` (steps.ts). */
const before = (page: Page, what: string) =>
  step(what, {
    still: () => still(page),
    screenshot: (path) => page.screenshot({ path, scale: 'css', animations: 'disabled' }),
    aloud: () => aloudInPage(page, true),
    moved: (most) => movedInPage(page, most),
  })

/** The same, once what is pressed is there and in view, where Playwright scrolls to it. */
const beforePress = async (locator: Locator, what: string) => {
  if (!keepsSteps) return
  await locator.waitFor().catch(() => {})
  await locator.scrollIntoViewIfNeeded({ timeout: budget.small }).catch(() => {})
  await before(locator.page(), keepsMotion ? `${what} ${locator.toString()}` : what)
}

const loc = (locator: Locator): Loc => {
  const made: Loc = {
    ...scope(locator),
    first: () => loc(locator.first()),
    inked: () => loc(locator.locator('span[style*="--syn-"]')),
    last: () => loc(locator.last()),
    nth: (index) => loc(locator.nth(index)),
    filter: ({ has, ...options }) => loc(locator.filter({ ...options, ...(has ? { has: locatorOf(has) } : {}) })),
    or: (other) => loc(locator.or(locatorOf(other))),
    click: async (options) => {
      if (options?.trial !== true) await beforePress(locator, 'click')
      await locator.click(options)
    },
    hover: () => locator.hover(),
    focus: () => locator.focus(),
    fill: (text) => locator.fill(text),
    press: async (chord) => {
      await beforePress(locator, `press ${chord}`)
      await locator.press(chord)
    },
    pressSequentially: (text) => locator.pressSequentially(text),
    selectWords: () =>
      locator.evaluate((node) => {
        const range = document.createRange()
        range.selectNodeContents(node)
        const selection = window.getSelection()
        selection?.removeAllRanges()
        selection?.addRange(range)
      }),
    dropFiles: async (paths) => (await made.dragFiles(paths))(),
    waitFor: (options) => locator.waitFor(options),
    scrollIntoViewIfNeeded: () => locator.scrollIntoViewIfNeeded(),
    pickFiles: async (paths) => {
      const chooser = locator.page().waitForEvent('filechooser')
      await locator.click()
      await (await chooser).setFiles([...paths])
    },
    dragFiles: async (paths) => {
      const dataTransfer = await held(locator.page(), paths)
      await locator.dispatchEvent('dragenter', { dataTransfer })
      return () => locator.dispatchEvent('drop', { dataTransfer })
    },
    boundingBox: () => locator.boundingBox(),
    boxNow: () =>
      locator.evaluateAll(([first]) => {
        if (first === undefined) return null
        const { x, y, width, height } = first.getBoundingClientRect()
        return { x, y, width, height }
      }),
    held: async () => {
      const part = await locator.elementHandle()
      if (part === null) throw new Error('No part to hold')
      return () => part.evaluate((element) => element.isConnected && (element as Element).checkVisibility())
    },
    all: async () => (await locator.all()).map(loc),
    count: () => locator.count(),
    isChecked: () => locator.isChecked(),
    isVisible: () => locator.isVisible(),
    textContent: () => locator.textContent(),
    picture: () =>
      locator.evaluate((image) =>
        image instanceof HTMLImageElement && image.naturalWidth > 0 ? { address: image.src, width: image.naturalWidth } : null,
      ),
    getAttribute: (name: AriaAttribute) => locator.getAttribute(name),
    screenshot: ({ path, animations }) => locator.screenshot({ path, scale: 'css', ...(animations ? { animations } : {}) }).then(() => {}),
    expected: expectations(locator),
  }
  LOCATORS.set(made, locator)
  return made
}

declare global {
  // What the driver catches in the main process, kept there.
  var driven:
    | {
        shown?: Array<Notified>
        /** Clicks each of them, in the same order. */
        clicks?: Array<() => void>
        count?: number
        awake?: Set<number>
        onBattery?: boolean
        outside?: Array<string>
        buttons?: Array<'minimize' | 'maximize' | 'unmaximize'>
        focused?: () => Electron.BrowserWindow | null
      }
    | undefined
  // A click on Althar's mark in the tray, which a spec can't press (main/edge/edgeWindows.ts).
  var altharClickMark: (() => void) | undefined
}

/** The conversation on show, as its section says it, and the scroller it is in. */
const scroller = (page: Page) =>
  page.locator('section[aria-label="Conversation"]:visible').locator('xpath=ancestor::div[contains(@class, "scroll")][1]')

/** The driver on one of the app's pages: a window's, or the tray's sheet. */
const windowOn = (electronApp: ElectronApplication, page: Page): Win => ({
  ...scope(page),
  keyboard: {
    press: async (chord) => {
      await before(page, `key ${chord}`)
      await page.keyboard.press(chord)
    },
    type: (text) => page.keyboard.type(text),
  },
  blur: () => page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined)),
  mouse: {
    move: (x, y, options) => page.mouse.move(x, y, options),
    down: () => page.mouse.down(),
    up: () => page.mouse.up(),
    click: (x, y) => page.mouse.click(x, y),
    wheel: (x, y) => page.mouse.wheel(x, y),
  },
  setSize: async (width, height, { below = false } = {}) => {
    if (below)
      await (
        await electronApp.browserWindow(page)
      ).evaluate((one, [wide, high]) => one.setMinimumSize(wide, high), [width, height] as const)
    await sizeWindow(electronApp, page, width, height)
  },
  emulate: (media) => page.emulateMedia(media),
  appearance: async () => ((await page.locator('html').getAttribute('data-theme')) === 'dark' ? 'dark' : 'light'),
  // But for a plan's countdown, which moves until the plan starts by itself (#1493).
  still: () => still(page, COUNTDOWN).then(() => {}),
  staleAfter: async (does) => {
    await does()
    return null
  },
  screenshot: async (options) => {
    await before(page, 'shot')
    await page.screenshot({ ...options, scale: 'css' })
  },
  kept: (key) => page.evaluate((key) => localStorage.getItem(key), key),
  keep: (key, value) => page.evaluate(([key, value]) => localStorage.setItem(key, value), [key, value] as const),
  reload: () => page.reload().then(() => {}),
  name: async () => String(await windowIdOf(electronApp, page)),
  close: () => closeWindow(electronApp, page),
  closed: async () => {
    if (!page.isClosed()) await page.waitForEvent('close', { timeout: budget.large })
  },
  buttonsLook: () =>
    page.locator('header [data-side]').evaluate((side) => /(kde|gnome|windows|plain)/.exec(side.className)?.[1] ?? side.className),
  closeActivated: async (phase) => {
    const id = await windowIdOf(electronApp, page)
    const closed = page.waitForEvent('close')
    await electronApp.evaluate(
      ({ app, BrowserWindow }, { id, phase }) => {
        const window = BrowserWindow.fromId(id)
        if (window === null) throw new Error('The window must be open before closing it.')
        // A Dock activation can arrive during native close, or after renderer destruction but before ownership cleanup.
        if (phase === 'closing') {
          window.once('close', () => app.emit('activate'))
          window.close()
        } else {
          window.prependOnceListener('closed', () => app.emit('activate'))
          window.destroy()
        }
      },
      { id, phase },
    )
    await closed
  },
  scrolled: () => scroller(page).evaluate((element) => element.scrollTop),
  scrollTo: (px) => scroller(page).evaluate((element, px) => void (element.scrollTop = px), px),
  holdRuntime: (only) => holdRuntime(page, only),
  connection: () =>
    page.evaluate(async () => {
      const { connection, identity } = await window.althar.workspaces!.state()
      return { state: connection, ...(identity === undefined ? {} : { role: identity.role, device: identity.deviceId }) }
    }),
  picksFolder: () =>
    page.evaluate(() =>
      window.althar.pickFolder().then(
        (picked) => picked !== null,
        () => false,
      ),
    ),
  savedWorkspaces: () => page.evaluate(async () => (await window.althar.workspaces!.list()).map(({ id, name }) => ({ id, name }))),
  openWorkspaces: (...ids) =>
    page.evaluate((ids) => {
      for (const id of ids) void window.althar.workspaces!.open(id)
    }, ids),
  timed: async (label, shown) => {
    // Timed in the page: nothing of the test's own is in it.
    await page.evaluate(
      ({ label, how }) => {
        const element = document.querySelector(`[aria-label="${label}"]`)
        if (element === null) throw new Error(`Nothing is named ${label}`)
        const read = () => (how === 'text' ? element.textContent : element.getAttribute('aria-pressed'))
        const before = read()
        const state = window as unknown as { pressedAt?: number; shownAt?: number }
        state.pressedAt = undefined
        state.shownAt = undefined
        const press = () => (state.pressedAt = performance.now())
        document.addEventListener('pointerup', press, { capture: true })
        const watch = new MutationObserver(() => {
          if (read() === before) return
          state.shownAt = performance.now()
          document.removeEventListener('pointerup', press, { capture: true })
          watch.disconnect()
        })
        watch.observe(element, { subtree: true, childList: true, characterData: true, attributes: true })
      },
      { label, how: shown },
    )
    return async () => {
      await expect.poll(() => page.evaluate(() => (window as unknown as { shownAt?: number }).shownAt)).toBeDefined()
      return page.evaluate(() => {
        const state = window as unknown as { pressedAt: number; shownAt: number }
        return Math.round(state.shownAt - state.pressedAt)
      })
    }
  },
  watch: async (label) => {
    await page.evaluate((label) => {
      const seen = ((window as unknown as { seen?: Record<string, boolean> }).seen ??= {})
      const shows = () => document.querySelector(`[aria-label="${label}"]`) !== null
      seen[label] = shows()
      new MutationObserver(() => {
        if (shows()) seen[label] = true
      }).observe(document.body, { childList: true, subtree: true })
    }, label)
    return () => page.evaluate((label) => (window as unknown as { seen: Record<string, boolean> }).seen[label] === true, label)
  },
  address: () => page.evaluate(() => location.hash),
  go: (address) => page.evaluate((address) => void (location.hash = address), address),
  memory: async () => {
    const devtools = await page.context().newCDPSession(page)
    await devtools.send('HeapProfiler.collectGarbage')
    const { usedSize } = await devtools.send('Runtime.getHeapUsage')
    const { nodes } = await devtools.send('Memory.getDOMCounters')
    return { heapMB: Math.round(usedSize / 1e5) / 10, nodes }
  },
  openApart: (id) => page.evaluate((id) => window.althar.workspaces!.openApart!(id), id).then(() => {}),
})

const attentionOf = (electronApp: ElectronApplication): Attention => ({
  catch: () =>
    electronApp.evaluate(({ app, Notification, powerMonitor, powerSaveBlocker }) => {
      const driven = (globalThis.driven ??= {})
      const shown: Array<Notified> = (driven.shown = [])
      driven.clicks = []
      const awake = (driven.awake = new Set<number>())
      // Wherever the tests run: not every desktop shows notifications or a count on its launcher.
      Notification.isSupported = () => true
      app.setBadgeCount = (count?: number) => {
        if (count !== undefined) driven.count = count
        return true
      }
      Notification.prototype.show = function (this: Electron.Notification) {
        shown.push({ title: this.title, body: this.body, silent: this.silent })
        driven.clicks?.push(() => this.emit('click'))
      }
      driven.onBattery = false
      powerMonitor.isOnBatteryPower = () => driven.onBattery === true
      let next = 1000
      powerSaveBlocker.start = (type) => {
        if (type !== 'prevent-app-suspension') throw new Error(`Held the wrong way: ${type}`)
        awake.add(next)
        return next++
      }
      powerSaveBlocker.stop = (id) => {
        awake.delete(id)
        return true
      }
    }),
  away: (is) =>
    electronApp.evaluate(({ app, BrowserWindow }, away) => {
      const driven = (globalThis.driven ??= {})
      driven.focused ??= BrowserWindow.getFocusedWindow.bind(BrowserWindow)
      BrowserWindow.getFocusedWindow = away ? () => null : driven.focused
      app.emit(away ? 'browser-window-blur' : 'browser-window-focus')
    }, is),
  notifications: () => electronApp.evaluate(() => globalThis.driven?.shown ?? []),
  click: (title) =>
    electronApp.evaluate((_electron, title) => {
      const { shown = [], clicks = [] } = globalThis.driven ?? {}
      const at = title === undefined ? shown.length - 1 : shown.findLastIndex((one) => one.title === title)
      const click = clicks[at]
      if (click === undefined) throw new Error('No such notification was shown')
      click()
    }, title),
  count: () => electronApp.evaluate(() => globalThis.driven?.count ?? null),
  holds: () => electronApp.evaluate(() => globalThis.driven?.awake?.size ?? 0),
  power: (source) =>
    electronApp.evaluate(({ powerMonitor }, onBattery) => {
      ;(globalThis.driven ??= {}).onBattery = onBattery
      powerMonitor.emit(onBattery ? 'on-battery' : 'on-ac')
    }, source === 'battery'),
})

const menuOf = (electronApp: ElectronApplication): AppMenu => ({
  labels: () => electronApp.evaluate(({ Menu }) => Menu.getApplicationMenu()?.items.map((item) => item.label) ?? []),
  bar: () => electronApp.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().some((window) => window.isMenuBarVisible())),
})

const trayOf = (electronApp: ElectronApplication): Tray => {
  const sheet = () => electronApp.windows().find((page) => page.url().includes('place=menu'))
  return {
    click: async () => {
      await electronApp.evaluate(() => globalThis.altharClickMark?.())
      await expect.poll(() => sheet() !== undefined).toBe(true)
      // Shown once drawn, as a click shows it.
      await expect
        .poll(() =>
          electronApp.evaluate(({ BrowserWindow }) =>
            BrowserWindow.getAllWindows().some((window) => window.webContents.getURL().includes('place=menu') && window.isVisible()),
          ),
        )
        .toBe(true)
      return windowOn(electronApp, sheet()!)
    },
    notch: async () => (await (await mainWindow(electronApp)).evaluate(() => window.althar.edge()))?.notch === true,
    island: async () => {
      const island = electronApp.windows().find((page) => page.url().includes('place=island'))
      return island === undefined ? undefined : windowOn(electronApp, island)
    },
  }
}

/** What each app drives, for the little a spec reads past the driver (internals.ts). */
export const ELECTRON = new WeakMap<App, { electronApp: ElectronApplication; page: Page; locate: (locator: Locator) => Loc }>()

/** Electron's app on `home`, launched as the specs launch it (support.ts, `launch`). */
export const launchElectron = async (home: string, env: Record<string, string>, options: LaunchOptions): Promise<App> => {
  // A page's camera is asked for by a switch of Chromium's (page.ts).
  const { link, scale, switches: asked = [], ...rest } = options as LaunchOptions & { readonly switches?: ReadonlyArray<string> }
  const switches = [
    ...asked,
    ...(link === undefined ? [] : [link]),
    ...(scale === undefined ? [] : [`--force-device-scale-factor=${scale}`]),
  ]
  const launched = await launch(home, env, { ...rest, switches })
  const { electronApp, child } = launched
  /** The page that draws its window: another once the window was closed and opened again. */
  let { page } = launched
  if (options.voice !== undefined)
    await page.evaluate(async (wav) => {
      const bytes = Uint8Array.from(atob(wav), (c) => c.charCodeAt(0))
      navigator.mediaDevices.getUserMedia = async () => {
        const context = new AudioContext()
        const source = context.createBufferSource()
        source.buffer = await context.decodeAudioData(bytes.buffer.slice(0))
        const out = context.createMediaStreamDestination()
        source.connect(out)
        source.start()
        return out.stream
      }
    }, readFileSync(options.voice).toString('base64'))
  const runtimePid = () =>
    electronApp.evaluate(
      ({ app }) => app.getAppMetrics().find((metric) => metric.type === 'Utility' && metric.name === 'Althar runtime')?.pid,
    )
  const crashRuntime = async () => {
    const killed = await runtimePid()
    if (killed === undefined) throw new Error('No runtime runs')
    await page.evaluate(() => Object.assign(window, { beforeCrash: true }))
    process.kill(killed, 'SIGKILL')
    await expect.poll(runtimePid).not.toBe(killed)
    await expect.poll(() => page.evaluate(() => 'beforeCrash' in window).catch(() => true)).toBe(false)
  }
  /** Whether what the file manager would show is kept: once a spec asks. */
  let catching = false
  const shownFiles = async () => {
    if (!catching) {
      catching = true
      await electronApp.evaluate(({ shell }) => {
        const shown: Array<string> = []
        Object.assign(globalThis, { shown })
        shell.showItemInFolder = (path) => void shown.push(path)
      })
    }
    return electronApp.evaluate(() => (globalThis as unknown as { shown: Array<string> }).shown)
  }
  /** The tray's sheet's page, if it is made. */
  const sheet = () => electronApp.windows().find((one) => one.url().includes('place=menu'))
  /** Whether main's notifications are kept rather than shown, as not every desktop shows them: once a spec asks. */
  let noting = false
  const saidInTray = async () => {
    if (!noting) {
      noting = true
      await electronApp.evaluate(({ Notification }) => {
        const said: Array<{ title: string; body: string }> = []
        Object.assign(globalThis, { said })
        Notification.isSupported = () => true
        Notification.prototype.show = function (this: Electron.Notification) {
          // It makes no sound: only what is said quietly is this.
          if (this.silent) said.push({ title: this.title, body: this.body })
        }
      })
    }
    return electronApp.evaluate(() => (globalThis as unknown as { said: Array<{ title: string; body: string }> }).said)
  }
  const running = () => child.exitCode === null && child.signalCode === null
  // Heard from the start, so it is said however soon the app goes.
  const exited = new Promise<void>((done) => (running() ? child.once('exit', () => done()) : done()))
  const tray = trayOf(electronApp)
  /** Althar's windows, by their names. */
  const windows = async () => {
    const pages = electronApp.windows().filter((one) => one.url().includes('/renderer/index.html'))
    return (await Promise.all(pages.map((one) => windowIdOf(electronApp, one)))).map(String).toSorted()
  }
  const canvas: Canvas = {
    shown: async () => {
      const view = await canvasView(electronApp)
      return view === null ? null : { address: view.address, profile: view.partition }
    },
    run: (script) => inCanvas(electronApp, script),
    reloadWith: (script) =>
      electronApp.evaluate(async ({ webContents }, source) => {
        const contents = webContents.getAllWebContents().find((one) => one.getURL().startsWith('althar-canvas://'))
        if (contents === undefined) throw new Error('No canvas view.')
        contents.debugger.attach('1.3')
        await contents.debugger.sendCommand('Page.enable')
        await contents.debugger.sendCommand('Page.addScriptToEvaluateOnNewDocument', { source })
        // Let go once the page has it: a view closed with its debugger on would keep it.
        contents.once('did-finish-load', () => contents.debugger.isAttached() && contents.debugger.detach())
        contents.reload()
      }, script),
    press: (at) => pressIn(electronApp, at),
    screenshot: ({ path }, of) => shoot(page, electronApp, of === undefined ? page : locatorOf(of), path),
  }
  const showing = async () => (await shownWindows(electronApp)).map(String).toSorted()
  const made: App = {
    kind: 'electron',
    window: windowOn(electronApp, page),
    canvas,
    opening: async (act) => {
      const [opened] = await Promise.all([electronApp.waitForEvent('window', { timeout: budget.medium }), act()])
      return windowOn(electronApp, opened)
    },
    // Quitting may end the app before the call that asked is answered.
    quit: () =>
      electronApp
        .evaluate(({ app }) => app.quit())
        .catch(() => undefined)
        .then(() => {}),
    quitAnyway: () => quitAnyway(electronApp, child),
    running,
    ended: () => exited,
    closeWindow: ({ reopening } = {}) =>
      reopening === undefined ? closeWindow(electronApp, page) : windowOn(electronApp, page).closeActivated(reopening),
    windowOpen: async () => (await windows()).length > 0,
    openFromTray: async () => {
      await (await tray.click()).getByRole('button', { name: 'Open Althar' }).click()
    },
    sheetMade: () => Promise.resolve(sheet() !== undefined),
    saidInTray,
    usingComputer: () => page.evaluate(async () => (await window.althar.computer!.states()).length),
    reopen: () => electronApp.evaluate(({ app }) => app.emit('activate')).then(() => {}),
    windowAgain: async () => {
      page = await mainWindow(electronApp)
      return windowOn(electronApp, page)
    },
    putAway: () =>
      electronApp.evaluate(({ BrowserWindow }) => {
        for (const window of BrowserWindow.getAllWindows()) window.hide()
      }),
    inFront: async () => (await showing()).length > 0,
    launchAgain: (link, more) =>
      new Promise((done, fail) => {
        // As the first was launched (support.ts, `launch`).
        const root = process.getuid?.() === 0 ? ['--no-sandbox'] : []
        const second = execFile(electronPath, [app, ...root, ...displaySwitches, ...(link === undefined ? [] : [link])], {
          env: { ...appEnv(home, env), ...more, ALTHAR_QUIET: '1' },
        })
        second.on('error', fail)
        second.on('exit', done)
      }),
    windows,
    showing,
    features: () =>
      page.evaluate(() => {
        const { features } = (window as unknown as { althar: { features: { now: () => { accounts: boolean }; set?: unknown } } }).althar
        return { ...features.now(), changes: features.set !== undefined }
      }),
    shownFiles,
    leaveError: (message) => page.evaluate((said) => queueMicrotask(() => void Promise.reject(new Error(said))), message),
    pressMenu: (id) =>
      electronApp
        .evaluate(({ Menu }, id) => {
          const menu = Menu.getApplicationMenu()
          const item =
            id === 'quit'
              ? menu?.items.flatMap((one) => one.submenu?.items ?? []).find((one) => one.role === 'quit')
              : menu?.getMenuItemById(id)
          if (!item) throw new Error(`The app menu has no ${id}.`)
          item.click()
        }, id)
        .then(() => {}),
    pasteFile: async (field, path) => {
      await electronApp.evaluate(
        async ({ clipboard, ClipboardItem }, [uri, name]) =>
          clipboard.write([new ClipboardItem({ 'text/uri-list': uri, 'text/plain': name })]),
        [pathToFileURL(path).href, basename(path)] as const,
      )
      await locatorOf(field).evaluate((element, name) => {
        const transfer = new DataTransfer()
        // As a file manager's copy may hand the page: a picture of the file, with nothing behind it.
        transfer.items.add(new File(['icon'], `${name}.png`, { type: 'image/png' }))
        element.dispatchEvent(new ClipboardEvent('paste', { clipboardData: transfer, bubbles: true, cancelable: true }))
      }, basename(path))
    },
    clipboardText: () => electronApp.evaluate(({ clipboard }) => clipboard.readText()),
    chooseFolder: (path) => chooseFolder(electronApp, path),
    saveInto: (into) =>
      electronApp.evaluate(({ dialog }, folder) => {
        const offered: Array<string> = []
        ;(globalThis as { offered?: Array<string> }).offered = offered
        dialog.showSaveDialog = (async (_window: unknown, options: Electron.SaveDialogOptions) => {
          offered.push(options.defaultPath ?? '')
          const name = (options.defaultPath ?? 'download').split(/[\\/]/).at(-1) ?? 'download'
          return { canceled: false, filePath: `${folder}/${name}` }
        }) as never
      }, into),
    savesOffered: () => electronApp.evaluate(() => (globalThis as { offered?: Array<string> }).offered ?? []),
    // As a second launch of Althar on it, whose arguments Windows and Linux hand to the one running.
    openLink: (link) => electronApp.evaluate(({ app }, argv) => void app.emit('second-instance', {}, argv, ''), ['althar', link]),
    catchOutside: () =>
      electronApp.evaluate(({ shell }) => {
        const outside: Array<string> = ((globalThis.driven ??= {}).outside = [])
        shell.openExternal = async (url) => void outside.push(url)
      }),
    outside: () => electronApp.evaluate(() => globalThis.driven?.outside?.splice(0) ?? []),
    catchButtons: () =>
      electronApp.evaluate(({ BrowserWindow }) => {
        const asked: Array<'minimize' | 'maximize' | 'unmaximize'> = ((globalThis.driven ??= {}).buttons = [])
        let maximized = false
        BrowserWindow.prototype.minimize = () => void asked.push('minimize')
        // The window told as the system would have it told, so what it draws follows.
        BrowserWindow.prototype.maximize = function () {
          maximized = true
          asked.push('maximize')
          this.webContents.send('althar:maximized', true)
        }
        BrowserWindow.prototype.unmaximize = function () {
          maximized = false
          asked.push('unmaximize')
          this.webContents.send('althar:maximized', false)
        }
        BrowserWindow.prototype.isMaximized = () => maximized
      }),
    buttons: () => electronApp.evaluate(() => globalThis.driven?.buttons ?? []),
    pressClose: () => pressClose(electronApp, page),
    attention: attentionOf(electronApp),
    menu: menuOf(electronApp),
    tray,
    runtimePid,
    crashRuntime,
    // As the main process reads it, which it tells the runtime, and as the window hears it.
    online: async (is) => {
      await electronApp.evaluate(({ net }, is) => {
        net.isOnline = () => is
      }, is)
      await electronApp.context().setOffline(!is)
    },
    dropConnection: () =>
      electronApp.evaluate(({ app }) => {
        // Each has a process of its own: the window's, and what hears the workspace for its notifications.
        const connections = app.getAppMetrics().filter((metric) => metric.name === 'Althar workspace connection')
        if (connections.length === 0) throw new Error('No dedicated workspace connection process')
        for (const { pid } of connections) process.kill(pid, 'SIGTERM')
      }),
    power: (phase) => electronApp.evaluate(({ powerMonitor }, phase) => void powerMonitor.emit(phase), phase),
    close: async () => {
      if (running()) await electronApp.close()
    },
  }
  ELECTRON.set(made, { electronApp, page, locate: loc })
  return made
}
