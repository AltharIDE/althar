import { fireEvent, render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { AgentsAtOnce, EdgeScene, KeepAwake, NotificationSound, SettingSwitch } from '../../../src/setup/Preferences/Preferences'
import { InSettingsPage } from '../../../src/setup/SettingParts/inSettingsPage'

/*
 * The app's preferences, at their edges: a slider not laid out yet, a sound chosen away, keeping the computer awake
 * where the system won't, a picture of the menu bar.
 */

const MACHINE = { count: 4, memory: 16, cores: 10 }

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('agents at once, before its track is laid out', () => {
  it('keeps the number it has under a press, and sends nothing for it', () => {
    const onChange = vi.fn()
    render(<AgentsAtOnce count={6} machine={MACHINE} onChange={onChange} />)
    const slider = screen.getByRole('slider', { name: 'Agents at once' })
    fireEvent.pointerDown(slider, { clientX: 120 })
    expect(slider).toHaveAttribute('aria-valuenow', '6')
    fireEvent.pointerUp(slider)
    expect(onChange).not.toHaveBeenCalled()
  })

  it('takes no move or release that a press didn’t start, and no key that isn’t a step', () => {
    const onChange = vi.fn()
    render(<AgentsAtOnce count={6} machine={MACHINE} onChange={onChange} />)
    const slider = screen.getByRole('slider', { name: 'Agents at once' })
    fireEvent.pointerMove(slider, { clientX: 140 })
    fireEvent.pointerUp(slider)
    fireEvent.keyDown(slider, { key: 'PageUp' })
    expect(slider).toHaveAttribute('aria-valuenow', '6')
    expect(onChange).not.toHaveBeenCalled()
  })
})

describe('a notification’s sound', () => {
  it('plays nothing when none is chosen', async () => {
    const onChange = vi.fn()
    const onPlay = vi.fn()
    render(<NotificationSound sounds={['Glass', 'Ping']} value="Glass" onChange={onChange} onPlay={onPlay} />)
    await userEvent.click(screen.getByRole('combobox', { name: 'Sound' }))
    await userEvent.click(await within(document.body).findByRole('option', { name: 'None' }))
    expect(onChange).toHaveBeenCalledWith(null)
    expect(onPlay).not.toHaveBeenCalled()
  })
})

describe('keeping the computer awake where the system won’t', () => {
  it('says so in the note’s place while it is on, on a settings page and off one, and only the note while it is off', () => {
    const awake = (on: boolean) => <KeepAwake on={on} onChange={vi.fn()} onBattery={false} onBatteryChange={vi.fn()} refused />
    const name = { name: 'Keep this Mac awake while work runs' }
    const { rerender } = render(awake(true))
    expect(screen.getByRole('switch', name)).toHaveAccessibleDescription('Can’t keep this Mac awake here.')
    rerender(<InSettingsPage.Provider value>{awake(true)}</InSettingsPage.Provider>)
    expect(screen.getByRole('switch', name)).toHaveAccessibleDescription('Can’t keep this Mac awake here.')
    rerender(<InSettingsPage.Provider value>{awake(false)}</InSettingsPage.Provider>)
    expect(screen.getByRole('switch', name)).toHaveAccessibleDescription('The display can still sleep.')
  })
})

describe('a row that depends on the one above', () => {
  it('sits indented under it', () => {
    const { container } = render(<SettingSwitch title="On battery too" checked={false} onChange={() => {}} indent />)
    expect(container.firstElementChild).toHaveClass('indent')
  })
})

describe('a picture of the menu bar', () => {
  it('hangs a sheet from the middle with no menu bar item to hang from, and keeps its scale where sizes can’t be watched', () => {
    vi.stubGlobal('ResizeObserver', undefined)
    const { container } = render(<EdgeScene sheet={<p>Island sheet</p>} />)
    expect(screen.getByText('Island sheet').parentElement).toHaveClass('hungMiddle')
    expect(container.querySelector<HTMLElement>('[class~="stage"]')?.style.transform).toBe('scale(0.6)')
  })
})
