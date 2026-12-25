import { type CloudAccount, type CloudPerson, type CloudPlace, type CloudSignInWays, codedError } from '@althar/contracts'
import { yourAccountText } from '@althar/ui/screens'
import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Client } from '../../../../src/renderer/data/client'
import { keys } from '../../../../src/renderer/data/reads'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { dayOf, placeRows, useCloudAccount, wayRows } from '../../../../src/renderer/shared/account/useCloudAccount'
import type { CloudSignInModel } from '../../../../src/renderer/shared/account/useCloudSignIn'
import { fakeClient } from '../../../fixtures'
import { servicesFor } from '../../../render'

/*
 * Settings › Your account's view model, as its screen drives it: each change shows at once and comes back with the
 * cloud's words where it is refused; removing a way in and deleting the account wait on the person proving it is them,
 * and go on only for the account they were asked of.
 */

const MARA: CloudPerson = {
  id: 'act_1',
  name: 'Mara Okafor',
  email: 'mara@kestrel.dev',
  handle: 'mara',
  picture: 'https://althar.ai/p/mara.png',
}
const LENA: CloudPerson = { id: 'act_2', name: 'Lena Brandt', email: 'lena@kestrel.dev', handle: 'lena' }
const WAYS: CloudSignInWays = {
  email: 'mara@kestrel.dev',
  passkeys: [{ id: 'cred_1', name: 'iCloud Keychain', addedAt: '2026-12-02T09:00:00.000Z' }],
  providers: [{ provider: 'github', linkedAt: '2026-12-02T09:00:00.000Z' }],
  addPasskey: 'https://althar.ai/passkeys/new',
}
const PLACES: ReadonlyArray<CloudPlace> = [
  {
    id: 'ses_1',
    via: 'app',
    device: 'Mara’s MacBook Pro',
    signedInAt: '2026-12-02T09:00:00.000Z',
    lastSeenAt: '2026-12-02T09:00:00.000Z',
    here: true,
  },
  {
    id: 'ses_2',
    via: 'browser',
    method: 'github',
    signedInAt: '2026-12-03T09:00:00.000Z',
    lastSeenAt: '2026-12-03T09:00:00.000Z',
    here: false,
  },
]
const UNREACHABLE = codedError({ _tag: 'CloudRefused', why: 'unreachable' })
const UNREACHABLE_WORDS = 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.'
const refuse = (why: 'confirm' | 'sign_in_again' | 'unreachable') => async () => {
  throw why === 'unreachable' ? UNREACHABLE : codedError({ _tag: 'CloudRefused', why })
}

/** Signing in, as the account's screen is given it: signed in as `person`, and done with the sign-in it started as `done`. */
const signInOf = (person: Omit<CloudPerson, 'id'> & { id?: string } = MARA, done: CloudPerson | null = null): CloudSignInModel => ({
  step: { kind: 'signedIn', name: person.name, email: person.email },
  account: { person },
  done,
  signIn: vi.fn(),
  openPage: vi.fn(),
  cancel: vi.fn(),
  signOut: vi.fn(),
})

/** The view model over a cloud that answers as given, with the account kept where every screen reads it. */
const mount = (calls: Partial<Client> = {}, signIn: CloudSignInModel = signInOf()) => {
  const { client } = fakeClient({
    getCloudAccount: vi.fn(async (): Promise<CloudAccount> => ({ person: MARA })),
    getCloudSignInWays: vi.fn(async () => WAYS),
    getCloudPlaces: vi.fn(async () => PLACES),
    ...calls,
  })
  const services = servicesFor(client)
  services.cache.setQueryData<CloudAccount>(keys.cloudAccount, { person: MARA })
  const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
  const hook = renderHook((given: CloudSignInModel) => useCloudAccount(given), { initialProps: signIn, wrapper })
  const kept = () => services.cache.getQueryData<CloudAccount>(keys.cloudAccount)?.person
  return { client, cache: services.cache, hook, model: () => hook.result.current, kept }
}

afterEach(() => vi.restoreAllMocks())

describe('the profile', () => {
  it('shows a new name at once, then as the cloud kept it', async () => {
    const answer = Promise.withResolvers<CloudPerson>()
    const { client, model, kept } = mount({ changeCloudProfile: vi.fn(() => answer.promise) })
    act(() => void model().setName('Mara O.'))
    expect(kept()?.name).toBe('Mara O.')
    expect(client.changeCloudProfile).toHaveBeenCalledWith({ name: 'Mara O.' })
    await act(async () => answer.resolve({ ...MARA, name: 'Mara O' }))
    expect(kept()?.name).toBe('Mara O')
  })

  it('puts nothing back over a later change as an earlier one is answered', async () => {
    const answers: Array<PromiseWithResolvers<CloudPerson>> = []
    const changeCloudProfile = vi.fn(() => {
      answers.push(Promise.withResolvers<CloudPerson>())
      return answers.at(-1)!.promise
    })
    const { model, kept } = mount({ changeCloudProfile })
    act(() => void model().setName('Mara O.'))
    act(() => void model().setHandle('mara-o'))
    await act(async () => answers[0]!.resolve({ ...MARA, name: 'Mara O.' }))
    expect(kept()?.handle).toBe('mara-o')
    // Refused, the first name says nothing of the second; the second, refused, says why.
    act(() => void model().setName('Mara'))
    act(() => void model().setName('Mara Jr'))
    await act(async () => answers[2]!.reject(new Error('Refused.')))
    expect(kept()?.name).toBe('Mara Jr')
    expect(model().problems.name).toBeUndefined()
    await act(async () => answers[3]!.reject(new Error('Refused.')))
    expect(model().problems.name).toBeTruthy()
  })

  it('refuses a picture it can’t send, and sends nothing', () => {
    const { client, model } = mount()
    act(() => model().choosePicture(new File(['GIF89a'], 'mara.gif', { type: 'image/gif' })))
    expect(model().problems.picture).toBe('That isn’t a picture Althar can use. Choose a PNG, JPEG or WebP.')
    const large = new File(['png'], 'mara.png', { type: 'image/png' })
    Object.defineProperty(large, 'size', { value: 6 * 1024 * 1024 })
    act(() => model().choosePicture(large))
    expect(model().problems.picture).toMatch(/^That picture is too large/)
    expect(client.setCloudPicture).not.toHaveBeenCalled()
  })

  it('takes the picture away at once, and puts it back with the cloud’s words where it is refused', async () => {
    const { client, cache, model, kept } = mount({ removeCloudPicture: vi.fn(refuse('unreachable')) })
    act(() => model().removePicture())
    expect(kept()?.picture).toBeUndefined()
    await waitFor(() => expect(model().problems.picture).toBe(UNREACHABLE_WORDS))
    expect(client.removeCloudPicture).toHaveBeenCalledWith({})
    // To be read again, as the cloud has it, wherever the account is shown.
    expect(cache.getQueryState(keys.cloudAccount)?.isInvalidated).toBe(true)
  })
})

describe('where they’re signed in', () => {
  it('signs a place out at once, and puts it back with the cloud’s words where it is refused', async () => {
    const answer = Promise.withResolvers<void>()
    const { client, cache, model } = mount({ endCloudPlace: vi.fn(() => answer.promise) })
    await waitFor(() => expect(model().places.rows).toHaveLength(2))
    const browser = model().places.rows?.[1]
    expect(browser).toMatchObject({ kind: 'browser', title: 'In a browser' })
    act(() => model().signOutPlace(browser!))
    expect(cache.getQueryData<ReadonlyArray<CloudPlace>>(keys.cloudPlaces)?.map((place) => place.id)).toEqual(['ses_1'])
    expect(client.endCloudPlace).toHaveBeenCalledWith({ placeId: 'ses_2' })

    await act(async () => answer.reject(UNREACHABLE))
    expect(model().places.said).toBe(UNREACHABLE_WORDS)
    await waitFor(() => expect(model().places.rows).toHaveLength(2))
  })

  it('says why where they can’t be read', async () => {
    const { model } = mount({ getCloudPlaces: vi.fn(refuse('unreachable')), getCloudSignInWays: vi.fn(refuse('unreachable')) })
    await waitFor(() => expect(model().places.failed).toBe(UNREACHABLE_WORDS))
    expect(model().ways.failed).toBe(UNREACHABLE_WORDS)
  })
})

describe('the ways in', () => {
  it('unlinks an account elsewhere at once, for this account, and reads the ways again once done', async () => {
    const { client, model } = mount({ unlinkCloudProvider: vi.fn(async () => undefined) })
    await waitFor(() => expect(model().ways.rows).toHaveLength(3))
    const github = model().ways.rows?.find((way) => way.kind === 'github')
    act(() => model().removeWay(github!))
    expect(model().ways.rows?.map((way) => way.kind)).toEqual(['passkey', 'email'])
    expect(client.unlinkCloudProvider).toHaveBeenCalledWith({ provider: 'github', account: 'act_1' })
    await waitFor(() => expect(client.getCloudSignInWays).toHaveBeenCalledTimes(2))
  })

  it('never removes the code by email', async () => {
    const { client, model } = mount()
    await waitFor(() => expect(model().ways.rows).toHaveLength(3))
    act(() => model().removeWay(model().ways.rows!.find((way) => way.kind === 'email')!))
    expect(model().ways.rows).toHaveLength(3)
    expect(client.removeCloudPasskey).not.toHaveBeenCalled()
    expect(client.unlinkCloudProvider).not.toHaveBeenCalled()
  })

  it('puts a way back with the cloud’s words where it is refused for want of anything but proof', async () => {
    const { model } = mount({ removeCloudPasskey: vi.fn(refuse('unreachable')) })
    await waitFor(() => expect(model().ways.rows).toHaveLength(3))
    act(() => model().removeWay(model().ways.rows![0]!))
    await waitFor(() => expect(model().ways.said).toBe(UNREACHABLE_WORDS))
    expect(model().proving).toBeNull()
  })

  it('opens the page to add a passkey in the browser', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    const { model } = mount()
    await waitFor(() => expect(model().ways.rows).toBeDefined())
    act(() => model().addPasskey())
    expect(open).toHaveBeenCalledWith('https://althar.ai/passkeys/new', '_blank', 'noopener')
  })
})

describe('proving it is them', () => {
  it('opens the passkey’s page at once, says where it couldn’t, and asks again when told', async () => {
    const { client, model } = mount({
      removeCloudPasskey: vi.fn(refuse('confirm')),
      confirmCloudIdentity: vi.fn(refuse('unreachable')),
    })
    await waitFor(() => expect(model().ways.rows).toHaveLength(3))
    act(() => model().removeWay(model().ways.rows![0]!))
    await waitFor(() => expect(model().proving?.by).toBe('passkey'))
    expect(client.confirmCloudIdentity).toHaveBeenCalledOnce()
    await waitFor(() => expect(model().proving?.problem).toBe(UNREACHABLE_WORDS))

    // Asked again, and refused again: the cloud's words, and the page isn't opened a second time.
    act(() => model().proveAgain())
    expect(model().proving?.busy).toBe(true)
    await waitFor(() => expect(model().proving?.busy).toBe(false))
    expect(model().proving?.problem).toBe('Confirm it’s you with your passkey first.')
    expect(client.removeCloudPasskey).toHaveBeenCalledTimes(2)
    expect(client.confirmCloudIdentity).toHaveBeenCalledOnce()

    act(() => model().stopProving())
    expect(model().proving).toBeNull()
  })

  it('leaves a sign-in started for it when they stop', async () => {
    const signIn = signInOf()
    const { model } = mount({ removeCloudPasskey: vi.fn(refuse('sign_in_again')) }, signIn)
    await waitFor(() => expect(model().ways.rows).toHaveLength(3))
    act(() => model().removeWay(model().ways.rows![0]!))
    await waitFor(() => expect(model().proving?.by).toBe('signIn'))
    act(() => model().signInToProve())
    expect(signIn.signIn).toHaveBeenCalledOnce()
    expect(model().proving?.started).toBe(true)
    act(() => model().stopProving())
    expect(signIn.cancel).toHaveBeenCalledOnce()
    expect(model().proving).toBeNull()
  })

  it('removes nothing where the sign-in for it was another account’s, and says so', async () => {
    const { client, hook, model } = mount({ removeCloudPasskey: vi.fn(refuse('sign_in_again')) })
    await waitFor(() => expect(model().ways.rows).toHaveLength(3))
    act(() => model().removeWay(model().ways.rows![0]!))
    await waitFor(() => expect(model().proving?.by).toBe('signIn'))
    act(() => model().signInToProve())

    const lena = signInOf(MARA, LENA)
    hook.rerender(lena)
    await waitFor(() => expect(model().ways.said).toBe(yourAccountText.anotherAccount))
    expect(lena.cancel).toHaveBeenCalled()
    expect(model().proving).toBeNull()
    expect(client.removeCloudPasskey).toHaveBeenCalledOnce()
  })

  it('asks nothing of a way in until it knows which account this is', async () => {
    const { id: _id, ...unnamed } = MARA
    const { client, model } = mount({}, signInOf(unnamed))
    await waitFor(() => expect(model().ways.rows).toHaveLength(3))
    act(() => model().removeWay(model().ways.rows![0]!))
    expect(model().ways.said).toBe(yourAccountText.accountUnread)
    expect(client.removeCloudPasskey).not.toHaveBeenCalled()
  })
})

describe('deleting the account', () => {
  it('stays open with the cloud’s words where it is refused for want of anything but proof, and closes', async () => {
    const answer = Promise.withResolvers<{ dueAt: string }>()
    const { client, model } = mount({ scheduleCloudDeletion: vi.fn(() => answer.promise) })
    act(() => model().askDelete())
    expect(model().deleting.stage).toBe('ask')
    act(() => model().deleteAccount())
    expect(model().deleting.stage).toBe('busy')
    expect(client.scheduleCloudDeletion).toHaveBeenCalledWith({ account: 'act_1' })

    await act(async () => answer.reject(UNREACHABLE))
    expect(model().deleting).toMatchObject({ stage: 'ask', problem: UNREACHABLE_WORDS })

    act(() => model().closeDelete())
    expect(model().deleting.stage).toBeNull()
  })

  it('confirms with a passkey, its page opened once, and goes on as they come back to the window', async () => {
    let proved = false
    const { client, model, kept } = mount({
      scheduleCloudDeletion: vi.fn(async () => {
        if (!proved) throw codedError({ _tag: 'CloudRefused', why: 'confirm' })
        return { dueAt: '2026-11-05T10:00:00.000Z' }
      }),
      confirmCloudIdentity: vi.fn(async () => ({ page: 'https://althar.ai/confirm?ceremony=cer_1' })),
    })
    act(() => model().askDelete())
    act(() => model().deleteAccount())
    await waitFor(() => expect(model().deleting.stage).toBe('confirm'))
    // Pressed again from the dialog before the browser was done: still waiting on it.
    act(() => model().deleteAccount())
    expect(model().deleting.stage).toBe('confirming')
    await waitFor(() => expect(model().deleting.stage).toBe('confirm'))

    proved = true
    act(() => void window.dispatchEvent(new Event('focus')))
    await waitFor(() => expect(model().deleting.stage).toBeNull())
    expect(kept()?.deletion).toEqual({ dueAt: '2026-11-05T10:00:00.000Z' })
    expect(client.confirmCloudIdentity).toHaveBeenCalledOnce()
  })

  it('closes, cancelling the sign-in started to prove it', async () => {
    const signIn = signInOf()
    const { model } = mount({ scheduleCloudDeletion: vi.fn(refuse('sign_in_again')) }, signIn)
    act(() => model().askDelete())
    act(() => model().deleteAccount())
    await waitFor(() => expect(model().deleting.stage).toBe('signIn'))
    act(() => model().signInToProve())
    act(() => model().closeDelete())
    expect(signIn.cancel).toHaveBeenCalledOnce()
    expect(model().deleting.stage).toBeNull()
  })
})

describe('the account’s rows', () => {
  const now = new Date('2026-12-06T12:00:00.000Z')

  it('says when a passkey was last used, and leaves out what it can’t name', () => {
    const rows = wayRows(
      {
        email: null,
        passkeys: [{ id: 'cred_1', name: 'iCloud Keychain', addedAt: '2026-12-02T09:00:00.000Z', lastUsedAt: '2026-12-06T11:00:00.000Z' }],
        providers: [
          { provider: 'unknown', linkedAt: '2026-12-02T09:00:00.000Z' },
          { provider: 'google', linkedAt: '2025-03-02T09:00:00.000Z' },
        ],
        addPasskey: 'https://althar.ai/passkeys/new',
      },
      now,
    )
    expect(rows.map((row) => [row.kind, row.title])).toEqual([
      ['passkey', 'iCloud Keychain'],
      ['google', 'Google'],
    ])
    expect(rows[0]?.note).toMatch(/^Last used /)
    // Another year's day says its year.
    expect(rows[1]?.note).toMatch(/2025/)
  })

  it('names a place by what it is where its device isn’t said, and how it signed in only where it is known', () => {
    const rows = placeRows(
      [
        {
          id: 'ses_1',
          via: 'app',
          signedInAt: '2026-12-02T09:00:00.000Z',
          lastSeenAt: '2026-12-02T09:00:00.000Z',
          here: false,
          method: 'unknown',
        },
        { id: 'ses_2', via: 'app', signedInAt: '2026-12-02T09:00:00.000Z', lastSeenAt: '2026-12-02T09:00:00.000Z', here: true },
      ],
      now,
    )
    expect(rows.map((row) => [row.kind, row.title])).toEqual([
      ['here', 'This Mac'],
      ['app', 'A computer'],
    ])
    expect(rows[1]?.note).not.toContain('signed in')
  })

  it('says no day for one it can’t read', () => {
    expect(dayOf('not a day')).toBe('')
  })
})
