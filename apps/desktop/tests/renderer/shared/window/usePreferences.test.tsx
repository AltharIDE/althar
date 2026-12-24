import { act, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { type AppPreferences, DEFAULT_PREFERENCES } from '../../../../src/main/preferences/appPreferences'
import { usePreferences } from '../../../../src/renderer/shared/window/usePreferences'
import { fakeClient, fakeHost } from '../../../fixtures'
import { withServices } from '../../../render'

/* The app's preferences as a window's Settings show them, one of several windows open on them (usePreferences.ts). */

function Appearance() {
  const { preferences, set } = usePreferences()
  return (
    <>
      <output>
        {preferences.appearance}, {preferences.keepAwake ? 'awake' : 'asleep'}
      </output>
      <button type="button" onClick={() => set('appearance', 'light')}>
        Light
      </button>
    </>
  )
}

/** A host whose main process says what another window changed, and answers this one's changes as the test has it. */
const opened = () => {
  const listeners = new Set<(now: AppPreferences) => void>()
  const answers: Array<(now: AppPreferences) => void> = []
  const setPreference = vi.fn(() => new Promise<AppPreferences>((done) => answers.push(done)))
  const host = fakeHost({
    setPreference,
    onPreferences: (listener) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
  })
  const view = withServices(<Appearance />, fakeClient().client, host)
  const kept = (some: Partial<AppPreferences>) =>
    act(async () => listeners.forEach((listener) => listener({ ...DEFAULT_PREFERENCES, ...some })))
  return { view, kept, setPreference, answers, listeners }
}
const shown = () => screen.getByRole('status').textContent

describe('the app’s preferences in a window', () => {
  it('show what another window changed, and the old choice pressed there is a change', async () => {
    const { view, kept, setPreference, listeners } = opened()
    await vi.waitFor(() => expect(shown()).toBe('light, awake'))
    await kept({ appearance: 'dark' })
    await vi.waitFor(() => expect(shown()).toBe('dark, awake'))
    await userEvent.click(screen.getByRole('button', { name: 'Light' }))
    await vi.waitFor(() => expect(shown()).toBe('light, awake'))
    expect(setPreference).toHaveBeenCalledExactlyOnceWith('appearance', 'light')
    view.unmount()
    expect(listeners.size).toBe(0)
  })

  it('keep a change of this window’s on its way over what another’s says meanwhile, then show both', async () => {
    const { kept, answers } = opened()
    await kept({ appearance: 'dark' })
    await vi.waitFor(() => expect(shown()).toBe('dark, awake'))
    await userEvent.click(screen.getByRole('button', { name: 'Light' }))
    await kept({ appearance: 'dark', keepAwake: false })
    await vi.waitFor(() => expect(shown()).toBe('light, awake'))
    await act(async () => answers[0]?.({ ...DEFAULT_PREFERENCES, appearance: 'light', keepAwake: false }))
    await vi.waitFor(() => expect(shown()).toBe('light, asleep'))
  })
})
