import type { NotebookCell, NotebookOutput } from '@althar/documents'
import { render, screen, waitFor } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { cleanOutput } from '../../src/files/Notebook/html'
import { NotebookView } from '../../src/files/Notebook/NotebookView'
import { fileViewerText } from '../../src/files/text'

const PICTURE = 'data:image/png;base64,iVBORw0KGgo='

const shown = (cells: ReadonlyArray<NotebookCell>, language = 'python') => {
  const onLink = vi.fn()
  return { onLink, ...render(<NotebookView notebook={{ language, cells }} onLink={onLink} text={fileViewerText} />) }
}
const code = (text: string, outputs: ReadonlyArray<NotebookOutput> = [], count: number | null = 1): NotebookCell => ({
  kind: 'code',
  text,
  count,
  outputs,
})

describe('a notebook', () => {
  it('shows its words, its code and its raw cells, with each code cell’s number', () => {
    const { container } = shown([
      { kind: 'markdown', text: '# Refunds\n\nBy *partner*.' },
      code('total = sum(amounts)\n', [], 7),
      code('never_run()', [], null),
      { kind: 'raw', text: 'kept as it is' },
    ])
    expect(screen.getByRole('heading', { name: 'Refunds' })).toBeInTheDocument()
    expect(screen.getByText('partner')).toBeInTheDocument()
    expect(container).toHaveTextContent('total = sum(amounts)')
    expect(screen.getByText('7')).toBeInTheDocument()
    expect(screen.getByText('kept as it is')).toBeInTheDocument()
  })

  it('shows what each cell printed, drew and answered, and how it failed', () => {
    shown([
      code('', [
        { kind: 'text', text: 'working\n', stream: 'stdout' },
        { kind: 'text', text: 'careful\n', stream: 'stderr' },
        { kind: 'picture', url: PICTURE, alt: 'Refunds by day' },
        { kind: 'markdown', text: '**Done**' },
        { kind: 'error', name: 'KeyError', message: "'amount'", trace: '' },
        { kind: 'error', name: 'ValueError', message: 'no', trace: 'Traceback: line 3' },
      ]),
    ])
    expect(screen.getByText('working')).toBeInTheDocument()
    expect(screen.getByText('careful')).toBeInTheDocument()
    expect(screen.getByRole('img', { name: 'Refunds by day' })).toHaveAttribute('src', PICTURE)
    expect(screen.getByText('Done')).toBeInTheDocument()
    expect(screen.getByText("KeyError: 'amount'")).toBeInTheDocument()
    expect(screen.getByText('Traceback: line 3')).toBeInTheDocument()
  })

  it('asks no server for a picture its words only name', () => {
    shown([{ kind: 'markdown', text: `![Carried](${PICTURE})\n\n![Elsewhere](https://example.com/track.png)` }])
    expect(screen.getByRole('img', { name: 'Carried' })).toHaveAttribute('src', PICTURE)
    expect(screen.queryByRole('img', { name: 'Elsewhere' })).not.toBeInTheDocument()
    expect(screen.getByText('Elsewhere')).toBeInTheDocument()
  })

  it('follows a link in an HTML output out of Althar, and nothing else in it', async () => {
    const { onLink } = shown([
      code('', [
        { kind: 'html', html: '<table><tr><td>Globex</td></tr></table><a href="https://example.com/a">Open</a><a href="/b">Near</a>' },
      ]),
    ])
    await userEvent.click(screen.getByText('Globex'))
    await userEvent.click(screen.getByText('Near'))
    expect(onLink).not.toHaveBeenCalled()
    await userEvent.click(screen.getByText('Open'))
    expect(onLink).toHaveBeenCalledWith('https://example.com/a')
  })

  it('says so where it is empty, and draws a long one as the person comes to it', async () => {
    const { unmount } = shown([])
    expect(screen.getByText('Nothing in this file.')).toBeInTheDocument()
    unmount()
    shown(
      Array.from({ length: 60 }, (_, index) => ({ kind: 'raw', text: `cell ${index}` }) as const),
      'cobol',
    )
    expect(screen.queryByText('cell 59')).not.toBeInTheDocument()
    await waitFor(() => expect(screen.getByText('cell 59')).toBeInTheDocument())
  })
})

describe('an output saved as HTML', () => {
  it('keeps its table and its words, and nothing that runs, fetches or reaches past its cell', () => {
    const clean = cleanOutput(
      [
        '<style>body { display: none }</style><script>alert(1)</script>',
        '<iframe src="https://example.com"></iframe><form action="https://example.com"><input></form>',
        '<table style="position: fixed" onclick="alert(1)"><tr><th colspan="2">Partner</th></tr></table>',
        `<img src="${PICTURE}" alt="kept"><img src="https://example.com/track.png" alt="named">`,
        '<a href="javascript:alert(1)">run</a><a href="https://example.com/">go</a>',
        '<svg><script>alert(1)</script></svg><link rel="stylesheet" href="https://example.com/a.css">',
      ].join(''),
    )
    const box = document.createElement('div')
    box.innerHTML = clean
    expect(box.querySelector('script, style, iframe, form, input, svg, link')).toBeNull()
    expect(box.querySelector('[onclick], [style]')).toBeNull()
    expect(box.querySelector('th')).toHaveAttribute('colspan', '2')
    expect([...box.querySelectorAll('img')].map((one) => one.getAttribute('src'))).toEqual([PICTURE, null])
    expect([...box.querySelectorAll('a')].map((one) => one.getAttribute('href'))).toEqual([null, 'https://example.com/'])
  })
})
