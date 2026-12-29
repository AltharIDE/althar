import { join } from 'node:path'

import { app, BrowserWindow, Menu, nativeImage, nativeTheme, type Rectangle, screen, Tray } from 'electron'

import { openFromEdge } from '../windows/bringForward'
import { darkPanel, followDesktopScheme, readSystemUsesLightTheme, type Scheme } from '../windows/colorScheme'
import { RAISED } from '../windows/windowOptions'
import {
  DEFAULT_EDGE,
  type EdgePlace,
  edgeIn,
  findNotch,
  findTray,
  isEdgePlace,
  markFile,
  type Notch,
  pointerOn,
  readEdge,
  sheetBounds,
  trayItems,
  writeEdge,
} from './edge'
import { answer, hear, tell } from '../ipc/ipc'

/*
 * The edge of the screen, drawn (edge.ts holds the choice and finds the
 * notch). The island is a panel round the notch: it never takes focus from
 * what you type in, shows on every Space and over full-screen apps, and lets
 * clicks through wherever it draws nothing, until the pointer is on it. It
 * sits over the menu bar's own items, which is above where macOS tells a
 * window of an app in the background that the pointer came in, so this
 * process watches the pointer itself (`POINTER`) and tells the page. The
 * menu bar's is Althar's mark, which drops a sheet under it; the mark gets a
 * dot while something waits on you. Both are for while you work in another
 * app: while one of Althar's windows has focus, on any screen, the island
 * hides and, on a Mac, the mark leaves the menu bar. Each page is
 * renderer/edge.html, with a port to the runtime like the window's, so it
 * reads and answers for itself.
 */

/** What the edge needs from the rest of the main process. */
export interface EdgeHost {
  /** The profile its choice is kept in. */
  readonly profile: () => string
  /** Gives a page a port to the runtime, once each time it loads. */
  readonly connect: (window: BrowserWindow) => void
  readonly preload: string
  /** renderer/edge.html. */
  readonly page: string
  /** Brings Althar's window forward: the tray's menu, off a Mac, opens it. */
  readonly open: () => void
  /** Quits Althar. */
  readonly quit: () => void
  /** resources/tray, the menu bar's pictures. */
  readonly pictures: string
  /** The end-to-end tests' quiet run (main/main.ts): the island is drawn clear and never takes the pointer. */
  readonly quiet?: boolean
  /**
   * Chromium draws on no display (`--ozone-platform=headless`, the end-to-end tests' run on Linux without Xvfb): no mark
   * goes in a tray, which there would fall back to GTK's, and GTK aborts the app without a display; the tests' own click
   * makes the sheet (`altharClickMark`).
   */
  readonly headless?: boolean
}

/**
 * The end-to-end tests' stand-in for a desktop's tray, so a spec doesn't hang on the computer it runs on: ALTHAR_FAKE_TRAY=1 for
 * one, 0 for none (e2e/support.ts); unset, the system is asked. Packaged builds leave this out.
 */
const trayHook = __ALTHAR_TEST_HOOKS__ ? process.env.ALTHAR_FAKE_TRAY : undefined
const fakeTray = trayHook === '1' ? true : trayHook === '0' ? false : undefined

/** The island's window: room for it open, and for a call said beside the notch. Clicks go through what it doesn't draw. */
const ISLAND = { width: 600, height: 640 }
/** The menu bar's sheet, as wide as the page draws it; as tall as what it holds, up to the screen. */
const SHEET = { width: 360, height: 420, gap: 6 }
/**
 * How long the menu bar's sheet is kept, hidden, after it was last shown or made: opened again within it, it opens at
 * once, as read; past it, it goes, and with it its page's process (some 65 MB on Linux) and its watch on the runtime.
 */
const SHEET_KEPT = 3 * 60_000
/** How long the screens settle after a change before the notch is looked for again. */
const SETTLE = 400
/** How often the pointer is looked at, while there is an island: often enough to feel at once, rarely enough to cost nothing. */
const POINTER = 80

const shared = (preload: string) => ({
  show: false,
  frame: false,
  resizable: false,
  movable: false,
  minimizable: false,
  maximizable: false,
  fullscreenable: false,
  skipTaskbar: true,
  hiddenInMissionControl: true,
  alwaysOnTop: true,
  // On a Mac a panel floats over every Space and over full-screen apps, without making Althar the active app.
  type: 'panel',
  webPreferences: { preload, sandbox: true, contextIsolation: true, nodeIntegration: false },
})

/** Where the edge is, as Settings says it: what the person chose, and what this computer has room for. */
export interface EdgeState {
  readonly place: EdgePlace
  /** A screen has a notch, to choose the island by. */
  readonly notch: boolean
  /** The system, as Node names it: darwin, win32, linux. */
  readonly platform: NodeJS.Platform
  /**
   * The system shows a tray, or a menu bar, with the mark in it: not every Linux desktop has one (edge.ts, `findTray`).
   * Off a Mac, closing the last window leaves Althar there (quit/quit.ts).
   */
  readonly tray: boolean
}

export interface Edge {
  /** Where it is, once the choice is read and the notch looked for the first time, and whether the system shows a tray, asked afresh. */
  readonly state: () => Promise<EdgeState>
  readonly choose: (place: EdgePlace) => Promise<void>
  /** How many calls wait on the person: the menu bar's mark gets its dot. */
  readonly waiting: (count: number) => void
  /** A page of the edge, rather than one of Althar's windows. */
  readonly owns: (window: BrowserWindow) => boolean
  /** Where the island draws in its page, as it changes: the pointer is watched against it. */
  readonly drawn: (window: BrowserWindow, rect: Rectangle) => void
  /** How tall the menu bar's sheet draws. */
  readonly sized: (window: BrowserWindow, height: number) => void
  /** Closes the menu bar's sheet, as after it opened something. */
  readonly settle: () => void
  /** Whether one of Althar's windows has focus: the edge steps aside while it has. */
  readonly front: (front: boolean) => void
}

export const startEdge = (host: EdgeHost): Edge => {
  let chosen: EdgePlace = DEFAULT_EDGE
  let notch: Notch | null = null
  let island: BrowserWindow | undefined
  let tray: Tray | undefined
  let sheet: BrowserWindow | undefined
  let waiting = 0
  /** Where the island draws, in its page; whether the pointer is on it; and the notch its page was drawn for. */
  let drawn: Rectangle | null = null
  let pointed = false
  let drawnFor: { readonly width: number; readonly height: number } | null = null
  /** Each look for the notch, counted, so one that answers late can't undo a later one. */
  let looking = 0
  /** Whether one of Althar's windows has focus, when nothing shows at the edge. */
  let inFront = false
  /** The system said it has no tray to put the mark in, the last time it was asked for one. */
  let trayless = false
  /** Puts the menu bar's sheet away for good once it has stayed hidden for `SHEET_KEPT`. */
  let sheetGoing: ReturnType<typeof setTimeout> | undefined
  /** Sheets drawn once: one made as the pointer came may be, and still loading, when the click comes. */
  const drawnSheets = new WeakSet<BrowserWindow>()
  /** The mark leaves the menu bar while Althar is in front only on a Mac: elsewhere a tray's icon stays, as the system's own do. */
  const markSteps = process.platform === 'darwin'

  const load = (window: BrowserWindow, query: Record<string, string>) => {
    // As its document is parsed, its script run and listening for the port (edge.tsx), not once all it loads is in.
    window.webContents.on('dom-ready', () => host.connect(window))
    window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
    window.webContents.on('will-navigate', (event) => event.preventDefault())
    void window.loadFile(host.page, { query })
  }

  /* ---- the island ---- */

  const islandBounds = (at: Notch) => ({
    x: Math.round(at.x + at.width / 2 - ISLAND.width / 2),
    y: Math.round(at.y),
    width: ISLAND.width,
    height: ISLAND.height,
  })

  const showIsland = (at: Notch) => {
    const size = { width: Math.round(at.width), height: Math.round(at.height) }
    // Moved, it keeps its page; a notch of another size (the screen scaled) is drawn afresh.
    if (island !== undefined && !island.isDestroyed()) {
      if (drawnFor?.width === size.width && drawnFor.height === size.height) return island.setBounds(islandBounds(at))
      dropIsland()
    }
    const made = new BrowserWindow({
      ...shared(host.preload),
      ...islandBounds(at),
      transparent: true,
      backgroundColor: '#00000000',
      hasShadow: false,
      roundedCorners: false,
      // Typing stays where it was; a first click on it still lands.
      focusable: false,
      acceptFirstMouse: true,
      // It sits in the menu bar, where a window may otherwise not go.
      enableLargerThanScreen: true,
    })
    made.setIgnoreMouseEvents(true, { forward: true })
    if (host.quiet === true) made.setOpacity(0)
    // Over the menu bar and its items, under a menu that opens later.
    made.setAlwaysOnTop(true, 'pop-up-menu')
    made.once('ready-to-show', () => {
      if (!inFront) made.showInactive()
    })
    made.on('closed', () => {
      if (island === made) island = undefined
    })
    load(made, { place: 'island', notchWidth: String(size.width), notchHeight: String(size.height) })
    island = made
    drawnFor = size
  }

  const dropIsland = () => {
    island?.destroy()
    island = undefined
    drawn = null
    drawnFor = null
    pointed = false
  }

  /** Shows the island, or hides it while Althar is in front: closed first, so it comes back at rest. */
  const placeIsland = () => {
    if (island === undefined || island.isDestroyed()) return
    if (!inFront) {
      if (!island.isVisible() && !island.webContents.isLoading()) island.showInactive()
      return
    }
    if (pointed) {
      pointed = false
      island.setIgnoreMouseEvents(true, { forward: true })
      tell(island.webContents, 'althar:edge-pointed', false)
    }
    island.hide()
  }

  /* Clicks land on the island while the pointer is on what it draws, and go through elsewhere; the page hears which, to open and close. */
  const watch = setInterval(() => {
    if (island === undefined || island.isDestroyed() || drawn === null || !island.isVisible() || host.quiet === true) return
    // Against where the window is now, which a change of screens may have moved.
    const on = pointerOn(drawn, island.getBounds(), screen.getCursorScreenPoint())
    if (on === pointed) return
    pointed = on
    island.setIgnoreMouseEvents(!on, { forward: true })
    tell(island.webContents, 'althar:edge-pointed', on)
  }, POINTER)
  watch.unref?.()

  /* ---- the menu bar ---- */

  let scheme: Scheme | undefined
  let taskbarLight: boolean | undefined
  const picture = (yours: boolean) => {
    // The Windows taskbar follows the system theme (SystemUsesLightTheme), not the apps' (nativeTheme).
    // On Linux Electron's nativeTheme says light where it has no word, on a dark panel too, so the desktop's setting comes from
    // the Settings portal; with none, most panels are dark: the mark is light.
    // Until it is read, the system's own (the taskbar's) scheme, never the app's: Settings › Appearance may differ from it.
    let dark = process.platform === 'win32' ? nativeTheme.shouldUseDarkColorsForSystemIntegratedUI : nativeTheme.shouldUseDarkColors
    if (process.platform === 'linux') dark = darkPanel(scheme)
    else if (taskbarLight !== undefined) dark = !taskbarLight
    const image = nativeImage.createFromPath(join(host.pictures, markFile(process.platform, dark, yours)))
    // The menu bar draws a template in its own colour, light or dark, whatever is behind it; elsewhere the file is the colour.
    if (process.platform === 'darwin') image.setTemplateImage(true)
    return image
  }

  /** The menu off a Mac, where the mark may not take a click (an AppIndicator ignores it) and may not show without a menu. */
  const trayMenu = () =>
    Menu.buildFromTemplate(
      trayItems(waiting).map((item) =>
        'separator' in item
          ? { type: 'separator' as const }
          : { label: item.label, click: () => (item.action === 'quit' ? host.quit() : host.open()) },
      ),
    )

  /** Beside the mark, on the screen it is on (`sheetBounds`). */
  const sheetPlace = (height: number) => {
    const bounds = tray?.getBounds()
    const mark = bounds !== undefined && bounds.width > 0 ? bounds : null
    const point = mark === null ? screen.getCursorScreenPoint() : { x: mark.x + mark.width / 2, y: mark.y + mark.height / 2 }
    const { workArea } = screen.getDisplayNearestPoint(point)
    return sheetBounds({ mark, workArea, size: { width: SHEET.width, height }, gap: SHEET.gap, mac: process.platform === 'darwin' })
  }

  /** The sheet's paper, light or dark as the app's appearance makes the scheme. */
  const sheetPaper = () => (nativeTheme.shouldUseDarkColors ? RAISED.dark : RAISED.light)
  // Changed while it is made, its paper follows, as its page does.
  nativeTheme.on('updated', () => {
    if (sheet !== undefined && !sheet.isDestroyed()) sheet.setBackgroundColor(sheetPaper())
  })

  /** Keeps the sheet, hidden, for `SHEET_KEPT`, then lets it go: shown again before then, it stays. */
  const keepSheetAWhile = (kept: BrowserWindow) => {
    clearTimeout(sheetGoing)
    sheetGoing = setTimeout(() => {
      if (kept.isDestroyed() || kept.isVisible()) return
      kept.destroy()
      if (sheet === kept) sheet = undefined
    }, SHEET_KEPT)
    sheetGoing.unref?.()
  }

  const makeSheet = (): BrowserWindow => {
    const made = new BrowserWindow({
      ...shared(host.preload),
      ...sheetPlace(SHEET.height),
      // Paper, with the system's own corners and shadow, as a menu has; the kit's raised shade (--n-1) in the theme's scheme.
      backgroundColor: sheetPaper(),
      hasShadow: true,
      roundedCorners: true,
    })
    // Clicking anywhere else puts it away, as a menu goes.
    made.on('blur', () => made.hide())
    made.once('ready-to-show', () => drawnSheets.add(made))
    made.on('show', () => clearTimeout(sheetGoing))
    made.on('hide', () => keepSheetAWhile(made))
    made.on('closed', () => {
      if (sheet === made) sheet = undefined
    })
    load(made, { place: 'menu' })
    sheet = made
    // Made but not yet shown, it goes too if no click comes.
    keepSheetAWhile(made)
    return made
  }

  /**
   * Made as the pointer comes onto the mark, where the system says so (a Mac's menu bar, a Windows taskbar), so the click
   * after finds it read, and kept a while longer if it is made already; elsewhere the click makes it.
   */
  const readySheet = () => {
    if (sheet === undefined || sheet.isDestroyed()) makeSheet()
    else if (!sheet.isVisible()) keepSheetAWhile(sheet)
  }

  const toggleSheet = () => {
    const shown = sheet !== undefined && !sheet.isDestroyed() && sheet.isVisible()
    if (shown) return sheet?.hide()
    const made = sheet !== undefined && !sheet.isDestroyed() ? sheet : makeSheet()
    made.setBounds(sheetPlace(made.getBounds().height))
    const open = () => {
      made.show()
      made.focus()
    }
    if (drawnSheets.has(made)) open()
    else made.once('ready-to-show', open)
  }

  const showTray = () => {
    if (tray !== undefined && !tray.isDestroyed()) return
    if (host.headless !== true) {
      tray = new Tray(picture(waiting > 0))
      tray.setToolTip('Althar')
      tray.on('click', toggleSheet)
      if (process.platform === 'darwin') tray.on('mouse-enter', readySheet)
      if (process.platform === 'win32') tray.on('mouse-move', readySheet)
      // Off a Mac the sheet's click may never come (AppIndicator), so the menu carries what it would.
      if (process.platform !== 'darwin') tray.setContextMenu(trayMenu())
    }
    // The sheet isn't made until it is wanted: a page kept hidden all day holds a process of its own and a watch on the runtime.
  }

  /** Takes the mark out of the menu bar; its sheet is kept, hidden, a while (`SHEET_KEPT`), for when it comes back. */
  const hideMark = () => {
    tray?.destroy()
    tray = undefined
    sheet?.hide()
  }

  const dropTray = () => {
    hideMark()
    clearTimeout(sheetGoing)
    sheet?.destroy()
    sheet = undefined
  }

  // The end-to-end tests' click on the mark, which no spec can press in a desktop's tray (e2e/inTray.spec.ts). Packaged
  // builds leave this out.
  if (__ALTHAR_TEST_HOOKS__) (globalThis as { altharClickMark?: () => void }).altharClickMark = toggleSheet

  /* ---- which, and where ---- */

  const apply = () => {
    if (edgeIn(chosen, notch) === 'island' && notch !== null) {
      dropTray()
      showIsland(notch)
      placeIsland()
    } else {
      dropIsland()
      if (inFront && markSteps) return hideMark()
      try {
        showTray()
        trayless = false
      } catch {
        // Where the system has no menu bar to put it in (a desktop without a tray), there is no edge, and Settings says so. A
        // desktop may also take the mark without a tray to show it in, which Electron doesn't say: `state` asks the bus.
        trayless = true
      }
    }
  }

  const look = async () => {
    const mine = ++looking
    const found = await findNotch(screen.getPrimaryDisplay().bounds.height)
    if (mine !== looking) return
    notch = found
    apply()
  }

  let settling: ReturnType<typeof setTimeout> | undefined
  const changed = () => {
    clearTimeout(settling)
    settling = setTimeout(() => void look(), SETTLE)
  }
  screen.on('display-added', changed)
  screen.on('display-removed', changed)
  screen.on('display-metrics-changed', changed)

  const redraw = () => {
    if (tray !== undefined && !tray.isDestroyed()) tray.setImage(picture(waiting > 0))
  }

  // The system's mode changes under a Windows taskbar: the setting is read again and the mark is drawn in the other colour.
  if (process.platform === 'win32') {
    const reread = () =>
      readSystemUsesLightTheme((light) => {
        taskbarLight = light
        redraw()
      })
    nativeTheme.on('updated', reread)
    reread()
  }

  // On Linux the portal tells when the desktop's light/dark setting changes, and the mark is drawn again.
  if (process.platform === 'linux') {
    const stop = followDesktopScheme((next) => {
      scheme = next
      redraw()
    })
    // On the process's exit, not will-quit: quitting ends in app.exit (main/main.ts), which skips will-quit, and a monitor left
    // running outlives Althar.
    process.once('exit', stop)
  }

  const first = readEdge(host.profile()).then((place) => {
    chosen = place
    return look()
  })

  return {
    state: async () => {
      await first
      // Asked each time: a desktop's panel may come, or go, after Althar starts.
      const shows = fakeTray ?? (await findTray(process.platform))
      return { place: chosen, notch: notch !== null, platform: process.platform, tray: !trayless && shows }
    },
    // Kept first, so a choice that can't be kept changes nothing, and Settings, going back, says what is so.
    choose: async (place) => {
      await writeEdge(host.profile(), place)
      chosen = place
      apply()
    },
    waiting: (count) => {
      waiting = count
      if (tray === undefined || tray.isDestroyed()) return
      tray.setImage(picture(count > 0))
      if (process.platform !== 'darwin') tray.setContextMenu(trayMenu())
    },
    owns: (window) => window === island || window === sheet,
    drawn: (window, rect) => {
      if (window === island) drawn = rect
    },
    sized: (window, height) => {
      if (window !== sheet || !Number.isFinite(height) || height <= 0) return
      const place = sheetPlace(Math.ceil(height))
      window.setBounds(window.isVisible() ? { ...window.getBounds(), height: place.height } : place)
    },
    settle: () => sheet?.hide(),
    front: (front) => {
      if (front === inFront) return
      inFront = front
      apply()
    },
  }
}

/** How long focus settles, moving between Althar's windows, before the edge hears whether Althar is in front. */
const FOCUS_SETTLE = 120

export interface EdgeOptions {
  /** Brings Althar's window forward on a thread, as the edge asks. */
  readonly openThread: (threadId: string) => void
  /** Brings Althar's window forward as it was. */
  readonly bringForward: () => void
  /** Whether one of Althar's windows has focus, on any screen. */
  readonly inFront: () => boolean
}

/**
 * The edge as main holds it: the window's channels for it from the start (where it shows, and its pages' own word on
 * where they draw and what to open in the window), and the edge itself once the app is ready.
 */
export const holdEdge = (options: EdgeOptions) => {
  let edge: Edge | undefined
  // Where Althar shows while the person is in another app, and what this computer has room for: a notch to choose the island by, a tray.
  answer('althar:edge', () => edge?.state() ?? null)
  answer('althar:set-edge', async (_event, place: unknown) => {
    if (!isEdgePlace(place)) throw new Error(`Althar can't show at ${String(place)}.`)
    await edge?.choose(place)
  })
  // From an edge page: where the island draws, how tall the menu bar's sheet is, and what to open in the window.
  hear('althar:edge-drawn', (event, rect: unknown) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    if (window === null || typeof rect !== 'object' || rect === null) return
    const { x, y, width, height } = rect as Record<string, unknown>
    if ([x, y, width, height].every((n) => typeof n === 'number' && Number.isFinite(n)))
      edge?.drawn(window, { x: x as number, y: y as number, width: width as number, height: height as number })
  })
  hear('althar:edge-size', (event, height: unknown) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    if (window !== null && typeof height === 'number') edge?.sized(window, height)
  })
  hear('althar:edge-open', (_event, threadId: unknown) => {
    openFromEdge(
      () => {
        if (typeof threadId === 'string' && threadId !== '') options.openThread(threadId)
        else options.bringForward()
      },
      () => edge?.settle(),
    )
  })
  return {
    /** Draws the edge, once the app is ready, and has it step aside while one of Althar's windows has focus. */
    start: (host: EdgeHost) => {
      edge = startEdge(host)
      // The edge is for while the person is in another app: it steps aside while one of Althar's windows has focus, on any screen.
      // Moving between Althar's windows blurs one before the other has focus, so it settles first.
      let focusing: ReturnType<typeof setTimeout> | undefined
      const focusChanged = () => {
        clearTimeout(focusing)
        focusing = setTimeout(() => {
          edge?.front(options.inFront())
        }, FOCUS_SETTLE)
      }
      app.on('browser-window-focus', focusChanged)
      app.on('browser-window-blur', focusChanged)
      focusChanged()
    },
    /** How many calls wait on the person: the menu bar's mark gets its dot. */
    waiting: (count: number) => edge?.waiting(count),
    /** Where it is, once it is drawn; nothing before. */
    state: () => edge?.state(),
  }
}
