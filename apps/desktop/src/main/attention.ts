import type { AttentionEvent } from '@althar/contracts'
import { app, BrowserWindow, Notification, powerMonitor, powerSaveBlocker } from 'electron'

import type { AppPreferences } from './appPreferences'
import { keepingAwake } from './awake'
import type { HeldPreferences } from './heldPreferences'
import { dockCount, notificationsShown, soundOf, tells } from './notify'

/*
 * What the runtime says needs the person (its `Nudges`, each by its kind),
 * outside the window: a notification of each kind they want told, unless
 * they are looking at the window, where it shows already; how many things
 * wait, on the Dock while its count is on and at the edge; never progress.
 * And whether any work runs, to keep the Mac awake by (awake.ts) and to hold
 * an update back.
 */

export interface AttentionOptions {
  readonly preferences: Pick<HeldPreferences, 'now'>
  /** Whether a window's home, by its web contents' id, is this computer's: one of its windows in front shows it already. */
  readonly onThisComputer: (id: number) => boolean
  /** Brings the window forward on a thread, as a notification clicked asks. */
  readonly openThread: (threadId: string) => void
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
        return void app.setBadgeCount(dockCount(waiting, preferences.now()))
      }
      if (event._tag !== 'Nudge' || typeof event.title !== 'string' || typeof event.body !== 'string' || typeof event.threadId !== 'string')
        return
      const focused = BrowserWindow.getFocusedWindow()
      if (
        !tells(event.kind, preferences.now()) ||
        (focused !== null && options.onThisComputer(focused.webContents.id)) ||
        !Notification.isSupported()
      )
        return
      const { threadId } = event
      const notification = new Notification({ title: event.title, body: event.body, ...soundOf(preferences.now()) })
      notification.on('click', () => {
        shown.drop(threadId, notification)
        options.openThread(threadId)
      })
      notification.on('close', () => shown.drop(threadId, notification))
      shown.add(threadId, notification)
      notification.show()
    },
    /** The runtime went: nothing runs without it, and a new one says again. */
    stopped: () => {
      awake.working(false)
      options.working(false)
    },
    /** How many things wait, as the runtime last said. */
    waiting: () => waiting,
    /** The person's choices on keeping the Mac awake, as kept. */
    wants: (now: AppPreferences) => awake.wants(now),
    /** The Dock's count, as the person has it. */
    count: (now: AppPreferences) => app.setBadgeCount(dockCount(waiting, now)),
    /** Follows the power source, once the app is ready: plugged in or on battery changes whether the Mac is held awake. */
    followPower: () => {
      powerMonitor.on('on-battery', awake.powerChanged)
      powerMonitor.on('on-ac', awake.powerChanged)
      // Linux may not say when the power source changes, so there it is looked at again each minute too.
      if (process.platform === 'linux') setInterval(awake.powerChanged, 60_000).unref()
    },
  }
}
