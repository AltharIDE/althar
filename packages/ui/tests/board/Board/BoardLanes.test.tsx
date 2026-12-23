import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { Board, BoardColumn, BoardDivider, boardText } from '../../../src/board/Board/Board'
import { Icon } from '../../../src/foundations/Icon/Icon'
import { BoardLane } from '../../../src/foundations/vocabulary'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

/* A board this wide, measured once. */
const measuredAt = (width: number) => vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => width)

describe('the board’s lanes', () => {
  it('lays out only its lanes, whatever else is among them', () => {
    render(
      <Board label="Kestrel’s work">
        <BoardColumn lane={BoardLane.Next} count={1}>
          <p>Add a retry</p>
        </BoardColumn>
        {'between'}
        <aside>Not a lane</aside>
        <BoardColumn lane={BoardLane.Running} count={0} />
      </Board>,
    )
    const board = screen.getByRole('region', { name: 'Kestrel’s work' })
    expect(board.style.gridTemplateColumns.split(') ').length).toBe(2)
    expect(within(board).getByText('Not a lane')).toBeInTheDocument()
  })

  it('sets no columns on a board without lanes', () => {
    render(
      <Board label="Kestrel’s work">
        <p>Loading</p>
      </Board>,
    )
    expect(screen.getByRole('region', { name: 'Kestrel’s work' }).getAttribute('style')).toBeNull()
  })

  it('shows what a lane holds where it says it is filled though it counts none, and says it is empty otherwise', () => {
    render(
      <Board label="Kestrel’s work">
        <BoardColumn lane={BoardLane.Running} count={0}>
          <p>Hidden</p>
        </BoardColumn>
        <BoardColumn lane={BoardLane.Settled} count={0} filled>
          <p>Kept for later</p>
        </BoardColumn>
      </Board>,
    )
    expect(screen.queryByText('Hidden')).toBeNull()
    expect(screen.getByText('Kept for later')).toBeInTheDocument()
  })

  it('collapses nothing by itself where the board can’t be measured', () => {
    vi.stubGlobal('ResizeObserver', undefined)
    measuredAt(300)
    render(
      <Board label="Kestrel’s work">
        <BoardColumn lane={BoardLane.Next} count={2} />
        <BoardColumn lane={BoardLane.Settled} count={0} />
      </Board>,
    )
    expect(screen.queryByRole('button', { name: /^Expand/ })).toBeNull()
  })

  it('keeps Needs you open while something waits in it, its chevron saying so', () => {
    const onFoldsChange = vi.fn()
    render(
      <Board label="Kestrel’s work" onFoldsChange={onFoldsChange}>
        <BoardColumn lane={BoardLane.Yours} count={2} />
      </Board>,
    )
    const chevron = screen.getByRole('button', { name: boardText.stays })
    expect(chevron).toHaveAttribute('aria-disabled', 'true')
    fireEvent.click(chevron)
    expect(onFoldsChange).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: /^Expand Needs you/ })).toBeNull()
  })

  it('gives the focus to the rail where the person collapses a lane, and back to its chevron when they open it', () => {
    const onFoldsChange = vi.fn()
    render(
      <Board label="Kestrel’s work" onFoldsChange={onFoldsChange}>
        <BoardColumn lane={BoardLane.Next} count={2} />
        <BoardColumn lane={BoardLane.Running} count={1} />
      </Board>,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Collapse Up next' }))
    expect(onFoldsChange).toHaveBeenLastCalledWith({ collapsed: [BoardLane.Next], opened: [] })
    expect(screen.getByRole('button', { name: 'Expand Up next, 2' })).toHaveFocus()
    fireEvent.click(screen.getByRole('button', { name: 'Expand Up next, 2' }))
    expect(onFoldsChange).toHaveBeenLastCalledWith({ collapsed: [], opened: [BoardLane.Next] })
    expect(screen.getByRole('button', { name: 'Collapse Up next' })).toHaveFocus()
  })

  it('gives the focus to the rail of a lane it collapses by itself, though the focus moved within the lane first', () => {
    const observers: Array<() => void> = []
    vi.stubGlobal(
      'ResizeObserver',
      class {
        constructor(private readonly heard: () => void) {
          observers.push(heard)
        }
        observe() {}
        disconnect() {}
      },
    )
    let width = 1200
    vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => width)
    render(
      <Board label="Kestrel’s work">
        <BoardColumn lane={BoardLane.Next} count={2}>
          <button type="button">First</button>
          <button type="button">Second</button>
        </BoardColumn>
        <BoardColumn lane={BoardLane.Running} count={3} />
        <BoardColumn lane={BoardLane.Yours} count={1} />
        <BoardColumn lane={BoardLane.Settled} count={0} />
      </Board>,
    )
    screen.getByRole('button', { name: 'First' }).focus()
    screen.getByRole('button', { name: 'Second' }).focus()
    // Narrower: the empty Settled goes first, then Up next, from under the focus.
    width = 600
    act(() => observers.forEach((heard) => heard()))
    expect(screen.getByRole('button', { name: 'Expand Up next, 2' })).toHaveFocus()
    expect(screen.getByRole('button', { name: 'Expand Settled, 0' })).toBeInTheDocument()
  })

  it('draws the shelf showing with its own glyph in the lane’s head', () => {
    const { container } = render(
      <BoardColumn
        lane={BoardLane.Settled}
        count={28}
        shelves={{
          label: 'Settled or kept for later',
          value: 'kept',
          onChange: vi.fn(),
          options: [
            { value: 'settled', label: 'Settled', count: 28 },
            { value: 'kept', label: 'Kept', count: 0, icon: 'pin' },
          ],
        }}
      />,
    )
    const pin = render(<Icon name="pin" size={11} />).container.querySelector('svg')!
    expect(container.querySelector('header > svg')?.innerHTML).toBe(pin.innerHTML)
    expect(screen.getByRole('button', { name: 'Kept 0', pressed: true })).toBeInTheDocument()
  })

  it('offers its orders from its head while it holds something, and keeps the button in sight while it isn’t in its own', async () => {
    const onChange = vi.fn()
    const order = (value: string) => ({
      label: 'Order',
      value,
      onChange,
      options: [
        { value: 'oldest', label: 'Oldest first' },
        { value: 'status', label: 'Status' },
      ],
    })
    const { rerender } = render(<BoardColumn lane={BoardLane.Running} count={0} order={order('oldest')} />)
    // Empty, there is nothing to sort.
    expect(screen.queryByRole('button', { name: 'Sort Running' })).toBeNull()
    rerender(<BoardColumn lane={BoardLane.Running} count={2} order={order('oldest')} />)
    const sort = screen.getByRole('button', { name: 'Sort Running' })
    expect(sort.className).not.toMatch(/sorted/)
    await userEvent.click(sort)
    expect(screen.getByRole('menuitemradio', { name: 'Oldest first' })).toHaveAttribute('aria-checked', 'true')
    await userEvent.click(screen.getByRole('menuitemradio', { name: 'Status' }))
    expect(onChange).toHaveBeenCalledWith('status')
    rerender(<BoardColumn lane={BoardLane.Running} count={2} order={order('status')} />)
    expect(screen.getByRole('button', { name: 'Sort Running' }).className).toMatch(/sorted/)
  })
})

describe('a divider in a lane', () => {
  it('names the group under it, with what to do with the group at its end', () => {
    const { container, rerender } = render(<BoardDivider end={<button type="button">Clear</button>}>When an agent is free</BoardDivider>)
    expect(container.querySelector('p')).toHaveTextContent('When an agent is freeClear')
    expect(screen.getByRole('button', { name: 'Clear' })).toBeInTheDocument()
    rerender(<BoardDivider end={null}>When an agent is free</BoardDivider>)
    expect(container.querySelector('p')?.children).toHaveLength(1)
    expect(screen.getByTitle('When an agent is free')).toHaveTextContent('When an agent is free')
  })
})

describe('the board’s first draw', () => {
  const columns = () => [
    <BoardColumn key="next" lane={BoardLane.Next} count={1}>
      <p data-move="next">Add a retry</p>
    </BoardColumn>,
    <BoardColumn key="running" lane={BoardLane.Running} count={1}>
      <p data-move="running">Paginate the list</p>
    </BoardColumn>,
    <BoardColumn key="settled" lane={BoardLane.Settled} count={0} />,
  ]

  it('shows the lanes its width folds without easing to them, and eases those folded after', async () => {
    // Room for two lanes and a rail.
    measuredAt(600)
    // Each time a card is looked at it stands further along, as one does beside lanes that fold; the board stays put.
    let at = 0
    // What the page had worked out of the board, each time it was made to.
    const workedOut: Array<readonly [columns: string, transition: string]> = []
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.tagName === 'SECTION' && this.style.gridTemplateColumns !== '')
        workedOut.push([this.style.gridTemplateColumns, this.style.transition])
      return new DOMRect(this.dataset.move === undefined ? 0 : (at += 40), 0, 180, 60)
    })
    const animate = vi.fn(() => ({ addEventListener: () => {}, cancel: () => {} }) as unknown as Animation)
    HTMLElement.prototype.animate = animate
    try {
      render(<Board label="Kestrel’s work">{columns()}</Board>)
      const board = screen.getByRole('region', { name: 'Kestrel’s work' })
      expect(screen.getByRole('button', { name: /^Expand Settled/ })).toBeInTheDocument()
      // The rail was worked out while the columns didn't ease, and no card slid to make way for it.
      expect(workedOut).toContainEqual([expect.stringContaining('minmax(40px, 40px)'), 'none'])
      expect(animate).not.toHaveBeenCalled()
      expect(board.style.transition).toBe('')
      // From then on a lane that folds eases, and the cards beside it slide.
      await userEvent.click(screen.getByRole('button', { name: /^Collapse Up next/ }))
      expect(board.style.transition).toBe('')
      expect(animate).toHaveBeenCalled()
    } finally {
      delete (HTMLElement.prototype as Partial<HTMLElement>).animate
    }
  })
})
