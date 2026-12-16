import { type AttentionEvent, nudgeBodyOf } from '@althar/contracts'
import { words } from '@althar/words'
import { app, BrowserWindow, Notification, powerMonitor, powerSaveBlocker } from 'electron'

import type { AppPreferences } from '../preferences/appPreferences'
import { keepingAwake } from './awake'
import type { HeldPreferences } from '../preferences/heldPreferences'
import { dockCount, notificationsShown, soundOf, tells } from './notify'

/*
 * What the runtime says needs the person (its `Nudges`, each by its kind),
 * outside the window: a notification of each kind they want told, unless
 * they are looking at the window, where it shows already; how many things
 * wait, on the Dock while its count is on and at the edge; never progress.
 * And whether any work runs, to keep the Mac awake by (awake.ts) and to hold
 * an update back. Each home a window is open on says the same, heard through
 * a connection of main's own (main/homes/attention.ts): its notifications open
 * the thread in that home's window, and its count joins this computer's on
 * the Dock; its work runs on the home, so it keeps nothing here awake.
 */

export interface AttentionOptions {
  readonly preferences: Pick<HeldPreferences, 'now'>
  /** Which home a window is on, by its web contents' id: `local`, or the home's identity. One of its windows in front shows what it says already. */
  readonly homeOf: (id: number) => string
  /** Brings the window forward on a thread, as a notification clicked asks. */
  readonly openThread: (threadId: string) => void
  /** Brings a home's window forward on a thread of the home's, as a notification of the home's clicked asks. */
  readonly openHomeThread: (homeId: string, threadId: string) => void
  /** A home's name, as the person keeps it here, by its identity: what its notifications start with. */
  readonly homeName: (homeId: string) => string | undefined
  /** Whether work runs, for updates: nothing restarts into one while it does. */
  readonly working: (now: boolean) => void
  /** How many things wait, for the edge's mark. */
  readonly waiting: (count: number) => void
}

export const startAttention = (options: AttentionOptions) => {
  const { preferences } = options
  /* Notifications the person may still click: kept, so they aren't collected before then. */
  const shown = notificationsShown<Notification>()

  /* The Mac held awake while work runs, by the app-suspension blocker: the display may still sleep. */
  const awake = keepingAwake({
    hold: () => powerSaveBlocker.start('prevent-app-suspension'),
    release: (id) => powerSaveBlocker.stop(id),
    onBattery: () => powerMonitor.isOnBatteryPower(),
  })

  /* How many things wait, as the runtime last said, for the Dock's count as it is turned on and off. */
  let waiting = 0
  /* And on each home a window is open on, as it last said: the Dock counts them with this computer's. */
  const homesWaiting = new Map<string, number>()
  const waitingEverywhere = () => [...homesWaiting.values()].reduce((sum, count) => sum + count, waiting)

  /**
   * A notification of what a runtime says needs the person, of a kind they want told: unless they are looking at a window
   * on that runtime's home (`local` for this computer's), where it shows already. Pressed, it opens the thread there.
   * One of a home's starts with the home's name as the person keeps it, which the home doesn't say: a home can't pass one
   * of its own off as this computer's. Its body is said here, in the app's language, from the sentence the home names.
   */
  const notify = (event: AttentionEvent, home: string, open: (threadId: string) => void) => {
    if (event._tag !== 'Nudge' || typeof event.title !== 'string' || typeof event.body !== 'string' || typeof event.threadId !== 'string')
      return
    const focused = BrowserWindow.getFocusedWindow()
    if (
      !tells(event.kind, preferences.now()) ||
      (focused !== null && options.homeOf(focused.webContents.id) === home) ||
      !Notification.isSupported()
    )
      return
    const { threadId } = event
    const title = home === 'local' ? event.title : words.main.attention.notifications.fromHome(options.homeName(home), event.title)
    // Its body in the app's language, by the sentence the home says it is; as the home wrote it where this app doesn't know it.
    const notification = new Notification({ title, body: nudgeBodyOf(event), ...soundOf(preferences.now()) })
    notification.on('click', () => {
      shown.drop(threadId, notification)
      open(threadId)
    })
    notification.on('close', () => shown.drop(threadId, notification))
    shown.add(threadId, notification)
    notification.show()
  }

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
    /** What a home a window is open on says, as it says it. */
    homeHeard: (homeId: string, event: AttentionEvent) => {
      if (event._tag === 'Waiting' && typeof event.count === 'number') {
        homesWaiting.set(homeId, event.count)
        return void app.setBadgeCount(dockCount(waitingEverywhere(), preferences.now()))
      }
      notify(event, homeId, (threadId) => options.openHomeThread(homeId, threadId))
    },
    /** A home no longer heard: what it said waits isn't known, so the Dock counts it no more. */
    homeGone: (homeId: string) => {
      if (homesWaiting.delete(homeId)) app.setBadgeCount(dockCount(waitingEverywhere(), preferences.now()))
    },
    /** The runtime went: nothing runs without it, and a new one says again. */
    stopped: () => {
      awake.working(false)
      options.working(false)
    },
    /** How many things wait, as the runtime and each home heard last said. */
    waiting: waitingEverywhere,
    /** The person's choices on keeping the Mac awake, as kept. */
    wants: (now: AppPreferences) => awake.wants(now),
    /** The Dock's count, as the person has it. */
    count: (now: AppPreferences) => app.setBadgeCount(dockCount(waitingEverywhere(), now)),
    /** Follows the power source, once the app is ready: plugged in or on battery changes whether the Mac is held awake. */
    followPower: () => {
      powerMonitor.on('on-battery', awake.powerChanged)
      powerMonitor.on('on-ac', awake.powerChanged)
      // Linux may not say when the power source changes, so there it is looked at again each minute too.
      if (process.platform === 'linux') setInterval(awake.powerChanged, 60_000).unref()
    },
  }
}
