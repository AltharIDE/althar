import type { Match, PageLink, Pages, PageSize } from '@althar/documents'
import {
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react'

import { Bar, Find, type Finding, NOT_FINDING, Zoom } from '../FileViewer/Bar'
import { useFindKey } from '../FileViewer/findKey'
import type { FileViewerText } from '../text'
import { PageView } from './PageView'
import s from './Pages.module.css'

/** Where the person is in a document, kept while a newer version of it opens. */
export interface Place {
  /** The page at the top of the screen, and how far down it: less than 0 in the margin over the first. */
  page: number
  down: number
  /** How it is zoomed; null fits the width. */
  zoom: number | null
}

const GAP = 14
const EDGE = 20
/** A page is never drawn larger than this to fit the width: a slide in a wide panel is no poster. */
const FITS = 1.6
/** What three lines of a slide's notes take, and the gap over them. */
const NOTES = 62

const SEARCH_PAUSE = 160

/** Where each page starts, at a zoom, and where the last one ends. */
const startsOf = (sizes: ReadonlyArray<PageSize>, scale: number) => {
  const starts: Array<number> = []
  let at = EDGE
  for (const size of sizes) {
    starts.push(at)
    at += size.height * scale + GAP + (size.notes === undefined ? 0 : NOTES)
  }
  return { starts, end: at - GAP + EDGE }
}

/**
 * The page the person is on: the first with half of itself, or half the screen, showing; scrolled to the end, the last, which
 * may never reach the top.
 */
const currentOf = (
  top: number,
  scrolled: number,
  height: number,
  sizes: ReadonlyArray<PageSize>,
  { starts, end }: ReturnType<typeof startsOf>,
  scale: number,
) => {
  const last = Math.max(0, sizes.length - 1)
  if (scrolled > 0 && scrolled + height >= end - 1) return last
  const tall = (sizes[top]?.height ?? 0) * scale
  return (starts[top] ?? 0) + tall - scrolled >= Math.min(tall, height) / 2 ? top : Math.min(top + 1, last)
}

/** A document as a column of pages: scrolled, zoomed, searched and copied from. Only those near the screen are drawn. */
export function PagesView({
  pages,
  place,
  onLink,
  text: t,
}: {
  pages: Pages
  /** Kept by the viewer, so it outlives one document opening in the place of another. */
  place: RefObject<Place>
  onLink: (url: string) => void
  /** First in its bar: which version is shown, where there are two. */
  text: FileViewerText
}) {
  const now = useSyncExternalStore(pages.onChange, pages.now, pages.now)
  const desk = useRef<HTMLDivElement>(null)
  const [room, setRoom] = useState({ width: 0, height: 0 })
  const [zoom, setZoom] = useState(() => place.current.zoom)
  const [scrolled, setScrolled] = useState(0)
  const widest = useMemo(() => now.sizes.reduce((most, size) => Math.max(most, size.width), 1), [now])
  const fit = room.width === 0 ? 1 : Math.min(FITS, Math.max(0.1, (room.width - 2 * EDGE) / widest))
  const scale = zoom ?? fit

  const tops = useMemo(() => startsOf(now.sizes, scale), [now, scale])
  const pageAt = useCallback(
    (top: number) => {
      let low = 0
      let high = tops.starts.length - 1
      while (low < high) {
        const middle = (low + high + 1) >> 1
        if ((tops.starts[middle] ?? 0) <= top) low = middle
        else high = middle - 1
      }
      return low
    },
    [tops],
  )

  useLayoutEffect(() => {
    const box = desk.current
    if (box === null) return undefined
    const measure = () => setRoom({ width: box.clientWidth, height: box.clientHeight })
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(box)
    return () => watch.disconnect()
  }, [])

  const goTo = useCallback(
    (page: number, down: number, above = 0) => {
      const box = desk.current
      const size = now.sizes[page]
      if (box === null || size === undefined) return
      const top = (tops.starts[page] ?? 0) + down * size.height * scale - above
      box.scrollTop = Math.max(0, top)
      setScrolled(box.scrollTop)
    },
    [now, tops, scale],
  )
  // As its zoom, its width or its pages change, what was at the top of the screen stays there.
  const placed = useRef('')
  useLayoutEffect(() => {
    if (room.width === 0) return
    const laid = `${scale} ${tops.end}`
    if (placed.current === laid) return
    placed.current = laid
    goTo(place.current.page, place.current.down)
  }, [room.width, scale, tops.end, goTo, place])
  const onScroll = () => {
    const top = desk.current?.scrollTop ?? 0
    setScrolled(top)
    const page = pageAt(top)
    place.current = {
      ...place.current,
      page,
      down: (top - (tops.starts[page] ?? 0)) / ((now.sizes[page]?.height ?? 1) * scale),
    }
  }
  const zoomTo = (next: number | null) => {
    place.current = { ...place.current, zoom: next }
    setZoom(next)
  }

  const current = currentOf(pageAt(scrolled), scrolled, room.height, now.sizes, tops, scale)
  const first = pageAt(scrolled - room.height)
  const last = pageAt(scrolled + 2 * room.height)

  const [finding, setFinding] = useState(false)
  const [words, setWords] = useState('')
  const [found, setFound] = useState<{ matches: ReadonlyArray<Match>; done: boolean; more: boolean; at: Match | null }>({
    matches: [],
    done: true,
    more: false,
    at: null,
  })
  const open = useCallback(() => setFinding(true), [])
  useFindKey(desk, open)
  const looked = useRef({ current, goTo })
  useEffect(() => {
    looked.current = { current, goTo }
  })
  // Counts each move the person makes, so one that waits for where it goes is dropped once they have moved again.
  const moves = useRef(0)
  const moved = () => {
    moves.current += 1
  }
  const show = useCallback(
    async (match: Match) => {
      const move = (moves.current += 1)
      const spans = await pages.text(match.page).catch(() => [])
      if (moves.current !== move) return
      const box = desk.current
      looked.current.goTo(match.page, spans[match.from.span]?.top ?? 0, (box?.clientHeight ?? 0) / 3)
    },
    [pages],
  )
  useEffect(() => {
    if (words.trim() === '') return undefined
    const stopped = new AbortController()
    const start = looked.current.current
    const move = moves.current
    let shown = false
    const wait = setTimeout(() => {
      void import('@althar/documents').then(({ search }) =>
        search(pages, words, start, stopped.signal, (matches, done, more) => {
          if (stopped.signal.aborted) return
          setFound((was) => {
            const kept = was.at === null ? undefined : matches.find((one) => same(one, was.at))
            return { matches, done, more, at: kept ?? matches.find((one) => one.page >= start) ?? matches[0] ?? null }
          })
          const nearest = matches.find((one) => one.page >= start) ?? matches[0]
          if (!shown && nearest !== undefined) {
            shown = true
            if (moves.current === move) void show(nearest)
          }
        }),
      )
    }, SEARCH_PAUSE)
    return () => {
      clearTimeout(wait)
      stopped.abort()
    }
  }, [pages, words, show])
  const said: Finding =
    words.trim() === ''
      ? { ...NOT_FINDING, words }
      : {
          words,
          at: found.at === null ? 0 : found.matches.indexOf(found.at),
          count: found.matches.length,
          looking: !found.done,
          more: found.more,
        }
  const step = (by: 1 | -1) => {
    const { matches, at } = found
    const next = matches[(matches.indexOf(at as Match) + by + matches.length) % matches.length]
    if (next === undefined) return
    setFound((was) => ({ ...was, at: next }))
    void show(next)
  }
  const onPages = useMemo(() => Map.groupBy(finding ? found.matches : [], (match) => match.page), [finding, found.matches])

  // A link to a place in the document: gone to once the document has said where that is.
  const [going, setGoing] = useState<{ readonly bookmark: string } | null>(null)
  const follow = useCallback(
    (link: PageLink) => (link.kind === 'external' ? onLink(link.url) : setGoing({ bookmark: link.bookmark })),
    [onLink],
  )
  useEffect(() => {
    if (going === null) return undefined
    let gone = false
    const move = (moves.current += 1)
    pages.find(going.bookmark).then(
      (target) => {
        if (target !== null && !gone && moves.current === move) looked.current.goTo(target.index, target.top, GAP)
      },
      () => {},
    )
    return () => {
      gone = true
    }
  }, [pages, going])

  return (
    <>
      <Bar
        start={
          <>
            <PageNumber
              current={current}
              total={now.sizes.length}
              onGo={(page) => {
                moved()
                goTo(page, 0, GAP)
              }}
              text={t}
            />
          </>
        }
      >
        <Zoom scale={scale} onZoom={zoomTo} onFit={() => zoomTo(null)} fitted={zoom === null} text={t} />
        <Find
          open={finding}
          finding={said}
          onOpen={open}
          onWords={(next) => {
            setWords(next)
            setFound({ matches: [], done: false, more: false, at: null })
          }}
          onStep={step}
          onClose={() => {
            setFinding(false)
            desk.current?.focus({ preventScroll: true })
          }}
          text={t}
        />
      </Bar>
      <div
        ref={desk}
        className={s.desk}
        tabIndex={0}
        onScroll={onScroll}
        onWheel={moved}
        onPointerDown={moved}
        onKeyDown={moved}
        data-zoom={Math.round(scale * 100)}
      >
        <div className={s.column} style={{ height: tops.end, width: widest * scale + 2 * EDGE }}>
          {room.width > 0 &&
            now.sizes.slice(first, last + 1).map((size, offset) => {
              const index = first + offset
              const top = tops.starts[index] ?? 0
              return (
                <PageAndNotes key={index} top={top + size.height * scale + 10} width={size.width * scale} notes={size.notes} text={t}>
                  <PageView
                    pages={pages}
                    index={index}
                    size={size}
                    version={now.versions[index] ?? 0}
                    scale={scale}
                    top={top}
                    matches={onPages.get(index) ?? NONE}
                    chosen={found.at?.page === index ? found.at : null}
                    onLink={follow}
                    label={`${size.hidden === true ? t.slideHidden : t.page} ${index + 1}`}
                    text={t}
                  />
                </PageAndNotes>
              )
            })}
        </div>
      </div>
    </>
  )
}

const NONE: ReadonlyArray<Match> = []

const same = (a: Match, b: Match | null) =>
  b !== null && a.page === b.page && a.from.span === b.from.span && a.from.offset === b.from.offset

function PageAndNotes({
  top,
  width,
  notes,
  text: t,
  children,
}: {
  top: number
  width: number
  notes: string | undefined
  text: FileViewerText
  children: ReactNode
}) {
  return (
    <>
      {children}
      {notes !== undefined && (
        <p className={s.notes} style={{ top, width }} title={notes}>
          <b>{t.notes}</b>
          {notes}
        </p>
      )}
    </>
  )
}

/** The page it is on, of how many: typed over to go to another. */
function PageNumber({
  current,
  total,
  onGo,
  text: t,
}: {
  current: number
  total: number
  onGo: (page: number) => void
  text: FileViewerText
}) {
  const [typed, setTyped] = useState<string | null>(null)
  const field = useRef<HTMLInputElement>(null)
  // A number that changes under the person, as a move lands, stays selected: what they type takes its place, not its end.
  const typing = typed !== null
  useLayoutEffect(() => {
    if (!typing && field.current !== null && field.current === document.activeElement) field.current.select()
  }, [current, typing])
  /** To the page the field says, the one it is on too: typed again, it is where the person wants to be. */
  const go = (said: string) => {
    const page = Number(said)
    if (Number.isInteger(page) && page >= 1) onGo(Math.min(page, total) - 1)
    setTyped(null)
  }
  // Heard as input, not only as a change: the number it shows typed over it is no change to React, yet the person's all
  // the same, kept while a move that lands before their Enter changes the page under it (#1569).
  const typedIn = (event: { readonly currentTarget: HTMLInputElement }) => setTyped(event.currentTarget.value)
  return (
    <span className={s.number}>
      <input
        ref={field}
        value={typed ?? String(current + 1)}
        inputMode="numeric"
        aria-label={t.page}
        onFocus={(event) => event.target.select()}
        onInput={typedIn}
        onChange={typedIn}
        onBlur={() => setTyped(null)}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            go(event.currentTarget.value)
            event.currentTarget.select()
          } else if (event.key === 'Escape' && typed !== null) {
            event.preventDefault()
            setTyped(null)
          }
        }}
      />
      {t.of(total)}
    </span>
  )
}
