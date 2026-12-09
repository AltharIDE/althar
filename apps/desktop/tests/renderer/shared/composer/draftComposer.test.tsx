import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { DraftComposer } from '../../../../src/renderer/shared/composer/DraftComposer'
import { draftOf, draftSent, focusDraft, setDraftText } from '../../../../src/renderer/shared/composer/drafts'

/*
 * A composer whose words are its thread's draft: Undo in it goes back
 * through that draft's own history, whichever thread it shows now, and
 * not past words that went.
 */

const field = () => screen.getByRole<HTMLTextAreaElement>('textbox')
const undo = () => fireEvent.keyDown(field(), { key: 'z', code: 'KeyZ', metaKey: true })
const composer = (draft: string) => <DraftComposer draft={draft} placeholder="Tell the lead" onSubmit={() => undefined} />

describe('a draft’s composer', () => {
  it('takes back the words of the thread it shows, and keeps another’s for when it shows that one again', async () => {
    const user = userEvent.setup()
    setDraftText('thread:a', 'For A')
    setDraftText('thread:b', 'For B')
    const { rerender } = render(composer('thread:a'))
    await user.type(field(), '?')
    rerender(composer('thread:b'))
    await user.type(field(), '!')
    undo()
    expect(draftOf('thread:b').text).toBe('For B')
    expect(draftOf('thread:a').text).toBe('For A?')
    // Nothing of B's before it showed: what was in it then stays.
    undo()
    expect(draftOf('thread:b').text).toBe('For B')
    rerender(composer('thread:a'))
    expect(field().value).toBe('For A?')
    undo()
    expect(draftOf('thread:a').text).toBe('For A')
  })

  it('brings back none of the words that went other than in a message, as a command done', async () => {
    const user = userEvent.setup()
    render(composer('thread:command'))
    await user.type(field(), '/clear')
    act(() => draftSent('thread:command'))
    expect(field().value).toBe('')
    undo()
    expect(field().value).toBe('')
    expect(draftOf('thread:command').text).toBe('')
  })

  it('takes the focus with its caret where it is asked, set before the focus that scrolls the field to it, focused already or not', async () => {
    setDraftText('thread:focus', 'First.\n\nLast.')
    render(composer('thread:focus'))
    const caret = vi.spyOn(HTMLTextAreaElement.prototype, 'setSelectionRange')
    const focus = vi.spyOn(HTMLTextAreaElement.prototype, 'focus')
    const blur = vi.spyOn(HTMLTextAreaElement.prototype, 'blur')
    const last = (spy: typeof caret | typeof focus | typeof blur) => spy.mock.invocationCallOrder.at(-1) ?? 0
    try {
      act(() => focusDraft('thread:focus', 6))
      await waitFor(() => expect(document.activeElement).toBe(field()))
      expect(field().selectionStart).toBe(6)
      expect(last(caret)).toBeLessThan(last(focus))
      expect(blur).not.toHaveBeenCalled()
      // Focused already, a field scrolls to its caret only as it takes the focus again.
      act(() => focusDraft('thread:focus', 0))
      await waitFor(() => expect(field().selectionStart).toBe(0))
      expect(blur).toHaveBeenCalledOnce()
      expect(last(blur)).toBeLessThan(last(caret))
      expect(last(caret)).toBeLessThan(last(focus))
      expect(document.activeElement).toBe(field())
    } finally {
      caret.mockRestore()
      focus.mockRestore()
      blur.mockRestore()
    }
  })
})
