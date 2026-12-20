import type { Meta, StoryObj } from '@storybook/react-vite'
import { type ReactNode, useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { SettingsLayout } from '../SettingsLayout/SettingsLayout'
import { SettingsNav } from '../SettingsNav/SettingsNav'
import {
  DictationSettings,
  NotificationPermission,
  type NotificationPermissionProps,
  NotificationSettings,
  NotificationSound,
  SettingGroup,
  SettingList,
} from './Preferences'

/*
 * The system's permissions Althar uses, each where it matters on Settings' pages (DEV-142): under Notifications, whether
 * the system shows Althar's, as far as it has said, with a test; under Dictation, the microphone's. The way to the
 * system's settings is beside each where it is off. No page of permissions of its own.
 */

type Section = 'this-mac' | 'notifications'

const TITLES: Readonly<Record<Section, string>> = { 'this-mac': 'Work on this Mac', notifications: 'Notifications' }

const SOUNDS = ['Basso', 'Blow', 'Glass', 'Ping', 'Pop', 'Purr', 'Tink']

const onOpenSettings = fn()
const onTest = fn()

/* A page of Althar's settings, as the Settings tab lays it out. */
function Page({ section, children }: { section: Section; children: ReactNode }) {
  return (
    <div style={{ height: '100vh' }}>
      <SettingsLayout
        section={section}
        title={TITLES[section]}
        side={
          <SettingsNav
            label="Settings"
            groups={[
              [
                { id: 'this-mac', title: TITLES['this-mac'], icon: 'load' },
                { id: 'notifications', title: TITLES.notifications, icon: 'bell' },
              ],
            ]}
            value={section}
            onChange={fn()}
          />
        }
      >
        {children}
      </SettingsLayout>
    </div>
  )
}

/* Notifications as the person keeps them, and the permission as the system last said it; a test, sent, offers another. */
function Notifications(props: Omit<NotificationPermissionProps, 'onTest' | 'onOpenSettings'>) {
  const [sent, setSent] = useState(props.sent ?? false)
  return (
    <Page section="notifications">
      <SettingList>
        <NotificationSettings value={{ calls: true, ready: true, stopped: false, badge: true }} onChange={fn()} />
        <NotificationSound sounds={SOUNDS} value="Glass" onChange={fn()} onPlay={fn()} />
        <NotificationPermission
          {...props}
          sent={sent}
          onOpenSettings={onOpenSettings}
          onTest={() => {
            setSent(true)
            onTest()
          }}
        />
      </SettingList>
    </Page>
  )
}

const meta = {
  title: 'Setup/SystemPermissions',
  component: Notifications,
  parameters: { layout: 'fullscreen' },
  args: { permission: 'unknown' },
} satisfies Meta<typeof Notifications>
export default meta
type Story = StoryObj<typeof meta>

/** Before a notification: macOS hasn't said, so nothing is claimed; a test finds out, and the system's settings are a link away. */
export const NotificationsNotSaid: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText(/doesn’t say whether they’re on/)).toBeVisible()
    await expect(c.queryByText('Allowed')).toBeNull()
    await expect(c.queryByText('Not allowed')).toBeNull()
    await expect(c.getByRole('button', { name: 'Open System Settings' })).toBeVisible()
  },
}

/** A test, pressed: it shows as sent at once, offering another, before the system says what became of it. */
export const NotificationsTestSent: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Send a test' }))
    await expect(onTest).toHaveBeenCalled()
    await expect(c.getByRole('button', { name: 'Send another' })).toBeVisible()
  },
}

/** macOS turned one away: they're off for Althar, and Open System Settings is beside it. */
export const NotificationsTurnedOff: Story = {
  args: { permission: 'denied' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Not allowed')).toBeVisible()
    await userEvent.click(c.getByRole('button', { name: 'Open System Settings' }))
    await expect(onOpenSettings).toHaveBeenCalled()
  },
}

/** macOS showed one: they're on, with nothing to open; a test sent from here offers another. */
export const NotificationsOn: Story = {
  args: { permission: 'allowed', sent: true },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Allowed')).toBeVisible()
    await expect(c.queryByRole('button', { name: 'Open System Settings' })).toBeNull()
    await expect(c.getByRole('button', { name: 'Send another' })).toBeVisible()
  },
}

/** Dictation, the microphone off for Althar: Open System Settings beside it. */
export const DictationMicrophoneOff: Story = {
  render: () => (
    <Page section="this-mac">
      <SettingGroup title="Dictation" headingLevel={2}>
        <DictationSettings
          microphones={[]}
          microphone={null}
          onMicrophone={fn()}
          permission="denied"
          onOpenSettings={onOpenSettings}
          model={{ name: 'Parakeet TDT 0.6B v3', state: 'present', onDisk: '670 MB', size: '670 MB' }}
          onRemove={fn()}
        />
      </SettingGroup>
    </Page>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText(/turned off for Althar/)).toBeVisible()
    await expect(c.getByRole('button', { name: 'Open System Settings' })).toBeVisible()
  },
}
