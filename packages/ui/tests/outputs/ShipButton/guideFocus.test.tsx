import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { expect, test, vi } from 'vitest'

import { ShipFar } from '../../../src/foundations/vocabulary'
import { ShipButton } from '../../../src/outputs/ShipButton/ShipButton'

/* How Ship works opens from the chevron's menu, whose item is gone by the time it closes: focus goes to the chevron. */
test('closing How Ship works gives focus back to the chevron', async () => {
  render(
    <ShipButton
      route={{ review: true, far: ShipFar.Ready }}
      onRoute={vi.fn()}
      onShip={vi.fn()}
      about={{ commits: '2 commits', to: 'PR #820', reviewer: 'Sol', theirs: false }}
    />,
  )
  const chevron = screen.getByRole('button', { name: 'How far it goes' })
  await userEvent.click(chevron)
  await userEvent.click(await screen.findByRole('menuitem', { name: 'How Ship works' }))
  await userEvent.click(await screen.findByRole('button', { name: 'Got it' }))
  await vi.waitFor(() => expect(document.activeElement).toBe(chevron))
})
