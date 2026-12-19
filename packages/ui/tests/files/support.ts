import type { LinkArea, Pages, PageSize, PagesNow, TextSpan, Workbook } from '@althar/documents'
import { vi } from 'vitest'

import type { Readers } from '../../src/files/readers'
import { isMac } from '../../src/foundations/keys'

/* What the viewer's readers answer, made in a test: no worker, and no library behind them. */

/** The system's find key. */
export const FIND_KEY = { key: 'f', metaKey: isMac, ctrlKey: !isMac }

/** A promise settled by the test, when it wants it to be. */
export const later = <T>() => Promise.withResolvers<T>()

/** A trouble as the readers say it: an error with its code. */
export const trouble = (code: string) => Object.assign(new Error(code), { code })

export const line = (text: string, top = 0.1, more: Partial<TextSpan> = {}): TextSpan => ({
  text,
  left: 0.1,
  top,
  size: 0.02,
  transform: 'scaleX(1)',
  dir: 'ltr',
  after: 'br',
  ...more,
})

export interface FakePages {
  /** Each page's lines. */
  readonly text: ReadonlyArray<ReadonlyArray<TextSpan>>
  readonly links?: ReadonlyArray<ReadonlyArray<LinkArea>>
  readonly sizes?: ReadonlyArray<PageSize>
  readonly whole?: boolean
  readonly paint?: Pages['paint']
  readonly find?: Pages['find']
}

export const fakePages = ({
  text,
  links = [],
  sizes = text.map(() => ({ width: 600, height: 800 })),
  whole = true,
  paint,
  find,
}: FakePages) => {
  let now: PagesNow = { sizes, versions: sizes.map(() => 0), whole }
  const listeners = new Set<() => void>()
  return {
    now: () => now,
    onChange: (listener: () => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    paint: vi.fn(paint ?? (() => Promise.resolve(document.createElement('canvas')))),
    text: vi.fn((index: number) => Promise.resolve(text[index] ?? [])),
    links: vi.fn((index: number) => Promise.resolve(links[index] ?? [])),
    find: vi.fn(find ?? (() => Promise.resolve(null))),
    close: vi.fn(),
    /** What it has laid out since. */
    change: (next: Partial<PagesNow>) => {
      now = { ...now, ...next }
      for (const listener of listeners) listener()
    },
  } satisfies Pages & { change: (next: Partial<PagesNow>) => void }
}

/** Readers that open nothing but what the test gives them. */
export const fakeReaders = (given: Partial<Readers>): Readers => {
  const none = () => Promise.reject(trouble('damaged'))
  return { pdf: none, word: none, slides: none, sheet: none, notebook: none, table: none, ...given }
}

type Mounted = Parameters<Workbook['mount']>

/** A workbook of these sheets, whose grid is only what it was asked. */
export const fakeWorkbook = (names: ReadonlyArray<string>, find?: Workbook['find']) => {
  const layout = (sheet: number) => ({ sheet }) as unknown as Mounted[1]
  const grid = { select: vi.fn(), zoom: vi.fn(), close: vi.fn() }
  const mount = vi.fn((..._asked: Mounted) => grid)
  return {
    grid,
    /** What its grid tells the viewer, as the last mounted. */
    events: () => mount.mock.lastCall![2],
    workbook: {
      tabs: names.map((name, index) => ({ index, name })),
      first: names.length === 0 ? null : { sheet: 0, layout: layout(0) },
      show: vi.fn((sheet: number) => Promise.resolve(layout(sheet))),
      mount,
      find: find ?? (() => Promise.resolve({ found: [], more: false })),
      close: vi.fn(),
    } satisfies Workbook,
  }
}

/** Gives every box a size, as jsdom lays nothing out, and answers what puts it back. */
export const roomOf = (width: number, height: number) => {
  const widths = vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(width)
  const heights = vi.spyOn(Element.prototype, 'clientHeight', 'get').mockReturnValue(height)
  return () => {
    widths.mockRestore()
    heights.mockRestore()
  }
}
