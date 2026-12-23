import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { HALYARD, KESTREL } from '../../../src/fixtures/home/home'
import { ChatBar, type ChatBarProps } from '../../../src/screens/Home/ChatBar'
import { Home } from '../../../src/screens/Home/Home'

const PROJECTS = [
  { id: 'p-kestrel', project: KESTREL },
  { id: 'p-halyard', project: HALYARD },
]

const bar = (props: Partial<ChatBarProps> = {}) =>
  render(<ChatBar back="Home" backKey="Esc" onBack={vi.fn()} title="Why is my Mac slow" {...props} />)

/** Opens the chat's options, as a key on its button does. */
const options = () => {
  fireEvent.keyDown(screen.getByRole('button', { name: 'Chat options' }), { key: 'Enter' })
  return within(screen.getByRole('menu', { name: 'Chat options' }))
}

/* The menu's rows in order, by the name each is read by, a separator as a rule, a group by its heading. */
const rows = () =>
  Array.from(
    screen.getByRole('menu', { name: 'Chat options' }).querySelectorAll('[role="menuitem"], [role="separator"], [role="group"]'),
  ).map((row) => {
    if (row.getAttribute('role') === 'separator') return '—'
    if (row.getAttribute('role') === 'group') return `${row.getAttribute('aria-label') ?? ''}:`
    const label = row.getAttribute('aria-labelledby')
    return (label === null ? null : document.getElementById(label)?.textContent) ?? row.textContent
  })

describe('the bar over a chat open on the home', () => {
  it('says which chat it is, after the way back home', () => {
    const onBack = vi.fn()
    bar({ onBack })
    expect(screen.getByRole('heading', { level: 2, name: 'Why is my Mac slow' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Back to Home' }))
    expect(onBack).toHaveBeenCalledTimes(1)
  })

  it('pins the chat, and takes its pin off', () => {
    const onPin = vi.fn()
    const { rerender } = bar({ onPin })
    fireEvent.click(screen.getByRole('button', { name: 'Pin' }))
    expect(onPin).toHaveBeenLastCalledWith(true)
    rerender(<ChatBar back="Home" onBack={vi.fn()} title="Why is my Mac slow" pinned onPin={onPin} />)
    fireEvent.click(screen.getByRole('button', { name: 'Unpin' }))
    expect(onPin).toHaveBeenLastCalledWith(false)
  })

  it('offers the rest in its options: Rename, a task in each project, then Archive', () => {
    bar({ onRename: vi.fn(), projects: PROJECTS, onMakeTask: vi.fn(), onArchive: vi.fn() })
    options()
    expect(rows()).toEqual(['Rename', '—', 'Make it a task in:', 'Kestrel', 'Halyard', '—', 'Archive'])
  })

  it('makes it a task in the project picked, and archives it', () => {
    const onMakeTask = vi.fn()
    const onArchive = vi.fn()
    bar({ projects: PROJECTS, onMakeTask, onArchive })
    fireEvent.click(options().getByRole('menuitem', { name: 'Halyard' }))
    expect(onMakeTask).toHaveBeenCalledWith('p-halyard')
    fireEvent.click(options().getByRole('menuitem', { name: 'Archive' }))
    expect(onArchive).toHaveBeenCalledTimes(1)
  })

  it('renames it in place, from its title or its options', () => {
    const onRename = vi.fn()
    bar({ onRename })
    fireEvent.click(options().getByRole('menuitem', { name: 'Rename' }))
    const field = screen.getByRole('textbox', { name: 'Rename' })
    fireEvent.change(field, { target: { value: 'Spotlight is indexing builds' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onRename).toHaveBeenCalledWith('Spotlight is indexing builds')
    fireEvent.click(screen.getByRole('button', { name: 'Rename: Why is my Mac slow' }))
    expect(screen.getByRole('textbox', { name: 'Rename' })).toHaveValue('Why is my Mac slow')
  })

  it('offers no move it hasn’t, and no options with none: a chat put away is only its title', () => {
    bar({ onMakeTask: vi.fn() })
    expect(screen.queryByRole('button', { name: 'Pin' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Chat options' })).toBeNull()
  })

  it('shows what a chat not made yet will offer, waiting, so nothing moves once it is', () => {
    bar({ onRename: vi.fn(), onPin: vi.fn(), onArchive: vi.fn(), waiting: true })
    expect(screen.getByRole('button', { name: 'Pin' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Chat options' })).toBeDisabled()
    expect(screen.queryByRole('button', { name: /^Rename/ })).toBeNull()
  })

  it('is drawn by the home over the chat open, with its way back', () => {
    const onBack = vi.fn()
    render(
      <Home
        running={[]}
        since={[]}
        looked=""
        projects={[]}
        open={<p>The chat</p>}
        openChat={{ title: 'Why is my Mac slow', onPin: vi.fn() }}
        onBack={onBack}
      />,
    )
    expect(screen.getByRole('heading', { level: 2, name: 'Why is my Mac slow' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Pin' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Back to Home' }))
    expect(onBack).toHaveBeenCalledTimes(1)
  })
})
