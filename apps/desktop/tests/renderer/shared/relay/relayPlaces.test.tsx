import { codedError, type CloudSignInState, type RelayReach } from '@althar/contracts'
import { isoAfter } from '@althar/testing'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { keys } from '../../../../src/renderer/data/reads'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { AccountRelay, ComputersRelay, RelayOfferHere } from '../../../../src/renderer/shared/relay/RelayPlaces'
import { accountsOn, fakeClient, fakeHost, onLinuxWorkspace } from '../../../fixtures'
import { servicesFor, withServices } from '../../../render'

/*
 * Reach this computer from anywhere, where the window offers it: the setting on Your account, the band at the head of
 * Computers and the line at the foot of Pair a phone or Add a worker. Each press shows at once and is taken back with
 * the workspace's words where it refuses; a workspace that runs no relay of its own, or one on another computer, offers none.
 */

const MARA = { id: 'act_1', name: 'Mara Okafor', email: 'mara@kestrel.dev', handle: 'mara' }
const CODE: CloudSignInState = {
  state: 'code',
  code: 'KX4-27Q',
  page: 'https://althar.ai/device',
  link: 'https://althar.ai/device?code=KX4-27Q',
  expiresAt: isoAfter(600_000),
}

/** A window with the person's Althar account on, as its feature flag (main/preferences/featureFlags.ts) has it, and the relay with it. */
const on = (given: Parameters<typeof fakeHost>[0] = {}) => fakeHost({ ...accountsOn(), ...given })

const reach = (given: Partial<RelayReach> = {}): RelayReach => ({ switchable: true, on: false, state: 'off', ...given })

/** A workspace whose relay stands at `first`, and changes as it is switched or given a new key once the test answers. */
const relayHome = (first: RelayReach) => {
  let now = first
  const changed = Promise.withResolvers<RelayReach>()
  const calls = {
    getRelayReach: vi.fn(async () => now),
    setRelayReach: vi.fn(async () => (now = await changed.promise)),
    newRelayKey: vi.fn(async () => (now = await changed.promise)),
    getCloudAccount: vi.fn(async () => ({ person: null })),
    getCloudSignIn: vi.fn(async (): Promise<CloudSignInState> => CODE),
  }
  return { calls, answer: changed.resolve, refuse: changed.reject }
}

describe('the relay on Your account', () => {
  it('turns on at once with its switch, and stands as the workspace answers', async () => {
    const home = relayHome(reach({ missed: { deviceId: 'dev_1', name: 'Mara’s iPhone', at: Date.now() } }))
    withServices(<AccountRelay />, fakeClient(home.calls).client, on())

    const card = await screen.findByRole('region', { name: /from anywhere/ })
    // A phone that tried from away while it was off is said under the switch.
    expect(within(card).getByText(/Mara’s iPhone couldn’t reach it away from its Wi-Fi, today at/)).toBeTruthy()

    await userEvent.click(within(card).getByRole('switch', { name: /from anywhere/ }))
    expect(within(card).getByRole('switch').getAttribute('aria-checked')).toBe('true')
    expect(within(card).getByText('Connecting to the relay…')).toBeTruthy()
    expect(home.calls.setRelayReach).toHaveBeenCalledWith({ on: true })

    home.answer(reach({ on: true, state: 'on' }))
    expect(await within(card).findByText(/reach it from anywhere, through Althar’s relay/)).toBeTruthy()
    expect(within(card).queryByText('Connecting to the relay…')).toBeNull()
  })

  it('goes back to how it stood where the workspace refuses, in the workspace’s words', async () => {
    const home = relayHome(reach())
    withServices(<AccountRelay />, fakeClient(home.calls).client, on())

    await userEvent.click(await screen.findByRole('switch', { name: /from anywhere/ }))
    expect(screen.getByRole('switch').getAttribute('aria-checked')).toBe('true')

    home.refuse(codedError({ _tag: 'RelayRefused', why: 'unsaved' }))
    expect(await screen.findByText(/couldn’t save whether this computer is reached from anywhere/)).toBeTruthy()
    expect(screen.getByRole('switch').getAttribute('aria-checked')).toBe('false')
  })

  it('offers a new key where another computer took its place', async () => {
    const home = relayHome(reach({ on: true, state: 'copied' }))
    withServices(<AccountRelay />, fakeClient(home.calls).client, on())

    await userEvent.click(await screen.findByRole('button', { name: 'Make a new key' }))
    expect(home.calls.newRelayKey).toHaveBeenCalled()
    expect(screen.getByText('Connecting to the relay…')).toBeTruthy()

    home.answer(reach({ on: true, state: 'on' }))
    expect(await screen.findByText(/reach it from anywhere, through Althar’s relay/)).toBeTruthy()
  })

  it('says a press the runtime never answered in the window’s words, not what broke inside it', async () => {
    const home = relayHome(reach({ on: true, state: 'copied' }))
    withServices(<AccountRelay />, fakeClient(home.calls).client, on())

    await userEvent.click(await screen.findByRole('button', { name: 'Make a new key' }))
    home.refuse(new Error('port closed'))
    expect(await screen.findByText(/Althar's runtime didn't answer/)).toBeTruthy()
    expect(screen.queryByText(/port closed/)).toBeNull()
    expect(screen.getByRole('button', { name: 'Make a new key' })).toBeTruthy()
  })

  it('reads a relay stopped without its words as refused', async () => {
    withServices(<AccountRelay />, fakeClient(relayHome(reach({ on: true, state: 'stopped' })).calls).client, on())
    expect(await screen.findByText('Althar’s relay refused this computer.')).toBeTruthy()
  })

  it('offers nothing where the workspace runs no relay of its own, or the window is on another computer’s workspace', async () => {
    const hosts = relayHome(reach({ switchable: false, on: true, state: 'on' }))
    const { container } = withServices(<AccountRelay />, fakeClient(hosts.calls).client, on())
    await waitFor(() => expect(hosts.calls.getRelayReach).toHaveBeenCalled())
    expect(container.innerHTML).toBe('')

    const studio = onLinuxWorkspace()
    const away = relayHome(reach())
    const other = withServices(
      <AccountRelay />,
      fakeClient({ ...away.calls, connection: studio.connection }).client,
      on({ workspaces: studio.workspaces }),
    )
    await waitFor(() => expect(away.calls.getRelayReach).toHaveBeenCalled())
    expect(other.container.innerHTML).toBe('')
  })
})

describe('the band at the head of Computers', () => {
  it('signs in in place, with the code under it', async () => {
    const home = relayHome(reach({ on: true, state: 'signed_out', why: 'lapsed' }))
    const startCloudSignIn = vi.fn(async () => ({ flowId: 'cloud_1', state: CODE }))
    withServices(<ComputersRelay />, fakeClient({ ...home.calls, startCloudSignIn }).client, on())

    const band = await screen.findByRole('region', { name: /from anywhere/ })
    expect(within(band).getByText(/Your sign-in here ran out/)).toBeTruthy()
    await userEvent.click(within(band).getByRole('button', { name: 'Sign in again' }))

    expect(await within(band).findByText('Code K X 4 2 7 Q')).toBeTruthy()
    // The code is under the band, so its own way to sign in is gone.
    expect(within(band).queryByRole('button', { name: 'Sign in again' })).toBeNull()
    expect(startCloudSignIn).toHaveBeenCalled()
  })

  it('turns on from the band where it is off', async () => {
    const home = relayHome(reach())
    withServices(<ComputersRelay />, fakeClient(home.calls).client, on())

    await userEvent.click(await screen.findByRole('button', { name: 'Reach it from anywhere' }))
    expect(home.calls.setRelayReach).toHaveBeenCalledWith({ on: true })
    expect(await screen.findByText('Connecting to the relay…')).toBeTruthy()
  })

  it('reads the relay again as the person signs in elsewhere in the window', async () => {
    const home = relayHome(reach({ state: 'signed_out' }))
    const services = servicesFor(fakeClient(home.calls).client, on())
    render(
      <ServicesProvider value={services}>
        <ComputersRelay />
      </ServicesProvider>,
    )
    await screen.findByRole('button', { name: 'Sign in' })
    const reads = home.calls.getRelayReach.mock.calls.length

    // As Your account or the door sets it once their sign-in is done.
    services.cache.setQueryData(keys.cloudAccount, { person: MARA })
    await waitFor(() => expect(home.calls.getRelayReach.mock.calls.length).toBeGreaterThan(reads))
  })
})

describe('the line at the foot of Pair a phone and Add a worker', () => {
  it('turns on from a worker’s foot, and says once that it’s on', async () => {
    const home = relayHome(reach())
    withServices(<RelayOfferHere at="worker" />, fakeClient(home.calls).client, on())

    expect(await screen.findByText(/Only a worker on this Mac’s network reaches it/)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Reach it from anywhere' }))
    expect(await screen.findByText('Connecting to the relay…')).toBeTruthy()

    home.answer(reach({ on: true, state: 'on' }))
    expect(await screen.findByText(/A worker away from this Mac’s network reaches it now/)).toBeTruthy()
  })

  it('signs in from a phone’s foot while signed out, the code holding its place', async () => {
    const home = relayHome(reach({ state: 'signed_out' }))
    const startCloudSignIn = vi.fn(async () => ({ flowId: 'cloud_1', state: CODE }))
    withServices(<RelayOfferHere at="phone" />, fakeClient({ ...home.calls, startCloudSignIn }).client, on())

    await userEvent.click(await screen.findByRole('button', { name: 'Sign in' }))
    expect(startCloudSignIn).toHaveBeenCalled()
    expect(await screen.findByText('Code K X 4 2 7 Q')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Sign in' })).toBeNull()
  })
})

describe('with Accounts off, as its feature flag is until it ships', () => {
  it('offers the relay nowhere, and never reads it from the workspace', async () => {
    const home = relayHome(reach())
    const { container } = withServices(
      <>
        <AccountRelay />
        <ComputersRelay />
        <RelayOfferHere at="phone" />
        <RelayOfferHere at="worker" />
      </>,
      fakeClient(home.calls).client,
    )
    expect(container.innerHTML).toBe('')
    expect(home.calls.getRelayReach).not.toHaveBeenCalled()
  })
})
