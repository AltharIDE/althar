import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { type CloudAccount, type CloudPlace, type CloudSignInWays, codedError } from '@althar/contracts'

import { SignedOutLine } from '../../../../../src/renderer/shared/account/SignedOutLine'
import type { Section } from '../../../../../src/renderer/features/settings/setting/sections'
import { SettingsPage } from '../../../../../src/renderer/features/settings/SettingsPage'
import { placeRows, wayRows } from '../../../../../src/renderer/shared/account/useCloudAccount'
import { useStart } from '../../../../../src/renderer/features/start/useStart'
import { fakeClient, fakeHost } from '../../../../fixtures'
import { withServices } from '../../../../render'

const navigated = vi.hoisted(() => ({ to: [] as Array<unknown> }))
vi.mock('@tanstack/react-router', async (original) => ({
  ...(await original<typeof import('@tanstack/react-router')>()),
  useNavigate: () => (to: unknown) => void navigated.to.push(to),
}))

function Settings({ first = 'account' }: { first?: Section }) {
  const [section, setSection] = useState<Section>(first)
  return <SettingsPage start={useStart()} section={section} onSection={setSection} />
}

const MARA = { name: 'Mara Okafor', email: 'mara@kestrel.dev', handle: 'mara' }
const WAYS: CloudSignInWays = {
  email: 'mara@kestrel.dev',
  passkeys: [{ id: 'cred_1', name: 'iCloud Keychain', addedAt: '2026-12-02T09:00:00.000Z' }],
  providers: [{ provider: 'github', linkedAt: '2026-12-02T09:00:00.000Z' }],
  addPasskey: 'https://althar.ai/passkeys/new',
}
const PLACES: ReadonlyArray<CloudPlace> = [
  {
    id: 'ses_2',
    via: 'app',
    device: 'build-box',
    method: 'email_code',
    signedInAt: '2026-12-03T09:00:00.000Z',
    lastSeenAt: '2026-12-03T09:00:00.000Z',
    here: false,
  },
  {
    id: 'ses_1',
    via: 'app',
    device: 'Mara’s MacBook Pro',
    method: 'passkey',
    signedInAt: '2026-12-02T09:00:00.000Z',
    lastSeenAt: '2026-12-02T09:00:00.000Z',
    here: true,
  },
]

/** The account as the runtime keeps it, which each test's cloud changes as it answers. */
const kept: { account: CloudAccount } = { account: { person: MARA } }

/** The person signed in, the cloud answering as given. */
const signedIn = (overrides: Parameters<typeof fakeClient>[0] = {}) => {
  kept.account = { person: MARA }
  return fakeClient({
    getCloudAccount: vi.fn(async () => kept.account),
    getCloudSignInWays: vi.fn(async () => WAYS),
    getCloudPlaces: vi.fn(async () => PLACES),
    changeCloudProfile: vi.fn(async (change?: { readonly name?: string; readonly handle?: string }) => {
      const person = { ...MARA, ...change }
      kept.account = { person }
      return person
    }),
    signOutOfCloud: vi.fn(async () => {
      kept.account = { person: null }
    }),
    ...overrides,
  })
}

describe('Settings › Your account', () => {
  it('is a card on top of the side, opening the whole account on one page', async () => {
    const { client } = signedIn()
    withServices(<Settings first="agents" />, client, fakeHost())
    const card = await screen.findByRole('button', { name: /Mara Okafor/ })
    expect(card.textContent).toContain('@mara')
    // Not in the list of sections: the card is where it opens.
    const sections = screen.getByRole('navigation', { name: 'Settings' })
    expect(within(sections).queryByRole('button', { name: 'Your account' })).toBeNull()
    await userEvent.click(card)
    expect(card.getAttribute('aria-current')).toBe('page')
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveProperty('value', 'Mara Okafor')
    expect(screen.getByRole('textbox', { name: 'Handle' })).toHaveProperty('value', 'mara')
    expect(await screen.findByText('iCloud Keychain')).toBeTruthy()
    expect(screen.getByText('A code by email')).toBeTruthy()
    expect(screen.getByText('GitHub')).toBeTruthy()
    expect(await screen.findByText('Mara’s MacBook Pro')).toBeTruthy()
    expect(screen.getByText('build-box')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Delete account…' })).toBeTruthy()
  })

  it('keeps a handle as the field is left, at once, and puts back one that is taken, saying so under it', async () => {
    const { client } = signedIn({
      changeCloudProfile: vi.fn(async () => {
        throw codedError({ _tag: 'CloudRefused', why: 'handle_taken', handle: 'admin' })
      }),
    })
    withServices(<Settings />, client, fakeHost())
    const handle = await screen.findByRole('textbox', { name: 'Handle' })
    // One that can't be a handle is said as it is typed, and never sent.
    await userEvent.clear(handle)
    await userEvent.type(handle, 'no way')
    expect(screen.getByText(/Lowercase letters, numbers and single hyphens/)).toBeTruthy()
    await userEvent.clear(handle)
    await userEvent.type(handle, 'Admin{Enter}')
    await waitFor(() => expect(client.changeCloudProfile).toHaveBeenCalledWith({ handle: 'admin' }))
    expect(await screen.findByText('@admin is taken.')).toBeTruthy()
    await waitFor(() => expect(screen.getByRole('textbox', { name: 'Handle' })).toHaveProperty('value', 'mara'))
  })

  it('signs this computer out at once, and offers signing in again', async () => {
    const { client } = signedIn()
    withServices(<Settings />, client, fakeHost())
    const here = await screen.findByText('Mara’s MacBook Pro')
    await userEvent.click(within(here.closest('div')!.parentElement!).getByRole('button', { name: 'Sign out' }))
    expect(await screen.findByRole('heading', { name: 'Sign in to Althar' })).toBeTruthy()
    expect(screen.getByText('Signed out. Your projects here are as they were.')).toBeTruthy()
    await waitFor(() => expect(client.signOutOfCloud).toHaveBeenCalledWith({}))
  })

  it('deletes the account once the person proves it is them in their browser, and cancels it from the banner', async () => {
    let proved = false
    const { client } = signedIn({
      scheduleCloudDeletion: vi.fn(async () => {
        if (!proved) throw codedError({ _tag: 'CloudRefused', why: 'confirm' })
        kept.account = { person: { ...MARA, deletion: { dueAt: '2026-11-05T10:00:00.000Z' } } }
        return { dueAt: '2026-11-05T10:00:00.000Z' }
      }),
      confirmCloudIdentity: vi.fn(async () => ({ page: 'https://althar.ai/confirm?ceremony=cer_1' })),
      cancelCloudDeletion: vi.fn(async () => {
        kept.account = { person: MARA }
      }),
    })
    withServices(<Settings />, client, fakeHost())
    await userEvent.click(await screen.findByRole('button', { name: 'Delete account…' }))
    const dialog = screen.getByRole('dialog', { name: 'Delete your Althar account?' })
    expect(within(dialog).getByText(/@mara/)).toBeTruthy()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Delete account' }))
    // The cloud asks for proof: its page opens in the browser, and the dialog says so.
    expect(await screen.findByRole('dialog', { name: 'Confirm it’s you' })).toBeTruthy()
    expect(client.confirmCloudIdentity).toHaveBeenCalledTimes(1)
    // Proved in the browser, the person comes back to the window: it is asked again, and done.
    proved = true
    act(() => void window.dispatchEvent(new Event('focus')))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(client.scheduleCloudDeletion).toHaveBeenCalledTimes(2)
    expect(await screen.findByText(/Your account will be deleted on (5 November|November 5)\./)).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Delete account…' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Cancel deletion' }))
    expect(screen.queryByText(/Your account will be deleted/)).toBeNull()
    await waitFor(() => expect(client.cancelCloudDeletion).toHaveBeenCalledWith({}))
  })

  it('removes a passkey at once, and where the cloud wants a fresh sign-in, offers it in place', async () => {
    const { client } = signedIn({
      removeCloudPasskey: vi.fn(async () => {
        throw codedError({ _tag: 'CloudRefused', why: 'sign_in_again' })
      }),
    })
    withServices(<Settings />, client, fakeHost())
    await userEvent.click(await screen.findByRole('button', { name: 'More for iCloud Keychain' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    expect(await screen.findByText(/Sign in again, and it’s deleted once you have/)).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Sign in again' })).toBeTruthy()
    // Put back, as the cloud has it.
    expect(await screen.findByText('iCloud Keychain')).toBeTruthy()
  })

  it('signed out from elsewhere: says why and whose, on the card and the page, with Sign in again', async () => {
    const { client } = fakeClient({
      getCloudAccount: vi.fn(async () => ({
        person: null,
        ended: { why: 'elsewhere' as const, person: MARA, at: '2026-12-06T09:00:00.000Z', aside: false },
      })),
    })
    withServices(<Settings />, client, fakeHost())
    expect(await screen.findByRole('heading', { name: 'You were signed out from elsewhere' })).toBeTruthy()
    expect(screen.getByText('Your projects here still work.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Sign in again' })).toBeTruthy()
    expect(screen.getByRole('button', { name: /Mara Okafor/ }).textContent).toContain('Signed out')
  })
})

describe('the window’s line for a sign-in that ended', () => {
  it('says why, opens the account with its sign-in started, and can be put aside', async () => {
    navigated.to.length = 0
    const { client } = fakeClient({
      getCloudAccount: vi.fn(async () => ({
        person: null,
        ended: { why: 'ran_out' as const, person: MARA, at: '2026-12-06T09:00:00.000Z', aside: false },
      })),
      putCloudEndingAside: vi.fn(async () => undefined),
    })
    withServices(<SignedOutLine />, client, fakeHost())
    expect(await screen.findByText('Your Althar sign-in ran out')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Sign in again' }))
    expect(navigated.to).toEqual([{ to: '/settings/$section', params: { section: 'account' }, search: { signIn: 'althar' } }])
    await userEvent.click(screen.getByRole('button', { name: 'Dismiss' }))
    expect(screen.queryByText('Your Althar sign-in ran out')).toBeNull()
    await waitFor(() => expect(client.putCloudEndingAside).toHaveBeenCalledWith({}))
  })
})

describe('the account’s rows', () => {
  const now = new Date('2026-12-06T12:00:00.000Z')
  it('lists the passkeys, then the code by email, then the accounts elsewhere', () => {
    expect(wayRows(WAYS, now).map((way) => [way.kind, way.title])).toEqual([
      ['passkey', 'iCloud Keychain'],
      ['email', 'A code by email'],
      ['github', 'GitHub'],
    ])
  })
  it('puts this computer first, and says how each other place signed in', () => {
    const rows = placeRows(PLACES, now)
    expect(rows.map((row) => [row.kind, row.title])).toEqual([
      ['here', 'Mara’s MacBook Pro'],
      ['app', 'build-box'],
    ])
    expect(rows[1]?.note).toContain('signed in with a code by email')
  })
})
