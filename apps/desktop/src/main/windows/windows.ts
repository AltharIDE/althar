import { homedir } from 'node:os'
import { join } from 'node:path'

import { type DraftLink, THREAD_LINK_FEATURE } from '@althar/contracts'
import { app, BrowserWindow, nativeImage, nativeTheme, protocol, shell, systemPreferences, type WebContents } from 'electron'

import { APP_VERSION_ARG, NO_SETUP_ARG, type WindowHome } from '../../homes/homes'
import { availableWindows, bringForward, focusedLast } from './bringForward'
import { CHROME_ARG, decideChrome, type DesktopChrome, parseHexAccent } from './desktop'
import { chromeOf, type FollowedChrome, followDesktopChrome, systemSources } from './desktopChrome'
import { outsideAddress, threadLinkAddress } from './externalLink'
import { homePartition, remoteExternalUrl } from '../ipc/policy'
import { canSetUp } from '../homes/setup'
import { answer, hear, tell } from '../ipc/ipc'
import { PICTURE_SCHEME } from '../places/pictureAddress'
import { type FetchPicture, type Resize, servePicture } from '../places/pictures'
import { PAGE, windowOptions } from './windowOptions'

/*
 * Althar's own windows, apart from the edge's pages: each opened on its home,
 * this computer's or another's, and locked down (07's renderer list):
 * sandboxed, context-isolated, no Node, links opened in the person's browser
 * and nowhere to go itself. Each is dressed for the desktop it sits on
 * (desktopChrome.ts, ADR-098), on paper of the scheme's shade, with its own
 * buttons; draws the pictures agents hand back from main (main/places/pictures.ts); and
 * gets a port to its runtime as each page load parses (`connect`). Brought
 * forward from wherever the person is, on a thread where a notification or
 * the edge asks.
 */

export interface WindowsOptions {
  /** The folder main runs from in the build, which the window's page, preload and pictures are found from. */
  readonly here: string
  /** The end-to-end tests' quiet run (main/main.ts): windows are drawn clear, let the pointer through and never take focus. */
  readonly quiet: boolean
  readonly profile: () => string
  /** The home a window is on, by its web contents' id (main/homes/main.ts). */
  readonly homeOf: (id: number) => WindowHome
  /** Puts a new window on its home. */
  readonly register: (window: BrowserWindow, home: WindowHome) => void
  /** A picture a home keeps, by its digest. */
  readonly readPicture: (homeId: string, digest: string) => ReturnType<FetchPicture>
  /** Gives a window's page its port to its runtime, as it loads. */
  readonly connect: (window: BrowserWindow) => void
  /** Hides the pages a window showed beside its conversations: it closed, or its page went. */
  readonly hidePages: (window: BrowserWindow) => void
  /** Althar's last window closed. */
  readonly lastClosed: () => void
  /** A window showed or came to the front, for usage data. */
  readonly opened: () => void
  /** Opens a worker's preview a window's link asks for; whether it was one. */
  readonly preview: (window: BrowserWindow, url: string) => boolean
}

/** A smaller copy of a picture, drawn by Chromium's own decoder: a JPEG stays one, anything else becomes a PNG, keeping its transparency. */
const resize: Resize = (bytes, type, width) => {
  const picture = nativeImage.createFromBuffer(bytes)
  if (picture.isEmpty() || picture.getSize().width <= width) return null
  const smaller = picture.resize({ width, quality: 'good' })
  return type === 'image/jpeg' ? { bytes: smaller.toJPEG(85), type } : { bytes: smaller.toPNG(), type: 'image/png' }
}

/** Opens a link from the window in the person's browser: web pages only, never a file or another app's scheme. */
const openOutside = (url: string, address = outsideAddress(url)) => {
  if (address !== null) void shell.openExternal(address)
}

export const startWindows = (options: WindowsOptions) => {
  const { here, quiet } = options
  const windows = new Set<BrowserWindow>()
  const closingWindows = new WeakSet<BrowserWindow>()
  /** Whether web contents are one of Althar's own windows: only they reach its bridge's calls. */
  const mine = (contents: WebContents) => [...windows].some((window) => !window.isDestroyed() && window.webContents === contents)
  const isLocal = (window: BrowserWindow) => options.homeOf(window.webContents.id).kind === 'local'
  /** Althar's windows on this computer's home. */
  const local = () => new Set([...windows].filter((window) => !window.isDestroyed() && isLocal(window)))

  /** Althar's picture for the window's icon on Linux, at the size X11 takes: the full-size file would silently overflow the property and leave the window iconless. */
  const windowIcon = () => nativeImage.createFromPath(join(here, '../../resources/icons/cobalt.png')).resize({ width: 128, height: 128 })

  /** The paper under every window's page, in the scheme's shade: what shows as it resizes, or before the page draws. */
  const paintPaper = () => {
    const paper = nativeTheme.shouldUseDarkColors ? PAGE.dark : PAGE.light
    for (const window of windows) if (!window.isDestroyed()) window.setBackgroundColor(paper)
  }
  nativeTheme.on('updated', paintPaper)

  /*
   * The desktop the windows sit on, and how they are dressed for it (desktopChrome.ts, ADR-098): read once the app is ready, handed
   * to each window as it opens so its first frame draws its buttons where they go, and sent to every window as the desktop changes.
   * On Linux every window is frameless with Althar's own bar, but where an X11 window manager can't move a frameless one (desktop.ts):
   * that is decided as the first window opens, from what is known then, since a window's frame can't change once it is open, and
   * every window of a run has the same.
   */
  let desktopLook: FollowedChrome | undefined
  let framed: boolean | undefined
  const chromeNow = (): DesktopChrome | undefined =>
    desktopLook === undefined ? undefined : chromeOf(desktopLook.current(), framed === true)
  const accentOffLinux = () => ({
    systemAccent: () => parseHexAccent(systemPreferences.getAccentColor()),
    onSystemAccent: (listener: () => void) => {
      if (process.platform === 'darwin') {
        const id = systemPreferences.subscribeNotification('AppleColorPreferencesChangedNotification', listener)
        return () => systemPreferences.unsubscribeNotification(id)
      }
      systemPreferences.on('accent-color-changed', listener)
      return () => void systemPreferences.off('accent-color-changed', listener)
    },
  })
  const startDesktopLook = () => {
    desktopLook ??= followDesktopChrome(
      systemSources({
        platform: process.platform,
        env: process.env,
        home: homedir(),
        profile: options.profile(),
        ...(process.platform === 'linux' ? {} : accentOffLinux()),
      }),
    )
    desktopLook.follow(() => {
      const chrome = chromeNow()
      for (const window of windows) if (!window.isDestroyed()) tell(window.webContents, 'althar:chrome', chrome)
    })
    process.once('exit', () => desktopLook?.stop())
    return desktopLook
  }

  /** Whether the windows of this run have the window manager's frame: decided once, as the first opens. */
  const framedNow = () => {
    framed ??= process.platform === 'linux' && desktopLook !== undefined && decideChrome(desktopLook.current().facts).kind === 'frame'
    return framed
  }

  const chromeArgs = () => {
    const chrome = chromeNow()
    return [
      ...(chrome === undefined ? [] : [CHROME_ARG + JSON.stringify(chrome)]),
      ...(canSetUp() ? [] : [NO_SETUP_ARG]),
      APP_VERSION_ARG + app.getVersion(),
    ]
  }

  /* The home sessions that serve pictures already: a scheme is handled once in a session. */
  const pictureSessions = new Set<string>()

  /**
   * A window on a home draws the pictures its threads show by the same address a local one does; its session answers them
   * from a store of that home's own here, fetching what it doesn't hold from the home (main/homes/pictures.ts).
   */
  const servePicturesOf = (window: BrowserWindow, home: WindowHome) => {
    const partition = homePartition(home)
    if (partition === undefined || home.kind === 'local' || pictureSessions.has(partition)) return
    pictureSessions.add(partition)
    const homeId = home.home.homeId
    window.webContents.session.protocol.handle(
      PICTURE_SCHEME,
      servePicture(join(options.profile(), 'home-pictures', homeId), resize, (digest) => options.readPicture(homeId, digest)),
    )
  }

  const open = (home: WindowHome = { kind: 'local' }) => {
    const partition = homePartition(home)
    const window = new BrowserWindow({
      width: 1280,
      height: 840,
      minWidth: 880,
      minHeight: 600,
      show: false,
      // Off a Mac the window is frameless, its own strip is the chrome (windowOptions.ts), but where an X11 window manager couldn't
      // move it so (desktop.ts); there the system's frame carries Althar's icon.
      ...windowOptions(process.platform, windowIcon(), nativeTheme.shouldUseDarkColors, framedNow()),
      webPreferences: {
        preload: join(here, '../preload/preload.cjs'),
        ...(partition === undefined ? {} : { partition }),
        // What the desktop says of the window's buttons, for its first frame (desktop.ts); changes come as althar:chrome.
        additionalArguments: chromeArgs(),
        sandbox: true,
        contextIsolation: true,
        nodeIntegration: false,
        // Drawn clear, it would otherwise count as hidden and be slowed down.
        backgroundThrottling: !quiet,
      },
    })
    if (quiet) {
      window.setOpacity(0)
      window.setIgnoreMouseEvents(true)
    }
    windows.add(window)
    options.register(window, home)
    servePicturesOf(window, home)
    window.on('focus', () => focusedLast(windows, window))
    window.on('close', () => closingWindows.add(window))
    // The window's own buttons say maximize or restore by what the window is (windowOptions.ts).
    window.on('maximize', () => tell(window.webContents, 'althar:maximized', true))
    window.on('unmaximize', () => tell(window.webContents, 'althar:maximized', false))
    window.on('closed', () => {
      windows.delete(window)
      // The pages it showed stay, hidden, for a window opened after to show again.
      options.hidePages(window)
      if (windows.size === 0) options.lastClosed()
    })
    // As its document is parsed, its scripts run and listening for the port (main.tsx), not once its fonts and pictures are in too.
    window.webContents.on('dom-ready', () => options.connect(window))
    // A document of the window's gone, as it reloads when the runtime restarts, takes with it what said where its pages show: they hide until the new one says.
    window.webContents.on('did-navigate', () => options.hidePages(window))
    window.once('ready-to-show', () => (quiet ? window.showInactive() : window.show()))
    window.on('show', options.opened)
    window.on('focus', options.opened)
    // The window shows Althar and nothing else: links open in the browser, and the window never goes anywhere.
    window.webContents.setWindowOpenHandler(({ url, features }) => {
      if (options.preview(window, url)) return { action: 'deny' }
      const remote = !isLocal(window)
      const allowed = remote ? remoteExternalUrl(url) : url
      // Only a thread's link, which Settings › Browser sends out, and a code host's page worked out from a repository's own remote
      // (`openHostPage`), may be plain http to the web; every other caller keeps the narrower rule.
      const thread = !remote && features.split(',').includes(THREAD_LINK_FEATURE)
      if (allowed !== null) openOutside(allowed, thread ? threadLinkAddress(allowed) : outsideAddress(allowed))
      return { action: 'deny' }
    })
    window.webContents.on('will-navigate', (event, url) => {
      event.preventDefault()
      const remote = !isLocal(window)
      const allowed = remote ? remoteExternalUrl(url) : url
      if (allowed !== null) openOutside(allowed)
    })
    void window.loadFile(join(here, '../renderer/index.html'))
    return window
  }

  /** Brings Althar's window forward, a window there is or a new one, from wherever the person is. */
  const forward = () => {
    return bringForward(availableWindows(local(), closingWindows), open, () => app.focus({ steal: true }), quiet)
  }

  /** Brings the window forward and tells its page, once the page is there to hear it: a new window's, or one still loading, once it has loaded. */
  const forwardTelling = (told: (contents: WebContents) => void) => {
    const { window, fresh } = forward()
    const send = () => told(window.webContents)
    if (fresh || window.webContents.isLoading()) window.webContents.once('did-finish-load', send)
    else send()
  }

  // Whether the window is maximized, as its own buttons ask.
  answer('althar:maximized', (event) => BrowserWindow.fromWebContents(event.sender)?.isMaximized() ?? false)
  // A terminal's paste key (Ctrl+V on Windows, Ctrl+Shift+V on Linux): the clipboard pasted where the window's focus is, as the Edit menu's Paste does.
  hear('althar:paste', (event) => {
    if (mine(event.sender)) event.sender.paste()
  })

  // The window's own buttons, from its strip: close, minimize, or maximize and back (windowOptions.ts names the chrome).
  hear('althar:window', (event, action: unknown) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    if (window === null) return
    if (action === 'close') window.close()
    else if (action === 'minimize') window.minimize()
    else if (action === 'toggle-maximize') {
      if (window.isMaximized()) window.unmaximize()
      else window.maximize()
    }
  })

  return {
    /** Althar's own windows, all of them, in the order they last had focus. */
    all: () => windows,
    /** How many there are, closing or not. */
    count: () => windows.size,
    /** Those that can still answer: neither closing nor gone. */
    available: () => availableWindows(windows, closingWindows),
    mine,
    /** Whether web contents are one of Althar's own windows on this computer's home. */
    mineLocal: (contents: WebContents) => mine(contents) && options.homeOf(contents.id).kind === 'local',
    local,
    /** Whether one of Althar's windows has focus, on any screen. */
    inFront: () => {
      const focused = BrowserWindow.getFocusedWindow()
      return focused !== null && windows.has(focused)
    },
    /** Opens a window on a home, this computer's where none is said. */
    open,
    /**
     * A home's window, as Manage homes or its chip asks: brought forward where one is open, or opened, on one of its
     * projects or on New project, which its preload holds until the page listens.
     */
    openHome: (home: WindowHome, projectId?: string, fresh?: boolean) => {
      const existing = [...windows].find((window) => {
        if (window.isDestroyed()) return false
        const current = options.homeOf(window.webContents.id)
        return home.kind === 'local' ? current.kind === 'local' : current.kind !== 'local' && current.home.id === home.home.id
      })
      if (existing !== undefined) {
        existing.show()
        if (!quiet) existing.focus()
        if (projectId !== undefined) tell(existing.webContents, 'althar:homes-project', projectId)
        if (fresh === true) tell(existing.webContents, 'althar:homes-new-project')
        return
      }
      const opened = open(home)
      // Its preload holds the project, or New project, until the page listens, once the window has drawn its first projects.
      if (projectId !== undefined)
        opened.webContents.once('did-finish-load', () => tell(opened.webContents, 'althar:homes-project', projectId))
      if (fresh === true) opened.webContents.once('did-finish-load', () => tell(opened.webContents, 'althar:homes-new-project'))
    },
    bringForward: forward,
    /**
     * Brings the window forward on a thread, as a notification or the edge asks. `asked` is a prompt the thread raised itself: the
     * window comes forward, but stays where it was where the thread is an aside, whose prompt shows in place.
     */
    openThread: (threadId: string, asked = false) => forwardTelling((contents) => tell(contents, 'althar:open', threadId, asked)),
    /** Brings the window forward on a link that drafts a task in a project, or on why it can't be followed (appLinks.ts). */
    openDraft: (link: DraftLink) => forwardTelling((contents) => tell(contents, 'althar:draft-link', link)),
    /** A home's name, as the person keeps it, by its identity: from a window open on it, where one is. */
    homeName: (homeId: string) => {
      for (const window of windows) {
        if (window.isDestroyed()) continue
        const current = options.homeOf(window.webContents.id)
        if (current.kind !== 'local' && current.home.homeId === homeId) return current.home.name
      }
      return undefined
    },
    /** Brings a home's window forward on one of its threads, as a notification of the home's asks; none where no window is on it now. */
    openHomeThread: (homeId: string, threadId: string) => {
      const window = [...availableWindows(windows, closingWindows)].findLast((one) => {
        const current = options.homeOf(one.webContents.id)
        return current.kind !== 'local' && current.home.homeId === homeId
      })
      if (window === undefined) return
      bringForward(
        new Set([window]),
        () => window,
        () => app.focus({ steal: true }),
        quiet,
      )
      tell(window.webContents, 'althar:open', threadId, false)
    },
    /** Opens Manage homes in the window in front, or in Althar's window brought forward. */
    showHomes: () => {
      const focused = BrowserWindow.getFocusedWindow()
      const window = focused !== null && mine(focused.webContents) ? focused : forward().window
      tell(window.webContents, 'althar:homes-open')
    },
    /** Starts following the desktop the windows sit on, once the app is ready. */
    followDesktop: startDesktopLook,
    /** Answers the pictures agents hand back, from the artifact store the runtime keeps in the profile, by digest. */
    servePictures: () => protocol.handle(PICTURE_SCHEME, servePicture(join(options.profile(), 'artifacts'), resize)),
  }
}

export type Windows = ReturnType<typeof startWindows>
