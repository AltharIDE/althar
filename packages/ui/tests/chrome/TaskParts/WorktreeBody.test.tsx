import { act, render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { WorktreeBody } from '../../../src/chrome/TaskParts/WorktreeBody'

/*
 * A task's worktree, open in its parts: its branch toward the one it goes into, its folder with its last name whole,
 * what it changed as one bar, and another branch to work toward, asked in place.
 */

describe('a worktree, open', () => {
  it('works toward another branch, the field closing at the press and empty once it is taken', async () => {
    const onToward = vi.fn(async () => null)
    render(<WorktreeBody branch="althar/retry" target="main" folder="/repo/retry" files={[]} onToward={onToward} />)
    const target = screen.getByRole('button', { name: 'Goes into main. Work toward another branch' })
    await userEvent.click(target)
    await userEvent.type(screen.getByRole('textbox', { name: 'Another branch to work toward' }), '  release/0.9 {Enter}')
    expect(onToward).toHaveBeenCalledWith('release/0.9')
    expect(screen.queryByRole('textbox')).toBeNull()
    expect(document.activeElement).toBe(target)

    // Opened again, the name it took is gone.
    await userEvent.click(target)
    expect(screen.getByRole('textbox', { name: 'Another branch to work toward' })).toHaveValue('')
    await userEvent.click(target)
    expect(screen.queryByRole('textbox')).toBeNull()
  })

  it('says why a branch was refused of that name alone, not of the next one being written', async () => {
    let refuse = (_why: string) => {}
    const onToward = vi.fn(() => new Promise<string>((done) => (refuse = done)))
    render(<WorktreeBody branch="althar/retry" target="main" folder={null} files={[]} onToward={onToward} />)
    const target = screen.getByRole('button', { name: 'Goes into main. Work toward another branch' })
    await userEvent.click(target)
    await userEvent.type(screen.getByRole('textbox'), 'release{Enter}')
    await userEvent.click(target)
    await userEvent.type(screen.getByRole('textbox'), '-2')
    await act(async () => refuse('No branch release.'))
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.getByRole('textbox')).toHaveValue('release-2')
  })

  it('closes the field on Escape, and asks toward another where it doesn’t know the one it goes into', async () => {
    render(<WorktreeBody branch={null} target={null} folder={null} place="Linux worker 3f9a2c" files={[]} onToward={vi.fn()} />)
    expect(screen.getByText('Linux worker 3f9a2c')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /Work toward…/ }))
    await userEvent.keyboard('{Escape}')
    expect(screen.queryByRole('textbox')).toBeNull()
    expect(screen.getByRole('button', { name: /Work toward…/ }).getAttribute('aria-expanded')).toBe('false')
  })

  it('says only where it goes where it can’t be pointed elsewhere, and nothing of a branch where there is none', () => {
    const { container, rerender } = render(<WorktreeBody branch="althar/retry" target="main" folder={null} files={[]} />)
    expect(screen.getByTitle('main').textContent).toBe('main')
    expect(screen.queryByRole('button', { name: /Work toward/ })).toBeNull()
    rerender(<WorktreeBody branch={null} target={null} folder={null} files={[]} />)
    expect(container.textContent).toBe('')
  })

  it('keeps a folder’s last name whole, past its trailing slashes and on Windows too', () => {
    const tailOf = (folder: string) => {
      const { unmount } = render(<WorktreeBody branch={null} target={null} folder={folder} files={[]} />)
      const tail = screen.getByTitle(folder).lastElementChild?.textContent
      unmount()
      return tail
    }
    expect(tailOf('/Users/ada/code/althar')).toBe('/althar')
    expect(tailOf('/Users/ada/code/althar//')).toBe('/althar//')
    expect(tailOf('C:\\Users\\ada\\althar')).toBe('\\althar')
    expect(tailOf('althar')).toBe('althar')
  })

  it('counts lines of the files it can, and lists them on its bar', async () => {
    render(
      <WorktreeBody
        branch={null}
        target={null}
        folder={null}
        files={[
          { path: 'logo.png', add: 0, del: 0, binary: true },
          { path: 'icon.png', add: 3, del: 2, binary: true },
        ]}
      />,
    )
    const bar = screen.getByRole('button', { name: 'Show the 2 files' })
    expect(bar.textContent).toContain('+0')
    expect(bar.textContent).toContain('−0')
    await userEvent.click(bar)
    expect(screen.getAllByRole('listitem').map((row) => row.textContent)).toEqual(['logo.png', 'icon.png'])
    await userEvent.click(screen.getByRole('button', { name: 'Hide the files' }))
    expect(screen.queryByRole('listitem')).toBeNull()
  })
})
