import { execFileSync } from 'node:child_process'
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { App, Loc, Scope } from './app'
import { expect } from './driver'
import { ELECTRON } from './electron'

/*
 * What a few specs read past what a person sees: Electron's through its main process and page, the native app's off the
 * pixels of a shot, where it has a counterpart at all.
 */

const electronOf = (app: App) => {
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  return found
}

/** The colour of the native window's bottom left pixel, which is bare paper, as `#RRGGBB`. */
const nativePaper = async (app: App): Promise<string> => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-paper-'))
  const path = join(folder, 'shot.png')
  try {
    await app.window.screenshot({ path })
    const hex = execFileSync('convert', [path, '-gravity', 'SouthWest', '-crop', '1x1+2+2', '-format', '%[hex:p{0,0}]', 'info:'], {
      encoding: 'utf8',
    })
    return `#${hex.trim().slice(0, 6).toUpperCase()}`
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
}

/** The window's own paper, under what it draws: Electron's windows' background colours, the native window's pixel. */
export const paper = async (app: App): Promise<ReadonlyArray<string>> =>
  app.kind === 'native'
    ? [await nativePaper(app)]
    : electronOf(app).electronApp.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((one) => one.getBackgroundColor()))

/** The page's own background, as CSS says it; the native app has the one surface, so its pixel. */
export const pageColour = async (app: App): Promise<string> => {
  if (app.kind === 'electron') return electronOf(app).page.evaluate(() => getComputedStyle(document.body).backgroundColor)
  const hex = await nativePaper(app)
  return `rgb(${[1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16)).join(', ')})`
}

/** What the system's own chrome is told to be; the native app draws all of its own, so the theme it shows. */
export const chromeTheme = (app: App): Promise<string> =>
  app.kind === 'native' ? app.window.appearance() : electronOf(app).electronApp.evaluate(({ nativeTheme }) => nativeTheme.themeSource)

/**
 * Whether the system is dark, the app as the system is. The native app says nothing of it: a Mac's is asked of the
 * system, and elsewhere the specs' display has none to ask, which is light.
 */
export const systemDark = async (app: App): Promise<boolean> => {
  if (app.kind === 'electron') return electronOf(app).electronApp.evaluate(({ nativeTheme }) => nativeTheme.shouldUseDarkColors)
  if (process.platform !== 'darwin') return false
  try {
    return execFileSync('defaults', ['read', '-g', 'AppleInterfaceStyle'], { encoding: 'utf8' }).trim() === 'Dark'
  } catch {
    // Unset where the system is light.
    return false
  }
}

/** The settings row lit for having been sent to it. The native window draws no such glow, so it finds none. */
export const litRow = (app: App): Loc => {
  if (app.kind === 'native') return app.window.getByRole('listitem', { name: 'lit' })
  const { page, locate } = electronOf(app)
  return locate(page.locator('[class*="glow"]'))
}

/**
 * Watches the window's calls of `tag`, from before they are made; what it returns waits until `count` of them were
 * answered well. The native app's calls aren't seen from outside it: what a spec reads after its reload, which starts
 * the app again, is what shows there that they were kept.
 */
export const answered = async (app: App, tag: string, count: number): Promise<() => Promise<void>> => {
  if (app.kind === 'native') return async () => {}
  const { page } = electronOf(app)
  // Observe completion without reading the profile database, which the runtime holds exclusively.
  await page.evaluate(
    ([tag, count]) => {
      const state = window as unknown as { kept: number }
      state.kept = 0
      const pending = new Set<string>()
      const watched = new WeakSet<MessagePort>()
      const packets = (value: unknown): Record<string, unknown>[] =>
        Array.isArray(value)
          ? value.flatMap(packets)
          : typeof value === 'object' && value !== null
            ? [value as Record<string, unknown>]
            : []
      // oxlint-disable-next-line typescript/unbound-method -- applied to the port it was called on
      const post = MessagePort.prototype.postMessage
      MessagePort.prototype.postMessage = function (this: MessagePort, ...args: Parameters<MessagePort['postMessage']>) {
        for (const packet of packets(args[0])) {
          if (packet._tag !== 'Request' || packet.tag !== tag) continue
          pending.add(String(packet.id))
          if (watched.has(this)) continue
          watched.add(this)
          const heard = (event: MessageEvent<unknown>) => {
            for (const reply of packets(event.data)) {
              if (reply._tag !== 'Exit' || !pending.delete(String(reply.requestId))) continue
              if ((reply.exit as { _tag?: string } | undefined)?._tag === 'Success') state.kept += 1
              if (state.kept === count) {
                MessagePort.prototype.postMessage = post
                this.removeEventListener('message', heard)
              }
            }
          }
          this.addEventListener('message', heard)
        }
        post.apply(this, args)
      } as MessagePort['postMessage']
    },
    [tag, count] as const,
  )
  return () => expect.poll(() => page.evaluate(() => (window as unknown as { kept: number }).kept)).toBe(count)
}

/** What a page's scripts threw and nothing caught, as they come. The native app has no page: a panic ends it. */
export const pageErrors = (app: App): ReadonlyArray<string> => {
  const errors: Array<string> = []
  if (app.kind === 'electron') electronOf(app).page.on('pageerror', (error) => errors.push(error.message))
  return errors
}

/** That the finder's chip, naming `title`, shows. */
export const chipShown = async (app: App, title: string): Promise<void> => {
  if (app.kind === 'native') return expect(app.window.getByRole('dialog', { name: 'Search' }).getByText(title).first()).toBeVisible()
  const chip = electronOf(app).page.getByRole('dialog', { name: 'Search' }).locator('[data-chip]')
  expect(await chip.evaluate((el) => getComputedStyle(el).visibility)).toBe('visible')
}
/**
 * The first round of the conversation that says something, as search finds it by what it says. `read` keeps its last
 * paragraph: the web's from the page, however hidden, and the native app's while the conversation is on show, since
 * its tree has only what is drawn. `focused` is that the keys are on the round that holds `sentence`; the web's by the
 * ids it names too, which the native app says nothing of.
 */
export const leadRound = (app: App) => {
  if (app.kind === 'native') {
    const rounds = app.window
      .getByRole('article', { name: 'Coordinator' })
      .filter({ has: app.window.getByRole('button', { name: 'Copy' }) })
    let said = ''
    return {
      read: async () => {
        await expect(rounds.first()).toBeAttached()
        // Its one paragraph, between how long it worked and Copy.
        said = /Worked for \S+\s+(.*?)\s*Copy$/.exec((await rounds.first().textContent()) ?? '')?.[1] ?? ''
      },
      lastSaid: async () => {
        expect(said).not.toBe('')
        return said
      },
      focused: (sentence: string) => expect(rounds.filter({ hasText: sentence })).toBeFocused(),
    }
  }
  const { page } = electronOf(app)
  const round = page.locator('article[data-items]:not([data-items=""])').first()
  return {
    read: async () => {},
    lastSaid: async () => {
      await expect(electronOf(app).locate(round)).toBeAttached()
      return round.locator('p').last().innerText()
    },
    focused: async (sentence: string) => {
      const focused = page.locator('article[data-items]:focus')
      const found = electronOf(app).locate(focused)
      await expect(found).toHaveCount(1)
      await expect(found).toContainText(sentence)
      expect((await focused.getAttribute('data-items'))!.length).toBeGreaterThan(0)
    },
  }
}

/**
 * Crashes the native app as a real fault does (SIGSEGV), and waits until it is gone. Its one process is found by the
 * home it was launched with, which only Linux's `/proc` says.
 */
export const crashNative = async (home: string): Promise<void> => {
  if (process.platform !== 'linux') throw new Error('The native app’s process is found through /proc, which this system has not')
  const running = () =>
    readdirSync('/proc').filter((pid) => {
      if (!/^\d+$/.test(pid)) return false
      try {
        return (
          readFileSync(`/proc/${pid}/comm`, 'utf8').startsWith('althar-native') &&
          readFileSync(`/proc/${pid}/environ`, 'utf8').split('\0').includes(`HOME=${home}`)
        )
      } catch {
        // Gone, or another user's.
        return false
      }
    })
  const [pid, ...others] = running()
  if (pid === undefined || others.length > 0) throw new Error(`Not the one native app on ${home}`)
  // A fault happens again as its handler returns, and the next one ends it; a signal sent doesn't, so it is sent again
  // until the app is gone.
  await expect
    .poll(() => {
      const left = running()
      for (const one of left) process.kill(Number(one), 'SIGSEGV')
      return left
    })
    .toEqual([])
}

/**
 * What main puts on the Dock from here, as the PNG it is given, and an icon's own picture as main reads it from
 * `path`. The native app says neither yet: it needs a test hook of its own.
 */
export const watchDock = async (app: App) => {
  if (app.kind === 'native') throw new Error('The native app says nothing of its Dock: the driver needs a hook for what it last put there')
  const { electronApp } = electronOf(app)
  await electronApp.evaluate(({ app }) => {
    const dock = app.dock
    if (dock === undefined) throw new Error('No Dock')
    const shown: Array<string> = []
    Object.assign(globalThis, { dockShown: shown })
    const setIcon = dock.setIcon.bind(dock)
    dock.setIcon = (picture) => {
      shown.push(typeof picture === 'string' ? picture : picture.toPNG().toString('base64'))
      setIcon(picture)
    }
  })
  return {
    last: () => electronApp.evaluate(() => (globalThis as unknown as { dockShown: Array<string> }).dockShown.at(-1) ?? null),
    pictureOf: (path: string) =>
      electronApp.evaluate(({ nativeImage }, path) => nativeImage.createFromPath(path).toPNG().toString('base64'), path),
  }
}

/** Sets the window's clock to `time`, for what it reads after its next reload. The native app's can't be set yet. */
export const setClock = async (app: App, time: Date): Promise<void> => {
  if (app.kind === 'native') throw new Error('The native app’s clock can’t be set: the driver needs a hook for it')
  await electronOf(app).page.clock.install({ time })
}

/** Shoots the icon picker with the Dock it shows the chosen icon in; the native app's shot is of the window. */
export const shootPickerRow = async (app: App, path: string): Promise<void> => {
  if (app.kind === 'native') return app.window.screenshot({ path, animations: 'disabled' })
  const { page } = electronOf(app)
  await page
    .getByRole('main')
    .locator('div')
    .filter({ has: page.getByRole('radiogroup', { name: 'App icon' }) })
    .filter({ has: page.locator('[aria-hidden="true"] img') })
    .last()
    .screenshot({ path, scale: 'css', animations: 'disabled' })
}

/**
 * Nothing of the welcome's card is drawn outside it, or outside what holds it: no scene, row or mark hangs past an edge.
 * The web's of every element; the native app's of what its tree says is in the card, across it alone, since the tree says
 * where a part is and not what a list that scrolls down cuts of it.
 */
export const fitsItsCard = async (app: App): Promise<void> => {
  if (app.kind === 'native') {
    const { window } = app
    const card = window
      .getByRole('region')
      .filter({ has: window.getByRole('heading', { level: 1 }) })
      .first()
    const box = await card.boundingBox()
    if (box === null) throw new Error('There is no card')
    const past: Array<string> = []
    for (const role of ['heading', 'button', 'img', 'listitem', 'checkbox', 'switch', 'textbox', 'searchbox'] as const)
      for (const part of await card.getByRole(role).all()) {
        const at = await part.boundingBox()
        if (at !== null && at.width > 0 && (at.x < box.x - 0.5 || at.x + at.width > box.x + box.width + 0.5))
          past.push(`${role} ${(await part.textContent()) ?? ''} ${JSON.stringify({ at, box })}`)
      }
    return expect(past).toEqual([])
  }
  const { page } = electronOf(app)
  expect(
    await page.evaluate(() => {
      const card = document.querySelector('h1')?.closest('section')
      if (!card) return ['no card']
      const box = card.getBoundingClientRect()
      const out: string[] = []
      for (const el of Array.from(card.querySelectorAll<HTMLElement>('*'))) {
        const r = el.getBoundingClientRect()
        const style = getComputedStyle(el)
        // Screen-reader-only labels have a 1px layout box but clip all their ink.
        if (r.width === 0 || r.height === 0 || style.visibility === 'hidden' || style.clip === 'rect(0px, 0px, 0px, 0px)') continue
        // What a scroller or the scene's frame clips is inside: only what would show past the card counts.
        const shown = { left: r.left, right: r.right, top: r.top, bottom: r.bottom }
        for (let up = el.parentElement; up && up !== card; up = up.parentElement)
          if (getComputedStyle(up).overflow !== 'visible') {
            const clip = up.getBoundingClientRect()
            shown.left = Math.max(shown.left, clip.left)
            shown.right = Math.min(shown.right, clip.right)
            shown.top = Math.max(shown.top, clip.top)
            shown.bottom = Math.min(shown.bottom, clip.bottom)
          }
        if (shown.right <= shown.left || shown.bottom <= shown.top) continue
        if (shown.left < box.left - 0.5 || shown.right > box.right + 0.5 || shown.top < box.top - 0.5 || shown.bottom > box.bottom + 0.5)
          out.push(
            `${el.tagName.toLowerCase()}.${el.className}: ${el.textContent?.slice(0, 60)} ${JSON.stringify({ shown, box: box.toJSON() })}`,
          )
      }
      return out
    }),
  ).toEqual([])
}

/** What a terminal in `within` has the keys by: the web's hidden field over its canvas, the native app's terminal itself. */
export const terminalKeys = (app: App, within: Scope): Loc =>
  app.kind === 'native' ? within.getByLabel('Terminal', { exact: true }) : within.getByRole('textbox', { name: 'Terminal input' })
