import { type AttentionEvent, nudgeBodyOf } from '@althar/contracts'
import { words } from '@althar/words'
import { app, BrowserWindow, Notification, powerMonitor, powerSaveBlocker, shell, type WebContents } from 'electron'

import type { Logs } from '../diagnostics/logs'
import { answer, tell } from '../ipc/ipc'
import type { AppPreferences } from '../preferences/appPreferences'
import { connectSessionBus } from '../system/sessionBus'
import { keepingAwake, type Power } from './awake'
import type { HeldPreferences } from '../preferences/heldPreferences'
import { holdThroughPortal } from './inhibit'
import { dockCount, NOTIFICATION_SETTINGS, notificationsHeard, notificationsShown, type NotificationsState, soundOf, tells } from './notify'

/*
 * What the runtime says needs the person (its `Nudges`, each by its kind),
 * outside the window: a notification of each kind they want told, unless
 * they are looking at the window, where it shows already; how many things
 * wait, on the Dock while its count is on and at the edge; never progress.
 * And whether any work runs, to keep this computer awake by (awake.ts) and to
 * hold an update back; where the system won't hold it, Settings says so. Each
 * workspace a window is open on says the same, heard through a connection of
 * main's own (main/workspaces/attention.ts): its notifications open the thread
 * in that workspace's window, and its count joins this computer's on the Dock;
 * its work runs on the workspace, so it keeps nothing here awake.
 * And, for Settings, whether the system shows Althar's notifications, as each
 * one says (notify.ts), a test notification, and the system's settings for
 * them (DEV-142).
 */

export interface AttentionOptions {
  readonly preferences: Pick<HeldPreferences, 'now'>
  /** Which workspace a window is on, by its web contents' id: `local`, or the workspace's identity. One of its windows in front shows what it says already. */
  readonly workspaceOf: (id: number) => string
  /** Brings the window forward on a thread, as a notification clicked asks. */
  readonly openThread: (threadId: string) => void
  /** Brings a workspace's window forward on a thread of the workspace's, as a notification of the workspace's clicked asks. */
  readonly openWorkspaceThread: (workspaceId: string, threadId: string) => void
  /** A workspace's name, as the person keeps it here, by its identity: what its notifications start with. */
  readonly workspaceName: (workspaceId: string) => string | undefined
  /** Whether work runs, for updates: nothing restarts into one while it does. */
  readonly working: (now: boolean) => void
  /** How many things wait, for the edge's mark. */
  readonly waiting: (count: number) => void
  /** Whether a page is one of Althar's own windows, which alone send a test or open the system's settings, and are told what changed. */
  readonly mine: (contents: WebContents) => boolean
  /** Althar runs in a Flatpak (`FLATPAK_ID`): it keeps this computer awake through the desktop's Inhibit portal (inhibit.ts). */
  readonly flatpak: boolean
  /** Main's log, for a hold the system refused. */
  readonly logs: Pick<Logs, 'info' | 'warn'>
}

/** Electron's blocker: the Mac's app-suspension assertion, and its like on Windows and on Linux outside a Flatpak. */
const appSuspension: Power['hold'] = () => {
  const id = powerSaveBlocker.start('prevent-app-suspension')
  return () => powerSaveBlocker.stop(id)
}

export const startAttention = (options: AttentionOptions) => {
  const { preferences } = options
  /* Notifications the person may still click: kept, so they aren't collected before then. */
  const shown = notificationsShown<Notification>()

  /* Whether the system shows them, as each says; Althar's windows are told as it changes, for Settings. */
  const allowed = notificationsHeard(process.platform, () => {
    for (const window of BrowserWindow.getAllWindows())
      if (!window.isDestroyed() && options.mine(window.webContents)) tell(window.webContents, 'althar:notifications', state())
  })
  const state = (): NotificationsState => ({
    platform: process.platform,
    notifications: allowed.now(),
    settings: NOTIFICATION_SETTINGS[process.platform] !== undefined,
  })
  /* The test Settings last sent, kept so it isn't collected before it says what became of it. */
  let test: Notification | undefined

  /*
   * This computer held awake while work runs, by the app-suspension blocker, or in a Flatpak the Inhibit portal: the
   * display may still sleep. Where the system refuses, Althar's windows are told, for the line beside the setting.
   */
  const awake = keepingAwake(
    {
      hold: options.flatpak
        ? holdThroughPortal({ connect: () => connectSessionBus(), reason: () => words.main.attention.awake.reason })
        : appSuspension,
      onBattery: () => powerMonitor.isOnBatteryPower(),
    },
    (refused, why) => {
      if (refused) options.logs.warn('This computer can’t be kept awake', { why: why ?? '' })
      else options.logs.info('This computer is kept awake again')
      for (const window of BrowserWindow.getAllWindows())
        if (!window.isDestroyed() && options.mine(window.webContents)) tell(window.webContents, 'althar:awake-refused', refused)
    },
  )
  answer('althar:awake-refused', () => awake.refused())

  /* How many things wait, as the runtime last said, for the Dock's count as it is turned on and off. */
  let waiting = 0
  /* And on each workspace a window is open on, as it last said: the Dock counts them with this computer's. */
  const workspacesWaiting = new Map<string, number>()
  const waitingEverywhere = () => [...workspacesWaiting.values()].reduce((sum, count) => sum + count, waiting)

  /**
   * A notification of what a runtime says needs the person, of a kind they want told: unless they are looking at a window
   * on that runtime's workspace (`local` for this computer's), where it shows already. Pressed, it opens the thread there.
   * One of a workspace's starts with the workspace's name as the person keeps it, which the workspace doesn't say: a workspace can't pass one
   * of its own off as this computer's. Its body is said here, in the app's language, from the sentence the workspace names.
   */
  const notify = (event: AttentionEvent, workspace: string, open: (threadId: string) => void) => {
    if (event._tag !== 'Nudge' || typeof event.title !== 'string' || typeof event.body !== 'string' || typeof event.threadId !== 'string')
      return
    const focused = BrowserWindow.getFocusedWindow()
    if (
      !tells(event.kind, preferences.now()) ||
      (focused !== null && options.workspaceOf(focused.webContents.id) === workspace) ||
      !Notification.isSupported()
    )
      return
    const { threadId } = event
    const title =
      workspace === 'local' ? event.title : words.main.attention.notifications.fromHome(options.workspaceName(workspace), event.title)
    // Its body in the app's language, by the sentence the workspace says it is; as the workspace wrote it where this app doesn't know it.
    const notification = new Notification({ title, body: nudgeBodyOf(event), ...soundOf(preferences.now()) })
    notification.on('click', () => {
      shown.drop(threadId, notification)
      open(threadId)
    })
    notification.on('close', () => shown.drop(threadId, notification))
    allowed.watch(notification)
    shown.add(threadId, notification)
    notification.show()
  }

  // Whether the system shows them, as far as it has said.
  answer('althar:notifications-state', () => state())
  // A notification now, with the sound Althar's have, whatever the switches say and though the window is in front: what
  // becomes of it says whether they're on. The test before it goes, as this one takes its place.
  answer('althar:notifications-test', (event) => {
    if (!options.mine(event.sender) || !Notification.isSupported()) return
    const said = words.main.attention.notifications.test
    const notification = new Notification({ title: said.title, body: said.body, ...soundOf(preferences.now()) })
    allowed.watch(notification)
    test?.close()
    test = notification
    notification.show()
  })
  // The system's notification settings, where it has them; what was heard may not hold once the person has been there.
  answer('althar:notifications-settings', async (event) => {
    const url = NOTIFICATION_SETTINGS[process.platform]
    if (!options.mine(event.sender) || url === undefined) return false
    await shell.openExternal(url)
    allowed.forget()
    return true
  })

  return {
    /** What the runtime says, as it says it. */
    heard: (event: AttentionEvent) => {
      if (event._tag === 'Working' && typeof event.working === 'boolean') {
        // Nothing restarts into an update while work runs.
        options.working(event.working)
        return awake.working(event.working)
      }
      if (event._tag === 'Waiting' && typeof event.count === 'number') {
        waiting = event.count
        options.waiting(event.count)
        return void app.setBadgeCount(dockCount(waitingEverywhere(), preferences.now()))
      }
      notify(event, 'local', options.openThread)
    },
    /** What a workspace a window is open on says, as it says it. */
    workspaceHeard: (workspaceId: string, event: AttentionEvent) => {
      if (event._tag === 'Waiting' && typeof event.count === 'number') {
        workspacesWaiting.set(workspaceId, event.count)
        return void app.setBadgeCount(dockCount(waitingEverywhere(), preferences.now()))
      }
      notify(event, workspaceId, (threadId) => options.openWorkspaceThread(workspaceId, threadId))
    },
    /** A workspace no longer heard: what it said waits isn't known, so the Dock counts it no more. */
    workspaceGone: (workspaceId: string) => {
      if (workspacesWaiting.delete(workspaceId)) app.setBadgeCount(dockCount(waitingEverywhere(), preferences.now()))
    },
    /** The runtime went: nothing runs without it, and a new one says again. */
    stopped: () => {
      awake.working(false)
      options.working(false)
    },
    /** How many things wait, as the runtime and each workspace heard last said. */
    waiting: waitingEverywhere,
    /** The person's choices on keeping this computer awake, as kept. */
    wants: (now: AppPreferences) => awake.wants(now),
    /** The Dock's count, as the person has it. */
    count: (now: AppPreferences) => app.setBadgeCount(dockCount(waitingEverywhere(), now)),
    /** Follows the power source, once the app is ready: plugged in or on battery changes whether this computer is held awake. */
    followPower: () => {
      powerMonitor.on('on-battery', awake.powerChanged)
      powerMonitor.on('on-ac', awake.powerChanged)
      // Linux may not say when the power source changes, so there it is looked at again each minute too.
      if (process.platform === 'linux') setInterval(awake.powerChanged, 60_000).unref()
    },
  }
}
