import { render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { Menu, MenuItem } from '../../../src/primitives/Menu/Menu'

const drawn = (onSelect: (pick: { apart: boolean }) => void) =>
  render(
    <Menu label="Workspaces" trigger={<button type="button">Workspaces</button>}>
      <MenuItem onSelect={onSelect}>studio</MenuItem>
    </Menu>,
  )

const pick = async (keys?: string) => {
  // One session, so a key held is still held as the item is clicked.
  const user = userEvent.setup()
  await user.click(screen.getByRole('button', { name: 'Workspaces' }))
  const item = within(await screen.findByRole('menu', { name: 'Workspaces' })).getByRole('menuitem', { name: 'studio' })
  if (keys === undefined) return user.click(item)
  await user.keyboard(`{${keys}>}`)
  await user.click(item)
  await user.keyboard(`{/${keys}}`)
}

describe('how an item was picked', () => {
  it('says plainly picked, as most items take it', async () => {
    const onSelect = vi.fn()
    drawn(onSelect)
    await pick()
    expect(onSelect).toHaveBeenCalledWith({ apart: false })
  })

  it('says apart where ⌘, Ctrl or Shift was held, as a link is opened apart', async () => {
    for (const key of ['Meta', 'Control', 'Shift']) {
      const onSelect = vi.fn()
      const { unmount } = drawn(onSelect)
      await pick(key)
      expect(onSelect, key).toHaveBeenCalledWith({ apart: true })
      unmount()
    }
  })

  it('forgets what the last press held, so the next plain one is plain', async () => {
    const onSelect = vi.fn()
    drawn(onSelect)
    await pick('Meta')
    await pick()
    expect(onSelect.mock.calls).toEqual([[{ apart: true }], [{ apart: false }]])
  })

  it('says apart for a key pressed with Shift held, from the keyboard', async () => {
    const onSelect = vi.fn()
    drawn(onSelect)
    await userEvent.click(screen.getByRole('button', { name: 'Workspaces' }))
    await screen.findByRole('menu', { name: 'Workspaces' })
    await userEvent.keyboard('{ArrowDown}{Shift>}{Enter}{/Shift}')
    expect(onSelect).toHaveBeenCalledWith({ apart: true })
  })
})
