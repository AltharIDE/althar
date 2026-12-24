import { words } from '@althar/words'
import { app, autoUpdater as squirrel, BrowserWindow, dialog } from 'electron'
import updater from 'electron-updater'
import { join } from 'node:path'

import { answer } from '../ipc/ipc'
import { follow, orPatches } from './channel'
import { runsHere } from './runsHere'
import { putsInOneStep } from './appImage'
import { tried, triedZip, type TrialPort, trying } from './trial'
import { checkFor, SETTLE, type UpdateGlance, type Updates, updating } from './updates'

/*
 * The updater wired to Electron (ADR-024): electron-updater reads the feed,
 * althar-mac.yml on the repository's latest GitHub Release, and downloads
 * the zip it names; Squirrel.Mac checks the new app is signed as this one
 * is, and puts it in place, to install when Althar restarts or quits. On
 * Windows the feed is althar.yml and the download the NSIS installer, which
 * runs silently as Althar quits; on Linux, althar-linux.yml and the
 * AppImage. There, the update is ready once it is down. Checks run a little
 * after launch, then every four hours, and from the app menu. Only a
 * packaged app updates.
 *
 * ALTHAR_UPDATE_FEED points the updater at another feed instead, an address
 * on this Mac alone: for testing an update against a local server. Squirrel
 * still takes only an update signed as the running app is.
 */

const FIRST_CHECK = 10_000
const EVERY = 4 * 60 * 60 * 1000

/** A feed for testing, at an address on this Mac alone; null for none, or for any other address. */
export const testFeed = (value: string | undefined): string | null => {
  if (value === undefined || value === '') return null
  try {
    const url = new URL(value)
    return url.protocol === 'http:' && ['127.0.0.1', 'localhost', '[::1]'].includes(url.hostname) ? url.toString() : null
  } catch {
    return null
  }
}

/** Starts checking for updates, and says what a window shows of them as it changes. */
export const startUpdates = (
  changed: (glance: UpdateGlance) => void,
  opened: Promise<void> = Promise.resolve(),
  timing: (stage: string, duration?: number) => void = () => {},
  trial: Pick<TrialPort, 'left' | 'failed'> = { left: () => {}, failed: () => {} },
): Updates => {
  const { autoUpdater } = updater
  autoUpdater.autoDownload = true
  // Squirrel puts a downloaded update in place at once, and it installs as Althar quits.
  autoUpdater.autoInstallOnAppQuit = true
  autoUpdater.allowPrerelease = false
  if (process.env.APPIMAGE !== undefined) putsInOneStep(autoUpdater)
  follow(autoUpdater)
  const feed = testFeed(process.env.ALTHAR_UPDATE_FEED)
  if (feed !== null) autoUpdater.setFeedURL({ provider: 'generic', url: feed })

  /** Whether what the feed named last can't be on this computer. */
  let left = false
  const updates = updating(
    {
      check: async () => {
        timing('updater-start')
        const began = performance.now()
        try {
          return await orPatches(
            autoUpdater,
            () => {
              left = false
              return checkFor(autoUpdater)
            },
            () => left,
          )
        } finally {
          timing('updater-done', Math.round(performance.now() - began))
        }
      },
      // On Windows the installer runs silently and opens the new version; elsewhere these say nothing.
      install: () => autoUpdater.quitAndInstall(process.platform === 'win32', process.platform === 'win32'),
      settle: () => new Promise((resolve) => setTimeout(resolve, SETTLE)),
    },
    changed,
  )
  const trials = trying(autoUpdater, {
    platform: process.platform,
    tries: (file) => (process.platform === 'darwin' ? triedZip(file, join(process.execPath, '../../..')) : tried(file)),
    // On a Mac electron-updater still serves the zip it was about to give Squirrel, which is asked for it now.
    place: () => (process.platform === 'darwin' ? squirrel.checkForUpdates() : updates.staged()),
    left: (version, why) => {
      updates.left()
      trial.left(version, why)
    },
    failed: trial.failed,
  })
  const { isUpdateSupported } = autoUpdater
  autoUpdater.isUpdateSupported = async (info) => {
    const fits = runsHere(info) && trials.wanted(info) && (await isUpdateSupported(info))
    left = !fits
    return fits
  }
  autoUpdater.on('checking-for-update', updates.checking)
  autoUpdater.on('update-available', (info) => updates.available(info.version))
  autoUpdater.on('update-not-available', updates.none)
  autoUpdater.on('error', (error) => updates.failed(error.message))
  // On a Mac, electron-updater's own update-downloaded comes as the zip is down; Squirrel's, once it has checked the app and put it in place.
  // Elsewhere Squirrel has no part, and the download is the update: the installer or AppImage runs as Althar quits.
  // A version that can be tried is tried before either (trial.ts).
  if (process.platform === 'darwin') squirrel.on('update-downloaded', updates.staged)
  autoUpdater.on('update-downloaded', (event) => void trials.downloaded(event))

  void opened.then(() => {
    setTimeout(() => void updates.check(), FIRST_CHECK)
    setInterval(() => void updates.check(), EVERY).unref()
  })
  return updates
}

/** The words of the app menu's check, as a dialog says what it found. */
export const checkText = {
  get current() {
    return words.main.app.updates.current
  },
  get currentDetail() {
    return words.main.app.updates.currentDetail
  },
  get downloading() {
    return words.main.app.updates.downloading
  },
  get downloadingDetail() {
    return words.main.app.updates.downloadingDetail
  },
  get ready() {
    return words.main.app.updates.ready
  },
  get readyDetail() {
    return words.main.app.updates.readyDetail
  },
  get readyWorking() {
    return words.main.app.updates.readyWorking
  },
  get restart() {
    return words.main.app.updates.restart
  },
  get later() {
    return words.main.app.updates.later
  },
  get ok() {
    return words.main.app.updates.ok
  },
  get failed() {
    return words.main.app.updates.failed
  },
}

/** The app menu's Check for Updates…: checks now, and says in a dialog what it found, with Restart where an update is ready and nothing runs. */
export const checkNow = async (updates: Updates) => {
  const found = await updates.check()
  const window = BrowserWindow.getFocusedWindow()
  const show = (options: Electron.MessageBoxOptions) =>
    window === null ? dialog.showMessageBox(options) : dialog.showMessageBox(window, options)
  switch (found.kind) {
    case 'none':
    case 'checking':
      return void show({
        type: 'info',
        message: checkText.current,
        detail: checkText.currentDetail(app.getVersion()),
        buttons: [checkText.ok],
      })
    case 'downloading':
      return void show({
        type: 'info',
        message: checkText.downloading(found.version),
        detail: checkText.downloadingDetail,
        buttons: [checkText.ok],
      })
    case 'failed':
      return void show({ type: 'warning', message: checkText.failed, detail: found.why, buttons: [checkText.ok] })
    case 'ready': {
      if (updates.glance().working)
        return void show({ type: 'info', message: checkText.ready(found.version), detail: checkText.readyWorking, buttons: [checkText.ok] })
      const { response } = await show({
        type: 'info',
        message: checkText.ready(found.version),
        detail: checkText.readyDetail,
        buttons: [checkText.restart, checkText.later],
        defaultId: 0,
        cancelId: 1,
      })
      if (response === 0) void updates.restart()
    }
  }
}

/**
 * Updates as main holds them: none until the app is ready, and none at all but in a packaged app that updates itself. The
 * window's channels answer either way: what it shows of an update ready to install (null where the app doesn't update, as
 * in development), restarting into it at the person's word, only while no work runs, and About's Check for updates, whose
 * dialog says what it found, as the app menu's does.
 */
export const holdUpdates = () => {
  let updates: Updates | undefined
  answer('althar:update', () => updates?.glance() ?? null)
  answer('althar:update-restart', () => updates?.restart() ?? false)
  answer('althar:update-check', async () => {
    if (updates !== undefined) await checkNow(updates)
  })
  return {
    /**
     * A packaged app looks for updates, and tells `changed` as one is ready, once `opened` settles. electron-updater supports
     * the Mac's zip, Windows' NSIS installer and the Linux AppImage; deb/rpm use their package managers.
     */
    start: (
      changed: (glance: UpdateGlance) => void,
      opened: Promise<void>,
      timing: (stage: string, duration?: number) => void,
      trial: Pick<TrialPort, 'left' | 'failed'>,
    ) => {
      if (
        app.isPackaged &&
        (process.platform === 'darwin' ||
          process.platform === 'win32' ||
          (process.platform === 'linux' && process.env.APPIMAGE !== undefined))
      )
        updates = startUpdates(changed, opened, timing, trial)
    },
    /** Whether work runs: nothing restarts into an update while it does. */
    working: (now: boolean) => updates?.working(now),
    /** The version of the update that waits to install; null for none. */
    ready: () => updates?.glance().ready ?? null,
    /** The app menu's Check for Updates…, where the app updates itself. */
    check: () => {
      const checking = updates
      return checking === undefined ? undefined : () => void checkNow(checking)
    },
  }
}
