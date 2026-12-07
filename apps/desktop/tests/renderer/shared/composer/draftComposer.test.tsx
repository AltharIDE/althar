import { fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { isMac } from '@althar/ui/foundations'

import type { Picked } from '../../../../src/main/browser/picked'
import { composerComment, savePageComment, takeOff, useComments } from '../../../../src/renderer/shared/composer/comments'
import { DraftComposer } from '../../../../src/renderer/shared/composer/DraftComposer'
import { draftOf } from '../../../../src/renderer/shared/composer/drafts'

/*
 * Each draft keeps its own Undo: a composer moved from one thread's draft to
 * another's takes back only what was done in the one it shows, and finds the
 * other's steps there again as it goes back to it.
 */

const picked: Picked = {
  selector: 'main > div.banner',
  label: 'div.banner',
  text: 'Something went wrong. Try again.',
  rect: { x: 24, y: 124, width: 592, height: 56 },
  font: '15px · 400 · Inter Variable',
  colour: '#26262b',
  background: '#f6e3e1',
  page: { width: 639, height: 702 },
}

/** A thread's composer, its comments taken off as a screen takes them off. */
function Thread({ draft }: { readonly draft: string }) {
  const comments = useComments(draft)
  return (
    <DraftComposer
      draft={draft}
      placeholder="Tell the lead"
      onSubmit={() => {}}
      comments={comments.map((comment, index) => composerComment(comment, index + 1))}
      onRemoveComment={(id) => takeOff(draft, id)}
    />
  )
}

const field = () => screen.getByRole<HTMLTextAreaElement>('textbox')
/** ⌘Z on a Mac, Ctrl+Z elsewhere. */
const undo = () => fireEvent.keyDown(field(), { key: 'z', code: 'KeyZ', metaKey: isMac, ctrlKey: !isMac })

describe('a composer moved between drafts', () => {
  it('takes back only what was done in the draft it shows, and keeps the other’s steps for when it goes back', async () => {
    const user = userEvent.setup()
    const on = { kind: 'page', picked, address: 'https://example.com/', viewport: 'fit' } as const
    savePageComment('task:a', null, 'The banner', on, null)
    const { rerender } = render(<Thread draft="task:a" />)
    await user.type(field(), 'Fix this')
    fireEvent.click(screen.getByRole('button', { name: 'Remove comment 1' }))
    expect(draftOf('task:a').text).toBe('Fix this')
    // To B: its own words, and Undo there takes back only them.
    rerender(<Thread draft="task:b" />)
    expect(field().value).toBe('')
    await user.type(field(), 'Other')
    undo()
    expect(field().value).toBe('')
    undo()
    expect(field().value).toBe('')
    // Back to A: its comment, then its words, as they went.
    rerender(<Thread draft="task:a" />)
    expect(screen.queryByRole('button', { name: 'Remove comment 1' })).toBeNull()
    undo()
    expect(screen.queryByRole('button', { name: 'Remove comment 1' })).not.toBeNull()
    expect(field().value).toBe('Fix this')
    undo()
    expect(field().value).toBe('')
    expect(draftOf('task:b').text).toBe('')
  })
})
