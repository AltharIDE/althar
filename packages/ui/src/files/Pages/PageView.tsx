import type { Match, PageLink, Pages, PageSize } from '@althar/documents'
import { memo, useEffect, useRef, useState } from 'react'

import { cssVars } from '../../lib/dom/cssVars'
import type { FileViewerText } from '../text'
import { markMatches, textLayer, type Layer } from './layer'
import s from './Pages.module.css'

/** How long a zoom settles before its pages are painted again: until then, their pictures stretch. */
const SETTLE = 120

export interface PageViewProps {
  pages: Pages
  index: number
  size: PageSize
  version: number
  /** CSS pixels on screen to one of the page's own. */
  scale: number
  top: number
  matches: ReadonlyArray<Match>
  chosen: Match | null
  onLink: (link: PageLink) => void
  label: string
  text: FileViewerText
}

/** One page: white paper of its size at once, then its picture, then its words over it. */
export const PageView = memo(function PageView({
  pages,
  index,
  size,
  version,
  scale,
  top,
  matches,
  chosen,
  onLink,
  label,
  text: t,
}: PageViewProps) {
  const paper = useRef<HTMLDivElement>(null)
  const over = useRef<HTMLDivElement>(null)
  const [layer, setLayer] = useState<Layer | null>(null)
  const [undrawn, setUndrawn] = useState(false)
  const link = useRef(onLink)
  useEffect(() => {
    link.current = onLink
  })

  useEffect(() => {
    const given = new AbortController()
    const draw = () => {
      pages.paint(index, scale * (window.devicePixelRatio || 1), given.signal).then(
        (canvas) => {
          if (canvas === null || given.signal.aborted) return
          canvas.className = s.picture ?? ''
          canvas.setAttribute('aria-hidden', 'true')
          paper.current?.replaceChildren(canvas)
          setUndrawn(false)
        },
        () => {
          if (!given.signal.aborted) setUndrawn(true)
        },
      )
    }
    // Its first picture is drawn at once; one already there stands while the zoom settles.
    const wait = setTimeout(draw, paper.current?.firstChild == null ? 0 : SETTLE)
    return () => {
      clearTimeout(wait)
      given.abort()
    }
  }, [pages, index, scale, version])

  useEffect(() => {
    let gone = false
    Promise.all([pages.text(index), pages.links(index)]).then(
      ([spans, areas]) => {
        if (gone) return
        const made = textLayer(spans, areas, (pressed) => link.current(pressed))
        over.current?.replaceChildren(made.root)
        setLayer(made)
      },
      () => {},
    )
    return () => {
      gone = true
    }
  }, [pages, index, version])

  useEffect(() => (layer === null ? undefined : markMatches(layer, matches, chosen)), [layer, matches, chosen])

  const width = size.width * scale
  return (
    <section
      className={s.page}
      aria-label={label}
      data-page={index + 1}
      style={{
        top,
        width,
        height: size.height * scale,
        ...(size.background === undefined ? {} : { background: size.background }),
        ...cssVars({ '--page-width': `${width}px` }),
      }}
    >
      <div ref={paper} className={s.paper} />
      {undrawn && <p className={s.undrawn}>{t.undrawn}</p>}
      <div ref={over} className={s.layer} />
    </section>
  )
})
