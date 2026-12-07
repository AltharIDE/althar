import { act, fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { DraftComposer } from '../../../../src/renderer/shared/composer/DraftComposer'
import { draftOf, draftSent, setDraftText } from '../../../../src/renderer/shared/composer/drafts'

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
    await user.type(field(), ' and more')
    rerender(composer('thread:b'))
    await user.type(field(), '!')
    undo()
    expect(draftOf('thread:b').text).toBe('For B')
    expect(draftOf('thread:a').text).toBe('For A and more')
    // Nothing of B's before it showed: what was in it then stays.
    undo()
    expect(draftOf('thread:b').text).toBe('For B')
    rerender(composer('thread:a'))
    expect(field().value).toBe('For A and more')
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
})
