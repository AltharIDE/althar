import { useEffect, useRef, useState } from 'react'

import { Head } from './Head'
import x from './Loupe.module.css'
import { shot, type ShotId } from './screens'

/*
 * PROTOTYPE (heroLab), features, A, "Look closer": the app's real screens,
 * one at a time, and a glass over each that shows it at twice its size. The
 * glass rests on a feature, says what it is under the window, and goes on to
 * the next after a while; move over the window and it follows you instead,
 * the way a loupe does over a print. Where motion is turned down it stays
 * where it is until asked on.
 */

interface Stop {
  shot: ShotId
  /** Where the glass rests, in hundredths of the screen's width and height. */
  at: readonly [number, number]
  name: string
  line: string
}

const STOPS: readonly Stop[] = [
  {
    shot: 'project-home',
    at: [30, 71],
    name: 'A plan before any work',
    line: 'Ask in plain words, and the coordinator says who builds it, who reviews it and what happens once it’s done. It starts on its own unless you hold it.',
  },
  {
    shot: 'project-home',
    at: [68, 22],
    name: 'Side by side',
    line: 'Each task runs in a worktree of its own, so no two agents ever work in the same files.',
  },
  {
    shot: 'review-code',
    at: [36, 35],
    name: 'Findings where they belong',
    line: 'Another lab reviews the change. Each finding sits under the line it’s about, the worst first.',
  },
  {
    shot: 'browser',
    at: [81, 40],
    name: 'A browser, built in',
    line: 'The lead tries what it built in the page beside you, and you can point at anything on it.',
  },
  {
    shot: 'automations',
    at: [30, 54],
    name: 'Work that starts itself',
    line: 'A nightly bump, a Monday review: on a schedule, on your computer, while Althar is open.',
  },
  { shot: 'home', at: [30, 42], name: 'Only what needs you', line: 'Every project’s questions and changes to accept, on one page.' },
]

/** How much closer the glass shows it than the window does. */
const ZOOM = 2
const STEP = 6500

const two = (n: number) => String(n).padStart(2, '0')

export function Loupe() {
  const [at, setAt] = useState(0)
  /** Where the pointer is over the window, while it is, in fractions of its size. */
  const [pointer, setPointer] = useState<{ x: number; y: number } | null>(null)
  const frame = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(0)
  // Read once: it changes only what runs after the first paint, never what's drawn.
  const [still] = useState(() => typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches)

  const stop = STOPS[at]!
  const screen = shot(stop.shot)
  const height = width * (screen.height / screen.width)

  useEffect(() => {
    const el = frame.current
    if (!el) return
    const watch = new ResizeObserver(([e]) => setWidth(e?.contentRect.width ?? 0))
    watch.observe(el)
    return () => watch.disconnect()
  }, [])

  // On to the next stop after a while, never while the glass is in hand or where motion is turned down.
  useEffect(() => {
    if (pointer || still) return
    const t = window.setTimeout(() => setAt((i) => (i + 1) % STOPS.length), STEP)
    return () => window.clearTimeout(t)
  }, [at, pointer, still])

  // The next stop's close picture, fetched ahead so the glass is never empty.
  useEffect(() => {
    const next = new Image()
    next.src = shot(STOPS[(at + 1) % STOPS.length]!.shot).two
  }, [at])

  const fx = pointer ? pointer.x : stop.at[0] / 100
  const fy = pointer ? pointer.y : stop.at[1] / 100
  const px = fx * width
  const py = fy * height

  const go = (by: number) => setAt((i) => (i + by + STOPS.length) % STOPS.length)

  return (
    <section className={x.section} aria-labelledby="loupe-h">
      <Head
        id="loupe-h"
        over="Look closer"
        title="Every detail,"
        beat="considered."
        lead="Real screens from the app, under a glass at twice their size."
      />
      <div className={x.desk}>
        <div
          ref={frame}
          className={x.frame}
          style={{ height: height || undefined }}
          data-held={pointer ? '' : undefined}
          onPointerMove={(e) => {
            if (e.pointerType !== 'mouse') return
            const r = e.currentTarget.getBoundingClientRect()
            setPointer({
              x: Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)),
              y: Math.min(1, Math.max(0, (e.clientY - r.top) / r.height)),
            })
          }}
          onPointerLeave={() => setPointer(null)}
        >
          <img key={stop.shot} className={x.screen} src={screen.one} width={screen.width} height={screen.height} alt="" decoding="async" />
          {width > 0 && (
            <div
              className={x.glass}
              aria-hidden="true"
              style={{
                left: px,
                top: py,
                backgroundImage: `url(${screen.two})`,
                backgroundSize: `${width * ZOOM}px ${height * ZOOM}px`,
                backgroundPosition: `calc(var(--r) - ${px * ZOOM}px) calc(var(--r) - ${py * ZOOM}px)`,
              }}
            />
          )}
        </div>
      </div>
      <div className={x.caption}>
        <p className={x.count} aria-hidden="true">
          {two(at + 1)} <span>/ {two(STOPS.length)}</span>
        </p>
        <div className={x.words} aria-live="polite">
          <h3 className={x.name}>{stop.name}</h3>
          <p className={x.line}>{stop.line}</p>
        </div>
        <div className={x.steps}>
          <button type="button" className={x.step} aria-label="The one before" onClick={() => go(-1)}>
            ←
          </button>
          <button type="button" className={x.step} aria-label="The next one" onClick={() => go(1)}>
            →
          </button>
        </div>
      </div>
    </section>
  )
}
