import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { PageCall, PageDone } from '@althar/runtime/pageBridge'
import { budget } from '@althar/testing/budget'
import sharp from 'sharp'

import type { App, Box, LaunchOptions, Loc, Win } from './app'
import { appKind, expect, launch } from './driver'
import { ELECTRON } from './electron'
import { NAMED, NATIVE, PROCESS, X_WINDOW } from './native'

/*
 * The web page beside a conversation, or in its tab, from the inside: what a script comes to in it, the person's pointer
 * and keys in it, where it is drawn, and a lead's calls on it. Electron draws it in a view of its own over the window's
 * page; the native app in its web helper, painted into the window. One spec drives either.
 */

export interface Inside {
  /** Where it is drawn in the window; null where it isn't, as behind another face or with none open. */
  drawn(): Promise<Box | null>
  /** Whether its drawing covers `part`, which the window shows over it. */
  covers(part: Loc): Promise<boolean>
  /** Whose page it is: `task_<id>` or `proj_<id>`. */
  owner(): Promise<string>
  /** What a script comes to in its own world, run as its own scripts are. */
  run<T>(script: string): Promise<T>
  /** Presses the first element `selector` finds in it, as the person's pointer does: moved over it, then pressed. */
  press(selector: string): Promise<void>
  /** Presses a key or a chord with the page having the keys. */
  key(chord: string): Promise<void>
  /** Whether the page has the keys, since one was last pressed in it. */
  hasKeys(): Promise<boolean>
  /** A picture of the window, or a part of it, as the person sees it, with the page where it shows. */
  screenshot(path: string, of?: Loc): Promise<void>
  /** A picture of the page alone as it shows, a PNG at a pixel to each of the window's. */
  picture(): Promise<Buffer>
  /** What went to the person's own browser. Nothing really does. */
  outside(): Promise<ReadonlyArray<string>>
  /** Asks the page what a lead's tool would, as the runtime does. */
  drive(owner: string, call: PageCall): Promise<PageDone>
  /** Holds the text a lead types next, as if the page were slow to take it. */
  holdText(): Promise<HeldText>
  /** The window made again from what it kept, the app, its runs and its pages as they were (a renderer's reload); what drives it since. */
  windowAgain(): Promise<Win>
}

export interface HeldText {
  /** Whether a text is held. */
  held(): Promise<boolean>
  /** Lets it go unsent: the person was there first. */
  letGo(): Promise<void>
}

interface PageOptions extends LaunchOptions {
  /** A camera there on any machine: a page asking for one is asked about, rather than told there is none. */
  readonly camera?: boolean
}

/** Launches the app on `home` as every spec does, with what a page needs, and gives its page's inside with it. */
export const launchWithPage = async (home: string, options: PageOptions = {}): Promise<{ app: App; inside: Inside }> => {
  const { camera = false, ...rest } = options
  if (appKind() === 'native') return nativeInside(home, camera, rest)
  const app = await launch(home, {}, { ...rest, ...(camera ? { switches: ['--use-fake-device-for-media-stream'] } : {}) } as LaunchOptions)
  return { app, inside: await electronInside(app) }
}

/** How far apart two pictures are: the share of pixels that differ by more than a little in any channel. Their sizes are the same. */
export const apart = async (one: Buffer, other: Buffer): Promise<number> => {
  const read = (png: Buffer) => sharp(png).removeAlpha().raw().toBuffer({ resolveWithObject: true })
  const [a, b] = await Promise.all([read(one), read(other)])
  if (a.info.width !== b.info.width || a.info.height !== b.info.height)
    throw new Error(`One picture is ${a.info.width}×${a.info.height}, the other ${b.info.width}×${b.info.height}`)
  let differ = 0
  for (let at = 0; at < a.data.length; at += 3)
    if ([0, 1, 2].some((channel) => Math.abs(a.data[at + channel]! - b.data[at + channel]!) > 24)) differ += 1
  return differ / (a.data.length / 3)
}

/** The middle of the first element a selector finds, in the page's own pixels, and how wide the page is laid out. */
const middleOf = (selector: string) =>
  `(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, wide: innerWidth } })()`

type At = { readonly x: number; readonly y: number; readonly wide: number }

/** Whether the panel a page is drawn in shows in the window. */
const panelOf = (window: Win) => window.getByRole('complementary', { name: 'Page' })

const nativeInside = async (home: string, camera: boolean, options: LaunchOptions) => {
  // Closing its window leaves Althar working, as a person who keeps it so has it: `windowAgain` closes one for another.
  const kept = join(home, 'profile', 'desktop.json')
  mkdirSync(join(home, 'profile'), { recursive: true })
  if (!existsSync(kept)) writeFileSync(kept, JSON.stringify({ keepWorkingOnClose: true }))
  const folder = mkdtempSync(join(tmpdir(), 'althar-page-'))
  const app = await launch(home, { ALTHAR_QUIT_WITHOUT_ASKING: '0', ...(camera ? { ALTHAR_WEB_FAKE_MEDIA: '1' } : {}) }, options)
  // Nothing goes to the person's real browser: what would is kept to look at.
  await app.catchOutside()
  const opened: Array<string> = []
  const asks = NATIVE.get(app)
  if (asks === undefined) throw new Error('Not a native app of the driver')
  const { window } = app
  type Shown = { readonly owner: string; readonly bounds: Box | null; readonly focused: boolean } | null
  const shown = async () => (await asks('inside shown')).page as Shown
  // A page's bar shows as it is opened, the page itself once it is made: what is run waits for it, as a page's own script does.
  const run = async <T>(script: string) => {
    await expect.poll(async () => (await shown()) !== null, { message: 'No page on show' }).toBe(true)
    return (await asks(`inside eval ${JSON.stringify(script)}`)).value as T
  }
  const drawn = async () => ((await panelOf(window).count()) === 0 ? null : ((await shown())?.bounds ?? null))
  const place = async () => {
    const box = await drawn()
    if (box === null) throw new Error('No page on show')
    return box
  }
  const inside: Inside = {
    drawn,
    // The window paints it with the rest of itself, and what opens over it after it.
    covers: () => Promise.resolve(false),
    owner: async () => (await shown())?.owner ?? '',
    run,
    press: async (selector) => {
      const [box, at] = [await place(), await run<At>(middleOf(selector))]
      const scale = box.width / at.wide
      await window.mouse.move(box.x + at.x * scale, box.y + at.y * scale)
      await window.mouse.click(box.x + at.x * scale, box.y + at.y * scale)
    },
    key: async (chord) => {
      await asks('inside focus')
      await window.keyboard.press(chord)
    },
    hasKeys: async () => (await shown())?.focused === true,
    screenshot: (path, of) => (of ?? window).screenshot({ path }),
    picture: async () => {
      const path = join(folder, 'page.png')
      const box = await place()
      await window.screenshot({ path, clip: box })
      const picture = readFileSync(path)
      const { width } = await sharp(picture).metadata()
      return width === box.width ? picture : sharp(picture).resize({ width: box.width }).png().toBuffer()
    },
    outside: async () => {
      opened.push(...(await app.outside()))
      return opened
    },
    // Started, then asked after: the driver answers one thing at a time, and a call may wait on what the spec does next.
    drive: async (owner, call) => {
      const { number } = await asks(`inside drive ${owner} ${JSON.stringify(call)}`)
      let done: PageDone | null = null
      await expect
        .poll(
          async () => {
            done ??= (await asks(`inside driven ${String(number)}`)).done as PageDone | null
            return done !== null
          },
          { timeout: budget.medium },
        )
        .toBe(true)
      return done!
    },
    holdText: async () => {
      await asks('inside hold')
      return {
        held: async () => (await asks('inside held')).held === true,
        letGo: async () => void (await asks('inside go')),
      }
    },
    windowAgain: async () => {
      // Back where it was, at its size, as a page's reload comes back to its own address.
      const [{ asked }, { width, height }] = [await asks('state'), await asks('window')]
      await app.closeWindow({ reopening: 'destroyed' })
      // The one opened in its place is the same to a spec, and the parts it holds are found there, as in a page's reload.
      const [named, again] = [NAMED.get(window), NAMED.get(await app.windowAgain())]
      if (named === undefined || again === undefined) throw new Error('Not a window of the native driver')
      named.name = again.name
      await window.setSize(Number(width), Number(height))
      await asks(`inside at ${String(asked)}`)
      await window.still()
      return window
    },
  }
  const cleared: App = { ...app, close: () => app.close().finally(() => rmSync(folder, { recursive: true, force: true })) }
  // The same app to all that asks it by itself.
  NATIVE.set(cleared, asks)
  const onX = X_WINDOW.get(app)
  if (onX !== undefined) X_WINDOW.set(cleared, onX)
  const process = PROCESS.get(app)
  if (process !== undefined) PROCESS.set(cleared, process)
  return { app: cleared, inside }
}

const electronInside = async (app: App): Promise<Inside> => {
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  const { electronApp, page } = found
  await electronApp.evaluate(({ shell, webContents, BrowserWindow }) => {
    const opened: Array<string> = []
    shell.openExternal = async (url: string) => void opened.push(url)
    const main = () => BrowserWindow.getAllWindows().find((one) => one.webContents.getURL().includes('/renderer/index.html'))
    const views = () => (main()?.contentView.children ?? []).filter((one): one is Electron.WebContentsView => 'webContents' in one)
    Object.assign(globalThis, {
      inside: {
        opened,
        /** The page's view, while the window draws it. */
        view: () => views().find((one) => one.getVisible()),
        /** The page itself, drawn or not. */
        contents: () => {
          const contents =
            views()[0]?.webContents ??
            webContents.getAllWebContents().find((one) => /(task|project)-/.test(one.session.storagePath?.split(/[\\/]/).at(-1) ?? ''))
          if (contents === undefined) throw new Error('No page beside the conversation.')
          return contents
        },
        main,
      },
    })
  })
  type Kept = {
    inside: {
      opened: Array<string>
      view(): Electron.WebContentsView | undefined
      contents(): Electron.WebContents
      main(): Electron.BrowserWindow | undefined
      /** Whether the page was given the keys, and the window hasn't taken them since. */
      keys?: boolean
      letGo?: () => void
      held?: boolean
    }
  }
  const drawn = () => electronApp.evaluate(() => (globalThis as unknown as Kept).inside.view()?.getBounds() ?? null)
  const run = <T>(script: string) =>
    electronApp.evaluate(
      async (_, code) => (await (globalThis as unknown as Kept).inside.contents().executeJavaScript(code, true)) as unknown,
      script,
    ) as Promise<T>
  const picture = async () => {
    const png = await electronApp.evaluate(async () => {
      const view = (globalThis as unknown as Kept).inside.view()
      if (view === undefined) return null
      const { width } = view.getBounds()
      const taken = await view.webContents.capturePage()
      return (taken.getSize().width > width ? taken.resize({ width }) : taken).toPNG().toString('base64')
    })
    if (png === null) throw new Error('No page on show')
    return Buffer.from(png, 'base64')
  }
  return {
    drawn,
    covers: async (part) => {
      const [view, box] = [await drawn(), await part.boundingBox()]
      if (view === null || box === null) return false
      return view.x < box.x + box.width && box.x < view.x + view.width && view.y < box.y + box.height && box.y < view.y + view.height
    },
    owner: () =>
      electronApp.evaluate(() => {
        const { storagePath } = (globalThis as unknown as Kept).inside.contents().session
        const [, kind, id] = /(task|project)-([0-9a-f]{32})/.exec(storagePath ?? '') ?? []
        return `${kind === 'project' ? 'proj' : kind}_${id}`
      }),
    run,
    press: async (selector) => {
      const at = await run<At>(middleOf(selector))
      await electronApp.evaluate(
        (_, { x, y }) => {
          const contents = (globalThis as unknown as Kept).inside.contents()
          contents.sendInputEvent({ type: 'mouseMove', x, y })
          contents.sendInputEvent({ type: 'mouseDown', x, y, button: 'left', clickCount: 1 })
          contents.sendInputEvent({ type: 'mouseUp', x, y, button: 'left', clickCount: 1 })
        },
        { x: Math.round(at.x), y: Math.round(at.y) },
      )
    },
    key: (chord) =>
      electronApp.evaluate((_, chord) => {
        const { inside } = globalThis as unknown as Kept
        // The window under test is never the system's active one, so which contents has the keys can't be read from it.
        if (inside.keys === undefined) {
          const main = inside.main()!.webContents
          const focus = main.focus.bind(main)
          main.focus = () => {
            inside.keys = false
            focus()
          }
        }
        inside.keys = true
        const parts = chord.split('+')
        // Electron names the arrows without Arrow.
        const keyCode = parts.at(-1)!.replace(/^Arrow/, '')
        const mod = process.platform === 'darwin' ? 'meta' : 'control'
        const modifiers = parts.slice(0, -1).map((one) => (one === 'ControlOrMeta' ? mod : one.toLowerCase())) as Array<
          'meta' | 'control' | 'shift' | 'alt'
        >
        const contents = inside.contents()
        contents.sendInputEvent({ type: 'keyDown', keyCode, modifiers })
        if (modifiers.length === 0 && keyCode.length === 1) contents.sendInputEvent({ type: 'char', keyCode })
        contents.sendInputEvent({ type: 'keyUp', keyCode, modifiers })
      }, chord),
    hasKeys: () => electronApp.evaluate(() => (globalThis as unknown as Kept).inside.keys === true),
    // The window's own screenshot leaves the page's view out, so its picture is laid where it is first, inside the app's
    // root, where nothing watches for what opens over the page.
    screenshot: async (path, of) => {
      const at = await drawn()
      if (at !== null)
        await page.evaluate(
          ({ at, png }) => {
            const picture = document.createElement('img')
            picture.src = `data:image/png;base64,${png}`
            picture.dataset.drawn = ''
            Object.assign(picture.style, {
              position: 'fixed',
              left: `${at.x}px`,
              top: `${at.y}px`,
              width: `${at.width}px`,
              height: `${at.height}px`,
              pointerEvents: 'none',
              zIndex: '2147483647',
            })
            document.getElementById('root')?.append(picture)
          },
          { at, png: (await picture()).toString('base64') },
        )
      await page.waitForFunction(() => [...document.querySelectorAll<HTMLImageElement>('img[data-drawn]')].every((one) => one.complete))
      await (of ?? app.window).screenshot({ path })
      await page.evaluate(() => {
        for (const one of document.querySelectorAll('img[data-drawn]')) one.remove()
      })
    },
    picture,
    outside: () => electronApp.evaluate(() => (globalThis as unknown as Kept).inside.opened),
    drive: (owner, call) =>
      electronApp.evaluate(
        (_, { owner, call }) =>
          (globalThis as unknown as { drivePage: (owner: string, call: unknown) => Promise<PageDone> }).drivePage(owner, call),
        { owner, call },
      ),
    holdText: async () => {
      await electronApp.evaluate(() => {
        const { inside } = globalThis as unknown as Kept
        const going = new Promise<void>((resolve) => (inside.letGo = resolve))
        const { debugger: tools } = inside.contents()
        const original = tools.sendCommand.bind(tools)
        tools.sendCommand = async (method: string, params?: Record<string, unknown>) => {
          if (method !== 'Input.insertText') return original(method, params)
          inside.held = true
          await going
          // The person typed first: the lead's text isn't sent at all.
          return {}
        }
      })
      return {
        held: () => electronApp.evaluate(() => (globalThis as unknown as Kept).inside.held === true),
        letGo: () => electronApp.evaluate(() => (globalThis as unknown as Kept).inside.letGo?.()),
      }
    },
    windowAgain: async () => {
      // A mark left on its document goes with it.
      await page.evaluate(() => Object.assign(window, { beforeReload: true }))
      await electronApp.evaluate(() => (globalThis as unknown as Kept).inside.main()?.webContents.reload())
      // Asked mid-reload, the document has no context to answer from: still reloading.
      await expect.poll(() => page.evaluate(() => 'beforeReload' in window).catch(() => true)).toBe(false)
      return app.window
    },
  }
}
