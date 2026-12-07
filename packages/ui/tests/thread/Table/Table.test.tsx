import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { Table } from '../../../src/thread/Table/Table'

describe('Table', () => {
  it('keeps columns of data to the widths it is given, a cell for each, and a value cut short whole on hover', () => {
    render(
      <Table
        head={['id', 'reason']}
        rows={[['re_1'], ['re_2', 'Duplicate charge, refunded in full']]}
        rowHeaders={false}
        widths={[4, 12]}
      />,
    )
    const rows = screen.getAllByRole('row')
    // The short row has an empty cell where its next column is.
    expect(rows[1]?.querySelectorAll('td')).toHaveLength(2)
    expect(screen.getByRole('cell', { name: 'Duplicate charge, refunded in full' })).toHaveAttribute(
      'title',
      'Duplicate charge, refunded in full',
    )
    expect(screen.getByRole('cell', { name: 're_1' })).not.toHaveAttribute('title')
    expect(screen.getByRole('table').style.width).toBe('calc(16ch + 48px)')
    expect([...document.querySelectorAll('col')].map((col) => col.style.width)).toEqual(['calc(4ch + 24px)', 'calc(12ch + 24px)'])
  })

  it('shares the width there is by the widths it is given, and each cell’s room, where it fits', () => {
    render(<Table head={['a', 'b']} rows={[['1', '2']]} widths={[10, 30]} fit />)
    expect(screen.getByRole('table').style.width).toBe('')
    // 10 and 30 characters, each with three of room: 13 and 33 of 46.
    expect([...document.querySelectorAll('col')].map((col) => col.style.width)).toEqual(['28.26%', '71.74%'])
  })

  it('draws no column widths where it is given none', () => {
    render(<Table head={['a']} rows={[['1']]} />)
    expect(document.querySelectorAll('col')).toHaveLength(0)
    expect(screen.getByRole('rowheader', { name: '1' })).toBeInTheDocument()
  })
})
