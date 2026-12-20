import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { NotificationsState } from '../../../../../src/main/attention/notify'
import type { NotificationsHost } from '../../../../../src/renderer/data/Services'
import { SettingsPage } from '../../../../../src/renderer/features/settings/SettingsPage'
import { useStart } from '../../../../../src/renderer/features/start/useStart'
import { fakeClient, fakeHost } from '../../../../fixtures'
import { withServices } from '../../../../render'

/*
 * Settings › Notifications, its last line (DEV-142): whether the system shows
 * Althar's notifications, as far as it has said, never claimed where it
 * hasn't; a test, shown at once as sent; and the way to the system's
 * settings where they're off or not known. Linux has none of it.
 */

const state = (overrides: Partial<NotificationsState> = {}): NotificationsState => ({
  platform: 'darwin',
  notifications: 'unknown',
  settings: true,
  ...overrides,
})

/** The main process's end, as the preload gives it: what it says, and saying a change as a notification would. */
const fakeNotifications = (initial: NotificationsState, overrides: Partial<NotificationsHost> = {}) => {
  let now = initial
  const listeners = new Set<(state: NotificationsState) => void>()
  const notifications: NotificationsHost = {
    state: vi.fn(async () => now),
    test: vi.fn(async () => {}),
    openSettings: vi.fn(async () => true),
    onChange: vi.fn((listener: (state: NotificationsState) => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    }),
    ...overrides,
  }
  return {
    notifications,
    says: (next: NotificationsState) =>
      act(() => {
        now = next
        listeners.forEach((listener) => listener(next))
      }),
  }
}

function Page() {
  return <SettingsPage start={useStart({ recheck: true })} section="notifications" onSection={() => {}} />
}

const show = (notifications?: NotificationsHost) =>
  withServices(<Page />, fakeClient().client, fakeHost(notifications === undefined ? {} : { notifications }))

describe('Settings › Notifications: whether the system shows them', () => {
  it('claims nothing before macOS has said, and offers the test and System Settings', async () => {
    const host = fakeNotifications(state())
    show(host.notifications)
    expect(await screen.findByText('macOS doesn’t say whether they’re on until Althar sends one.')).toBeTruthy()
    expect(screen.queryByText('Allowed')).toBeNull()
    expect(screen.queryByText('Not allowed')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Open System Settings' }))
    expect(host.notifications.openSettings).toHaveBeenCalledTimes(1)
  })

  it('shows a test as sent at once, and says what macOS did with it as it says', async () => {
    let sent: () => void = () => {}
    const host = fakeNotifications(state(), { test: vi.fn(() => new Promise<void>((resolve) => (sent = resolve))) })
    show(host.notifications)
    await userEvent.click(await screen.findByRole('button', { name: 'Send a test' }))
    // Before main has answered.
    expect(screen.getByRole('button', { name: 'Send another' })).toBeTruthy()
    sent()
    host.says(state({ notifications: 'refused' }))
    expect(await screen.findByText('Not allowed')).toBeTruthy()
    expect(screen.getByText('Notifications are off for Althar, so none reach you.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Open System Settings' })).toBeTruthy()
    host.says(state({ notifications: 'allowed' }))
    expect(await screen.findByText('Allowed')).toBeTruthy()
    expect(screen.getByText('Notifications are on for Althar.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Open System Settings' })).toBeNull()
  })

  it('takes the test back, and says so, where it couldn’t be sent', async () => {
    const host = fakeNotifications(state(), { test: vi.fn(async () => Promise.reject(new Error('gone'))) })
    show(host.notifications)
    await userEvent.click(await screen.findByRole('button', { name: 'Send a test' }))
    expect(await screen.findByText('The test couldn’t be sent. Try again.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Send a test' })).toBeTruthy()
  })

  it('says what macOS did with a notification before the section opened', async () => {
    show(fakeNotifications(state({ notifications: 'refused' })).notifications)
    expect(await screen.findByText('Not allowed')).toBeTruthy()
  })

  it('words Windows its own way, and never claims they’re on there', async () => {
    const host = fakeNotifications(state({ platform: 'win32', notifications: 'refused' }))
    show(host.notifications)
    expect(await screen.findByText('Windows turned down Althar’s last notification.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Open Settings' }))
    expect(host.notifications.openSettings).toHaveBeenCalledTimes(1)
    host.says(state({ platform: 'win32', notifications: 'unknown' }))
    expect(await screen.findByText('Windows doesn’t say whether they’re on.')).toBeTruthy()
    expect(screen.queryByText('Allowed')).toBeNull()
  })

  it('shows nothing on Linux, which has no such setting, nor where the window can’t reach main', async () => {
    const host = fakeNotifications(state({ platform: 'linux', settings: false }))
    show(host.notifications)
    await screen.findByRole('switch', { name: 'A task is ready for you' })
    await waitFor(() => expect(host.notifications.state).toHaveBeenCalled())
    expect(screen.queryByText('Permission')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Send a test' })).toBeNull()
  })
})
