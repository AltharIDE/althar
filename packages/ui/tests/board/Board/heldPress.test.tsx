import type { ReactNode } from 'react'

import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { Board, BoardColumn } from '../../../src/board/Board/Board'
import { CardTitle } from '../../../src/board/Board/CardTitle'
import { BoardLane } from '../../../src/foundations/vocabulary'

/*
 * A press on a card that sets off for another lane while the button is down
 * opens it all the same (useHeldPress.ts); on one that stays, a press is what
 * the browser makes of it, and nothing more.
 */

const press = { button: 0, isPrimary: true, clientX: 0, clientY: 0 }

const card = (onOpen: () => void, key = 'a') => (
  <div key={key} data-move="task">
    <CardTitle onOpen={onOpen}>Cache the rates</CardTitle>
    <button type="button">Answer</button>
  </div>
)

const board = (inside: { readonly running?: ReactNode; readonly you?: ReactNode }) => (
  <Board label="Work">
    <BoardColumn lane={BoardLane.Running} count={1}>
      {inside.running}
    </BoardColumn>
    <BoardColumn lane={BoardLane.Yours} count={1}>
      {inside.you}
    </BoardColumn>
  </Board>
)

const title = () => screen.getByRole('button', { name: 'Cache the rates' })
const settled = () => act(() => vi.runAllTimers())

describe('a press on a card of the board', () => {
  beforeEach(() => void vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] }))
  afterEach(() => void vi.useRealTimers())

  it('opens one drawn in another lane while the button was down', () => {
    const open = vi.fn()
    const { rerender } = render(board({ running: card(open) }))
    fireEvent.pointerDown(title(), press)
    rerender(board({ you: card(open, 'b') }))
    fireEvent.pointerUp(document.body, press)
    settled()
    expect(open).toHaveBeenCalledTimes(1)
  })

  it('opens one that stays once, by the browser’s own click', () => {
    const open = vi.fn()
    render(board({ running: card(open) }))
    fireEvent.pointerDown(title(), press)
    fireEvent.pointerUp(title(), press)
    fireEvent.click(title())
    settled()
    expect(open).toHaveBeenCalledTimes(1)
  })

  it('opens nothing where the button comes up on a button of its own', () => {
    const open = vi.fn()
    render(board({ running: card(open) }))
    fireEvent.pointerDown(title(), press)
    fireEvent.pointerUp(screen.getByRole('button', { name: 'Answer' }), press)
    settled()
    expect(open).not.toHaveBeenCalled()
  })

  it('leaves a press for a menu alone: a Mac’s with Control held', () => {
    const open = vi.fn()
    render(board({ running: card(open) }))
    fireEvent.pointerDown(title(), { ...press, ctrlKey: true })
    fireEvent.pointerUp(title(), { ...press, ctrlKey: true })
    settled()
    expect(open).not.toHaveBeenCalled()
  })
})
