import { render, screen } from '@testing-library/react'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { FileArtifact } from '../../../src/thread/FileArtifact/FileArtifact'
import { ThreadShellProvider } from '../../../src/thread/Shell/Shell'

describe('FileArtifact', () => {
  it('opens its document in the panel by where the host reads it, shown by its name as the person reads it', async () => {
    const openDoc = vi.fn()
    render(
      <ThreadShellProvider value={{ openDoc }}>
        <FileArtifact path="docs/notes.md" source="/t/kestrel/task/api/docs/notes.md" kind="Markdown" body="# Notes" />
      </ThreadShellProvider>,
    )
    await userEvent.click(screen.getByRole('button', { name: 'Read in the panel' }))
    expect(openDoc).toHaveBeenCalledWith({ path: 'docs/notes.md', source: '/t/kestrel/task/api/docs/notes.md', body: '# Notes' })
  })

  it('opens it by its path alone where the host gives no other', async () => {
    const openDoc = vi.fn()
    render(
      <ThreadShellProvider value={{ openDoc }}>
        <FileArtifact path="docs/notes.md" kind="Markdown" body="# Notes" />
      </ThreadShellProvider>,
    )
    await userEvent.click(screen.getByRole('button', { name: 'Read in the panel' }))
    expect(openDoc).toHaveBeenCalledWith({ path: 'docs/notes.md', body: '# Notes' })
  })

  it('opens a table as a table, by where the host reads it, with the rows read', async () => {
    const openDoc = vi.fn()
    const table = { head: ['day', 'refunds'], rows: [['2026-11-02', '14']], total: 1 }
    render(
      <ThreadShellProvider value={{ openDoc }}>
        <FileArtifact path="reports/refunds.csv" source="/t/kestrel/task/api/reports/refunds.csv" kind="CSV" table={table} />
      </ThreadShellProvider>,
    )
    await userEvent.click(screen.getByRole('button', { name: 'Read in the panel' }))
    expect(openDoc).toHaveBeenCalledWith({
      path: 'reports/refunds.csv',
      source: '/t/kestrel/task/api/reports/refunds.csv',
      body: '',
      table,
    })
  })

  it('opens a table that doesn’t read as one, to its source; without a panel, it only says what is wrong', async () => {
    const openDoc = vi.fn()
    const unread = { head: [], rows: [] }
    const { rerender } = render(
      <ThreadShellProvider value={{ openDoc }}>
        <FileArtifact path="reports/refunds.csv" kind="CSV" table={unread} error="This file doesn’t read as a table." />
      </ThreadShellProvider>,
    )
    await userEvent.click(screen.getByRole('button', { name: 'Read in the panel' }))
    expect(openDoc).toHaveBeenCalledWith({ path: 'reports/refunds.csv', body: '', table: unread })
    rerender(
      <ThreadShellProvider value={{}}>
        <FileArtifact path="reports/refunds.csv" kind="CSV" table={unread} error="This file doesn’t read as a table." />
      </ThreadShellProvider>,
    )
    expect(screen.getByText('This file doesn’t read as a table.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Read in the panel' })).not.toBeInTheDocument()
  })

  it('previews a table’s first five rows and six columns, and says how many more there are once they are counted', () => {
    const head = ['a', 'b', 'c', 'd', 'e', 'f', 'g']
    const rows = Array.from({ length: 9 }, (_, i) => head.map((column) => `${column}${i}`))
    const { rerender } = render(<FileArtifact path="wide.csv" kind="CSV" table={{ head, rows }} />)
    expect(screen.getAllByRole('columnheader').map((cell) => cell.textContent)).toEqual(['a', 'b', 'c', 'd', 'e', 'f'])
    expect(screen.getAllByRole('row')).toHaveLength(6)
    // Not counted yet: the line keeps its place, and says nothing.
    expect(screen.queryByText(/more/)).not.toBeInTheDocument()
    rerender(<FileArtifact path="wide.csv" kind="CSV" table={{ head, rows, total: 1 }} />)
    expect(screen.getByText('1 more column')).toBeInTheDocument()
    rerender(
      <FileArtifact
        path="wide.csv"
        kind="CSV"
        table={{ head: head.slice(0, 3), rows: rows.map((row) => row.slice(0, 3)), total: 1_206 }}
      />,
    )
    expect(screen.getByText('1,201 more rows')).toBeInTheDocument()
  })

  it('keeps no place for a count that can’t come: rows that couldn’t be counted leave only the columns past those shown', () => {
    const head = ['a', 'b']
    const rows = [['a0', 'b0']]
    const { container, rerender } = render(<FileArtifact path="small.csv" kind="CSV" table={{ head, rows }} />)
    // Counting: the line is there, and says nothing.
    expect(container.querySelector('[role="region"]')?.nextElementSibling?.textContent).toBe('\u00a0')
    rerender(<FileArtifact path="small.csv" kind="CSV" table={{ head, rows }} counting={false} />)
    expect(container.querySelector('[role="region"]')?.nextElementSibling).toBeNull()
    const wide = ['a', 'b', 'c', 'd', 'e', 'f', 'g']
    rerender(<FileArtifact path="wide.csv" kind="CSV" table={{ head: wide, rows: [wide] }} counting={false} />)
    expect(screen.getByText('1 more column')).toBeInTheDocument()
  })

  it('cuts its preview without letting focus scroll it: its button stands past the foot of what shows', () => {
    const css = readFileSync(resolve(process.cwd(), 'src/thread/FileArtifact/FileArtifact.module.css'), 'utf8')
    expect(/^\.preview \{[^}]*\}/m.exec(css)?.[0]).toMatch(/overflow: clip;/)
  })
})
