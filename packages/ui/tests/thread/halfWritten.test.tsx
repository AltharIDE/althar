import { fireEvent, render, screen } from '@testing-library/react'
import type { ReactElement } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { AutomationCard } from '../../src/coordinator/AutomationCard/AutomationCard'
import { IssueDraft, issueDraftText } from '../../src/coordinator/IssueDraft/IssueDraft'
import { DRAFT_LINEAR } from '../../src/fixtures/work/coordinator'
import { REVIEW_DRAFT } from '../../src/fixtures/thread/reviews'
import { IssueDraftState, ReviewDraftState } from '../../src/foundations/vocabulary'
import { halfWritten } from '../../src/lib/dom/halfWritten'
import { NoteForm } from '../../src/primitives/NoteForm/NoteForm'
import { Permissions } from '../../src/thread/Permission/Permission'
import { Question } from '../../src/thread/Question/Question'
import { ReviewDraft, reviewDraftText } from '../../src/thread/ReviewDraft/ReviewDraft'
import { Stuck } from '../../src/thread/Stuck/Stuck'

/*
 * What a card in a thread has half written is there again as the card is:
 * scrolled far from, or behind the task's outputs, it isn't drawn. Its words
 * go once they are sent or put away.
 */

/** The card gone, and drawn anew. */
const again = (card: ReactElement) => {
  const { unmount } = render(card)
  return () => {
    unmount()
    return render(card)
  }
}

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } })

describe('what is half written', () => {
  it('is there again in a question: what was picked, and the person’s own words', () => {
    const onAnswer = vi.fn()
    const back = again(
      <Question
        memory="question:1"
        parts={[
          {
            id: 'where',
            question: 'Where?',
            options: [
              { id: 'here', label: 'Here' },
              { id: 'there', label: 'There' },
            ],
          },
          { id: 'why', question: 'Why?', options: [] },
        ]}
        onAnswer={onAnswer}
      />,
    )
    fireEvent.click(screen.getByRole('radio', { name: /There/ }))
    type(screen.getAllByRole('textbox').at(-1)!, 'It is nearer ')
    const { unmount } = back()
    expect(screen.getByRole('radio', { name: /There/ })).toBeChecked()
    expect(screen.getAllByRole('textbox').at(-1)).toHaveValue('It is nearer ')
    fireEvent.submit(screen.getByRole('form'))
    expect(onAnswer).toHaveBeenCalledWith({ where: { optionIds: ['there'] }, why: { optionIds: [], words: 'It is nearer' } })
    unmount()
    expect(halfWritten('question:1')).toBeUndefined()
  })

  it('is there again in a note, which takes no focus as it comes back, and goes with Cancel', () => {
    const back = again(<NoteForm memory="note:1" onSubmit={vi.fn()} onCancel={vi.fn()} />)
    type(screen.getByRole('textbox'), 'Use the other')
    const elsewhere = document.body.appendChild(document.createElement('button'))
    elsewhere.focus()
    const { unmount } = back()
    expect(screen.getByRole('textbox')).toHaveValue('Use the other')
    expect(elsewhere).toHaveFocus()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    unmount()
    expect(halfWritten('note:1')).toBeUndefined()
    elsewhere.remove()
  })

  it('is there again in what a stuck step’s lead is told', () => {
    const onTell = vi.fn()
    const back = again(<Stuck memory="stuck:1" step="Checks" what="It stopped." tried={[]} onTell={onTell} />)
    fireEvent.click(screen.getByRole('button', { name: /Tell/ }))
    type(screen.getByRole('textbox'), 'Skip the lint')
    back()
    expect(screen.getByRole('textbox')).toHaveValue('Skip the lint')
    fireEvent.submit(screen.getByRole('textbox').closest('form')!)
    expect(onTell).toHaveBeenCalledWith('Skip the lint')
    expect(halfWritten('stuck:1')).toBeUndefined()
  })

  it('is there again in a permission’s no', () => {
    const onAnswer = vi.fn()
    const back = again(
      <Permissions project="kestrel" items={[{ id: 'a', what: 'Run it', cmd: 'bun test', memory: 'permission:1' }]} onAnswer={onAnswer} />,
    )
    fireEvent.click(screen.getByRole('radio', { name: /say what to do instead/ }))
    type(screen.getByRole('textbox'), 'Only the unit tests')
    back()
    expect(screen.getByRole('radio', { name: /say what to do instead/ })).toBeChecked()
    expect(screen.getByRole('textbox')).toHaveValue('Only the unit tests')
  })

  it('is there again in an issue being reworded, and goes with Cancel', () => {
    const back = again(<IssueDraft {...DRAFT_LINEAR} memory="issue:1" state={IssueDraftState.Pending} onChange={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: issueDraftText.edit }))
    type(screen.getByLabelText(issueDraftText.bodyLabel), 'As it stands now')
    const { unmount } = back()
    expect(screen.getByLabelText(issueDraftText.bodyLabel)).toHaveValue('As it stands now')
    expect(screen.getByLabelText(issueDraftText.titleLabel)).not.toHaveFocus()
    fireEvent.click(screen.getByRole('button', { name: issueDraftText.cancel }))
    expect(halfWritten('issue:1')).toBeUndefined()
    unmount()
    expect(halfWritten('issue:1')).toBeUndefined()
  })

  it('is there again in a review being reworded', () => {
    const back = again(<ReviewDraft {...REVIEW_DRAFT} memory="review:1" state={ReviewDraftState.Pending} onChange={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: reviewDraftText.edit }))
    type(screen.getByLabelText(reviewDraftText.summaryLabel), 'Two things')
    back()
    expect(screen.getByLabelText(reviewDraftText.summaryLabel)).toHaveValue('Two things')
    fireEvent.click(screen.getByRole('button', { name: reviewDraftText.cancel }))
    expect(halfWritten('review:1')).toBeUndefined()
  })

  it('is there again in an automation’s prompt', () => {
    const back = again(
      <AutomationCard
        memory="automation:1"
        stage="proposed"
        name="Look around"
        project="kestrel"
        prompt="Look."
        when={[]}
        whenValue=""
        whenWords="Every day"
        ends={[]}
        endsValue=""
        picker={() => null}
        onPromptChange={vi.fn()}
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }))
    type(screen.getByRole('textbox'), 'Look at every')
    back()
    expect(screen.getByRole('textbox')).toHaveValue('Look at every')
  })

  it('keeps the last forty', () => {
    for (let n = 0; n < 45; n++) {
      const { unmount } = render(<NoteForm memory={`many:${n}`} defaultValue="x" onSubmit={vi.fn()} onCancel={vi.fn()} />)
      unmount()
    }
    expect(halfWritten('many:4')).toBeUndefined()
    expect(halfWritten('many:5')).toBe('x')
  })
})
