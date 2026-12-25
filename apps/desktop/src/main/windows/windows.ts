import { homedir } from 'node:os'
import { join } from 'node:path'

import { type AppLink, THREAD_LINK_FEATURE } from '@althar/contracts'
import { app, BrowserWindow, nativeImage, nativeTheme, protocol, shell, systemPreferences, type WebContents } from 'electron'

import { APP_VERSION_ARG, LICENCES_ARG, NO_SETUP_ARG, type RemoteWorkspace, type WindowWorkspace } from '../../workspaces/workspaces'
import { availableWindows, bringForward, focusedLast } from './bringForward'
import { CHROME_ARG, decideChrome, type DesktopChrome, parseHexAccent } from './desktop'
import { chromeOf, type FollowedChrome, followDesktopChrome, systemSources } from './desktopChrome'
import { outsideAddress, threadLinkAddress } from './externalLink'
import { workspacePartition, remoteExternalUrl } from '../ipc/policy'
import { canSetUp } from '../workspaces/setup'
import { answer, hear, tell } from '../ipc/ipc'
import { FILE_SCHEME, VIEWER_SCHEME } from '../files/fileAddress'
import { heicToJpeg } from '../files/heic'
import { type ReadPiece, serveFile } from '../files/serveFile'
import { serveViewerCode } from '../files/viewerCode'
import { PICTURE_SCHEME } from '../places/pictureAddress'
import { type FetchPicture, type Resize, servePicture } from '../places/pictures'
import { linkHunts } from './linkHunt'
import { PAGE, windowOptions } from './windowOptions'
import { carriesLicences } from '../places/licences'
import { takePlace, windowPlaces } from './windowPlaces'

/*
 * Althar's own windows, apart from the edge's pages: each opened on its workspace,
 * this computer's or another's, and locked down (07's renderer list):
 * sandboxed, context-isolated, no Node, links opened in the person's browser
 * and nowhere to go itself. Each is dressed for the desktop it sits on
 * (desktopChrome.ts, ADR-098), on paper of the scheme's shade, with its own
 * buttons; draws the pictures and files agents hand back from main (main/places/pictures.ts,
 * main/files/serveFile.ts); and
 * gets a port to its runtime as each page load parses (`connect`). Brought
 * forward from wherever the person is, on a thread where a notification or
 * the edge asks. A workspace the person goes to from a window takes that window's
 * place, the window it was on parked behind it (windowPlaces.ts); one asked
 * for apart opens beside it, as every workspace did before.
 */

export interface WindowsOptions {
  /** The folder main runs from in the build, which the window's page, preload and pictures are found from. */
  readonly here: string
  /** The end-to-end tests' quiet run (main/main.ts): windows are drawn clear, let the pointer through and never take focus. */
  readonly quiet: boolean
  readonly profile: () => string
  /** The workspace a window is on, by its web contents' id (main/workspaces/main.ts). */
  readonly workspaceOf: (id: number) => WindowWorkspace
  /** The workspaces the person has saved, those with a window open or not: a link to a task looks for it on each. */
  readonly savedWorkspaces: () => Promise<ReadonlyArray<RemoteWorkspace>>
  /** Puts a new window on its workspace. */
  readonly register: (window: BrowserWindow, workspace: WindowWorkspace) => void
  /** A picture a workspace keeps, by its digest. */
  readonly readPicture: (workspaceId: string, digest: string) => ReturnType<FetchPicture>
  /** A piece of a file a thread shows, for the window's viewer: from a workspace, or from this computer's where `workspaceId` is null. */
  readonly readFile: (workspaceId: string | null, ...asked: Parameters<ReadPiece>) => ReturnType<ReadPiece>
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
  /** Which windows take turns in one place, and which of them are parked there, hidden behind the one shown. */
  const places = windowPlaces<BrowserWindow>()
  /** Whether web contents are one of Althar's own windows: only they reach its bridge's calls. */
  const mine = (contents: WebContents) => [...windows].some((window) => !window.isDestroyed() && window.webContents === contents)
  const isLocal = (window: BrowserWindow) => options.workspaceOf(window.webContents.id).kind === 'local'
  /** Althar's windows on this computer's workspace. */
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

  const carried = carriesLicences()
  const chromeArgs = () => {
    const chrome = chromeNow()
    return [
      ...(chrome === undefined ? [] : [CHROME_ARG + JSON.stringify(chrome)]),
      ...(canSetUp() ? [] : [NO_SETUP_ARG]),
      APP_VERSION_ARG + app.getVersion(),
      ...(carried ? [LICENCES_ARG] : []),
    ]
  }

  /**
   * Answers what a window draws by Althar's own addresses, in its session: the pictures its threads show, the files its
   * viewer opens, each from its workspace, and the viewer's own code, from the bundle.
   */
  const serveIn = (protocol: Electron.Protocol, workspaceId: string | null, pictures: (request: Request) => Promise<Response>) => {
    protocol.handle(PICTURE_SCHEME, pictures)
    protocol.handle(
      FILE_SCHEME,
      serveFile((...asked) => options.readFile(workspaceId, ...asked), heicToJpeg()),
    )
    protocol.handle(VIEWER_SCHEME, serveViewerCode(join(here, '../renderer/assets')))
  }

  /* The workspace sessions that serve pictures already: a scheme is handled once in a session. */
  const pictureSessions = new Set<string>()

  /**
   * A window on a workspace draws the pictures its threads show by the same address a local one does; its session answers them
   * from a store of that workspace's own here, fetching what it doesn't hold from the workspace (main/workspaces/pictures.ts).
   */
  const servePicturesOf = (window: BrowserWindow, workspace: WindowWorkspace) => {
    const partition = workspacePartition(workspace)
    if (partition === undefined || workspace.kind === 'local' || pictureSessions.has(partition)) return
    pictureSessions.add(partition)
    const workspaceId = workspace.workspace.workspaceId
    serveIn(
      window.webContents.session.protocol,
      workspaceId,
      servePicture(join(options.profile(), 'home-pictures', workspaceId), resize, (digest) => options.readPicture(workspaceId, digest)),
    )
  }

  /**
   * Hands `to` the place `from` has: `to` shows where `from` was, at its size, and `from` is parked behind it, still on
   * its workspace. Where `from` is parked itself, the place is the window shown there.
   */
  const swap = (from: BrowserWindow, to: BrowserWindow) => {
    const shown = places.isParked(from) ? (places.shownBy(from) ?? from) : from
    places.shown(to, shown)
    // Leaving full screen, it hides once it has, unless the person has come back to it by then.
    takePlace(shown, to, quiet, () => standing(shown) && places.isParked(shown))
    focusedLast(windows, to)
  }

  /** Whether a window can still be shown or hidden: neither closing nor gone. */
  const standing = (window: BrowserWindow) => !window.isDestroyed() && !closingWindows.has(window)

  /** A window apart, a step down and to the right of the one it was asked from, so the two don't hide each other. */
  const beside = (window: BrowserWindow, from?: BrowserWindow) => {
    if (from === undefined || !standing(from)) return
    const { x, y, width, height } = from.getNormalBounds()
    window.setBounds({ x: x + 28, y: y + 28, width, height })
  }

  /**
   * Brings a window forward; where it's parked, it takes its place back from the window shown there, and where it's
   * coming, it's the latest pick there, to take the place once it has drawn.
   */
  const reveal = (window: BrowserWindow) => {
    if (places.isComing(window)) {
      places.ask(window)
      if (!quiet) app.focus({ steal: true })
      return { window, fresh: false }
    }
    const shown = places.isParked(window) ? places.shownBy(window) : undefined
    if (shown === undefined || !standing(shown)) {
      places.apart(window)
      return bringForward(
        new Set([window]),
        () => window,
        () => app.focus({ steal: true }),
        quiet,
      )
    }
    if (!quiet) app.focus({ steal: true })
    swap(shown, window)
    return { window, fresh: false }
  }

  /** Opens a window on a workspace, this computer's where none is said; `beside` a window, coming in its place until it has drawn. */
  const open = (workspace: WindowWorkspace = { kind: 'local' }, beside?: BrowserWindow) => {
    const partition = workspacePartition(workspace)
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
    places.add(window, beside)
    options.register(window, workspace)
    servePicturesOf(window, workspace)
    window.on('focus', () => focusedLast(windows, window))
    window.on('close', () => closingWindows.add(window))
    // The window's own buttons say maximize or restore by what the window is (windowOptions.ts).
    window.on('maximize', () => tell(window.webContents, 'althar:maximized', true))
    window.on('unmaximize', () => tell(window.webContents, 'althar:maximized', false))
    // In full screen macOS draws no traffic lights, so the bar keeps no room for them.
    window.on('enter-full-screen', () => tell(window.webContents, 'althar:full-screen', true))
    window.on('leave-full-screen', () => tell(window.webContents, 'althar:full-screen', false))
    window.on('closed', () => {
      windows.delete(window)
      // The window the person closed was every workspace parked behind it too.
      for (const parked of places.gone(window)) if (standing(parked)) parked.close()
      // The pages it showed stay, hidden, for a window opened after to show again.
      options.hidePages(window)
      if (windows.size === 0) options.lastClosed()
    })
    // As its document is parsed, its scripts run and listening for the port (main.tsx), not once its fonts and pictures are in too.
    window.webContents.on('dom-ready', () => options.connect(window))
    // A document of the window's gone, as it reloads when the runtime restarts, takes with it what said where its pages show: they hide until the new one says.
    window.webContents.on('did-navigate', () => options.hidePages(window))
    // Opened beside a window, it takes the place once it has drawn, so the place never shows an empty page: where it's still
    // the person's latest pick there. Overtaken by a later one, it waits parked behind, drawn; apart, it shows on its own.
    window.once('ready-to-show', () => {
      if (!standing(window)) return
      const from = places.ready(window)
      if (from !== undefined) {
        if (standing(from)) swap(from, window)
        return
      }
      if (places.isParked(window)) return
      if (quiet) window.showInactive()
      else window.show()
    })
    window.on('show', options.opened)
    window.on('focus', options.opened)
    // The window shows Althar and nothing else: links open in the browser, and the window never goes anywhere.
    window.webContents.setWindowOpenHandler(({ url, features }) => {
      if (options.preview(window, url)) return { action: 'deny' }
      const remote = !isLocal(window)
      const allowed = remote ? remoteExternalUrl(url) : url
      // Only a thread's link, which Settings › Browser sends out, may be plain http to the web; every other caller keeps the narrower rule.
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

  /**
   * Brings a window on this computer's workspace forward, a window there is or a new one, from wherever the person is: one
   * shown before one parked, and a parked one takes its place back.
   */
  const forwardLocal = () => {
    const available = [...availableWindows(local(), closingWindows)]
    const window = available.findLast(places.isShown) ?? available.at(-1)
    if (window === undefined)
      return bringForward(
        new Set<BrowserWindow>(),
        () => open(),
        () => app.focus({ steal: true }),
        quiet,
      )
    return reveal(window)
  }

  /** Brings Althar's window forward as it is, on whatever workspace it's on, from wherever the person is: this computer's where none shows. */
  const forward = () => {
    const shown = new Set([...availableWindows(windows, closingWindows)].filter(places.isShown))
    return shown.size > 0
      ? bringForward(
          shown,
          () => open(),
          () => app.focus({ steal: true }),
          quiet,
        )
      : forwardLocal()
  }

  /**
   * Brings a window on this computer's workspace forward, a parked one taking its place back, and tells its page, once the
   * page is there to hear it: a new window's, or one still loading, once it has loaded.
   */
  const forwardTelling = (told: (contents: WebContents) => void) => {
    const { window, fresh } = forwardLocal()
    const send = () => told(window.webContents)
    if (fresh || window.webContents.isLoading()) window.webContents.once('did-finish-load', send)
    else send()
  }

  // Whether the window is maximized, as its own buttons ask.
  answer('althar:maximized', (event) => BrowserWindow.fromWebContents(event.sender)?.isMaximized() ?? false)
  answer('althar:full-screen', (event) => BrowserWindow.fromWebContents(event.sender)?.isFullScreen() ?? false)
  // A terminal's paste key (Ctrl+V on Windows, Ctrl+Shift+V on Linux): the clipboard pasted where the window's focus is, as the Edit menu's Paste does.
  hear('althar:paste', (event) => {
    if (mine(event.sender)) event.sender.paste()
  })

  // A task a link names isn't on the workspace a window is on (or it couldn't say): the next workspace is asked, as it is, a saved one with no
  // window in a window opened for it, and this computer's, once none is left, says so (linkHunt.ts).
  const workspaceKey = (contents: WebContents) => {
    const workspace = options.workspaceOf(contents.id)
    return workspace.kind === 'local' ? 'local' : workspace.workspace.workspaceId
  }
  const hunts = linkHunts<BrowserWindow>({
    windows: () =>
      [...availableWindows(windows, closingWindows)].map((window) => ({
        window,
        workspace: workspaceKey(window.webContents),
        shown: places.isShown(window),
      })),
    saved: async () =>
      (await options.savedWorkspaces()).map((workspace) => ({
        workspace: workspace.workspaceId,
        open: () => open({ kind: workspace.https === undefined ? 'ssh' : 'https', workspace }),
      })),
    tell: (window, link, hunt, fresh) => {
      const send = () => tell(window.webContents, 'althar:link', link, hunt)
      if (fresh || window.webContents.isLoading()) window.webContents.once('did-finish-load', send)
      else send()
    },
    nowhere: (link, hunt) => forwardTelling((contents) => tell(contents, 'althar:link', link, hunt)),
    closing: (window, then) => {
      window.once('closed', then)
      return () => void window.off('closed', then)
    },
    close: (window) => {
      if (standing(window)) window.close()
    },
    later: (ms, then) => {
      const timer = setTimeout(then, ms)
      return () => clearTimeout(timer)
    },
  })
  hear(
    'althar:link-missed',
    (event, hunt: unknown, task: unknown, project: unknown, tried: unknown, unreached: unknown, unsearched: unknown) => {
      const window = BrowserWindow.fromWebContents(event.sender)
      if (window !== null && mine(event.sender))
        hunts.missed(window, workspaceKey(event.sender), hunt, task, project, tried, unreached, unsearched)
    },
  )
  // The window a link was passed on to has the task: it comes forward, and nothing before it did, unless a newer link has taken over.
  answer('althar:link-found', (event, hunt: unknown) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    if (window === null || !mine(event.sender) || !hunts.found(window, hunt)) return false
    reveal(window)
    return true
  })

  // The window's own buttons, from its strip: close, minimize, or maximize and back (windowOptions.ts names the chrome).
  hear('althar:window', (event, action: unknown) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    if (window === null) return
    if (action === 'close') window.close()
    // A workspace's window going back: the window parked behind it, the one it came from, takes its place back; none, it closes.
    else if (action === 'back') {
      const behind = places.behind(window)
      if (behind !== undefined && standing(behind)) swap(window, behind)
      else window.close()
    } else if (action === 'minimize') window.minimize()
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
    /** Whether web contents are one of Althar's own windows on this computer's workspace. */
    mineLocal: (contents: WebContents) => mine(contents) && options.workspaceOf(contents.id).kind === 'local',
    local,
    /** Whether one of Althar's windows has focus, on any screen. */
    inFront: () => {
      const focused = BrowserWindow.getFocusedWindow()
      return focused !== null && windows.has(focused)
    },
    /** Opens a window on a workspace, this computer's where none is said. */
    open,
    /**
     * A workspace's window, as its menu, Manage workspaces or connecting one asks, from the window `from` (its web contents' id): the
     * workspace takes that window's place, its own window coming out from behind it where it's parked there or elsewhere, or
     * opening there; or brought forward where it's shown in another window already. `apart`, or asked from no window, it
     * has a window of its own: brought forward, or opened beside. On one of its projects, or on New project, which its
     * preload holds until the page listens: with a folder of its own computer picked there, by its path, where one is given.
     */
    openWorkspace: (workspace: WindowWorkspace, projectId?: string, fresh?: boolean, from?: number, apart = false, folder?: string) => {
      const on = (window: BrowserWindow) => {
        const current = options.workspaceOf(window.webContents.id)
        return workspace.kind === 'local'
          ? current.kind === 'local'
          : current.kind !== 'local' && current.workspace.id === workspace.workspace.id
      }
      const asking = from === undefined ? undefined : [...windows].find((window) => standing(window) && window.webContents.id === from)
      // Its window shown, or else the last parked: one already there is never opened twice.
      const all = [...windows].filter((window) => standing(window) && on(window))
      const existing = all.findLast((window) => !places.isParked(window)) ?? all.at(-1)
      const tellIt = (window: BrowserWindow, loading: boolean) => {
        const say = (send: () => void) => (loading ? window.webContents.once('did-finish-load', send) : send())
        if (projectId !== undefined) say(() => tell(window.webContents, 'althar:workspaces-project', projectId))
        if (fresh === true) say(() => tell(window.webContents, 'althar:workspaces-new-project', ...(folder === undefined ? [] : [folder])))
      }
      if (existing !== undefined) {
        // A pick that keeps the window where it is, or brings forward a workspace shown elsewhere, is the latest from it: a
        // workspace still drawing to take its place is overtaken, and waits parked once drawn.
        const overtaking = asking !== undefined && !apart && !places.isComing(existing) && !places.isParked(existing)
        if (overtaking) places.overtake(asking)
        if (existing === asking) return tellIt(existing, false)
        // Still drawing: picked again, it's the latest pick where it was asked from, to take that place once drawn; apart,
        // it shows on its own once drawn.
        if (places.isComing(existing)) {
          if (apart) {
            places.apart(existing)
            beside(existing, asking)
          } else places.ask(existing, asking)
          return tellIt(existing, existing.webContents.isLoading())
        }
        if (asking !== undefined && !apart && places.isParked(existing)) swap(asking, existing)
        else if (apart && places.isParked(existing)) {
          places.apart(existing)
          beside(existing, asking)
          bringForward(
            new Set([existing]),
            () => existing,
            () => app.focus({ steal: true }),
            quiet,
          )
        } else
          bringForward(
            new Set([existing]),
            () => existing,
            () => app.focus({ steal: true }),
            quiet,
          )
        return tellIt(existing, existing.webContents.isLoading())
      }
      // Its preload holds the project, or New project, until the page listens, once the window has drawn its first projects.
      const opened = asking === undefined || apart ? open(workspace) : open(workspace, asking)
      if (apart) beside(opened, asking)
      tellIt(opened, true)
    },
    /** Brings Althar's window forward as it is, on whatever workspace it's on. */
    bringForward: forward,
    /** Brings a window on this computer's workspace forward, a parked one taking its place back. */
    bringForwardLocal: forwardLocal,
    /**
     * Brings the window forward on a thread, as a notification or the edge asks. `asked` is a prompt the thread raised itself: the
     * window comes forward, but stays where it was where the thread is an aside, whose prompt shows in place.
     */
    openThread: (threadId: string, asked = false) => forwardTelling((contents) => tell(contents, 'althar:open', threadId, asked)),
    /** Brings the window forward on a link that drafts a task in a project or opens a task, or on why it can't be followed (appLinks.ts). */
    openLink: (link: AppLink) => {
      // A task's link begins a look for it, this computer's window first; any other link has none.
      const hunt = link.kind === 'task' ? hunts.begin() : undefined
      forwardTelling((contents) => tell(contents, 'althar:link', link, hunt))
    },
    /** A workspace's name, as the person keeps it, by its identity: from a window open on it, where one is. */
    workspaceName: (workspaceId: string) => {
      for (const window of windows) {
        if (window.isDestroyed()) continue
        const current = options.workspaceOf(window.webContents.id)
        if (current.kind !== 'local' && current.workspace.workspaceId === workspaceId) return current.workspace.name
      }
      return undefined
    },
    /** Brings a workspace's window forward on one of its threads, as a notification of the workspace's asks; none where no window is on it now. */
    openWorkspaceThread: (workspaceId: string, threadId: string) => {
      const on = [...availableWindows(windows, closingWindows)].filter((one) => {
        const current = options.workspaceOf(one.webContents.id)
        return current.kind !== 'local' && current.workspace.workspaceId === workspaceId
      })
      const window = on.findLast(places.isShown) ?? on.at(-1)
      if (window === undefined) return
      reveal(window)
      const send = () => tell(window.webContents, 'althar:open', threadId, false)
      if (window.webContents.isLoading()) window.webContents.once('did-finish-load', send)
      else send()
    },
    /** Opens Manage workspaces in the window in front, or in Althar's window brought forward. */
    showWorkspaces: () => {
      const focused = BrowserWindow.getFocusedWindow()
      const window = focused !== null && mine(focused.webContents) ? focused : forward().window
      tell(window.webContents, 'althar:workspaces-open')
    },
    /** Starts following the desktop the windows sit on, once the app is ready. */
    followDesktop: startDesktopLook,
    /** Answers this computer's windows' own addresses: pictures from the artifact store the runtime keeps in the profile, by digest, and files. */
    serveHere: () => serveIn(protocol, null, servePicture(join(options.profile(), 'artifacts'), resize)),
  }
}

export type Windows = ReturnType<typeof startWindows>
