import { act, render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { PresetOffer } from '../../../src/coordinator/PresetOffer/PresetOffer'

/*
 * Radix shuts every tooltip as another opens. The info mark once had a tooltip of its own, kept shut, that still tried
 * to open as the pointer came to rest: where it tried after the card had opened, as on a loaded machine where their two
 * waits fell in different turns, it shut the card under the pointer (#1365). Focused first, the card is open before the
 * pointer comes, so a tooltip of its own would try after it on any machine.
 */
describe('the offer to keep a preset', () => {
  it('keeps its info mark’s card open as the pointer comes to rest on the mark', async () => {
    render(<PresetOffer name="Local, no review" onKeep={vi.fn()} onDecline={vi.fn()} />)
    const mark = screen.getByRole('button', { name: 'What are parts and presets?' })
    act(() => mark.focus())
    const card = await screen.findByText(/is a named set of parts/)
    await userEvent.hover(mark)
    expect(card).toBeVisible()
  })
})
