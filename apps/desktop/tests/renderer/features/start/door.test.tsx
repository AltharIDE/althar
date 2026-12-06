import { cleanup, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { CloudSignInState } from '@althar/contracts'

import { useAccountSignIn } from '../../../../src/renderer/features/accounts/useAccountSignIn'
import { leftOf, stepOf } from '../../../../src/renderer/shared/account/useCloudSignIn'
import type { Section } from '../../../../src/renderer/features/settings/setting/sections'
import { SettingsPage } from '../../../../src/renderer/features/settings/SettingsPage'
import { StartView } from '../../../../src/renderer/features/start/StartView'
import { useStart } from '../../../../src/renderer/features/start/useStart'
import { fakeClient, fakeHost } from '../../../fixtures'
import { withServices } from '../../../render'
import { meetTheDoor } from '../../../welcome'

function Start() {
  const start = useStart()
  return <StartView model={start} accounts={useAccountSignIn(start)} onProject={vi.fn()} onNew={vi.fn()} home={() => <p>The home</p>} />
}

function Settings() {
  const [section, setSection] = useState<Section>('account')
  return <SettingsPage start={useStart()} section={section} onSection={setSection} />
}

const MARA = { name: 'Mara Okafor', email: 'mara@kestrel.dev' }
const CODE: CloudSignInState = {
  state: 'code',
  code: 'KX4-27Q',
  page: 'https://althar.ai/device',
  link: 'https://althar.ai/device?code=KX4-27Q',
  expiresAt: new Date(Date.now() + 600_000).toISOString(),
}

/** A first run with no projects, and the cloud's sign-in answering as the states given, in turn; the last stays. */
const firstRun = (states: ReadonlyArray<CloudSignInState> = []) => {
  const left = [...states]
  return fakeClient({
    listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })),
    getCloudAccount: vi.fn(async () => ({ person: null })),
    startCloudSignIn: vi.fn(async () => ({ flowId: 'cloud_1', state: { state: 'starting' as const } })),
    getCloudSignIn: vi.fn(async () => (left.length > 1 ? left.shift() : left[0]) ?? { state: 'starting' as const }),
    cancelCloudSignIn: vi.fn(async () => undefined),
  }).client
}

describe('the door before the welcome', () => {
  it('meets a first run, goes on to the welcome with no account, and isn’t met again', async () => {
    meetTheDoor()
    const client = firstRun()
    withServices(<Start />, client, fakeHost())
    expect(await screen.findByRole('heading', { name: 'Welcome to Althar', level: 1 })).toBeTruthy()
    expect(screen.getByRole('list', { name: 'What an Althar account brings' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /^Use Althar on this Mac/ }))
    expect(await screen.findByRole('heading', { name: 'Work happens in projects', level: 1 })).toBeTruthy()
    expect(client.startCloudSignIn).not.toHaveBeenCalled()

    // Shown again, the first screen is the welcome, never the door.
    cleanup()
    withServices(<Start />, client, fakeHost())
    expect(await screen.findByRole('list', { name: 'Steps' })).toBeTruthy()
    expect(screen.queryByRole('heading', { name: 'Welcome to Althar' })).toBeNull()
  })

  it('signs in by the code the browser confirms, greets the person, and the welcome goes on', async () => {
    meetTheDoor()
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    const client = firstRun([CODE, CODE, { state: 'done', person: MARA }])
    withServices(<Start />, client, fakeHost())
    await userEvent.click(await screen.findByRole('button', { name: /^Sign in to Althar/ }))
    // At once, its cells held while the runtime asks the cloud.
    expect(screen.getByRole('heading', { name: 'Finish in your browser', level: 1 })).toBeTruthy()
    expect(screen.getByText('Asking Althar Cloud for a code')).toBeTruthy()
    expect(await screen.findByText('Code K X 4 2 7 Q')).toBeTruthy()
    expect(screen.getByText(/^\d+:\d\d left$/)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /Open the page again/ }))
    expect(opened).toHaveBeenCalledWith('https://althar.ai/device?code=KX4-27Q', '_blank')
    expect(await screen.findByRole('heading', { name: 'Welcome, Mara', level: 1 })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(await screen.findByRole('heading', { name: 'Work happens in projects', level: 1 })).toBeTruthy()
    opened.mockRestore()
  })

  it('stops the sign-in under way when the person goes on with no account', async () => {
    meetTheDoor()
    const client = firstRun([CODE])
    withServices(<Start />, client, fakeHost())
    await userEvent.click(await screen.findByRole('button', { name: /^Sign in to Althar/ }))
    expect(await screen.findByText('Code K X 4 2 7 Q')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(client.cancelCloudSignIn).toHaveBeenCalledWith({ flowId: 'cloud_1' })
    await userEvent.click(await screen.findByRole('button', { name: /^Use Althar on this Mac/ }))
    expect(await screen.findByRole('heading', { name: 'Work happens in projects', level: 1 })).toBeTruthy()
  })
})

describe('a sign-in’s state, as the door draws it', () => {
  it('counts the code’s time down, and dims the code it showed once it runs out', () => {
    expect(leftOf('2026-12-06T10:10:00.000Z', Date.parse('2026-12-06T10:00:19.000Z'))).toBe('9:41')
    expect(leftOf('2026-12-06T10:10:00.000Z', Date.parse('2026-12-06T10:11:00.000Z'))).toBe('0:00')
    expect(stepOf({ state: 'expired' }, 'KX4-27Q', 0)).toEqual({ kind: 'ranOut', code: 'KX4-27Q' })
    expect(stepOf({ state: 'stopped' }, null, 0)).toEqual({ kind: 'stopped' })
    // A newer home's state this window doesn't know: said, never drawn as something it isn't.
    expect(stepOf({ state: 'unknown' }, null, 0).kind).toBe('failed')
  })
})

describe('Settings › Your account', () => {
  it('heads the list, says who is signed in, and signs out at once', async () => {
    const { client } = fakeClient({
      getCloudAccount: vi.fn(async () => ({ person: MARA })),
      signOutOfCloud: vi.fn(async () => undefined),
    })
    withServices(<Settings />, client, fakeHost())
    const sections = screen.getByRole('navigation', { name: 'Settings' })
    expect(sections.querySelector('button')?.textContent).toBe('Your account')
    expect(await screen.findByText('Mara Okafor')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }))
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeTruthy()
    await waitFor(() => expect(client.signOutOfCloud).toHaveBeenCalledWith({}))
  })
})
