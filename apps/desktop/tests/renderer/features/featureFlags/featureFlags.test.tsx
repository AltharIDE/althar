import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ALL_OFF, featuresIn, flagsIn } from '../../../../src/main/preferences/featureFlags'
import { FeatureFlagsMenu } from '../../../../src/renderer/features/featureFlags/FeatureFlagsMenu'
import { useFeature } from '../../../../src/renderer/shared/window/features'
import { fakeClient, fakeHost, featuresHost } from '../../../fixtures'
import { withServices } from '../../../render'

function Accounts() {
  return <p>{useFeature('accounts') ? 'Accounts on' : 'Accounts off'}</p>
}

/** ⌘⌥⇧F, as the tests' window is a Mac's. */
const shortcut = () => userEvent.keyboard('{Meta>}{Alt>}{Shift>}F{/Shift}{/Alt}{/Meta}')

describe('feature flags', () => {
  it('reads each flag on only where it is kept as on, and a page handed nothing it can read has them all off', () => {
    expect(flagsIn(undefined)).toEqual(ALL_OFF)
    expect(flagsIn({ accounts: 'yes', other: true })).toEqual({ accounts: false })
    expect(flagsIn({ accounts: true })).toEqual({ accounts: true })
    expect(featuresIn(undefined)).toEqual({ flags: ALL_OFF, dev: false })
    expect(featuresIn('nonsense')).toEqual({ flags: ALL_OFF, dev: false })
    expect(featuresIn({ flags: { accounts: true }, dev: 'yes' })).toEqual({ flags: { accounts: true }, dev: false })
    expect(featuresIn({ flags: { accounts: true }, dev: true })).toEqual({ flags: { accounts: true }, dev: true })
  })

  it('opens a small menu by its shortcut in a build from source, where Accounts turns on at once and everywhere', async () => {
    const features = featuresHost({}, true)
    const { client } = fakeClient()
    withServices(
      <>
        <Accounts />
        <FeatureFlagsMenu />
      </>,
      client,
      fakeHost({ features }),
    )
    expect(screen.getByText('Accounts off')).toBeTruthy()
    await shortcut()
    expect(screen.getByRole('dialog', { name: 'Feature flags' })).toBeTruthy()
    const accounts = screen.getByRole('switch', { name: 'Accounts' })
    expect(accounts.getAttribute('aria-checked')).toBe('false')
    await userEvent.click(accounts)
    expect(accounts.getAttribute('aria-checked')).toBe('true')
    expect(features.set).toHaveBeenCalledWith('accounts', true)
    expect(await screen.findByText('Accounts on')).toBeTruthy()
    // The same shortcut closes it.
    await shortcut()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('takes a switch back, saying so, where main couldn’t keep it', async () => {
    const features = { ...featuresHost({}, true), set: vi.fn(async () => Promise.reject(new Error('disk full'))) }
    withServices(<FeatureFlagsMenu />, fakeClient().client, fakeHost({ features }))
    await shortcut()
    const accounts = screen.getByRole('switch', { name: 'Accounts' })
    await userEvent.click(accounts)
    expect(await screen.findByText('Althar couldn’t keep that flag. Try again.')).toBeTruthy()
    expect(accounts.getAttribute('aria-checked')).toBe('false')
  })

  it('has no menu and no way to turn a flag on in a packaged app', async () => {
    withServices(
      <>
        <Accounts />
        <FeatureFlagsMenu />
      </>,
      fakeClient().client,
      fakeHost({ features: featuresHost() }),
    )
    await shortcut()
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(screen.getByText('Accounts off')).toBeTruthy()
  })

  it('has every flag off in a window handed none, as an edge page', () => {
    const host = fakeHost()
    expect(host.features).toBeUndefined()
    withServices(<Accounts />, fakeClient().client, host)
    expect(screen.getByText('Accounts off')).toBeTruthy()
  })
})
