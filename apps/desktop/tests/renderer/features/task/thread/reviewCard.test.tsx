import { act, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ReviewCard } from '../../../../../src/renderer/features/task/thread/ReviewCard'
import { items } from '../../../../fixtures'

/*
 * A review draft's card: what the person chose of it shows from the press, until that press is answered; an earlier one's
 * answer, which may come after a later press, leaves what they chose since.
 */

/** The card, each change it sends held until it is answered. */
const held = () => {
  const item = items.review()
  if (item.kind !== 'review_draft') throw new Error('Expected a review draft')
  const answers: Array<() => void> = []
  const onChange = vi.fn(() => new Promise<void>((answered) => answers.push(answered)))
  render(<ReviewCard draft={item.content} actions={{ onChange, onPost: vi.fn(), onDiscard: vi.fn() }} />)
  return {
    /** The change sent `at`, from 0, is answered. */
    answer: (at: number) => act(async () => answers[at]?.()),
  }
}

describe('what the person chose of a review draft', () => {
  it('keeps the verdict chosen last as an earlier one is answered', async () => {
    const { answer } = held()
    const chosen = () => screen.getAllByRole('radio', { checked: true }).map((one) => one.textContent)
    await userEvent.click(screen.getByRole('radio', { name: 'Approve' }))
    await userEvent.click(screen.getByRole('radio', { name: 'Comment' }))
    await answer(0)
    expect(chosen()).toEqual(['Comment'])
    // Answered itself, the card says it: this one's was never read back.
    await answer(1)
    expect(screen.queryByRole('radio', { checked: true })).toBeNull()
  })

  it('keeps a comment as it was put last as an earlier press on it is answered', async () => {
    const { answer } = held()
    const first = () => screen.getAllByRole('switch')[0]!
    const kept = () => first().getAttribute('aria-checked') === 'true'
    expect(kept()).toBe(true)
    for (let press = 0; press < 3; press++) await userEvent.click(first())
    expect(kept()).toBe(false)
    await answer(0)
    expect(kept()).toBe(false)
    await answer(2)
    expect(kept()).toBe(true)
  })
})
