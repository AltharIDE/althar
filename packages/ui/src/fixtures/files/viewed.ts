import type { Notebook, OpenTable, Pages, PageSize, TextSpan, Workbook } from '@althar/documents'

import type { Readers, Trouble } from '../../files/readers'

/*
 * Files as the viewer's readers open them, for its stories: pages drawn here as their lines, so a story needs no file and
 * no library behind it. The app's own samples are real files (packages/documents/src/testing).
 */

/** The line that is a link. */
const TERMS = 'The terms are on example.com.'

const LINES: ReadonlyArray<ReadonlyArray<string>> = [
  [
    'Refund limits',
    'Partners share one refund budget of 500 a minute.',
    'Past it, a refund waits for the next minute and is tried again.',
    TERMS,
  ],
  ['Who decides', 'A partner’s own limit stands where it is lower.', 'Changes to a limit take effect at once.'],
  ['What a partner sees', 'A refund that waits says so, with when it will be tried.', 'Nothing is lost: each is tried until it is done.'],
]

/** Where a line of a page stands, as fractions of it. */
const spanOf = (page: ReadonlyArray<string>, index: number, size: PageSize): TextSpan => ({
  text: page[index] ?? '',
  left: 0.1,
  top: (60 + (index === 0 ? 0 : 24 + index * 26)) / size.height,
  size: (index === 0 ? 24 : 13) / size.width,
  transform: 'none',
  dir: 'ltr',
  after: 'br',
  ...(page[index] === TERMS ? { link: { kind: 'external', url: 'https://example.com/terms' } } : {}),
})

const pagesOf = (size: PageSize, notes?: string): Pages => {
  const sizes = LINES.map((_, index) => (index === 0 && notes !== undefined ? { ...size, notes } : size))
  const now = { sizes, versions: sizes.map(() => 0), whole: true }
  const text = (index: number) => Promise.resolve((LINES[index] ?? []).map((_, at, page) => spanOf(page, at, size)))
  return {
    now: () => now,
    onChange: () => () => {},
    text,
    links: () => Promise.resolve([]),
    find: () => Promise.resolve(null),
    close: () => {},
    paint: async (index, density) => {
      const canvas = document.createElement('canvas')
      canvas.width = size.width * density
      canvas.height = size.height * density
      const context = canvas.getContext('2d')
      if (context === null) return canvas
      context.scale(density, density)
      context.fillStyle = 'white'
      context.fillRect(0, 0, size.width, size.height)
      context.fillStyle = '#26231f'
      context.textBaseline = 'top'
      for (const span of await text(index)) {
        context.font = `${span.size > 0.03 ? 600 : 400} ${span.size * size.width}px sans-serif`
        context.fillText(span.text, span.left * size.width, span.top * size.height)
      }
      return canvas
    },
  }
}

const NOTEBOOK: Notebook = {
  language: 'python',
  cells: [
    { kind: 'markdown', text: '# Refunds by partner\n\nOne week of refunds, by the partner who asked for them.' },
    {
      kind: 'code',
      count: 1,
      text: "import pandas as pd\n\nrefunds = pd.read_csv('refunds.csv')\nrefunds.groupby('partner').sum()",
      outputs: [
        {
          kind: 'html',
          html: '<table><thead><tr><th>partner</th><th>amount</th></tr></thead><tbody><tr><td>Globex</td><td>1,204.50</td></tr><tr><td>Initech</td><td>311.00</td></tr></tbody></table>',
        },
      ],
    },
    {
      kind: 'code',
      count: 2,
      text: 'print(refunds.total())',
      outputs: [
        {
          kind: 'error',
          name: 'AttributeError',
          message: "'DataFrame' object has no attribute 'total'",
          trace: "AttributeError: 'DataFrame' object has no attribute 'total'",
        },
      ],
    },
    { kind: 'code', count: null, text: '# Not run yet', outputs: [] },
  ],
}

const TABLE = {
  head: ['day', 'partner', 'refunds', 'amount'],
  rows: Array.from({ length: 24 }, (_, index) => [
    `2026-11-${String(index + 1).padStart(2, '0')}`,
    ['Globex', 'Initech', 'Umbrella'][index % 3] ?? '',
    String(3 + ((index * 7) % 11)),
    (40 + index * 12.5).toFixed(2),
  ]),
}

/** A table gives its rows once each, so every opening has one of its own. */
const tableOf = (): OpenTable => {
  let read = 0
  return {
    head: TABLE.head,
    total: TABLE.rows.length,
    next: (most) => Promise.resolve(TABLE.rows.slice(read, (read += most))),
    close: () => {},
  }
}

const COLUMN = 110
const ROW = 22

/** A workbook whose grid draws its cells once, where it is mounted: its scrolling and its selection are the app's own. */
const WORKBOOK: Workbook = {
  tabs: [
    { index: 0, name: 'Refunds' },
    { index: 1, name: 'Partners' },
    { index: 2, name: 'Limits' },
  ],
  first: { sheet: 0, layout: {} as never },
  show: () => Promise.resolve({} as never),
  find: () => Promise.resolve({ found: [{ sheet: 0, cell: { row: 1, col: 1 } }], more: false }),
  close: () => {},
  mount: ({ root, canvas }, _layout, events) => {
    const { clientWidth: width, clientHeight: height } = root
    const density = window.devicePixelRatio || 1
    canvas.width = width * density
    canvas.height = height * density
    canvas.style.width = `${width}px`
    canvas.style.height = `${height}px`
    const context = canvas.getContext('2d')
    if (context !== null) {
      context.scale(density, density)
      context.fillStyle = 'white'
      context.fillRect(0, 0, width, height)
      context.font = '13px sans-serif'
      context.textBaseline = 'middle'
      ;[TABLE.head, ...TABLE.rows].forEach((row, at) => {
        context.fillStyle = '#26231f'
        row.forEach((cell, column) => context.fillText(cell, column * COLUMN + 8, at * ROW + ROW / 2))
        context.fillStyle = '#e4dfd6'
        context.fillRect(0, (at + 1) * ROW, width, 1)
      })
    }
    queueMicrotask(() => {
      events.onNear([{ row: 1, col: 1, text: 'Globex' }])
      events.onCell({ name: 'B2', row: 1, col: 1 })
    })
    return { select: () => {}, zoom: () => {}, close: () => {} }
  },
}

/** Readers that open the files above, whatever they are asked for. */
export const viewedReaders: Readers = {
  pdf: () => Promise.resolve(pagesOf({ width: 612, height: 792 })),
  word: () => Promise.resolve(pagesOf({ width: 612, height: 792 })),
  slides: () => Promise.resolve(pagesOf({ width: 720, height: 405 }, 'Start with what changes for a partner.')),
  sheet: () => Promise.resolve(WORKBOOK),
  notebook: () => Promise.resolve(NOTEBOOK),
  table: () => Promise.resolve(tableOf()),
}

/** A drawing, as its own address. */
const chart = (bars: ReadonlyArray<number>) =>
  `data:image/svg+xml,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" width="480" height="280"><rect width="480" height="280" fill="#f6f2ea"/>${bars
      .map((bar, index) => `<rect x="${40 + index * 82}" y="${240 - bar}" width="54" height="${bar}" fill="#b8652f"/>`)
      .join('')}</svg>`,
  )}`

/** A notebook whose cells print what the one above doesn't: raw text, what went to stderr, a drawing and words as results. */
const PRINTED: Notebook = {
  language: 'python',
  cells: [
    { kind: 'raw', text: 'Kept as it is: refunds.csv, exported on 1 December.' },
    {
      kind: 'code',
      count: 1,
      text: 'refunds.plot.bar()',
      outputs: [
        { kind: 'text', stream: 'stdout', text: '24 days read\n' },
        { kind: 'text', stream: 'stderr', text: 'UserWarning: 2 rows have no partner\n' },
        { kind: 'picture', url: chart([60, 110, 90, 170, 200]), alt: 'Refunds by day' },
      ],
    },
    {
      kind: 'code',
      count: 2,
      text: 'Markdown(summary)',
      outputs: [{ kind: 'markdown', text: '**Globex** asked for the most, *1,204.50* in all.' }],
    },
  ],
}

/** The same readers, opening the notebook above. */
export const printedReaders: Readers = { ...viewedReaders, notebook: () => Promise.resolve(PRINTED) }

/** Readers of files with nothing in them: no cell, no row, no sheet. */
export const emptyReaders: Readers = {
  ...viewedReaders,
  notebook: () => Promise.resolve({ language: 'python', cells: [] }),
  table: () => Promise.resolve({ head: [], total: 0, next: () => Promise.resolve([]), close: () => {} }),
  sheet: () => Promise.resolve({ ...WORKBOOK, tabs: [], first: null }),
}

/** Readers that open nothing, for this reason. */
export const troubledReaders = (code: Trouble): Readers => {
  const troubled = () => Promise.reject(Object.assign(new Error(code), { code }))
  return { pdf: troubled, word: troubled, slides: troubled, sheet: troubled, notebook: troubled, table: troubled }
}

/** Readers still opening. */
export const slowReaders: Readers = (() => {
  const slow = () => new Promise<never>(() => {})
  return { pdf: slow, word: slow, slides: slow, sheet: slow, notebook: slow, table: slow }
})()

/** Readers partly through a large file. */
export const halfwayReaders: Readers = {
  ...slowReaders,
  sheet: async (_, __, onProgress) => {
    // Said only once it has taken longer than a glance.
    await new Promise((resolve) => setTimeout(resolve, 150))
    onProgress(12_400_000, 48_900_000)
    return new Promise<never>(() => {})
  },
}

export const chartNow = chart([60, 110, 90, 170, 200])
export const chartBefore = chart([60, 80, 70, 100, 120])
