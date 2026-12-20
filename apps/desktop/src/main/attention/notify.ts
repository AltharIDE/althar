import type { AppPreferences } from '../preferences/appPreferences'

/*
 * What the person asked to be told outside the window (Linear DEV-14): each
 * kind of nudge the runtime says has a switch of its own, and the Dock's
 * count one more. A kind the app doesn't know is told, as a call would be.
 * And whether the system shows them at all, as Settings says it.
 */

/** Whether a nudge of this kind shows as a notification. */
export const tells = (kind: unknown, preferences: AppPreferences): boolean =>
  kind === 'ready' ? preferences.notifyReady : kind === 'stopped' ? preferences.notifyStopped : preferences.notifyCalls

/** The system's own notification sound, where it has no alert sounds to choose from (Windows, Linux). */
export const SYSTEM_SOUND = 'default'

/** How a notification sounds: silent, the system's own sound, or the Mac alert sound the person chose. */
export const soundOf = (preferences: AppPreferences): { readonly silent: boolean; readonly sound?: string } =>
  preferences.sound === null
    ? { silent: true }
    : preferences.sound === SYSTEM_SOUND
      ? { silent: false }
      : { silent: false, sound: preferences.sound }

/** What the Dock counts: how many things wait, or nothing while its count is off. */
export const dockCount = (waiting: number, preferences: AppPreferences): number => (preferences.badge ? waiting : 0)

/* ---- whether the system shows them (DEV-142) ---------------------------------------- */

/**
 * Whether the system shows Althar's notifications, as far as it has said: it took one on a system where that means they
 * are on, it turned one away, or it hasn't said.
 */
export type NotificationsAllowed = 'allowed' | 'refused' | 'unknown'

/** What Settings shows of Althar's notifications, as the main process knows it. */
export interface NotificationsState {
  /** The system, for the words that name its settings. */
  readonly platform: string
  readonly notifications: NotificationsAllowed
  /** Whether the system has notification settings Althar can open: macOS and Windows; Linux has none to open, or to read. */
  readonly settings: boolean
}

/** The system's notification settings, where it has a way to open them. On a Mac, Notifications in System Settings, which lists Althar. */
export const NOTIFICATION_SETTINGS: Partial<Record<NodeJS.Platform, string>> = {
  darwin: 'x-apple.systempreferences:com.apple.preference.notifications',
  win32: 'ms-settings:notifications',
}

/** What a notification says of itself, as Electron's does: it was shown, or the system turned it away. */
export interface Telling {
  on(event: 'show' | 'failed', listener: () => void): unknown
}

/**
 * Whether the system shows Althar's notifications, as each notification says. Neither macOS nor Windows lets an app
 * read this, and Electron has no way to ask, but each notification says what became of it. One that fails was turned
 * away: off, in the system's settings. On a Mac, one shown means they are on, since macOS fails every one it won't
 * allow; on Windows, one may fail after it was shown, so being shown says only that the last refusal no longer holds.
 * Linux says neither. The last one said stands until the person opens the system's settings from Althar, where they
 * may change it: then nothing is known until the next notification, or a test.
 */
export const notificationsHeard = (platform: NodeJS.Platform, changed: (now: NotificationsAllowed) => void) => {
  let now: NotificationsAllowed = 'unknown'
  const become = (next: NotificationsAllowed) => {
    if (next === now) return
    now = next
    changed(next)
  }
  return {
    /** Hears what becomes of a notification, before it is shown. */
    watch: (notification: Telling) => {
      notification.on('failed', () => become('refused'))
      if (platform === 'darwin') notification.on('show', () => become('allowed'))
      else if (platform === 'win32') notification.on('show', () => now === 'refused' && become('unknown'))
    },
    now: () => now,
    /** The person went to change it in the system's settings: what was heard may no longer hold. */
    forget: () => become('unknown'),
  }
}

/** How many threads' notifications are kept to be clicked: older ones are closed. */
export const SHOWN_MOST = 20

/**
 * Notifications the person may still click, kept so they aren't collected
 * before then: one per thread, its newest, which replaces the one before;
 * and no more than `most`. A notification that went into Notification
 * Center may never say it closed, so none is kept for ever.
 */
export const notificationsShown = <N extends { readonly close: () => void }>(most = SHOWN_MOST) => {
  const byThread = new Map<string, N>()
  return {
    /** Keeps `notification` for its thread, closing the one it replaces and the oldest past `most`. */
    add: (threadId: string, notification: N) => {
      const before = byThread.get(threadId)
      byThread.delete(threadId)
      byThread.set(threadId, notification)
      before?.close()
      for (const [oldest, old] of byThread) {
        if (byThread.size <= most) break
        byThread.delete(oldest)
        old.close()
      }
    },
    /** Lets go of a notification clicked or closed, unless a newer one replaced it. */
    drop: (threadId: string, notification: N) => {
      if (byThread.get(threadId) === notification) byThread.delete(threadId)
    },
    size: () => byThread.size,
  }
}
