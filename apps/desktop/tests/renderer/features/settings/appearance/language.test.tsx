import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { Language } from '../../../../../src/renderer/features/settings/appearance/AppearanceSection'

/* Settings › Appearance's Language, which shows once Althar has more than one. */

describe('the language row', () => {
  it('offers the system’s, and each language by the name its speakers call it', async () => {
    const change = vi.fn()
    render(<Language value="system" onChange={change} />)
    expect(screen.getByRole('radio', { name: 'Match the system' }).getAttribute('aria-checked')).toBe('true')
    await userEvent.click(screen.getByRole('radio', { name: 'English' }))
    expect(change).toHaveBeenCalledWith('en')
  })
})
