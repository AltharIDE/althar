import type { OpenTable } from '@althar/documents'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { RowsView } from '../../src/files/Rows/RowsView'
import { fileViewerText } from '../../src/files/text'

/** A table of so many rows, each numbered, read as it is asked for. */
const tableOf = (total: number, head: ReadonlyArray<string> = ['partner', 'amount']) => {
  let read = 0
  const next = vi.fn((most: number) => {
    const from = read
    read = Math.min(total, read + most)
    return Promise.resolve(Array.from({ length: read - from }, (_, index) => [`row ${from + index}`, '1']))
  })
  return { head, total, next, close: vi.fn() } satisfies OpenTable
}

const shown = (table: OpenTable) => render(<RowsView table={table} name="refunds.csv" text={fileViewerText} />)

afterEach(() => vi.restoreAllMocks())

/** How tall what is in the box is against the box, as jsdom lays nothing out. */
const scrollable = (height = 5000) => {
  vi.spyOn(Element.prototype, 'scrollHeight', 'get').mockReturnValue(height)
  vi.spyOn(Element.prototype, 'clientHeight', 'get').mockReturnValue(500)
}

describe('a CSV or TSV', () => {
  it('shows its columns and rows, and how many it has', async () => {
    shown(tableOf(3))
    expect(await screen.findByRole('cell', { name: 'row 2' })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'amount' })).toBeInTheDocument()
    expect(screen.getByText('3 rows')).toBeInTheDocument()
  })

  it('reads its next rows only as the person nears the end of those there', async () => {
    scrollable()
    const table = tableOf(1000)
    shown(table)
    await screen.findByRole('cell', { name: 'row 199' })
    expect(table.next).toHaveBeenCalledTimes(1)
    const box = screen.getByRole('table').closest<HTMLElement>('[tabindex]') ?? screen.getByRole('table').parentElement!
    box.scrollTop = 1000
    fireEvent.scroll(box)
    expect(table.next).toHaveBeenCalledTimes(1)
    box.scrollTop = 4200
    fireEvent.scroll(box)
    await waitFor(() => expect(table.next).toHaveBeenCalledTimes(3))
    expect(screen.getByRole('cell', { name: 'row 399' })).toBeInTheDocument()
  })

  it('reads on until the room there is fills', async () => {
    scrollable(500)
    const table = tableOf(450)
    shown(table)
    expect(await screen.findByRole('cell', { name: 'row 449' })).toBeInTheDocument()
    expect(table.next).toHaveBeenCalledTimes(3)
  })

  it('keeps the rows there where the next can’t be read', async () => {
    scrollable(500)
    const table = tableOf(450)
    table.next.mockImplementationOnce((most) => Promise.resolve(Array.from({ length: most }, () => ['first', '1'])))
    table.next.mockImplementationOnce(() => Promise.reject(new Error('stopped')))
    shown(table)
    await waitFor(() => expect(table.next).toHaveBeenCalledTimes(2))
    expect(screen.getAllByRole('cell', { name: 'first' })).toHaveLength(200)
  })

  it('says so where it is empty', () => {
    shown(tableOf(0, []))
    expect(screen.getByText('Nothing in this file.')).toBeInTheDocument()
  })
})
