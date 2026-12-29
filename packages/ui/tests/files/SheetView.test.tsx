import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { SheetView } from '../../src/files/Sheet/SheetView'
import { fileViewerText } from '../../src/files/text'
import { fakeWorkbook, FIND_KEY, later } from './support'

const copied = vi.fn((_text: string) => Promise.resolve())
beforeEach(() => {
  vi.stubGlobal('navigator', Object.assign(Object.create(navigator) as Navigator, { clipboard: { writeText: copied } }))
})
afterEach(() => {
  vi.unstubAllGlobals()
  copied.mockClear()
})

const shown = (names: ReadonlyArray<string>, find?: Parameters<typeof fakeWorkbook>[1]) => {
  const fake = fakeWorkbook(names, find)
  const onLink = vi.fn()
  const view = render(<SheetView workbook={fake.workbook} onLink={onLink} text={fileViewerText} />)
  return { ...view, ...fake, onLink }
}
const tab = (name: string) => screen.getByRole('tab', { name })

describe('a workbook', () => {
  it('has a tab for each sheet, chosen at once as it is pressed, and its cells once they are laid out', async () => {
    const laid = later<never>()
    const { workbook, grid } = shown(['Refunds', 'Partners'])
    expect(tab('Refunds')).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('grid', { name: 'Refunds' })).toBeInTheDocument()
    workbook.show.mockReturnValueOnce(laid.promise)
    await userEvent.click(tab('Partners'))
    expect(tab('Partners')).toHaveAttribute('aria-selected', 'true')
    expect(workbook.mount).toHaveBeenCalledTimes(1)
    laid.resolve({ sheet: 1 } as never)
    await waitFor(() => expect(workbook.mount).toHaveBeenCalledTimes(2))
    expect(grid.close).toHaveBeenCalledTimes(1)
    expect(workbook.mount.mock.lastCall![1]).toEqual({ sheet: 1 })
  })

  it('shows the last tab pressed, however late an earlier one comes', async () => {
    const slow = later<never>()
    const { workbook } = shown(['One', 'Two', 'Three'])
    workbook.show.mockReturnValueOnce(slow.promise)
    await userEvent.click(tab('Two'))
    await userEvent.click(tab('Three'))
    await waitFor(() => expect(workbook.mount).toHaveBeenCalledTimes(2))
    slow.resolve({ sheet: 1 } as never)
    await slow.promise
    expect(tab('Three')).toHaveAttribute('aria-selected', 'true')
    expect(workbook.mount.mock.lastCall![1]).toEqual({ sheet: 2 })
  })

  it('moves along its tabs by the keys', () => {
    const { workbook } = shown(['One', 'Two', 'Three'])
    const list = screen.getByRole('tablist', { name: 'Sheets' })
    const press = (key: string) => fireEvent.keyDown(list, { key })
    press('ArrowLeft')
    expect(tab('Three')).toHaveFocus()
    press('ArrowRight')
    expect(tab('One')).toHaveFocus()
    press('End')
    expect(tab('Three')).toHaveFocus()
    press('Home')
    expect(tab('One')).toHaveFocus()
    press('a')
    expect(workbook.show).toHaveBeenCalledTimes(4)
  })

  it('says the cell the person is on, whole, and the cells about it to a screen reader', async () => {
    const { events } = shown(['Refunds'])
    events().onNear([
      { row: 3, col: 1, text: 'Globex, Ltd.' },
      { row: 3, col: 2, text: '12.50' },
      { row: 4, col: 1, text: 'Initech' },
    ])
    events().onCell({ name: 'B4', row: 3, col: 1 })
    expect(await screen.findByText('B4')).toBeInTheDocument()
    expect(screen.getByTitle('Globex, Ltd.')).toBeInTheDocument()
    const grid = screen.getByRole('grid')
    expect(within(grid).getAllByRole('row')).toHaveLength(2)
    expect(document.getElementById(grid.getAttribute('aria-activedescendant')!)).toHaveTextContent('Globex, Ltd.')
  })

  it('zooms the grid, and the next sheet as large', async () => {
    const { grid, workbook } = shown(['One', 'Two'])
    await userEvent.click(screen.getByRole('button', { name: 'Zoom in' }))
    expect(grid.zoom).toHaveBeenLastCalledWith(1.1)
    await userEvent.click(tab('Two'))
    await waitFor(() => expect(workbook.mount).toHaveBeenCalledTimes(2))
    expect(workbook.mount.mock.lastCall![4]).toBe(1.1)
    await userEvent.click(screen.getByRole('button', { name: 'Fit the width, 110%' }))
    expect(grid.zoom).toHaveBeenLastCalledWith(1)
  })

  it('follows a link out, and one to another sheet by its name', async () => {
    const { events, onLink, workbook } = shown(['Refunds', 'Partners'])
    events().onLink('https://example.com/')
    expect(onLink).toHaveBeenCalledWith('https://example.com/')
    events().onSheet('nowhere', { row: 0, col: 0 })
    events().onSheet('PARTNERS', { row: 8, col: 2 })
    await waitFor(() => expect(workbook.mount).toHaveBeenCalledTimes(2))
    expect(workbook.mount.mock.lastCall![3]).toEqual({ row: 8, col: 2 })
    expect(workbook.show).toHaveBeenCalledTimes(1)
  })

  it('copies what is selected, and says what stopped it', async () => {
    const { events } = shown(['Refunds'])
    events().onCopy('a\tb')
    expect(copied).toHaveBeenCalledWith('a\tb')
    copied.mockRejectedValueOnce(new Error('no'))
    events().onCopy('c')
    expect(await screen.findByText('These cells couldn’t be copied.')).toBeInTheDocument()
    events().onTrouble('too-many')
    expect(await screen.findByText('Choose fewer than 200,000 cells to copy.')).toBeInTheDocument()
    events().onTrouble('undrawn')
    expect(await screen.findByText('This page can’t be drawn.')).toBeInTheDocument()
    events().onTrouble('uncopied')
    expect(await screen.findByText('These cells couldn’t be copied.')).toBeInTheDocument()
    events().onCell({ name: 'A1', row: 0, col: 0 })
    await waitFor(() => expect(screen.queryByRole('status')).not.toBeInTheDocument())
  })

  it('says so where a sheet can’t be read', async () => {
    const { workbook } = shown(['One', 'Two'])
    workbook.show.mockRejectedValueOnce(new Error('damaged'))
    await userEvent.click(tab('Two'))
    expect(await screen.findByRole('status')).toHaveTextContent('It can’t be read')
  })

  it('says so where it has no sheet to show', () => {
    shown([])
    expect(screen.getByText('This workbook has no sheets to show.')).toBeInTheDocument()
    expect(screen.queryByRole('tablist')).not.toBeInTheDocument()
  })
})

describe('finding in a workbook', () => {
  const at = (sheet: number, row: number) => ({ sheet, cell: { row, col: 0 } })
  const look = async (words: string) => {
    fireEvent.keyDown(screen.getByRole('grid'), FIND_KEY)
    const bar = screen.getByRole('search')
    await userEvent.type(within(bar).getByRole('textbox'), words)
    return bar
  }

  it('goes to what it finds, on the sheet it is on', async () => {
    const find = vi.fn(() => Promise.resolve({ found: [at(0, 4), at(0, 9), at(1, 2)], more: true }))
    const { grid, workbook } = shown(['Refunds', 'Partners'], find)
    const bar = await look('glo')
    expect(await within(bar).findByText('1 of 3+')).toBeInTheDocument()
    expect(find).toHaveBeenCalledTimes(1)
    expect(grid.select).toHaveBeenLastCalledWith({ row: 4, col: 0 })
    await userEvent.keyboard('{Enter}')
    expect(grid.select).toHaveBeenLastCalledWith({ row: 9, col: 0 })
    await userEvent.keyboard('{Enter}')
    await waitFor(() => expect(tab('Partners')).toHaveAttribute('aria-selected', 'true'))
    await waitFor(() => expect(workbook.mount.mock.lastCall![3]).toEqual({ row: 2, col: 0 }))
    await userEvent.keyboard('{Shift>}{Enter}{/Shift}')
    await waitFor(() => expect(tab('Refunds')).toHaveAttribute('aria-selected', 'true'))
    await userEvent.keyboard('{Escape}')
    expect(screen.getByRole('grid')).toHaveFocus()
  })

  it('says there is none, too where looking failed', async () => {
    const find = vi.fn(() => Promise.resolve({ found: [], more: false }))
    shown(['Refunds'], find)
    const bar = await look('zz')
    expect(await within(bar).findByText('None')).toBeInTheDocument()
    await userEvent.keyboard('{Enter}')
    find.mockRejectedValueOnce(new Error('stopped'))
    await userEvent.type(within(bar).getByRole('textbox'), 'z')
    expect(within(bar).getByText('Looking…')).toBeInTheDocument()
    expect(await within(bar).findByText('None')).toBeInTheDocument()
    await userEvent.clear(within(bar).getByRole('textbox'))
    expect(within(bar).queryByText('None')).not.toBeInTheDocument()
  })
})
