import { act, fireEvent, render, screen } from '@testing-library/react'
import { useEffect, useState } from 'react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import { Board, BoardColumn } from '../../../src/board/Board/Board'
import { CardTitle } from '../../../src/board/Board/CardTitle'
import { BoardLane } from '../../../src/foundations/vocabulary'

/* A press on a card that sets off for another lane while the button is down. Lanes are 200 px wide, side by side. */

const pointer = (type: string, on: Element, x: number, y = 20) =>
  fireEvent(on, new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: y }))

const LANES = [BoardLane.Next, BoardLane.Running]

beforeEach(() => {
  vi.useFakeTimers()
  // jsdom makes no PointerEvent of a mouse's: each is the page's first pointer.
  Object.defineProperty(MouseEvent.prototype, 'isPrimary', { configurable: true, get: () => true })
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function rect(this: HTMLElement) {
    const lane = this.closest('[data-lane]')?.getAttribute('data-lane')
    return new DOMRect(lane === BoardLane.Running ? 200 : 0, 0, 180, 60)
  })
})
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  Reflect.deleteProperty(MouseEvent.prototype, 'isPrimary')
})

let start = () => {}
function Work({ onOpen, onStop }: { onOpen: () => void; onStop: () => void }) {
  const [at, setAt] = useState<BoardLane>(BoardLane.Next)
  useEffect(() => {
    start = () => setAt(BoardLane.Running)
  }, [])
  return (
    <Board label="Work" version={at}>
      {LANES.map((lane) => (
        <BoardColumn key={lane} lane={lane} count={at === lane ? 1 : 0}>
          {at === lane && (
            <article data-move="one">
              <CardTitle onOpen={onOpen}>Fix login</CardTitle>
              <button type="button" onClick={onStop}>
                Stop
              </button>
            </article>
          )}
        </BoardColumn>
      ))}
    </Board>
  )
}

const drawn = () => {
  const [onOpen, onStop] = [vi.fn(), vi.fn()]
  render(<Work onOpen={onOpen} onStop={onStop} />)
  return { onOpen, onStop }
}
const moves = () => {
  act(() => start())
}

it('opens a card that changed lanes while it was held down', () => {
  const { onOpen } = drawn()
  pointer('pointerdown', screen.getByRole('button', { name: 'Fix login' }), 50)
  moves()
  pointer('pointerup', document.body, 52)
  vi.runAllTimers()
  expect(onOpen).toHaveBeenCalledTimes(1)
})

it('opens one that stayed once, by its own click', () => {
  const { onOpen } = drawn()
  const title = screen.getByRole('button', { name: 'Fix login' })
  pointer('pointerdown', title, 50)
  pointer('pointerup', title, 50)
  fireEvent.click(title)
  vi.runAllTimers()
  expect(onOpen).toHaveBeenCalledTimes(1)
})

it('opens nothing where the button comes up away from it, or went down on a button of its own', () => {
  const { onOpen, onStop } = drawn()
  pointer('pointerdown', screen.getByRole('button', { name: 'Fix login' }), 50)
  moves()
  pointer('pointerup', document.body, 600)
  pointer('pointerdown', screen.getByRole('button', { name: 'Stop' }), 250)
  pointer('pointerup', document.body, 250)
  vi.runAllTimers()
  expect(onOpen).not.toHaveBeenCalled()
  expect(onStop).not.toHaveBeenCalled()
})
