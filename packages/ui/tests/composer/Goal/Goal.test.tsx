import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { Goal } from '../../../src/composer/Goal/Goal'

/*
 * The goal's line over the composer: what it is and how it stands, and who set
 * it where that isn't the person, as a window on another computer sets one.
 */

const GOAL = {
  objective: 'Get checkout tests passing in every supported browser.',
  status: 'active',
  rounds: 2,
  roundLimit: 12,
  progress: null,
  detail: null,
  waiting: false,
} as const

const line = (setBy?: 'person' | 'anotherConnection' | 'unknown') => {
  render(<Goal goal={setBy === undefined ? GOAL : { ...GOAL, setBy }} objectiveLimit={4000} expanded={false} onExpand={vi.fn()} />)
  return within(screen.getByRole('region', { name: 'Goal' }))
}

describe('Goal', () => {
  it('says a goal was set from another connection, beside how it stands', () => {
    const goal = line('anotherConnection')
    expect(goal.getByText('Set from another connection')).toBeTruthy()
    expect(goal.getByRole('status').textContent).toBe('Active')
  })

  it('says nothing more of one the person set, one its home says none of, or one it doesn’t know', () => {
    for (const setBy of ['person', undefined, 'unknown'] as const) {
      const goal = line(setBy)
      expect(goal.queryByText('Set from another connection')).toBeNull()
      expect(goal.getByRole('status').textContent).toBe('Active')
      document.body.innerHTML = ''
    }
  })

  it('is open on what didn’t hold, to save again or put back', () => {
    const onEdit = vi.fn()
    const onPutBack = vi.fn()
    const shown = (unsent?: string) => (
      <Goal
        goal={GOAL}
        objectiveLimit={4000}
        expanded
        onExpand={vi.fn()}
        onEdit={onEdit}
        onPutBack={onPutBack}
        {...(unsent === undefined ? {} : { unsent })}
      />
    )
    const { rerender } = render(shown('Get them passing in two.'))
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Objective' }).value).toBe('Get them passing in two.')
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(onEdit).toHaveBeenCalledWith('Get them passing in two.')
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(onPutBack).toHaveBeenCalled()
    rerender(shown())
    expect(screen.queryByRole('textbox')).toBeNull()
  })
})
