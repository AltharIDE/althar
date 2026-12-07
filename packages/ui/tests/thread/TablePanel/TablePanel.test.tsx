import { fireEvent, render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { TablePanel } from '../../../src/thread/TablePanel/TablePanel'

const table = { head: ['day', 'refunds'], rows: [['2026-11-02', '14']], total: 1 }
const source = { text: 'day,refunds\n2026-11-02,14\n', from: 1, total: 2, cut: false }

/** Lays the table's box out as a browser would: jsdom lays nothing out. */
const laidOut = (
  box: HTMLElement,
  { scrollHeight, clientHeight, scrollTop }: { scrollHeight: number; clientHeight: number; scrollTop: number },
) => {
  Object.defineProperty(box, 'scrollHeight', { configurable: true, value: scrollHeight })
  Object.defineProperty(box, 'clientHeight', { configurable: true, value: clientHeight })
  box.scrollTop = scrollTop
}

describe('TablePanel', () => {
  it('reads more rows as the person scrolls within a screen of the end of those read, and not before', () => {
    const onMore = vi.fn()
    render(<TablePanel path="r.csv" table={{ ...table, total: 900 }} more onMore={onMore} onClose={vi.fn()} />)
    const box = screen.getByRole('region', { name: 'r.csv' })
    laidOut(box, { scrollHeight: 4000, clientHeight: 500, scrollTop: 1000 })
    fireEvent.scroll(box)
    expect(onMore).not.toHaveBeenCalled()
    laidOut(box, { scrollHeight: 4000, clientHeight: 500, scrollTop: 3100 })
    fireEvent.scroll(box)
    expect(onMore).toHaveBeenCalledTimes(1)
  })

  it('reads no more where there are none', () => {
    const onMore = vi.fn()
    render(<TablePanel path="r.csv" table={table} onMore={onMore} onClose={vi.fn()} />)
    const box = screen.getByRole('region', { name: 'r.csv' })
    laidOut(box, { scrollHeight: 500, clientHeight: 500, scrollTop: 0 })
    fireEvent.scroll(box)
    expect(onMore).not.toHaveBeenCalled()
  })

  it('switches between the table and its source by m, but not as the person types, nor with a modifier', async () => {
    render(
      <div>
        <TablePanel path="r.csv" table={table} source={source} onClose={vi.fn()} onOpen={vi.fn()} />
        <input aria-label="elsewhere" />
      </div>,
    )
    const open = screen.getByRole('button', { name: 'Open in editor' })
    open.focus()
    fireEvent.keyDown(open, { key: 'm', metaKey: true })
    expect(screen.getByRole('columnheader', { name: 'day' })).toBeInTheDocument()
    await userEvent.keyboard('m')
    expect(screen.queryByRole('columnheader')).not.toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Source' })).toBeChecked()
    await userEvent.click(screen.getByRole('radio', { name: 'Table' }))
    expect(screen.getByRole('columnheader', { name: 'day' })).toBeInTheDocument()
  })

  it('shows the source alone, under what is wrong, where it doesn’t read as a table; and no source where it can’t be read', () => {
    const { rerender } = render(<TablePanel path="r.csv" error="This file doesn’t read as a table." source={source} onClose={vi.fn()} />)
    expect(screen.getByText('This file doesn’t read as a table.')).toBeInTheDocument()
    expect(screen.getByText(/2026-11-02,14/)).toBeInTheDocument()
    expect(screen.queryByRole('radiogroup')).not.toBeInTheDocument()
    rerender(<TablePanel path="r.csv" error="This file isn’t in the task’s worktree." source={null} onClose={vi.fn()} />)
    expect(screen.getByText('This file isn’t in the task’s worktree.')).toBeInTheDocument()
    expect(screen.queryByText(/2026-11-02,14/)).not.toBeInTheDocument()
    expect(screen.queryByText(/can’t be shown as written/)).not.toBeInTheDocument()
  })

  it('says its source can’t be shown, where it reads as a table but not as written', () => {
    render(<TablePanel path="r.csv" table={table} source={null} defaultWay="source" onClose={vi.fn()} />)
    expect(screen.getByText('This file can’t be shown as written here. Open it in your editor.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Copy/ })).not.toBeInTheDocument()
  })

  it('says how many of all the rows show, once it holds no more of them', () => {
    const { rerender } = render(<TablePanel path="r.csv" table={{ ...table, total: 12_480 }} more onClose={vi.fn()} />)
    expect(screen.queryByText(/The first/)).not.toBeInTheDocument()
    rerender(<TablePanel path="r.csv" table={{ ...table, total: 12_480 }} onClose={vi.fn()} />)
    expect(screen.getByText('The first 1 of 12,480 rows show here.')).toBeInTheDocument()
    expect(screen.getByText('12,480 rows')).toBeInTheDocument()
  })
})
