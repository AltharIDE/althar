import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { SystemLine, SystemLineRow, SystemLineRows } from '../../../src/thread/SystemLine/SystemLine'

describe('what Althar did between two messages, as a line', () => {
  it('opens to a row for each thing, each drawn only once opened', () => {
    render(
      <SystemLine words="Queued #1, reconnected">
        <SystemLineRows>
          <SystemLineRow words="Queued #1" when={{ at: '20:48', iso: '2026-12-16T20:48:00Z' }}>
            It merges once its checks pass.
          </SystemLineRow>
          <SystemLineRow words="Reconnected" />
        </SystemLineRows>
      </SystemLine>,
    )
    const line = screen.getByRole('button', { name: 'Queued #1, reconnected' })
    expect(line).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByRole('listitem')).toBeNull()
    fireEvent.click(line)
    expect(screen.getAllByRole('listitem')).toHaveLength(2)
    expect(screen.queryByText('It merges once its checks pass.')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: /^Queued #1\s*20:48$/ }))
    expect(screen.getByText('It merges once its checks pass.')).toBeVisible()
    // A row that says all there is isn't a button.
    expect(screen.queryByRole('button', { name: 'Reconnected' })).toBeNull()
  })

  it('is plain words where there is nothing to open, with what goes on now after them', () => {
    render(<SystemLine words="Lost the connection" now="Waiting for the connection" />)
    expect(screen.queryByRole('button')).toBeNull()
    expect(screen.getByText('Lost the connection')).toBeVisible()
    expect(screen.getByText('Waiting for the connection')).toBeVisible()
  })
})
