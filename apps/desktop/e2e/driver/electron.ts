import { execFile } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { basename, extname, join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { type ElectronApplication, expect, type Locator, type Page } from '@playwright/test'

import { canvasView, inCanvas, pressIn, shoot } from '../canvasViews'
import { appEnv, chooseFolder, closeWindow, displaySwitches, launch, mainWindow, quitAnyway, sizeWindow, still } from '../support'
import type { App, AriaAttribute, Canvas, Expectations, Expected, LaunchOptions, Loc, RoleOptions, Scope, TextOptions, Win } from './app'

/* The driver on Electron's app: Playwright, as the specs drive it without one (e2e/support.ts), each call passed on. */

const electronPath = createRequire(import.meta.url)('electron') as string
const app = join(import.meta.dirname, '..', '..')

type Checks = Pick<ReturnType<typeof expect<Locator>>, keyof Expectations>

const checks = (on: Checks): Expectations => ({
  toBeVisible: (options) => on.toBeVisible(options),
  toBeHidden: (options) => on.toBeHidden(options),
  toHaveCount: (count, options) => on.toHaveCount(count, options),
  toHaveText: (text, options) => on.toHaveText(text, options),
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
})

/** Kept with each of the driver's locators, for one that takes another (`or`, a filter's `has`). */
const LOCATORS = new WeakMap<Loc, Locator>()

const locatorOf = (other: Loc): Locator => {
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

const loc = (locator: Locator): Loc => {
  const made: Loc = {
    ...scope(locator),
    first: () => loc(locator.first()),
    inked: () => loc(locator.locator('span[style*="--syn-"]')),
    last: () => loc(locator.last()),
    nth: (index) => loc(locator.nth(index)),
    filter: ({ has, ...options }) => loc(locator.filter({ ...options, ...(has ? { has: locatorOf(has) } : {}) })),
    or: (other) => loc(locator.or(locatorOf(other))),
    click: (options) => locator.click(options),
    hover: () => locator.hover(),
    focus: () => locator.focus(),
    fill: (text) => locator.fill(text),
    press: (chord) => locator.press(chord),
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
    all: async () => (await locator.all()).map(loc),
    count: () => locator.count(),
    isChecked: () => locator.isChecked(),
    isVisible: () => locator.isVisible(),
    textContent: () => locator.textContent(),
    getAttribute: (name: AriaAttribute) => locator.getAttribute(name),
    screenshot: ({ path, animations }) => locator.screenshot({ path, scale: 'css', ...(animations ? { animations } : {}) }).then(() => {}),
    expected: expectations(locator),
  }
  LOCATORS.set(made, locator)
  return made
}

/** Althar's window as the driver has it: the page that draws it. */
const windowOn = (electronApp: ElectronApplication, page: Page): Win => ({
  ...scope(page),
  keyboard: { press: (chord) => page.keyboard.press(chord), type: (text) => page.keyboard.type(text) },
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
  still: () => still(page).then(() => {}),
  screenshot: (options) => page.screenshot({ ...options, scale: 'css' }).then(() => {}),
  kept: (key) => page.evaluate((key) => localStorage.getItem(key), key),
  keep: (key, value) => page.evaluate(([key, value]) => localStorage.setItem(key, value), [key, value] as const),
  reload: () => page.reload().then(() => {}),
})

/** What each app drives, for the little a spec reads past the driver (internals.ts). */
export const ELECTRON = new WeakMap<App, { electronApp: ElectronApplication; page: Page; locate: (locator: Locator) => Loc }>()

/** Electron's app on `home`, launched as the specs launch it (support.ts, `launch`). */
export const launchElectron = async (home: string, env: Record<string, string>, options: LaunchOptions): Promise<App> => {
  const { link, ...rest } = options
  const launched = await launch(home, env, { ...rest, ...(link === undefined ? {} : { switches: [link] }) })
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
      ({ app }) => app.getAppMetrics().find((metric) => metric.type === 'Utility' && metric.name === 'Althar runtime')?.pid ?? null,
    )
  const crashRuntime = async () => {
    const killed = await runtimePid()
    if (killed === null) throw new Error('No runtime runs')
    await page.evaluate(() => Object.assign(window, { beforeCrash: true }))
    await electronApp.evaluate((_electron, pid) => process.kill(pid, 'SIGKILL'), killed)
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
  const exited = new Promise<void>((done) => child.once('exit', () => done()))
  const closeReopening = async (phase: 'closing' | 'destroyed') => {
    const closed = page.waitForEvent('close')
    await electronApp.evaluate(({ app, BrowserWindow }, phase) => {
      const window = BrowserWindow.getAllWindows().find((window) => window.webContents.getURL().includes('/renderer/index.html'))
      if (window === undefined) throw new Error('The main window must be open before closing it.')
      // A Dock activation can arrive during native close, or after renderer destruction but before ownership cleanup.
      if (phase === 'closing') {
        window.once('close', () => app.emit('activate'))
        window.close()
      } else {
        window.prependOnceListener('closed', () => app.emit('activate'))
        window.destroy()
      }
    }, phase)
    await closed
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
  // Nothing goes to the person's real browser: what would is kept to look at.
  await electronApp.evaluate(({ shell }) => {
    const opened: Array<string> = []
    Object.assign(globalThis, { openedOutside: opened })
    shell.openExternal = async (url: string) => void opened.push(url)
  })
  const made: App = {
    kind: 'electron',
    window: windowOn(electronApp, page),
    canvas,
    outside: () => electronApp.evaluate(() => (globalThis as unknown as { openedOutside: Array<string> }).openedOutside),
    // Quitting may end the app before the call that asked is answered.
    quit: () =>
      electronApp
        .evaluate(({ app }) => app.quit())
        .catch(() => undefined)
        .then(() => {}),
    quitAnyway: () => quitAnyway(electronApp, child),
    running,
    ended: () => exited,
    closeWindow: ({ reopening } = {}) => (reopening === undefined ? closeWindow(electronApp, page) : closeReopening(reopening)),
    windowOpen: async () => !page.isClosed(),
    openFromTray: async () => {
      await electronApp.evaluate(() => (globalThis as { altharClickMark?: () => void }).altharClickMark?.())
      // Shown once drawn, as a click shows it.
      await expect
        .poll(() =>
          electronApp.evaluate(({ BrowserWindow }) =>
            BrowserWindow.getAllWindows().some((window) => window.webContents.getURL().includes('place=menu') && window.isVisible()),
          ),
        )
        .toBe(true)
      await sheet()!.getByRole('button', { name: 'Open Althar' }).click()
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
    inFront: () =>
      electronApp.evaluate(({ BrowserWindow }) =>
        BrowserWindow.getAllWindows().some((window) => window.webContents.getURL().endsWith('/renderer/index.html') && window.isVisible()),
      ),
    launchAgain: () =>
      new Promise((done, fail) => {
        // As the first was launched (support.ts, `launch`).
        const root = process.getuid?.() === 0 ? ['--no-sandbox'] : []
        const second = execFile(electronPath, [app, ...root, ...displaySwitches], { env: { ...appEnv(home, env), ALTHAR_QUIET: '1' } })
        second.on('error', fail)
        second.on('exit', done)
      }),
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
    crashRuntime,
    close: () => electronApp.close(),
  }
  ELECTRON.set(made, { electronApp, page, locate: loc })
  return made
}
