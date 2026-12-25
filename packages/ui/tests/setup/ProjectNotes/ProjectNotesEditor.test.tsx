import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { type KeptNote, ProjectNotes } from '../../../src/setup/ProjectNotes/ProjectNotes'

/* A project's note being said in other words: its field, what it holds, and the keys that finish it. */

const NOTE: KeptNote = { id: 'note_1', body: 'Dependency setup runs outside the sandbox.' }

const editing = (limit?: number) => {
  const onEdit = vi.fn()
  render(<ProjectNotes notes={[NOTE]} onEdit={onEdit} onRemove={() => {}} {...(limit === undefined ? {} : { limit })} />)
  fireEvent.click(screen.getByRole('button', { name: `Edit “${NOTE.body}”` }))
  return { onEdit, field: screen.getByRole('textbox', { name: 'Note' }) }
}

describe('changing a note', () => {
  it('takes any length without a limit, and says nothing of what is left', () => {
    const { field } = editing()
    expect(field).not.toHaveAttribute('maxlength')
    expect(screen.queryByText(/characters? left/)).not.toBeInTheDocument()
  })

  it('keeps nothing when Enter is pressed on an emptied field, and stays open', () => {
    const { onEdit, field } = editing()
    fireEvent.change(field, { target: { value: '   ' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onEdit).not.toHaveBeenCalled()
    expect(screen.getByRole('textbox', { name: 'Note' })).toBeInTheDocument()
  })

  it('leaves Enter to an input method still composing', () => {
    const { onEdit, field } = editing()
    fireEvent.change(field, { target: { value: 'Setup runs in the sandbox now.' } })
    fireEvent.keyDown(field, { key: 'Enter', isComposing: true })
    expect(onEdit).not.toHaveBeenCalled()
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onEdit).toHaveBeenCalledWith('note_1', 'Setup runs in the sandbox now.')
  })

  it('says when one character is left', () => {
    const { field } = editing(NOTE.body.length + 1)
    expect(field).toHaveAttribute('maxlength', String(NOTE.body.length + 1))
    expect(screen.getByText('1 character left')).toBeInTheDocument()
  })

  it('is open on what didn’t hold, taking focus from nothing, and is said again though it reads as the note does', () => {
    const onEdit = vi.fn()
    const onPutBack = vi.fn()
    const shown = (unsent: ReadonlyMap<string, string>) => (
      <>
        <input aria-label="Elsewhere" autoFocus />
        <ProjectNotes notes={[NOTE]} onEdit={onEdit} onRemove={vi.fn()} unsent={unsent} onPutBack={onPutBack} />
      </>
    )
    const { rerender } = render(shown(new Map([['note_1', 'Setup runs in the sandbox.']])))
    const field = screen.getByRole('textbox', { name: 'Note' })
    expect(field).toHaveValue('Setup runs in the sandbox.')
    expect(screen.getByRole('textbox', { name: 'Elsewhere' })).toHaveFocus()
    fireEvent.change(field, { target: { value: NOTE.body } })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onEdit).toHaveBeenCalledWith('note_1', NOTE.body)
    fireEvent.keyDown(field, { key: 'Escape' })
    expect(onPutBack).toHaveBeenCalledWith('note_1')
    rerender(shown(new Map()))
    expect(screen.queryByRole('textbox', { name: 'Note' })).not.toBeInTheDocument()
  })
})
