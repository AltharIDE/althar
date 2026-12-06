import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { SettingList } from '../../../src/setup/Preferences/Preferences'
import { TaskFolderPlace, type TaskFolderPlaceProps } from '../../../src/setup/TaskFolderPlace/TaskFolderPlace'

const GB = 1024 ** 3

const row = (props: Partial<TaskFolderPlaceProps> = {}) => {
  const given: TaskFolderPlaceProps = {
    crumbs: ['Studio SSD', 'Althar'],
    path: '/Volumes/Studio SSD/Althar',
    defaultPath: '~/Althar',
    inUse: '/Volumes/Studio SSD/Althar',
    from: 'setting',
    problem: null,
    free: 612 * GB,
    earlier: [{ folder: '~/Althar', count: 11 }],
    onChoose: vi.fn(),
    onDefault: vi.fn(),
    onShow: vi.fn(),
    ...props,
  }
  render(
    <SettingList>
      <TaskFolderPlace {...given} />
    </SettingList>,
  )
  return given
}

/** Opens the menu as a pointer does (Radix opens on pointer down). */
const open = () => {
  const button = screen.getByRole('button', { name: /Task folders/ })
  fireEvent.pointerDown(button, { button: 0, ctrlKey: false, pointerType: 'mouse' })
  return button
}

describe('where task folders go, as a row', () => {
  it('says the place as a file manager does, its full path on hover, and one line of facts', () => {
    row()
    const button = screen.getByRole('button', { name: /Task folders/ })
    expect(button.textContent).toBe('Studio SSDAlthar')
    expect(button.getAttribute('title')).toBe('/Volumes/Studio SSD/Althar')
    expect(screen.getByText('612 GB free')).toBeTruthy()
    expect(screen.getByText('11 earlier folders still in ~/Althar')).toBeTruthy()
  })

  it('leads with what’s wrong, and the menu leads with the way back', () => {
    const given = row({ problem: 'missing', inUse: '~/Althar', free: null, earlier: [] })
    expect(screen.getByText('Not connected · new tasks use ~/Althar')).toBeTruthy()
    expect(screen.queryByText(/free$/)).toBeNull()
    open()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Use ~/Althar instead' }))
    expect(given.onDefault).toHaveBeenCalledOnce()
  })

  it('says when the disk has little room left', () => {
    row({ free: 1.2 * GB, earlier: [] })
    expect(screen.getByText('1.2 GB left')).toBeTruthy()
  })

  it('offers the chosen folder and the default, another folder, and the folder in the file manager', () => {
    const given = row()
    open()
    expect(screen.getAllByRole('menuitemradio').map((item) => item.textContent)).toEqual(['/Volumes/Studio SSD/Althar', '~/AltharDefault'])
    fireEvent.click(screen.getByRole('menuitemradio', { name: /~\/Althar/ }))
    expect(given.onDefault).toHaveBeenCalledOnce()
    open()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Choose another folder…' }))
    expect(given.onChoose).toHaveBeenCalledOnce()
  })

  it('only says so where it is set outside Althar', () => {
    row({ from: 'environment', earlier: [] })
    expect((screen.getByRole('button', { name: /Task folders/ }) as HTMLButtonElement).disabled).toBe(true)
    expect(screen.getByText('Set by ALTHAR_WORKTREES')).toBeTruthy()
  })

  it('says a refused pick in red under the row', () => {
    row({ error: 'That folder is in a git repository. Choose one outside it.' })
    expect(screen.getByRole('alert').textContent).toContain('git repository')
  })
})
