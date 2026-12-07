import { act, fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { Menu, MenuItem } from '../../../src/primitives/Menu/Menu'

/*
 * Where focus goes as a menu goes: back to its button, once the menu is gone,
 * unless the person put it somewhere else meanwhile, as into another menu
 * opened while the first one went.
 */

const menus = () =>
  render(
    <>
      <Menu label="Pages" trigger={<button type="button">Pages</button>}>
        <MenuItem onSelect={() => undefined}>Marks</MenuItem>
      </Menu>
      <Menu label="Download" trigger={<button type="button">Download</button>}>
        <MenuItem onSelect={() => undefined}>PNG</MenuItem>
      </Menu>
    </>,
  )

/** Opens a menu by its button, as a press of the mouse does. */
const open = (name: string) => fireEvent.pointerDown(screen.getByRole('button', { name }), { button: 0, pointerType: 'mouse' })

/** Waits past the moment a menu that went gives focus back. */
const gone = () => act(() => new Promise((done) => setTimeout(done, 10)))

describe('a menu that goes', () => {
  it('gives focus back to its button once it is gone', async () => {
    menus()
    open('Pages')
    fireEvent.click(screen.getByRole('menuitem', { name: 'Marks' }))
    await gone()
    expect(screen.queryByRole('menu', { name: 'Pages' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Pages' })).toHaveFocus()
  })

  it('leaves focus in another menu opened as it went, and that menu open', async () => {
    menus()
    open('Pages')
    fireEvent.click(screen.getByRole('menuitem', { name: 'Marks' }))
    // Opened before the first one gave focus back: as fast a press as a test's, or the first one's going taking long.
    open('Download')
    const download = screen.getByRole('menu', { name: 'Download' })
    expect(download).toContainElement(document.activeElement as HTMLElement)
    await gone()
    expect(screen.getByRole('menu', { name: 'Download' })).toContainElement(document.activeElement as HTMLElement)
    expect(screen.getByRole('button', { name: 'Pages' })).not.toHaveFocus()
  })
})
