import { describe, expect, it, vi } from 'vite-plus/test'

import { openNotebook } from '../../src/index'
import { plain, readNotebook, type NotebookOutput } from '../../src/notebook/read'
import { ipynb } from '../../src/testing/files'
import { failureOf } from '../../src/worker/failure'
import { app, unhurried } from '../support/app'

const PNG = 'iVBORw0KGgo='

/** A notebook of one code cell that gave these outputs, as they stand in its file. */
const ran = (...outputs: ReadonlyArray<unknown>): ReadonlyArray<NotebookOutput> => {
  const [cell] = readNotebook(JSON.stringify({ cells: [{ cell_type: 'code', source: 'x', outputs }] })).cells
  return cell?.kind === 'code' ? cell.outputs : []
}
const result = (data: object) => ran({ output_type: 'execute_result', data })

describe('a notebook opened', () => {
  it('is read in a worker, which stops once it has been', async () => {
    const { serve, running, workers } = app()
    const file = serve(
      'n.ipynb',
      ipynb([{ words: '# Title' }, { code: 'print(1)', ran: 3, printed: '1\n', png: `${PNG}\n` }, { code: 'x = 2' }], 'Julia'),
    )
    const progress = vi.fn<(read: number, total: number | null) => void>()
    expect(await openNotebook(file, unhurried(), progress)).toEqual({
      language: 'julia',
      cells: [
        { kind: 'markdown', text: '# Title' },
        {
          kind: 'code',
          text: 'print(1)',
          count: 3,
          outputs: [
            { kind: 'text', text: '1\n', stream: 'stdout' },
            { kind: 'picture', url: `data:image/png;base64,${PNG}`, alt: '' },
          ],
        },
        { kind: 'code', text: 'x = 2', count: null, outputs: [] },
      ],
    })
    expect(progress).toHaveBeenLastCalledWith(file.bytes, file.bytes)
    expect([workers.length, running()]).toEqual([1, 0])
  })

  it.each([
    ['is no JSON', '# Not a notebook'],
    ['holds no cells', '{"nbformat": 4}'],
    ['is another JSON', '[1, 2, 3]'],
  ])('is damaged where it %s, and its worker stops', async (_, text) => {
    const { serve, running } = app()
    expect(await openNotebook(serve('n.ipynb', text), unhurried()).catch(failureOf)).toBe('damaged')
    expect(running()).toBe(0)
  })
})

describe("a notebook's cells", () => {
  it('may be kept as lines, and one of a kind nobody knows is left out', () => {
    const { cells, language } = readNotebook(
      JSON.stringify({
        cells: [
          { cell_type: 'markdown', source: ['one\n', 2, 'two'] },
          { cell_type: 'raw', source: 'as it is' },
          { cell_type: 'sql', source: 'select 1' },
          null,
          { cell_type: 'code', source: null, execution_count: '3' },
        ],
      }),
    )
    expect(cells).toEqual([
      { kind: 'markdown', text: 'one\ntwo' },
      { kind: 'raw', text: 'as it is' },
      { kind: 'code', text: '', count: null, outputs: [] },
    ])
    expect(language).toBe('python')
  })

  it('show the pictures pasted into them', () => {
    const text = '![a](attachment:a.png) ![a](attachment:a.png) ![b](attachment:b.tiff)'
    const { cells } = readNotebook(
      JSON.stringify({
        cells: [
          {
            cell_type: 'markdown',
            source: text,
            attachments: { 'a.png': { 'text/plain': 'a', 'image/png': `${PNG}\n` }, 'b.tiff': { 'image/tiff': 'AAAA' } },
          },
        ],
      }),
    )
    const address = `data:image/png;base64,${PNG}`
    expect(cells).toEqual([{ kind: 'markdown', text: `![a](${address}) ![a](${address}) ![b](attachment:b.tiff)` }])
  })

  it('are read from a notebook of the older format too, in a worksheet, with headings of their own', () => {
    const older = {
      nbformat: 3,
      metadata: { kernelspec: { language: 'R' } },
      worksheets: [
        {
          cells: [
            { cell_type: 'heading', level: 2, source: 'Results' },
            { cell_type: 'heading', level: 12, source: 'Deep' },
            { cell_type: 'heading', source: 'Plain' },
            {
              cell_type: 'code',
              input: ['1 + 1'],
              prompt_number: 7,
              outputs: [
                { output_type: 'pyout', prompt_number: 7, text: ['2'] },
                { output_type: 'stream', stream: 'stderr', text: 'careful' },
                { output_type: 'display_data', png: PNG, text: 'a plot' },
                { output_type: 'pyerr', ename: 'E', evalue: 'why', traceback: ['line 1', 'line 2'] },
              ],
            },
          ],
        },
      ],
    }
    expect(readNotebook(JSON.stringify(older))).toEqual({
      language: 'r',
      cells: [
        { kind: 'markdown', text: '## Results' },
        { kind: 'markdown', text: '###### Deep' },
        { kind: 'markdown', text: '# Plain' },
        {
          kind: 'code',
          text: '1 + 1',
          count: 7,
          outputs: [
            { kind: 'text', text: '2', stream: 'result' },
            { kind: 'text', text: 'careful', stream: 'stderr' },
            { kind: 'picture', url: `data:image/png;base64,${PNG}`, alt: 'a plot' },
            { kind: 'error', name: 'E', message: 'why', trace: 'line 1\nline 2' },
          ],
        },
      ],
    })
  })
})

describe('what a cell gave', () => {
  it('is joined where it was printed in pieces, each stream apart', () => {
    const printed = (text: string, name = 'stdout') => ({ output_type: 'stream', name, text })
    expect(ran(printed('one '), printed('two'), printed(''), printed('oh', 'stderr'), printed('three'))).toEqual([
      { kind: 'text', text: 'one two', stream: 'stdout' },
      { kind: 'text', text: 'oh', stream: 'stderr' },
      { kind: 'text', text: 'three', stream: 'stdout' },
    ])
    // Two results are two, and one that printed nothing is none.
    expect(
      ran({ output_type: 'execute_result', data: { 'text/plain': '1' } }, { output_type: 'execute_result', data: { 'text/plain': '1' } }),
    ).toHaveLength(2)
    expect(ran(printed(''))).toEqual([])
  })

  it('is the richest form that shows without running anything', () => {
    const svg = '<svg xmlns="http://www.w3.org/2000/svg"/>'
    const words = { 'text/plain': 'words' }
    expect(result({ ...words, 'text/html': '<b>1</b>', 'image/jpeg': ['AA\n', 'BB'] })).toEqual([
      { kind: 'picture', url: 'data:image/jpeg;base64,AABB', alt: 'words' },
    ])
    expect(result({ ...words, 'image/svg+xml': svg })).toEqual([
      { kind: 'picture', url: `data:image/svg+xml,${encodeURIComponent(svg)}`, alt: 'words' },
    ])
    expect(result({ ...words, 'text/html': '<table><tr><td>1</td></tr></table>' })).toEqual([
      { kind: 'html', html: '<table><tr><td>1</td></tr></table>' },
    ])
    expect(result({ ...words, 'text/markdown': '*one*' })).toEqual([{ kind: 'markdown', text: '*one*' }])
    expect(result({ ...words, 'text/latex': '$x$' })).toEqual([{ kind: 'markdown', text: '$x$' }])
    expect(result({ 'application/json': { a: 1 } })).toEqual([{ kind: 'text', text: '{\n  "a": 1\n}', stream: 'result' }])
    expect(result({ 'application/vnd.custom': 'x' })).toEqual([])
  })

  it('is its words where its page is only a script, which never runs', () => {
    const chart = '<style>a{}</style><div id="c"></div><script>draw("#c", "a<b")</script>'
    expect(result({ 'text/html': chart, 'text/plain': 'Chart(...)' })).toEqual([{ kind: 'text', text: 'Chart(...)', stream: 'result' }])
    // One that says something of its own too shows that.
    const said = `${chart}<p>Sales by month</p>`
    expect(result({ 'text/html': said, 'text/plain': 'Chart(...)' })).toEqual([{ kind: 'html', html: said }])
  })

  it('takes a script or a style to its own closing tag, whatever it holds', () => {
    for (const html of [
      '<script>add("<style>a{}</style>"); draw()</script>',
      '<style>a::after { content: "</script>" } b{}</style>',
      '<script>draw()</SCRIPT >',
      '<div></div><script>draw("#c")',
    ])
      expect(result({ 'text/html': html, 'text/plain': 'Chart(...)' }), html).toEqual([
        { kind: 'text', text: 'Chart(...)', stream: 'result' },
      ])
    const said = '<script>add("</style>")</script>Sales by month<style>a{}</style>'
    expect(result({ 'text/html': said, 'text/plain': 'Chart(...)' })).toEqual([{ kind: 'html', html: said }])
  })

  it('says an error with what it was and where', () => {
    const error = { output_type: 'error', ename: 'ValueError', evalue: 'no', traceback: ['\u001B[0;31mValueError\u001B[0m', 'line 2'] }
    expect(ran(error)).toEqual([{ kind: 'error', name: 'ValueError', message: 'no', trace: 'ValueError\nline 2' }])
  })

  it('is left out where it is of a kind nobody knows', () => {
    expect(ran({ output_type: 'update_display_data' }, 'odd')).toEqual([])
  })
})

it('leaves text as a terminal would: without its colours, a line written over again as its last', () => {
  expect(plain('\u001B[1;32mgreen\u001B[0m')).toBe('green')
  expect(plain('\u001B]8;;https://example.com\u0007link\u001B]8;;\u0007')).toBe('link')
  expect(plain('10%\r50%\r100%\r\ndone\r')).toBe('100%\ndone')
})
