import { describe, expect, it, vi } from 'vite-plus/test'

import { openTable, WorkerClosedError } from '../../src/index'
import { TABLE_BYTES } from '../../src/table/table'
import { failureOf } from '../../src/worker/failure'
import { app, unhurried } from '../support/app'

const opened = (name: string, text: string | Uint8Array) => openTable(app().serve(name, text), name, unhurried())

describe('a table', () => {
  it('names its columns by its first row, and gives the rest as they are asked for', async () => {
    const { serve, running } = app()
    const file = serve('people.csv', 'name,city\nAda,London\n"Grace, H.","New\nYork"\nMary,\n')
    const progress = vi.fn<(read: number, total: number | null) => void>()
    const table = await openTable(file, 'people.csv', unhurried(), progress)
    expect([table.head, table.total]).toEqual([['name', 'city'], 3])
    expect(await table.next(2)).toEqual([
      ['Ada', 'London'],
      ['Grace, H.', 'New\nYork'],
    ])
    expect(await table.next(2)).toEqual([['Mary', '']])
    expect(await table.next(2)).toEqual([])
    expect(progress).toHaveBeenLastCalledWith(file.bytes, file.bytes)
    expect(running()).toBe(1)
    table.close()
    expect(running()).toBe(0)
  })

  it('is parted by tabs where it is a TSV, and by commas where its name says nothing', async () => {
    expect((await opened('a.tsv', 'a,b\tc\n1\t2\n')).head).toEqual(['a,b', 'c'])
    expect((await opened('a.data', 'a,b\tc\n1,2\n')).head).toEqual(['a', 'b\tc'])
  })

  it('reads past the mark some programs start a text with', async () => {
    const table = await opened('a.csv', '\uFEFFname,age\nAda,36\n')
    expect(table.head).toEqual(['name', 'age'])
    expect(await table.next(10)).toEqual([['Ada', '36']])
  })

  it('may be empty, or only its head', async () => {
    expect(await opened('a.csv', '')).toMatchObject({ head: [], total: 0 })
    expect(await opened('a.csv', 'name,age\n')).toMatchObject({ head: ['name', 'age'], total: 0 })
  })
})

describe('a table that does not open', () => {
  it('is damaged where a quote never ends, and its worker stops', async () => {
    const { serve, running } = app()
    const file = serve('a.csv', 'name\n"Ada\nGrace\n')
    expect(await openTable(file, 'a.csv', unhurried()).catch(failureOf)).toBe('damaged')
    expect(running()).toBe(0)
  })

  it('is never asked for where it is too large', async () => {
    const { serve, asked } = app()
    const file = { ...serve('a.csv', 'a'), bytes: TABLE_BYTES + 1 }
    expect(await openTable(file, 'a.csv', unhurried()).catch(failureOf)).toBe('too-large')
    expect(asked).toEqual([])
  })

  it('stops its worker where the person closes it as it opens', async () => {
    const closed = new AbortController()
    const { serve, workers, running } = app(() => queueMicrotask(() => closed.abort()))
    await expect(openTable(serve('a.csv', 'a\n1\n'), 'a.csv', closed.signal)).rejects.toBeInstanceOf(WorkerClosedError)
    expect(workers).toHaveLength(1)
    expect(running()).toBe(0)
  })
})
