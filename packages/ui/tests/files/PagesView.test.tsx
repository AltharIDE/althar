import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { PagesView, type Place } from '../../src/files/Pages/PagesView'
import { fileViewerText } from '../../src/files/text'
import { FIND_KEY, fakePages, type FakePages, line, roomOf, later } from './support'

let restore = () => {}
beforeEach(() => {
  restore = roomOf(640, 600)
})
afterEach(() => restore())

const shown = (given: FakePages, place: Place = { page: 0, down: -1, zoom: null }) => {
  const pages = fakePages(given)
  const onLink = vi.fn()
  const kept = { current: place }
  const view = render(<PagesView pages={pages} place={kept} onLink={onLink} text={fileViewerText} />)
  const desk = view.container.querySelector<HTMLElement>('[data-zoom]')!
  const scrollTo = (top: number) => {
    desk.scrollTop = top
    fireEvent.scroll(desk)
  }
  return { ...view, pages, onLink, place: kept, desk, scrollTo }
}

const ten = { text: Array.from({ length: 10 }, (_, index) => [line(`This is page ${index + 1}`), line('Refunds')]) }
const pageNumber = () => screen.getByRole('textbox', { name: 'Page' })

describe('a document as pages', () => {
  it('draws the pages near the screen, each with its picture and its words, and no others', async () => {
    const { pages, container } = shown(ten)
    expect(await screen.findByText('This is page 1')).toBeInTheDocument()
    await waitFor(() => expect(container.querySelector('canvas')).toBeInTheDocument())
    expect(screen.queryByRole('region', { name: 'Page 10' })).not.toBeInTheDocument()
    expect(pages.paint).not.toHaveBeenCalledWith(9, expect.anything(), expect.anything())
    expect(screen.getByText('of 10')).toBeInTheDocument()
  })

  it('counts the page that shows most, and the last at the end, where it never reaches the top', async () => {
    const { scrollTo, place } = shown({ text: ten.text.slice(0, 3) })
    expect(pageNumber()).toHaveValue('1')
    scrollTo(700)
    await waitFor(() => expect(pageNumber()).toHaveValue('2'))
    expect(place.current.page).toBe(0)
    scrollTo(1870)
    await waitFor(() => expect(pageNumber()).toHaveValue('3'))
  })

  it('goes to the page typed, the last for one past it, and nowhere for what is no page', async () => {
    const user = userEvent.setup()
    const { desk } = shown(ten)
    await user.clear(pageNumber())
    await user.type(pageNumber(), '4{Enter}')
    await waitFor(() => expect(pageNumber()).toHaveValue('4'))
    const there = desk.scrollTop
    expect(there).toBeGreaterThan(2000)
    await user.clear(pageNumber())
    await user.type(pageNumber(), 'x{Enter}')
    expect(desk.scrollTop).toBe(there)
    expect(pageNumber()).toHaveValue('4')
    await user.type(pageNumber(), '7{Escape}')
    expect(pageNumber()).toHaveValue('4')
    await user.type(pageNumber(), '9')
    await user.tab()
    expect(pageNumber()).toHaveValue('4')
    await user.clear(pageNumber())
    await user.type(pageNumber(), '99{Enter}')
    await waitFor(() => expect(pageNumber()).toHaveValue('10'))
  })

  it('is typed over whole, where the page changes as the person is about to type', async () => {
    const user = userEvent.setup()
    const { scrollTo } = shown(ten)
    await user.click(pageNumber())
    scrollTo(2000)
    await waitFor(() => expect(pageNumber()).toHaveValue('3'))
    await user.keyboard('1')
    expect(pageNumber()).toHaveValue('1')
  })

  it('goes to the page typed where it is the one shown, though a move lands before Enter', async () => {
    const { scrollTo } = shown(ten)
    const field = pageNumber()
    act(() => field.focus())
    // Typed over the 1 it shows: the same value, which the field takes as the person's all the same.
    fireEvent.input(field, { target: { value: '1' } })
    scrollTo(2000)
    expect(pageNumber()).toHaveValue('1')
    fireEvent.keyDown(field, { key: 'Enter' })
    await waitFor(() => expect(pageNumber()).toHaveValue('1'))
  })

  it('zooms by steps about the same place, and back to the width', async () => {
    const user = userEvent.setup()
    const { desk, scrollTo, place } = shown(ten)
    const fit = screen.getByRole('button', { name: 'Fit the width, 100%' })
    expect(fit).toHaveAttribute('aria-pressed', 'true')
    scrollTo(2000)
    await user.click(screen.getByRole('button', { name: 'Zoom in' }))
    expect(desk.dataset['zoom']).toBe('110')
    expect(place.current.zoom).toBe(1.1)
    // The same page, as far down it.
    const { page, down } = place.current
    expect(desk.scrollTop).toBeCloseTo(20 + page * (880 + 14) + down * 880, 0)
    await user.click(screen.getByRole('button', { name: 'Zoom out' }))
    await user.click(screen.getByRole('button', { name: 'Zoom out' }))
    expect(desk.dataset['zoom']).toBe('90')
    await user.click(screen.getByRole('button', { name: 'Fit the width, 90%' }))
    expect(desk.dataset['zoom']).toBe('100')
    expect(place.current.zoom).toBeNull()
  })

  it('opens a newer version where the person was', () => {
    const { desk } = shown(ten, { page: 3, down: 0.5, zoom: 2 })
    expect(desk.dataset['zoom']).toBe('200')
    expect(desk.scrollTop).toBe(20 + 3 * (1600 + 14) + 800)
  })

  it('paints a page again as its picture changes, and says where one can’t be drawn', async () => {
    const { pages, container } = shown({ text: [[line('One')]] })
    await waitFor(() => expect(container.querySelector('canvas')).toBeInTheDocument())
    const first = container.querySelector('canvas')
    pages.change({ versions: [1] })
    await waitFor(() => expect(container.querySelector('canvas')).not.toBe(first))
    pages.paint.mockRejectedValueOnce(new Error('lost'))
    pages.change({ versions: [2] })
    expect(await screen.findByText('This page can’t be drawn.')).toBeInTheDocument()
    pages.change({ versions: [3] })
    await waitFor(() => expect(screen.queryByText('This page can’t be drawn.')).not.toBeInTheDocument())
  })

  it('keeps the picture there where a painting was given up', async () => {
    const { pages, container } = shown({ text: [[line('One')]], paint: () => Promise.resolve(null) })
    await waitFor(() => expect(pages.paint).toHaveBeenCalled())
    expect(container.querySelector('canvas')).not.toBeInTheDocument()
  })

  it('shows more pages as they are laid out', async () => {
    const { pages } = shown({ text: ten.text.slice(0, 2), sizes: [{ width: 600, height: 800 }], whole: false })
    expect(screen.getByText('of 1')).toBeInTheDocument()
    pages.change({ sizes: [600, 600].map((width) => ({ width, height: 800 })), versions: [0, 0], whole: true })
    expect(await screen.findByText('of 2')).toBeInTheDocument()
    expect(await screen.findByText('This is page 2')).toBeInTheDocument()
  })

  it('says a slide’s notes under it, and which is hidden', async () => {
    shown({
      text: [[line('Plan')], [line('Spare')]],
      sizes: [
        { width: 600, height: 340, notes: 'Say why first.', background: 'rgb(1, 2, 3)' },
        { width: 600, height: 340, hidden: true },
      ],
    })
    expect(await screen.findByText('Say why first.')).toHaveTextContent('NotesSay why first.')
    expect(screen.getByRole('region', { name: 'Page 1' }).style.background).toBe('rgb(1, 2, 3)')
    expect(screen.getByRole('region', { name: 'Hidden slide 2' })).toBeInTheDocument()
  })

  it('follows a link out, and one to a place in it', async () => {
    const user = userEvent.setup()
    const { onLink, desk, pages } = shown({
      text: [
        [
          line('The terms', 0.1, { link: { kind: 'external', url: 'https://example.com/terms' }, title: 'Terms' }),
          line('See part two', 0.2, { link: { kind: 'internal', bookmark: 'two' } }),
        ],
        [line('Part two')],
      ],
      links: [
        [
          { left: 0.1, top: 0.5, width: 0.2, height: 0.05, link: { kind: 'external', url: 'https://example.com/logo' } },
          { left: 0.1, top: 0.6, width: 0.2, height: 0.05, link: { kind: 'internal', bookmark: 'nowhere' } },
        ],
      ],
      find: (bookmark) => Promise.resolve(bookmark === 'two' ? { index: 1, top: 0.25 } : null),
    })
    await user.click(await screen.findByText('The terms'))
    expect(onLink).toHaveBeenLastCalledWith('https://example.com/terms')
    await user.click(screen.getByRole('link', { name: 'https://example.com/logo' }))
    expect(onLink).toHaveBeenLastCalledWith('https://example.com/logo')
    await user.click(screen.getByText('See part two'))
    await waitFor(() => expect(desk.scrollTop).toBe(20 + 814 + 200 - 14))
    expect(onLink).toHaveBeenCalledTimes(2)
    const there = desk.scrollTop
    desk.scrollTop = 0
    fireEvent.scroll(desk)
    await user.click(document.querySelector<HTMLElement>('a[data-area][aria-label=""]')!)
    await waitFor(() => expect(pages.find).toHaveBeenLastCalledWith('nowhere'))
    expect(desk.scrollTop).not.toBe(there)
  })
})

describe('finding in a document', () => {
  const find = async (words: string) => {
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Find' }))
    const bar = screen.getByRole('search', { name: 'Find in this file' })
    await user.type(within(bar).getByRole('textbox'), words)
    return { user, bar }
  }

  it('counts what it finds, goes to the first from where the person is, and steps both ways round', async () => {
    const { desk, scrollTo } = shown(ten)
    scrollTo(2000)
    await waitFor(() => expect(pageNumber()).toHaveValue('3'))
    const { user, bar } = await find('refunds')
    expect(await within(bar).findByText('3 of 10')).toBeInTheDocument()
    await waitFor(() => expect(desk.scrollTop).toBe(20 + 2 * 814 + 80 - 200))
    await user.keyboard('{Enter}')
    expect(await within(bar).findByText('4 of 10')).toBeInTheDocument()
    await user.keyboard('{Shift>}{Enter}{/Shift}')
    await user.click(within(bar).getByRole('button', { name: 'Previous match' }))
    await user.click(within(bar).getByRole('button', { name: 'Previous match' }))
    expect(await within(bar).findByText('1 of 10')).toBeInTheDocument()
    await user.click(within(bar).getByRole('button', { name: 'Previous match' }))
    expect(await within(bar).findByText('10 of 10')).toBeInTheDocument()
    await user.click(within(bar).getByRole('button', { name: 'Next match' }))
    expect(await within(bar).findByText('1 of 10')).toBeInTheDocument()
  })

  it('never pulls the person back to a match, or where a link leads, once they have gone elsewhere', async () => {
    const target = later<{ index: number; top: number }>()
    const link = { left: 0.1, top: 0.6, width: 0.2, height: 0.05, link: { kind: 'internal' as const, bookmark: 'b' } }
    const { desk, pages } = shown({ ...ten, links: [[link]], find: () => target.promise })
    const { user, bar } = await find('refunds')
    expect(await within(bar).findByText('1 of 10')).toBeInTheDocument()
    const goTo = async (page: string) => {
      fireEvent.change(pageNumber(), { target: { value: page } })
      await user.type(pageNumber(), '{Enter}')
    }
    // The page it still says it is on, as the step is on its way, is one to go to as any other.
    for (const leave of [() => goTo('1'), () => goTo('5'), () => fireEvent.wheel(desk), () => fireEvent.pointerDown(desk)]) {
      const held = later<ReturnType<typeof line>[]>()
      pages.text.mockReturnValue(held.promise)
      await user.click(within(bar).getByRole('button', { name: 'Next match' }))
      await leave()
      const at = desk.scrollTop
      await act(async () => held.resolve([line('Refunds')]))
      expect(desk.scrollTop).toBe(at)
    }
    await goTo('1')
    fireEvent.click(await waitFor(() => document.querySelector('a[data-area]')!))
    await goTo('3')
    const at = desk.scrollTop
    await act(async () => target.resolve({ index: 7, top: 0 }))
    expect(desk.scrollTop).toBe(at)
  })

  it('says it is looking, and then that there is none', async () => {
    const held = later<ReturnType<typeof line>[]>()
    const { pages } = shown({ text: [[line('One')]] })
    await screen.findByText('One')
    pages.text.mockReturnValue(held.promise)
    const { bar, user } = await find('zzz')
    expect(within(bar).getByText('Looking…')).toBeInTheDocument()
    await user.keyboard('{Enter}')
    held.resolve([])
    expect(await within(bar).findByText('None')).toBeInTheDocument()
    expect(within(bar).getByRole('button', { name: 'Next match' })).toBeDisabled()
    await user.clear(within(bar).getByRole('textbox'))
    expect(within(bar).queryByText('None')).not.toBeInTheDocument()
  })

  it('opens with the system’s find key and closes with Escape, back to the document', async () => {
    const { desk } = shown(ten)
    desk.focus()
    fireEvent.keyDown(desk, { ...FIND_KEY, shiftKey: true })
    fireEvent.keyDown(document.body, FIND_KEY)
    expect(screen.queryByRole('search')).not.toBeInTheDocument()
    fireEvent.keyDown(desk, FIND_KEY)
    const bar = screen.getByRole('search')
    await userEvent.type(within(bar).getByRole('textbox'), '{Escape}')
    expect(screen.queryByRole('search')).not.toBeInTheDocument()
    expect(desk).toHaveFocus()
  })

  it('marks each match, the one it is on apart, and takes the marks away as it closes', async () => {
    const marks = new Map<string, Set<Range>>()
    vi.stubGlobal('CSS', { highlights: marks })
    vi.stubGlobal('Highlight', class extends Set<Range> {})
    try {
      shown({ text: [[line('Refunds and refunds'), line('refunds')]] })
      await screen.findByText('refunds')
      const { user, bar } = await find('refunds')
      await within(bar).findByText('1 of 3')
      await waitFor(() => expect([...marks.get('althar-found')!].map(String)).toEqual(['refunds', 'refunds']))
      expect([...marks.get('althar-found-at')!].map(String)).toEqual(['Refunds'])
      await user.keyboard('{Enter}')
      await waitFor(() => expect([...marks.get('althar-found')!].map(String)).toEqual(['Refunds', 'refunds']))
      await user.click(within(bar).getByRole('button', { name: 'Close find' }))
      expect(marks.get('althar-found')!.size + marks.get('althar-found-at')!.size).toBe(0)
    } finally {
      vi.unstubAllGlobals()
    }
  })
})
