import type { Notebook, Pages } from '@althar/documents'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { FilePanel } from '../../src/files/FilePanel/FilePanel'
import { FileViewer, type FileViewerProps } from '../../src/files/FileViewer/FileViewer'
import { troubleOf } from '../../src/files/readers'
import { formatOf, isShownFormat, isWrittenFormat, nameOf } from '../../src/lib/files/formats'
import { fakePages, fakeReaders, fakeWorkbook, later, line, roomOf, trouble } from './support'

let restore = () => {}
beforeEach(() => {
  restore = roomOf(640, 600)
})
afterEach(() => restore())

const pagesOf = (text: string) => fakePages({ text: [[line(text)]] })
const file = (name: string, version?: string) => ({ name, url: `althar-file://${name}`, ...(version === undefined ? {} : { version }) })

describe('what a file is shown as', () => {
  it('goes by its name, in any case, and is nothing for one Althar doesn’t show', () => {
    expect(['a/Form.PDF', 'b.docx', 'b.xlsx', 'b.pptx', 'b.ipynb', 'b.tsv', 'b.avif', 'b.HEIC', 'b.mov', 'b.wav'].map(formatOf)).toEqual([
      'pdf',
      'word',
      'sheet',
      'slides',
      'notebook',
      'table',
      'picture',
      'photo',
      'video',
      'audio',
    ])
    expect(['a.doc', 'a.xlsm', 'Makefile', 'a.pdf.zip', 'a.constructor', ''].map(formatOf)).toEqual([null, null, null, null, null, null])
  })

  it('says which are text too', () => {
    expect(['a.svg', 'a.csv', 'a.ipynb'].every(isWrittenFormat)).toBe(true)
    expect(['a.svg', 'a.ts', 'a.md'].some(isShownFormat)).toBe(false)
    expect(isShownFormat('a.pdf')).toBe(true)
    expect(nameOf('reports/q3/refunds.pdf')).toBe('refunds.pdf')
  })

  it('reads an unknown failure as a damaged file', () => {
    expect([new Error('x'), null, 'x', { code: 3 }, { code: 'ENOENT' }, { code: 'gone' }].map(troubleOf)).toEqual([
      'damaged',
      'damaged',
      'damaged',
      'damaged',
      'damaged',
      'gone',
    ])
  })
})

describe('the viewer', () => {
  it('shows each kind as what it is', async () => {
    const { workbook } = fakeWorkbook(['Refunds'])
    const readers = fakeReaders({
      pdf: () => Promise.resolve(pagesOf('A form')),
      word: () => Promise.resolve(pagesOf('A letter')),
      slides: () => Promise.resolve(pagesOf('A plan')),
      sheet: () => Promise.resolve(workbook),
      notebook: () => Promise.resolve({ language: 'python', cells: [{ kind: 'raw', text: 'A cell' }] }),
      table: () => Promise.resolve({ head: ['partner'], total: 1, next: () => Promise.resolve([['Globex']]), close: () => {} }),
    })
    const { rerender } = render(<FileViewer file={file('a.pdf')} readers={readers} />)
    expect(await screen.findByText('A form')).toBeInTheDocument()
    for (const [name, words] of [
      ['a.docx', 'A letter'],
      ['a.pptx', 'A plan'],
      ['a.xlsx', 'Refunds'],
      ['a.ipynb', 'A cell'],
      ['a.csv', 'Globex'],
    ] as const) {
      rerender(<FileViewer file={file(name)} readers={readers} />)
      expect(await screen.findByText(words)).toBeInTheDocument()
    }
  })

  it('shows nothing for a kind it doesn’t, nor for no file', () => {
    const { container, rerender } = render(<FileViewer file={file('a.zip')} />)
    expect(container).toBeEmptyDOMElement()
    rerender(<FileViewer file={null} before={null} />)
    expect(container).toBeEmptyDOMElement()
  })

  it('holds its place while it opens, and says how far a slow one is', async () => {
    const opening = later<Pages>()
    let say: (read: number, total: number | null) => void = () => {}
    const word = vi.fn((_source: unknown, _signal: AbortSignal, onProgress: typeof say) => {
      say = onProgress
      return opening.promise
    })
    const clock = vi.spyOn(performance, 'now').mockReturnValue(0)
    try {
      render(<FileViewer file={file('a.docx')} readers={fakeReaders({ word })} />)
      const status = screen.getByRole('status', { name: 'Opening…' })
      say(1e6, 8e6)
      clock.mockReturnValue(5000)
      say(2e6, null)
      expect(status).not.toHaveTextContent('MB')
      say(3_000_000, 8_000_000)
      expect(await screen.findByText('3.0 MB of 8.0 MB')).toBeInTheDocument()
      opening.resolve(pagesOf('A letter'))
      expect(await screen.findByText('A letter')).toBeInTheDocument()
      expect(screen.queryByRole('status')).not.toBeInTheDocument()
    } finally {
      clock.mockRestore()
    }
  })

  it('says why one didn’t open, with a way to try again and into its own app', async () => {
    const onOpen = vi.fn()
    const pdf = vi.fn((): Promise<Pages> => Promise.reject(trouble('away')))
    render(<FileViewer file={file('a.pdf')} onOpen={onOpen} readers={fakeReaders({ pdf })} />)
    expect(await screen.findByText('The computer it’s on can’t be reached.')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Open in its app' }))
    expect(onOpen).toHaveBeenCalledTimes(1)
    pdf.mockImplementation(() => Promise.resolve(pagesOf('A form')))
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('A form')).toBeInTheDocument()
  })

  it('offers no second try where one can’t help, and no app where there is none', async () => {
    const word = () => Promise.reject(trouble('password'))
    const { rerender } = render(<FileViewer file={file('a.docx')} readers={fakeReaders({ word })} />)
    expect(await screen.findByText('It’s locked with a password, which only its own app can ask for.')).toBeInTheDocument()
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
    rerender(<FileViewer file={file('b.xlsx')} readers={fakeReaders({ sheet: () => Promise.reject(trouble('too-large')) })} />)
    expect(await screen.findByText('It’s too large to show here.')).toBeInTheDocument()
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
  })

  it('asks for a locked PDF’s password until it is right', async () => {
    const pdf = vi.fn((_source: unknown, _signal: AbortSignal, options?: { password?: string }) =>
      options?.password === 'spring'
        ? Promise.resolve(pagesOf('A locked form'))
        : Promise.reject(trouble(options?.password === undefined ? 'password' : 'wrong-password')),
    )
    render(<FileViewer file={file('a.pdf')} readers={fakeReaders({ pdf })} />)
    const field = await screen.findByLabelText('Password')
    expect(screen.getByText('It’s locked with a password.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Open' })).toBeDisabled()
    fireEvent.submit(field.closest('form')!)
    expect(pdf).toHaveBeenCalledTimes(1)
    await userEvent.type(field, 'winter{Enter}')
    expect(await screen.findByText('That isn’t its password.')).toBeInTheDocument()
    expect(screen.getByLabelText('Password')).toBeInvalid()
    await userEvent.clear(screen.getByLabelText('Password'))
    await userEvent.type(screen.getByLabelText('Password'), 'spring{Enter}')
    expect(await screen.findByText('A locked form')).toBeInTheDocument()
  })

  it('reads a newer version in the place of the one there, which stays until it has come', async () => {
    const first = pagesOf('As it was')
    const next = later<Pages>()
    const pdf = vi.fn<() => Promise<Pages>>().mockResolvedValueOnce(first).mockReturnValueOnce(next.promise)
    const { rerender, unmount } = render(<FileViewer file={file('a.pdf', '1')} readers={fakeReaders({ pdf })} />)
    await screen.findByText('As it was')
    rerender(<FileViewer file={file('a.pdf', '2')} readers={fakeReaders({ pdf })} />)
    expect(pdf).toHaveBeenCalledTimes(2)
    expect(screen.getByText('As it was')).toBeInTheDocument()
    expect(first.close).not.toHaveBeenCalled()
    const second = pagesOf('As it is')
    next.resolve(second)
    expect(await screen.findByText('As it is')).toBeInTheDocument()
    expect(first.close).toHaveBeenCalledTimes(1)
    unmount()
    expect(second.close).toHaveBeenCalledTimes(1)
  })

  it('lets go of the one there where the newer can’t be read', async () => {
    const first = pagesOf('As it was')
    const pdf = vi.fn<() => Promise<Pages>>().mockResolvedValueOnce(first).mockRejectedValueOnce(trouble('gone'))
    const { rerender } = render(<FileViewer file={file('a.pdf', '1')} readers={fakeReaders({ pdf })} />)
    await screen.findByText('As it was')
    rerender(<FileViewer file={file('a.pdf', '2')} readers={fakeReaders({ pdf })} />)
    expect(await screen.findByText('This file isn’t there any more.')).toBeInTheDocument()
    expect(first.close).toHaveBeenCalledTimes(1)
  })

  it('gives up one the person left before it opened, and closes it if it opens all the same', async () => {
    const opening = later<Pages>()
    const signals: AbortSignal[] = []
    const pdf = (_source: unknown, signal: AbortSignal) => {
      signals.push(signal)
      return opening.promise
    }
    const { unmount } = render(<FileViewer file={file('a.pdf')} readers={fakeReaders({ pdf })} />)
    unmount()
    expect(signals[0]!.aborted).toBe(true)
    const late = pagesOf('late')
    opening.resolve(late)
    await waitFor(() => expect(late.close).toHaveBeenCalledTimes(1))
    const failing = later<Notebook>()
    const other = render(<FileViewer file={file('a.ipynb')} readers={fakeReaders({ notebook: () => failing.promise })} />)
    other.unmount()
    failing.reject(trouble('gone'))
    await expect(failing.promise).rejects.toThrow('gone')
  })

  it('shows a changed file as it was and as it is', async () => {
    const pdf = (source: { url: string }) => Promise.resolve(pagesOf(source.url.includes('old') ? 'Last year' : 'This year'))
    const both: FileViewerProps = { file: file('a.pdf'), before: { name: 'a.pdf', url: 'althar-file://old' } }
    const { rerender } = render(<FileViewer {...both} readers={fakeReaders({ pdf })} />)
    expect(await screen.findByText('This year')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('radio', { name: 'Before' }))
    expect(await screen.findByText('Last year')).toBeInTheDocument()
    expect(screen.queryByText('This year')).not.toBeInTheDocument()
    // One the change deleted is only as it was, and one it added only as it is.
    rerender(<FileViewer {...both} file={null} readers={fakeReaders({ pdf })} />)
    expect(await screen.findByText('Last year')).toBeInTheDocument()
    expect(screen.queryByRole('radio')).not.toBeInTheDocument()
    rerender(<FileViewer {...both} before={null} readers={fakeReaders({ pdf })} />)
    expect(await screen.findByText('This year')).toBeInTheDocument()
    expect(screen.queryByRole('radio')).not.toBeInTheDocument()
  })

  it('keeps the choice itself in place as what it is over loads, changes or is chosen', async () => {
    const opening = later<Pages>()
    const before = { name: 'a.pdf', url: 'althar-file://old' }
    const readers = fakeReaders({ pdf: (source) => (source.url.includes('old') ? opening.promise : Promise.resolve(pagesOf('This year'))) })
    const { rerender } = render(<FileViewer file={file('a.pdf')} before={before} readers={readers} />)
    const choice = screen.getByRole('radio', { name: 'Before' })
    await screen.findByText('This year')
    expect(screen.getByRole('radio', { name: 'Before' })).toBe(choice)
    rerender(<FileViewer file={file('a.pdf', '2')} before={before} readers={readers} />)
    await userEvent.click(choice)
    expect(choice).toBeChecked()
    expect(choice).toHaveFocus()
    opening.resolve(pagesOf('Last year'))
    await screen.findByText('Last year')
    expect(screen.getByRole('radio', { name: 'Before' })).toBe(choice)
    expect(choice).toHaveFocus()
  })

  it('reads a file once where what it was before is known only later', async () => {
    const pdf = vi.fn(() => Promise.resolve(pagesOf('This year')))
    const readers = fakeReaders({ pdf })
    const { rerender } = render(<FileViewer file={file('a.pdf')} readers={readers} />)
    await screen.findByText('This year')
    rerender(<FileViewer file={file('a.pdf')} before={{ name: 'a.pdf', url: 'althar-file://old' }} readers={readers} />)
    expect(screen.getByRole('radio', { name: 'After' })).toBeChecked()
    expect(screen.getByText('This year')).toBeInTheDocument()
    expect(pdf).toHaveBeenCalledTimes(1)
  })

  it('keeps the choice of version over every kind, and where one can’t be read', async () => {
    const before = (name: string) => ({ name, url: 'althar-file://old' })
    const readers = fakeReaders({ notebook: () => Promise.resolve({ language: 'r', cells: [] }) })
    const { rerender } = render(<FileViewer file={file('a.docx')} before={before('a.docx')} readers={readers} />)
    await screen.findByText(/It can’t be read/)
    expect(screen.getByRole('radio', { name: 'After' })).toBeInTheDocument()
    rerender(
      <FileViewer
        file={file('a.pdf')}
        before={before('a.pdf')}
        readers={fakeReaders({ pdf: () => Promise.reject(trouble('password')) })}
      />,
    )
    await screen.findByLabelText('Password')
    expect(screen.getByRole('radio', { name: 'After' })).toBeInTheDocument()
    rerender(<FileViewer file={file('a.ipynb')} before={before('a.ipynb')} readers={readers} />)
    await screen.findByText('Nothing in this file.')
    expect(screen.getByRole('radio', { name: 'After' })).toBeInTheDocument()
    rerender(<FileViewer file={file('a.mp4')} before={before('a.mp4')} readers={readers} />)
    await screen.findByLabelText('a.mp4')
    expect(screen.getByRole('radio', { name: 'After' })).toBeInTheDocument()
  })

  it('opens a link in a new window, which the app hands to the browser', async () => {
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    const pages = fakePages({ text: [[line('Terms', 0.1, { link: { kind: 'external', url: 'https://example.com/' } })]] })
    render(<FileViewer file={file('a.pdf')} readers={fakeReaders({ pdf: () => Promise.resolve(pages) })} />)
    await userEvent.click(await screen.findByText('Terms'))
    expect(opened).toHaveBeenCalledWith('https://example.com/', '_blank', 'noopener,noreferrer')
    opened.mockRestore()
  })
})

describe('a picture, a film and a sound', () => {
  const loaded = (picture: HTMLElement, width: number, height: number) => {
    Object.defineProperties(picture, { naturalWidth: { value: width }, naturalHeight: { value: height } })
    fireEvent.load(picture)
  }

  it('shows a picture whole, says its size, and zooms it', async () => {
    render(<FileViewer file={file('a.avif')} />)
    const picture = await screen.findByRole('img', { name: 'a.avif' })
    loaded(picture, 1200, 800)
    expect(await screen.findByText('1200 × 800')).toBeInTheDocument()
    expect(picture).toHaveStyle({ width: '600px', height: '400px' })
    await userEvent.click(screen.getByRole('button', { name: 'Zoom in' }))
    expect(picture).toHaveStyle({ width: '804px' })
    await userEvent.click(screen.getByRole('button', { name: 'Fit the width, 67%' }))
    expect(picture).toHaveStyle({ width: '600px' })
  })

  it('gives a drawing with no size of its own the one a browser does', async () => {
    render(<FileViewer file={file('a.svg')} />)
    loaded(await screen.findByRole('img', { name: 'a.svg' }), 0, 0)
    expect(await screen.findByText('300 × 150')).toBeInTheDocument()
  })

  it('says so where one can’t be shown or played, and tries again', async () => {
    const { rerender } = render(<FileViewer file={file('a.png')} />)
    fireEvent.error(await screen.findByRole('img', { name: 'a.png' }))
    expect(await screen.findByText(/It can’t be read/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByRole('img', { name: 'a.png' })).toBeInTheDocument()
    rerender(<FileViewer file={file('a.webm')} />)
    fireEvent.error(await screen.findByLabelText('a.webm'))
    expect(await screen.findByText('It can’t be played here.')).toBeInTheDocument()
  })

  it('plays only when the person does', async () => {
    render(<FileViewer file={file('a.wav')} />)
    const player = await screen.findByLabelText('a.wav')
    expect(player.tagName).toBe('AUDIO')
    expect(player).toHaveAttribute('controls')
    expect(player).not.toHaveAttribute('autoplay')
  })
})

describe('a file in the side panel', () => {
  it('says its name and where it is, and opens its own app', async () => {
    const onOpen = vi.fn()
    const onClose = vi.fn()
    const { rerender } = render(<FilePanel path="photos/a.png" file={file('a.png')} onOpen={onOpen} onClose={onClose} />)
    expect(screen.getByRole('complementary', { name: 'a.png' })).toBeInTheDocument()
    expect(screen.getByTitle('photos/a.png')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Open in its app' }))
    expect(onOpen).toHaveBeenCalledTimes(1)
    await userEvent.click(screen.getByRole('button', { name: /^Close/ }))
    expect(onClose).toHaveBeenCalledTimes(1)
    rerender(<FilePanel path="a.png" file={file('a.png')} onClose={onClose} />)
    expect(screen.queryByTitle('a.png')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Open in its app' })).not.toBeInTheDocument()
  })
})
