import { useEffect, useLayoutEffect, useRef, useState } from 'react'

import type { Size } from './state'
import { isTyping } from './keys'
import s from './Design.module.css'

/*
 * A design as it is: its own page, live, in a frame drawn at the design's
 * width and scaled to its place, so it can be scrolled, typed in and pressed
 * wherever it shows. In the app an HTML canvas is a view of its own the main
 * process lays there; here it is a frame. Frames named alike scroll together.
 */

const WIDTH: Readonly<Record<Size, number>> = { desktop: 1280, phone: 390 }
const TALL: Readonly<Record<Size, number>> = { desktop: 800, phone: 844 }

/* Frames that scroll as one, by name: the two takes of a comparison. */
const linked = new Map<string, Set<HTMLIFrameElement>>()
const link = (name: string, frame: HTMLIFrameElement) => {
  const set = linked.get(name) ?? new Set()
  linked.set(name, set.add(frame))
  return () => void set.delete(frame)
}

export function Design({
  src,
  title,
  size = 'desktop',
  fit = 'width',
  still = false,
  scroll,
  onReady,
}: {
  src: string
  title: string
  size?: Size
  /** As wide as its place, filling it down; or the design's first screen, whole, in the place. */
  fit?: 'width' | 'screen'
  /** Only to look at: no scrolling or pressing in it. */
  still?: boolean
  /** Scrolls with the others of this name. */
  scroll?: string
  onReady?: (document: Document, scale: number) => void
}) {
  const place = useRef<HTMLDivElement>(null)
  const frame = useRef<HTMLIFrameElement>(null)
  const [box, setBox] = useState({ width: 0, height: 0 })
  useLayoutEffect(() => {
    const element = place.current
    if (element === null) return
    const measure = () => setBox({ width: element.clientWidth, height: element.clientHeight })
    measure()
    const watching = new ResizeObserver(measure)
    watching.observe(element)
    return () => watching.disconnect()
  }, [])
  const width = WIDTH[size]
  // A phone is never drawn larger than it is, and is seen whole; a page fills its place across.
  const scale =
    box.width === 0
      ? 0
      : fit === 'screen' || size === 'phone'
        ? Math.min(box.width / width, box.height / TALL[size], size === 'phone' ? 1 : 9)
        : box.width / width
  const tall = fit === 'screen' || size === 'phone' ? TALL[size] : scale === 0 ? 0 : box.height / scale
  useEffect(() => {
    const element = frame.current
    if (element === null || scroll === undefined) return
    const off = link(scroll, element)
    let stop = () => {}
    const listen = () => {
      const view = element.contentWindow
      if (view === null) return
      const moved = () => {
        for (const one of linked.get(scroll) ?? []) {
          if (one === element || one.contentWindow === null) continue
          if (Math.abs(one.contentWindow.scrollY - view.scrollY) > 1) one.contentWindow.scrollTo(0, view.scrollY)
        }
      }
      view.addEventListener('scroll', moved, { passive: true })
      stop = () => view.removeEventListener('scroll', moved)
    }
    element.addEventListener('load', listen)
    if (element.contentDocument?.readyState === 'complete') listen()
    return () => {
      off()
      stop()
      element.removeEventListener('load', listen)
    }
  }, [scroll, src])
  const across = width * scale
  return (
    <div ref={place} className={`${s.place} ${still ? s.still : ''}`}>
      <div
        className={`${s.clip} ${size === 'phone' ? s.phone : ''}`}
        style={{ width: across, height: tall * scale, marginLeft: -across / 2 }}
      >
        <iframe
          ref={frame}
          title={title}
          src={src}
          className={s.frame}
          style={{ width, height: tall, left: 0, transform: `scale(${scale})` }}
          tabIndex={still ? -1 : undefined}
          scrolling={still ? 'no' : undefined}
          onLoad={(event) => {
            const inside = event.currentTarget.contentDocument
            if (inside === null) return
            // Pressed into, the design has the keyboard: the arena's keys still flip, but for what is typed in it.
            inside.addEventListener('keydown', (pressed) => {
              if (!isTyping(pressed)) window.dispatchEvent(new KeyboardEvent('keydown', { key: pressed.key, bubbles: true }))
            })
            onReady?.(inside, scale)
          }}
        />
      </div>
      <span
        className={`${s.sheet} ${size === 'phone' ? s.phone : ''}`}
        style={{ width: across, height: tall * scale, marginLeft: -across / 2 }}
        aria-hidden="true"
      />
    </div>
  )
}
