import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { isoAfter } from '@althar/testing'

import {
  type CloudAccount,
  type CloudPerson,
  type CloudPlace,
  type CloudSignInState,
  type CloudSignInWays,
  codedError,
} from '@althar/contracts'

import { SignedOutLine } from '../../../../../src/renderer/shared/account/SignedOutLine'
import type { Section } from '../../../../../src/renderer/features/settings/setting/sections'
import { SettingsPage } from '../../../../../src/renderer/features/settings/SettingsPage'
import { placeRows, wayRows } from '../../../../../src/renderer/shared/account/useCloudAccount'
import { useStart } from '../../../../../src/renderer/features/start/useStart'
import { accountsOn, fakeClient, fakeHost } from '../../../../fixtures'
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

const MARA = { id: 'act_1', name: 'Mara Okafor', email: 'mara@kestrel.dev', handle: 'mara' }
const LENA = { id: 'act_2', name: 'Lena Brandt', email: 'lena@kestrel.dev', handle: 'lena' }
const CODE: CloudSignInState = {
  state: 'code',
  code: 'KX4-27Q',
  page: 'https://althar.ai/device',
  link: 'https://althar.ai/device?code=KX4-27Q',
  expiresAt: '2026-12-06T09:10:00.000Z',
}
/** Signing in by a code, which the browser confirms as `who` once `confirmed` says so. */
const signingIn = (who: () => CloudPerson | null) => ({
  startCloudSignIn: vi.fn(async () => ({ flowId: 'cloud_1', state: CODE })),
  getCloudSignIn: vi.fn(async (): Promise<CloudSignInState> => {
    const person = who()
    return person === null ? CODE : { state: 'done', person }
  }),
  cancelCloudSignIn: vi.fn(async () => undefined),
})
/** The window asks how a sign-in stands each second. */
const POLLED = { timeout: 3000 }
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
  it('isn’t there while accounts are off, as a release has them: no card, no banner, and its address opens Agents', async () => {
    const { client } = signedIn({
      getCloudAccount: vi.fn(async () => ({ person: { ...MARA, deletion: { dueAt: isoAfter(30 * 24 * 3_600_000) } } })),
    })
    withServices(<Settings />, client, fakeHost())
    expect(await screen.findByRole('heading', { name: 'Agents', level: 1 })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Mara Okafor|Sign in to Althar/ })).toBeNull()
    expect(screen.queryByText(/deleted/)).toBeNull()
    expect(client.getCloudAccount).not.toHaveBeenCalled()
    expect(client.getCloudSignInWays).not.toHaveBeenCalled()
    expect(client.getCloudPlaces).not.toHaveBeenCalled()
  })

  it('is a card on top of the side, opening the whole account on one page', async () => {
    const { client } = signedIn()
    withServices(<Settings first="agents" />, client, fakeHost(accountsOn()))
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

  it('keeps a handle as the field is left, at once, and leaves one that is taken there to change, saying so under it', async () => {
    const { client } = signedIn({
      changeCloudProfile: vi.fn(async () => {
        throw codedError({ _tag: 'CloudRefused', why: 'handle_taken', handle: 'admin' })
      }),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    const handle = await screen.findByRole('textbox', { name: 'Handle' })
    // One that can't be a handle is said as it is typed, and never sent.
    await userEvent.clear(handle)
    await userEvent.type(handle, 'no way')
    expect(screen.getByText(/Lowercase letters, numbers and single hyphens/)).toBeTruthy()
    await userEvent.clear(handle)
    await userEvent.type(handle, 'Admin{Enter}')
    await waitFor(() => expect(client.changeCloudProfile).toHaveBeenCalledWith({ handle: 'admin' }))
    expect(await screen.findByText('@admin is taken.')).toBeTruthy()
    // It stays as typed, to change, though the account has the one before again; Escape puts that back.
    await waitFor(() => expect(client.getCloudAccount).toHaveBeenCalledTimes(2))
    expect(handle).toHaveProperty('value', 'admin')
    await userEvent.type(handle, '{Escape}')
    expect(handle).toHaveProperty('value', 'mara')
  })

  it('signs this computer out at once, and offers signing in again', async () => {
    const { client } = signedIn()
    withServices(<Settings />, client, fakeHost(accountsOn()))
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
    withServices(<Settings />, client, fakeHost(accountsOn()))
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
    // Both for the account it was asked of.
    expect(client.scheduleCloudDeletion).toHaveBeenLastCalledWith({ account: 'act_1' })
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
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await userEvent.click(await screen.findByRole('button', { name: 'More for iCloud Keychain' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    expect(await screen.findByText(/Sign in again, and it’s deleted once you have/)).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Sign in again' })).toBeTruthy()
    // Put back, as the cloud has it.
    expect(await screen.findByText('iCloud Keychain')).toBeTruthy()
  })

  it('with no passkey, deletes once signed in again to the same account', async () => {
    let again: CloudPerson | null = null
    const { client } = signedIn({
      ...signingIn(() => again),
      scheduleCloudDeletion: vi.fn(async () => {
        if (again === null) throw codedError({ _tag: 'CloudRefused', why: 'sign_in_again' })
        kept.account = { person: { ...MARA, deletion: { dueAt: '2026-11-05T10:00:00.000Z' } } }
        return { dueAt: '2026-11-05T10:00:00.000Z' }
      }),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await userEvent.click(await screen.findByRole('button', { name: 'Delete account…' }))
    await userEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete account' }))
    const proving = await screen.findByRole('dialog', { name: 'Sign in again to delete it' })
    await userEvent.click(within(proving).getByRole('button', { name: 'Sign in again' }))
    expect(await within(proving).findByText('Waiting for your browser')).toBeTruthy()
    again = MARA
    expect(await screen.findByText(/Your account will be deleted on/, {}, POLLED)).toBeTruthy()
    expect(client.scheduleCloudDeletion).toHaveBeenCalledTimes(2)
    expect(client.scheduleCloudDeletion).toHaveBeenLastCalledWith({ account: 'act_1' })
  })

  it('deletes nothing where the browser signed in to another account, and says so', async () => {
    let again: CloudPerson | null = null
    const { client } = signedIn({
      ...signingIn(() => again),
      scheduleCloudDeletion: vi.fn(async () => {
        throw codedError({ _tag: 'CloudRefused', why: 'sign_in_again' })
      }),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await userEvent.click(await screen.findByRole('button', { name: 'Delete account…' }))
    await userEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete account' }))
    const proving = await screen.findByRole('dialog', { name: 'Sign in again to delete it' })
    await userEvent.click(within(proving).getByRole('button', { name: 'Sign in again' }))
    expect(await within(proving).findByText('Waiting for your browser')).toBeTruthy()
    again = LENA
    expect(await screen.findByText('You signed in to another Althar account, so nothing was changed.', {}, POLLED)).toBeTruthy()
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(client.scheduleCloudDeletion).toHaveBeenCalledOnce()
  })

  it('deletes nothing where another account signed in while its dialog was open', async () => {
    const { client, emit } = signedIn({ scheduleCloudDeletion: vi.fn(async () => ({ dueAt: '2026-11-05T10:00:00.000Z' })) })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await userEvent.click(await screen.findByRole('button', { name: 'Delete account…' }))
    expect(within(screen.getByRole('dialog')).getByText(/@mara/)).toBeTruthy()
    // A sign-in finished meanwhile, as Lena, and the runtime says the account changed: the dialog asked of Mara's
    // account closes, and nothing is asked.
    kept.account = { person: LENA }
    act(() => emit({ _tag: 'CloudAccount' }))
    expect(await screen.findByText('You signed in to another Althar account, so nothing was changed.')).toBeTruthy()
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(client.scheduleCloudDeletion).not.toHaveBeenCalled()
  })

  it('asks nothing that can’t be taken back until it knows which account this is', async () => {
    const { client } = signedIn({ scheduleCloudDeletion: vi.fn(async () => ({ dueAt: '2026-11-05T10:00:00.000Z' })) })
    const { id: _id, ...unnamed } = MARA
    kept.account = { person: unnamed }
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await userEvent.click(await screen.findByRole('button', { name: 'Delete account…' }))
    expect(await screen.findByText('Althar is still reading which account this is. Try again in a moment.')).toBeTruthy()
    expect(screen.queryByRole('dialog')).toBeNull()
    await userEvent.click(await screen.findByRole('button', { name: 'More for iCloud Keychain' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    expect(client.removeCloudPasskey).not.toHaveBeenCalled()
    expect(client.scheduleCloudDeletion).not.toHaveBeenCalled()
  })

  it('leaving the sign-in for it asks nothing more of the cloud', async () => {
    const { client } = signedIn({
      ...signingIn(() => null),
      scheduleCloudDeletion: vi.fn(async () => {
        throw codedError({ _tag: 'CloudRefused', why: 'sign_in_again' })
      }),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await userEvent.click(await screen.findByRole('button', { name: 'Delete account…' }))
    await userEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete account' }))
    const proving = await screen.findByRole('dialog', { name: 'Sign in again to delete it' })
    await userEvent.click(within(proving).getByRole('button', { name: 'Sign in again' }))
    expect(await within(proving).findByText('Waiting for your browser')).toBeTruthy()
    // The code's own Cancel, before the dialog's.
    await userEvent.click(within(proving).getAllByRole('button', { name: 'Cancel' })[0]!)
    expect(await within(proving).findByRole('button', { name: 'Sign in again' })).toBeTruthy()
    await act(() => new Promise((resolve) => setTimeout(resolve, 1200)))
    expect(client.scheduleCloudDeletion).toHaveBeenCalledOnce()
    expect(screen.getByRole('dialog', { name: 'Sign in again to delete it' })).toBeTruthy()
  })

  it('offers Sign out here while where they’re signed in is read, and where it can’t be', async () => {
    const { client } = signedIn({
      getCloudPlaces: vi.fn(async () => {
        throw codedError({ _tag: 'CloudRefused', why: 'unreachable' })
      }),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    expect(await screen.findByText('Althar couldn’t reach Althar Cloud. Check your connection, and try again.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }))
    expect(await screen.findByRole('heading', { name: 'Sign in to Althar' })).toBeTruthy()
    await waitFor(() => expect(client.signOutOfCloud).toHaveBeenCalledWith({}))
  })

  it('signed out from elsewhere: says why and whose, on the card and the page, with Sign in again', async () => {
    const { client } = fakeClient({
      getCloudAccount: vi.fn(async () => ({
        person: null,
        ended: { why: 'elsewhere' as const, person: MARA, at: '2026-12-06T09:00:00.000Z', aside: false },
      })),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    expect(await screen.findByRole('heading', { name: 'You were signed out from elsewhere' })).toBeTruthy()
    expect(screen.getByText('Your projects here still work.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Sign in again' })).toBeTruthy()
    expect(screen.getByRole('button', { name: /Mara Okafor/ }).textContent).toContain('Signed out')
  })
})

describe('the picture', () => {
  /** Files read only when a test says, in the order it says, or failing to be. */
  const reads: Array<() => void> = []
  const unreadable: Array<() => void> = []
  class SlowReader {
    result: string | null = null
    onload: (() => void) | null = null
    onerror: (() => void) | null = null
    readAsDataURL(file: File) {
      reads.push(() => {
        this.result = `data:${file.type};base64,${btoa(file.name)}`
        this.onload?.()
      })
      unreadable.push(() => this.onerror?.())
    }
  }
  afterEach(() => {
    vi.unstubAllGlobals()
    reads.length = 0
    unreadable.length = 0
  })
  const choose = async (name: string) => {
    const input = document.querySelector('input[type="file"]') as HTMLInputElement
    await userEvent.upload(input, new File([name], name, { type: 'image/png' }))
  }
  const picturesSent = (client: ReturnType<typeof signedIn>['client']) =>
    vi.mocked(client.setCloudPicture).mock.calls.map(([sent]) => atob(sent.bodyBase64))

  it('sends the last one chosen, whichever file is read first, and never one removed meanwhile', async () => {
    vi.stubGlobal('FileReader', SlowReader)
    const { client } = signedIn({
      setCloudPicture: vi.fn(async ({ bodyBase64 }: { bodyBase64: string }) => ({
        ...MARA,
        picture: `data:image/png;base64,${bodyBase64}`,
      })),
      removeCloudPicture: vi.fn(async () => MARA),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await screen.findByRole('textbox', { name: 'Name' })
    await choose('first.png')
    await choose('second.png')
    // The second is read first, then the first: only the second goes.
    await act(async () => reads[1]?.())
    await act(async () => reads[0]?.())
    await waitFor(() => expect(picturesSent(client)).toEqual(['second.png']))
    // One chosen, then removed before it was read: it never goes, and removing it does.
    await choose('third.png')
    await userEvent.click(screen.getByRole('button', { name: 'Your picture' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Remove picture' }))
    await act(async () => reads[2]?.())
    await waitFor(() => expect(client.removeCloudPicture).toHaveBeenCalledOnce())
    expect(picturesSent(client)).toEqual(['second.png'])
  })

  it('keeps the next one waiting on the one still being sent, when a file between can’t be read', async () => {
    vi.stubGlobal('FileReader', SlowReader)
    const answers: Array<() => void> = []
    const { client } = signedIn({
      setCloudPicture: vi.fn(
        ({ bodyBase64 }: { bodyBase64: string }) =>
          new Promise<CloudPerson>((resolve) => answers.push(() => resolve({ ...MARA, picture: `data:image/png;base64,${bodyBase64}` }))),
      ),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await screen.findByRole('textbox', { name: 'Name' })
    // A is read and being sent; B can't be read; then C is chosen and read.
    await choose('a.png')
    await act(async () => reads[0]?.())
    await waitFor(() => expect(picturesSent(client)).toEqual(['a.png']))
    await choose('b.png')
    await act(async () => unreadable[1]?.())
    await choose('c.png')
    await act(async () => reads[2]?.())
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)))
    // Nothing goes before A has been answered.
    expect(picturesSent(client)).toEqual(['a.png'])
    await act(async () => answers[0]?.())
    await waitFor(() => expect(picturesSent(client)).toEqual(['a.png', 'c.png']))
    await act(async () => answers[1]?.())
  })

  it('sends each in turn: one chosen while the one before is sent goes after it', async () => {
    vi.stubGlobal('FileReader', SlowReader)
    const answers: Array<() => void> = []
    const { client } = signedIn({
      setCloudPicture: vi.fn(
        ({ bodyBase64 }: { bodyBase64: string }) =>
          new Promise<CloudPerson>((resolve) => answers.push(() => resolve({ ...MARA, picture: `data:image/png;base64,${bodyBase64}` }))),
      ),
    })
    withServices(<Settings />, client, fakeHost(accountsOn()))
    await screen.findByRole('textbox', { name: 'Name' })
    await choose('first.png')
    await act(async () => reads[0]?.())
    await waitFor(() => expect(picturesSent(client)).toEqual(['first.png']))
    await choose('second.png')
    await act(async () => reads[1]?.())
    // Not sent until the first has been answered.
    expect(picturesSent(client)).toEqual(['first.png'])
    await act(async () => answers[0]?.())
    await waitFor(() => expect(picturesSent(client)).toEqual(['first.png', 'second.png']))
    await act(async () => answers[1]?.())
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Change your picture' }).querySelector('img')?.getAttribute('src')).toBe(
        `data:image/png;base64,${btoa('second.png')}`,
      ),
    )
  })
})

describe('Sign in again, from the window’s bar', () => {
  function Asked() {
    const [signIn, setSignIn] = useState<string | undefined>('althar')
    return (
      <SettingsPage
        start={useStart()}
        section="account"
        onSection={() => undefined}
        {...(signIn === undefined ? {} : { signIn })}
        onSignInTaken={() => {
          taken.push(signIn)
          setSignIn(undefined)
        }}
      />
    )
  }
  const taken: Array<string | undefined> = []

  it('starts one sign-in, and signing out later starts none', async () => {
    taken.length = 0
    let confirmed = false
    const { client } = signedIn({ ...signingIn(() => (confirmed ? MARA : null)) })
    kept.account = { person: null, ended: { why: 'ran_out', person: MARA, at: '2026-12-06T09:00:00.000Z', aside: false } }
    withServices(<Asked />, client, fakeHost(accountsOn()))
    expect(await screen.findByText('Waiting for your browser')).toBeTruthy()
    expect(taken).toEqual(['althar'])
    confirmed = true
    kept.account = { person: MARA }
    const here = await screen.findByText('Mara’s MacBook Pro', {}, POLLED)
    await userEvent.click(within(here.closest('div')!.parentElement!).getByRole('button', { name: 'Sign out' }))
    expect(await screen.findByRole('heading', { name: 'Sign in to Althar' })).toBeTruthy()
    await act(() => new Promise((resolve) => setTimeout(resolve, 100)))
    expect(client.startCloudSignIn).toHaveBeenCalledOnce()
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
    withServices(<SignedOutLine />, client, fakeHost(accountsOn()))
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
