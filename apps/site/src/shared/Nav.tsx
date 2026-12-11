import { Brand, BrandMark, Logo } from '@althar/ui/foundations'
import { type CSSProperties, type RefObject, useEffect, useId, useRef, useState } from 'react'

import { LINKS } from '../content/facts'
import { DiscordMark } from './DiscordMark'
import { useHydrated, useStill } from '../lib/browser'
import { cx } from '../lib/cx'
import { useDownload } from '../lib/download'
import { useHere } from '../lib/pathname'
import { glassDrop, type GlassDrop } from './glassDrop'
import { useLightUnder } from './LightUnder'
import { scrolledAway } from './menuScroll'
import s from './Nav.module.css'

/*
 * The site's nav, the lens: a capsule of nearly clear glass floating under
 * the top edge, with the mark, the pages with the one being read marked,
 * GitHub, the download, and on a phone a Menu that drops the pages. Over
 * paper it is paper with a rim; once a head's light is under it
 * (useLightUnder) it takes the light's cobalt as smoked glass and its words
 * turn white, and over a dark section it is smoked graphite, white on it.
 *
 * Pointed at or tabbed through, the pages and GitHub have a drop of the
 * same glass under them, gliding from one to the next (glassDrop). It comes
 * in as the page opens: after the first screen, on the homepage (`opening`).
 *
 * The glass is a layer of its own beside what reads on it, never around it:
 * a box with a backdrop filter is where the boxes in it stop seeing the
 * page, and the phone's menu is glass of its own. Only opacity and
 * transforms move.
 */

export const PAGES = [
  { href: '/', name: 'Home' },
  { href: '/changelog', name: 'Changelog' },
  { href: '/docs', name: 'Docs' },
  { href: '/office-hours', name: 'Office hours' },
]

/** Whether the page has scrolled past `past` px. */
function useScrolled(past: number) {
  const [scrolled, setScrolled] = useState(false)
  useEffect(() => {
    const on = () => setScrolled(window.scrollY > past)
    on()
    window.addEventListener('scroll', on, { passive: true })
    return () => window.removeEventListener('scroll', on)
  }, [past])
  return scrolled
}

/** Where each thing on the bar comes in, one after another. */
const nth = (i: number) => ({ '--i': i }) as CSSProperties

/**
 * How the redesign's lab (home/heroLab) tries the nav at every width: the lens as it is; morph, a row across the page at
 * the top that gathers into the lens once read on; notch, a graphite capsule hanging from the window's top edge, as the
 * Mac's notch is, drawn in to the mark and the download as you read and opening again when pointed at; and three on
 * morph's row: tuck, gone as you read on and back as the lens as soon as you turn back up; where, the lens saying which
 * section you're in, a hairline along its foot for how far down the page; corners, the row leaving only the mark and
 * the download, each at its corner, once read on.
 */
export type NavLook = 'lens' | 'morph' | 'notch' | 'tuck' | 'where' | 'corners'
const LOOK: Record<NavLook, string | undefined> = {
  lens: undefined,
  morph: s.lookD,
  notch: s.lookN,
  tuck: cx(s.lookD, s.lookT),
  where: cx(s.lookD, s.lookW),
  corners: cx(s.lookD, s.lookK),
}

/** Whether to tuck the nav away, while `on`: once read past the first screen and going on down; back as soon as you turn up. */
function useTucked(on: boolean) {
  const [tucked, setTucked] = useState(false)
  useEffect(() => {
    if (!on) return
    let last = window.scrollY
    const move = () => {
      const y = window.scrollY
      if (Math.abs(y - last) < 6) return
      setTucked(y > last && y > 420)
      last = y
    }
    window.addEventListener('scroll', move, { passive: true })
    return () => window.removeEventListener('scroll', move)
  }, [on])
  return on && tucked
}

/**
 * Which section has the window's middle, by `places` (a section's id or the id of the heading it's labelled by, to its
 * name), while `on`; and how far down the page, written to `wrap` as --read, a frame at a time.
 */
function useWhere(on: boolean, places: Record<string, string> | undefined, wrap: RefObject<HTMLDivElement | null>) {
  const [name, setName] = useState<string | null>(null)
  useEffect(() => {
    if (!on || !places) return
    const io = new IntersectionObserver(
      (seen) => {
        for (const e of seen) {
          if (!e.isIntersecting) continue
          const el = e.target as HTMLElement
          // A section with no name of its own (one inside another) leaves the name as it was.
          const named = places[el.id] ?? places[el.getAttribute('aria-labelledby') ?? '']
          if (named) setName(named)
        }
      },
      // A band a hundredth of the window tall at its middle: a line of no height is crossed by nothing.
      { rootMargin: '-49.5% 0px -49.5% 0px' },
    )
    for (const section of document.querySelectorAll('main section')) io.observe(section)
    let frame = 0
    const read = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => {
        const most = document.documentElement.scrollHeight - window.innerHeight
        wrap.current?.style.setProperty('--read', String(most > 0 ? Math.min(1, window.scrollY / most) : 0))
      })
    }
    read()
    window.addEventListener('scroll', read, { passive: true })
    return () => {
      io.disconnect()
      window.removeEventListener('scroll', read)
      cancelAnimationFrame(frame)
    }
  }, [on, places, wrap])
  return on ? name : null
}

/**
 * `opening`: the page opens with its first screen coming up out of the dark, and the nav comes in after it; `look`, the
 * lab's (NavLook); `places`, for its where, the names of the page's sections.
 */
export function Nav({
  opening = false,
  look = 'lens',
  places,
}: { opening?: boolean; look?: NavLook; places?: Record<string, string> } = {}) {
  const here = useHere()
  const wrap = useRef<HTMLDivElement>(null)
  const bar = useRef<HTMLElement>(null)
  const sheetEl = useRef<HTMLDivElement>(null)
  const row = useRef<HTMLDivElement>(null)
  const drop = useRef<HTMLSpanElement>(null)
  const lens = useRef<GlassDrop>(null)
  const button = useRef<HTMLButtonElement>(null)
  const sheet = useId()
  const scrolled = useScrolled(8)
  const under = useLightUnder(bar)
  // The card hangs below the bar, so it asks for itself: over the light it is smoked cobalt, over a dark section graphite, and on paper it stays paper.
  const sheetUnder = useLightUnder(sheetEl, true)
  const [open, setOpen] = useState(false)
  // The hero's opening starts once the page's script runs; so does the nav's entrance, timed to follow it. Held still, it is simply there.
  const opened = useHydrated()
  const held = useStill()
  // The reader's own installer once known, the releases page until then. It reads Download either way: the capsule keeps its width.
  const download = useDownload()
  const tucked = useTucked(look === 'tuck')
  const where = useWhere(look === 'where', places, wrap)

  useEffect(() => {
    if (!row.current || !drop.current) return
    const made = glassDrop(row.current, drop.current)
    lens.current = made
    return () => {
      made.stop()
      lens.current = null
    }
  }, [])

  // Widened past a phone's width, the menu has nothing to drop: it closes.
  useEffect(() => {
    const phone = window.matchMedia('(max-width: 900px)')
    const on = () => {
      if (!phone.matches) setOpen(false)
    }
    phone.addEventListener('change', on)
    return () => phone.removeEventListener('change', on)
  }, [])

  // Escape closes it, and leaves you on its button. The page keeps scrolling under the card: a short move stays, and past that the menu closes. A tap beside the card closes it without following what is underneath.
  useEffect(() => {
    if (!open) return
    const openedAt = window.scrollY
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      setOpen(false)
      button.current?.focus()
    }
    const scroll = () => {
      if (scrolledAway(openedAt, window.scrollY)) setOpen(false)
    }
    const outside = (e: MouseEvent) => {
      const target = e.target
      if (!(target instanceof Node)) return
      if (bar.current?.contains(target) || sheetEl.current?.contains(target)) return
      e.preventDefault()
      e.stopPropagation()
      setOpen(false)
    }
    window.addEventListener('keydown', key)
    window.addEventListener('scroll', scroll, { passive: true })
    document.addEventListener('click', outside, true)
    return () => {
      window.removeEventListener('keydown', key)
      window.removeEventListener('scroll', scroll)
      document.removeEventListener('click', outside, true)
    }
  }, [open])

  const close = () => setOpen(false)
  return (
    <div
      ref={wrap}
      className={cx(
        s.wrap,
        LOOK[look],
        opening && s.opening,
        held && s.still,
        scrolled && s.scrolled,
        tucked && !open && s.tucked,
        under && s.lit,
        under === 'ink' && s.ink,
        open && s.open,
      )}
      data-opened={opened ? '' : undefined}
      // Tabbed on out of the menu into the page it covers, it closes.
      onBlur={(e) => {
        if (open && e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) close()
      }}
    >
      <div className={s.scrim} aria-hidden="true" />
      <header ref={bar} className={s.bar} onPointerLeave={() => lens.current?.point(null)}>
        <span className={s.glass} aria-hidden="true" />
        <span className={s.tint} aria-hidden="true" />
        <span className={s.graphite} aria-hidden="true" />
        {look === 'where' && <span className={s.read} aria-hidden="true" />}
        <div
          ref={row}
          className={s.row}
          onPointerOver={(e) => {
            if (e.pointerType === 'touch') return
            const at = e.target as Element
            const item = at.closest('[data-drop]')
            // Between two of them it stays where it was; on the mark or the download, it goes.
            if (item || at.closest('a, button')) lens.current?.point(item)
          }}
          onFocus={(e) => lens.current?.focus(e.target.matches('[data-drop]:focus-visible') ? e.target : null)}
          onBlur={() => lens.current?.focus(null)}
        >
          <span ref={drop} className={s.drop} aria-hidden="true" />
          <a className={s.mark} href="/" aria-label="Althar" style={nth(0)}>
            <Logo size={18} />
            <span>Althar</span>
          </a>
          {look === 'where' && where && (
            <span className={s.where} aria-hidden="true">
              <span key={where} className={s.place}>
                {where}
              </span>
            </span>
          )}
          <nav className={s.links} aria-label="Site">
            {PAGES.map((p, i) => (
              <a key={p.href} href={p.href} data-drop aria-current={here(p.href) ? 'page' : undefined} style={nth(1 + i)}>
                {p.name}
              </a>
            ))}
          </nav>
          <span className={s.end}>
            <a className={s.github} href={LINKS.repo} data-drop aria-label="GitHub" style={nth(1 + PAGES.length)}>
              <BrandMark brand={Brand.GitHub} size={16} />
            </a>
            <a className={s.download} href={download.href} title={download.os ? download.label : undefined} style={nth(2 + PAGES.length)}>
              <i aria-hidden="true" />
              Download
            </a>
            <button
              ref={button}
              type="button"
              className={s.menu}
              style={nth(3 + PAGES.length)}
              aria-expanded={open}
              aria-controls={sheet}
              onClick={() => setOpen(!open)}
            >
              {open ? 'Close' : 'Menu'}
            </button>
          </span>
        </div>
      </header>
      <div id={sheet} ref={sheetEl} inert={!open} className={cx(s.sheet, sheetUnder && s.lit, sheetUnder === 'ink' && s.ink)}>
        <span className={s.glass} aria-hidden="true" />
        <span className={s.tint} aria-hidden="true" />
        <span className={s.graphite} aria-hidden="true" />
        <nav aria-label="Site">
          {PAGES.map((p, i) => (
            <a key={p.href} href={p.href} style={nth(i)} onClick={close} aria-current={here(p.href) ? 'page' : undefined}>
              {p.name}
            </a>
          ))}
          <a href={LINKS.discord} style={nth(PAGES.length)} onClick={close}>
            <DiscordMark size={16} />
            Discord
          </a>
          <a href={LINKS.repo} style={nth(PAGES.length + 1)} onClick={close}>
            <BrandMark brand={Brand.GitHub} size={16} />
            GitHub
          </a>
        </nav>
      </div>
    </div>
  )
}

/** Under the nav, the first screen keeps the room it floats in. */
export function NavSpace() {
  return <div className={s.space} aria-hidden="true" />
}
