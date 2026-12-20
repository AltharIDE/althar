import { useEffect, useState } from 'react'

import type { NotificationPermissionText, NotifyPermission } from '@althar/ui/setup'

import type { NotificationsState } from '../../../../main/attention/notify'
import { usePress } from '../../../data/press'
import { useServices } from '../../../data/Services'
import { text } from '../setting/text'

/*
 * Settings › Notifications' permission (DEV-142): whether the system shows
 * Althar's notifications, as far as it has said, a test, and the way to the
 * system's settings for them. No system lets Althar ask, so the main process
 * hears it from each notification (main/attention/notify.ts), forgets it as
 * the person goes to change it, and says so as either happens; this reads it
 * as the section opens and hears it from then on. Linux has no such setting
 * to read or open: nothing shows there.
 */

export interface NotificationPermissionModel {
  readonly permission: NotifyPermission
  /** Opens the system's notification settings. */
  readonly openSettings: () => void
  /** Sends a notification now, as Althar's would. */
  readonly test: () => void
  /** A test was sent from here. */
  readonly sent: boolean
  /** The last test didn't reach the main process. */
  readonly failed: boolean
  /** The words for this system: the kit's are the Mac's. */
  readonly text: Partial<NotificationPermissionText>
}

/** Whether the system shows them, as the settings say it. */
export const permissionOf = (state: NotificationsState): NotifyPermission =>
  state.notifications === 'allowed' ? 'allowed' : state.notifications === 'refused' ? 'denied' : 'unknown'

/** Null where there is nothing to show: no way to the main process, not read yet, or a system with no such setting. */
export const useNotificationPermission = (): NotificationPermissionModel | null => {
  const { host } = useServices()
  const notifications = host.notifications
  const [state, setState] = useState<NotificationsState | null>(null)
  const [sent, setSent] = useState(false)
  const [failed, setFailed] = useState(false)
  const press = usePress()

  useEffect(() => {
    if (notifications === undefined) return
    let live = true
    const off = notifications.onChange((next) => live && setState(next))
    void notifications.state().then(
      (next) => live && setState(next),
      // Unread, the row doesn't show: notifications work as they did.
      () => undefined,
    )
    return () => {
      live = false
      off()
    }
  }, [notifications])

  if (notifications === undefined || state === null || !state.settings) return null
  return {
    permission: permissionOf(state),
    text: state.platform === 'win32' ? text.notifyWindows : {},
    sent,
    failed,
    openSettings: () => void notifications.openSettings(),
    test: () =>
      void press({
        show: () => {
          setSent(true)
          setFailed(false)
        },
        send: () => notifications.test(),
        back: () => {
          setSent(false)
          setFailed(true)
        },
      }),
  }
}
