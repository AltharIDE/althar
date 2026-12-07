import { act, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { TablePage, TablePlace } from '@althar/contracts'

import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { TableDocument } from '../../../../src/renderer/shared/thread/TableDocument'
import { fakeClient } from '../../../fixtures'
import { servicesFor } from '../../../render'

/*
 * A CSV in the side panel as it reads on: the next page asked for while the
 * person scrolls, and the file read again as the agent changes it. Neither
 * says what isn't so nor draws empty what it showed.
 */

const REPORT = '/w/kestrel/refunds.csv'

/** A page of ids, from `from`, and where the next starts; none after the last. */
const page = (from: number, count: number, next: TablePlace | null): TablePage => ({
  path: REPORT,
  bytes: 2_400_000,
  head: ['id'],
  rows: Array.from({ length: count }, (_, at) => [`re_${from + at}`]),
  next,
})

/** A read held until the test lets it go. */
const held = () => {
  let done: (page: TablePage) => void = () => undefined
  const read = new Promise<TablePage>((resolve) => {
    done = resolve
  })
  return { read, done }
}

/** Scrolls the panel's rows within a screen of their end. */
const nearTheEnd = (panel: HTMLElement) => {
  const rows = within(panel).getByRole('region', { name: 'refunds.csv' })
  Object.defineProperty(rows, 'scrollHeight', { configurable: true, value: 1200 })
  Object.defineProperty(rows, 'clientHeight', { configurable: true, value: 600 })
  rows.scrollTop = 200
  act(() => {
    rows.dispatchEvent(new Event('scroll'))
  })
}

const panelOf = (version: string) => (
  <TableDocument threadId="th1" doc={{ path: 'refunds.csv', source: REPORT, body: '' }} version={version} onClose={vi.fn()} />
)

describe('a table in the side panel, read on', () => {
  it('says nothing of where its rows stop while the next page is read', async () => {
    const second = held()
    const readTable = vi.fn(async ({ after }: { after?: TablePlace }) =>
      after === undefined ? page(1, 2, { byte: 20, line: 4 }) : second.read,
    )
    const { client } = fakeClient({ readTable, countTableRows: vi.fn(async () => ({ rows: 3 })) })
    render(<ServicesProvider value={servicesFor(client)}>{panelOf('v1')}</ServicesProvider>)
    const panel = await screen.findByRole('complementary', { name: 'refunds.csv' })
    expect(await within(panel).findByText('3 rows')).toBeTruthy()
    nearTheEnd(panel)
    expect(readTable).toHaveBeenLastCalledWith({ threadId: 'th1', path: REPORT, after: { byte: 20, line: 4 } })
    // The page is on its way: the rows don't stop at the two read.
    expect(within(panel).queryByText(/The first/)).toBeNull()
    await act(async () => {
      second.done(page(3, 1, null))
      await second.read
    })
    expect(await within(panel).findByRole('cell', { name: 're_3' })).toBeTruthy()
    expect(within(panel).queryByText(/The first/)).toBeNull()
  })

  it('keeps the rows, the count and the switch it showed while the file the agent changed is read again', async () => {
    const again = held()
    const readTable = vi.fn(async ({ after }: { after?: TablePlace }) =>
      readTable.mock.calls.length > 1 && after === undefined ? again.read : page(1, 2, { byte: 20, line: 4 }),
    )
    const counts = [{ rows: 3 }, { rows: 4 }]
    const { client } = fakeClient({ readTable, countTableRows: vi.fn(async () => counts.shift() ?? { rows: 4 }) })
    const services = servicesFor(client)
    const { rerender } = render(<ServicesProvider value={services}>{panelOf('v1')}</ServicesProvider>)
    const panel = await screen.findByRole('complementary', { name: 'refunds.csv' })
    expect(await within(panel).findByText('3 rows')).toBeTruthy()
    rerender(<ServicesProvider value={services}>{panelOf('v2')}</ServicesProvider>)
    // Read again from its first page: what it showed stands, never a skeleton.
    expect(readTable).toHaveBeenCalledTimes(2)
    expect(within(panel).getByRole('cell', { name: 're_1' })).toBeTruthy()
    expect(within(panel).getByText('3 rows')).toBeTruthy()
    expect(within(panel).getByRole('radio', { name: 'Table' })).toBeTruthy()
    expect(within(panel).queryByText(/The first/)).toBeNull()
    await act(async () => {
      again.done({ ...page(10, 2, { byte: 22, line: 4 }), head: ['id'] })
      await again.read
    })
    expect(await within(panel).findByRole('cell', { name: 're_10' })).toBeTruthy()
    expect(await within(panel).findByText('4 rows')).toBeTruthy()
  })
})
