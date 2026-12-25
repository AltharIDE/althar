import { useEffect, useRef, useState } from 'react'

import { words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import { useReducedMotion } from '../../lib/motion/motion'
import { useTheme } from '../../lib/dom/theme'
import s from './ArtifactDrawing.module.css'

/*
 * An artifact while its chat draws the first version, and nothing is
 * published yet (ADR-104): boards printed in the halftone of Althar's mark,
 * and rings going out from its cobalt point across them, the boards glinting
 * as each passes. Its room's canvas shows it large, with what it is under the
 * boards; the thread that started it shows it small in its picture.
 *
 * It lays itself out again whenever its place changes size, and carries on
 * from where it was: a row of boards where the place is wide, two by two
 * where it is tall, its dots scaled to the boards, the words under them. The
 * boards are drawn once to a picture of their own; each frame draws that and
 * only the dots a ring is passing over, at most thirty times a second, and
 * none while it is out of sight or the window is hidden. With motion reduced
 * it is still: the boards, a ring half way out. Decoration, but for its words.
 */

export const artifactDrawingText = words.kit.thread.artifactDrawing

export type ArtifactDrawingScale = 'room' | 'card'

export interface ArtifactDrawingProps {
  /** Large in the artifact's room, with its words; small in a thread's picture, without. */
  scale: ArtifactDrawingScale
  /** In the room: what it is. */
  title?: string
  /** Still whatever the system says, as a screenshot wants it. */
  still?: boolean
  className?: string
  text?: Partial<typeof artifactDrawingText>
}

interface Box {
  readonly x: number
  readonly y: number
  readonly w: number
  readonly h: number
}

interface Dot {
  readonly x: number
  readonly y: number
  readonly r: number
  /** How far from the point, 0 to 1 of the furthest. */
  readonly d: number
}

/** Where everything goes in a place of a size, worked out again only as it changes. */
export interface DrawingPlan {
  readonly width: number
  readonly height: number
  readonly boards: ReadonlyArray<Box>
  readonly pitch: number
  readonly point: { readonly x: number; readonly y: number; readonly r: number }
  /** The boards' dots, set; and the field's around them, shown only as a ring passes. */
  readonly dots: ReadonlyArray<Dot>
  readonly field: ReadonlyArray<Dot>
  /** Where the words go under the boards; and whether the place is small. */
  readonly wordsTop: number
  readonly small: boolean
}

/** Boards in units: portrait frames and one landscape, as a set of directions often is. */
const P = { w: 0.46, h: 1 }
const L = { w: 1.25, h: 0.78 }
const GAP = 0.12

/** The boards in a box: a row of four where that lets them be larger, two by two where that does. */
export const arrange = (art: Box, most: number): ReadonlyArray<Box> => {
  const rowW = P.w * 3 + L.w + GAP * 3
  const rowU = Math.min(art.w / rowW, art.h / P.h, most)
  const gridW = P.w + L.w + GAP
  const gridH = P.h * 2 + GAP
  const gridU = Math.min(art.w / gridW, art.h / gridH, most)
  if (rowU >= gridU * 0.92) {
    let x = art.x + (art.w - rowW * rowU) / 2
    const middle = art.y + art.h / 2
    return [P, P, L, P].map((one) => {
      const box = { x, y: middle - (one.h * rowU) / 2, w: one.w * rowU, h: one.h * rowU }
      x += (one.w + GAP) * rowU
      return box
    })
  }
  const left = art.x + (art.w - gridW * gridU) / 2
  const top = art.y + (art.h - gridH * gridU) / 2
  const row = (y: number, first: typeof P, second: typeof P) => [
    { x: left, y: y + ((P.h - first.h) * gridU) / 2, w: first.w * gridU, h: first.h * gridU },
    { x: left + (first.w + GAP) * gridU, y: y + ((P.h - second.h) * gridU) / 2, w: second.w * gridU, h: second.h * gridU },
  ]
  return [...row(top, P, L), ...row(top + (P.h + GAP) * gridU, L, P)]
}

/** How dark a board is at a point of it: its headline and a button darkest, a block, the rest pale; darker toward the foot. */
const toneAt = (board: Box, x: number, y: number) => {
  const down = (y - board.y) / board.h
  const across = (x - board.x) / board.w
  if (down > 0.07 && down < 0.17 && across > 0.1 && across < 0.8) return 0.85
  if (down > 0.8 && down < 0.88 && across > 0.12 && across < 0.5) return 0.7
  if (down > 0.26 && down < 0.76 && across > 0.1 && across < 0.9) return 0.38 + down * 0.3
  return 0.1 + down * 0.1
}

/** A screen of dots over a box, turned 15° as the mark's halftone is, keeping those `tone` gives a tone. */
const screen = (box: Box, pitch: number, centre: { x: number; y: number }, far: number, tone: (x: number, y: number) => number | null) => {
  const a = (15 * Math.PI) / 180
  const reach =
    Math.ceil(Math.hypot(box.w, box.h) / pitch / 2 + Math.hypot(box.x + box.w / 2 - centre.x, box.y + box.h / 2 - centre.y) / pitch) + 2
  const out: Array<Dot> = []
  for (let i = -reach; i <= reach; i++)
    for (let k = -reach; k <= reach; k++) {
      const x = centre.x + (i * Math.cos(a) - k * Math.sin(a)) * pitch
      const y = centre.y + (i * Math.sin(a) + k * Math.cos(a)) * pitch
      if (x < box.x - pitch || x > box.x + box.w + pitch || y < box.y - pitch || y > box.y + box.h + pitch) continue
      const kept = tone(x, y)
      if (kept === null) continue
      out.push({ x, y, r: (pitch / 2) * Math.sqrt(kept) * 0.95, d: Math.min(1, Math.hypot(x - centre.x, y - centre.y) / far) })
    }
  return out
}

/** Where everything goes in a place `width` by `height`. */
export const planOf = (width: number, height: number, scale: ArtifactDrawingScale): DrawingPlan => {
  const card = scale === 'card'
  const small = card || height < 360 || width < 440
  const pad = card ? 16 : Math.max(20, Math.min(width, height) * 0.08)
  const words = card ? 0 : small ? 46 : 76
  const between = card ? 0 : small ? 14 : 30
  const room = { x: pad, y: pad, w: Math.max(40, width - pad * 2), h: Math.max(40, height - pad * 2 - words - between) }
  // Never so large they shout: a board is at most this tall, a share of the place's own.
  const placed = arrange(room, card ? 200 : Math.min(300, height * 0.42))
  const top = Math.min(...placed.map((one) => one.y))
  const bottom = Math.max(...placed.map((one) => one.y + one.h))
  // The boards and the words under them, as one group, in the middle of the place.
  const shift = Math.max(pad, (height - (bottom - top + between + words)) / 2) - top
  const boards = placed.map((one) => ({ ...one, y: one.y + shift }))
  const left = Math.min(...boards.map((one) => one.x))
  const art = { x: left, y: top + shift, w: Math.max(...boards.map((one) => one.x + one.w)) - left, h: bottom - top }
  const unit = Math.max(...boards.map((one) => one.h))
  const pitch = card ? Math.max(2.4, Math.min(4.4, unit * 0.034)) : Math.max(3.4, Math.min(9, unit * 0.031))
  const centre = { x: art.x + art.w / 2, y: art.y + art.h / 2 }
  const far = Math.hypot(art.w, art.h) / 2
  const on = (x: number, y: number) => boards.find((one) => x > one.x && x < one.x + one.w && y > one.y && y < one.y + one.h)
  const dots = screen(art, pitch, centre, far, (x, y) => {
    const board = on(x, y)
    return board === undefined ? null : toneAt(board, x, y)
  })
  // The field: the place around the boards, clear of the words under them.
  const field = screen({ x: 0, y: 0, w: width, h: card ? height : art.y + art.h + between - 6 }, pitch, centre, far, (x, y) =>
    on(x, y) === undefined ? 0.02 : null,
  )
  return {
    width,
    height,
    boards,
    pitch,
    point: { x: centre.x, y: centre.y, r: Math.max(2, Math.min(6, unit * 0.022)) },
    dots,
    field,
    wordsTop: art.y + art.h + between,
    small,
  }
}

/** Rings go out from the point every `every` ms, crossing the boards in `crossing`; the boards come in over `intro`. */
export const RIPPLE = { every: 1800, crossing: 3200, intro: 1500, frame: 1000 / 30 } as const
/** Its still: the boards set, a ring half way out. */
export const STILL_AT = RIPPLE.intro + 900

const clamp = (x: number) => Math.min(1, Math.max(0, x))
const ease = (x: number) => 1 - (1 - clamp(x)) ** 3
/** How far out each ring is at `t`, 0 at the point to 1 past the furthest board. */
export const ringsAt = (t: number): ReadonlyArray<number> => {
  const out: Array<number> = []
  for (let n = Math.floor(t / RIPPLE.every); n >= 0 && t - n * RIPPLE.every < RIPPLE.crossing; n--)
    out.push((t - n * RIPPLE.every) / RIPPLE.crossing)
  return out
}
const WIDTH = 0.08
/** How strongly the rings at `t` lift a dot `d` from the point: 0 where none passes. */
export const waveAt = (rings: ReadonlyArray<number>, d: number) => {
  let v = 0
  for (const r of rings) v += Math.exp(-(((d - r * 1.25) / WIDTH) ** 2)) * (1 - r)
  return Math.min(1, v)
}

type Context = CanvasRenderingContext2D

const dot = (c: Context, x: number, y: number, r: number) => {
  if (r < 0.25) return
  c.beginPath()
  c.arc(x, y, r, 0, Math.PI * 2)
  c.fill()
}

/** The boards set, as a ring leaves them: drawn once to a picture of their own, which each frame draws first. */
const baseOf = (plan: DrawingPlan, ink: string, ratio: number) => {
  const picture = document.createElement('canvas')
  picture.width = Math.round(plan.width * ratio)
  picture.height = Math.round(plan.height * ratio)
  const c = picture.getContext('2d')
  if (c === null) return null
  c.setTransform(ratio, 0, 0, ratio, 0, 0)
  c.fillStyle = ink
  c.globalAlpha = 0.45
  for (const one of plan.dots) dot(c, one.x, one.y, one.r * 0.72)
  return picture
}

/** One frame at `t` ms: the boards as they come in, the dots a ring is passing over lifted, the field where it passes, the point. */
const draw = (c: Context, plan: DrawingPlan, base: HTMLCanvasElement | null, t: number, ink: string, live: string) => {
  c.clearRect(0, 0, plan.width, plan.height)
  const shown = ease(t / RIPPLE.intro)
  const rings = ringsAt(t)
  c.fillStyle = ink
  if (base !== null && shown >= 1) {
    c.globalAlpha = 1
    c.drawImage(base, 0, 0, plan.width, plan.height)
  }
  for (const one of plan.dots) {
    const w = waveAt(rings, one.d)
    // Set, and no ring on it: the picture has it already.
    if (base !== null && shown >= 1 && w < 0.03) continue
    c.globalAlpha = 0.45 + 0.35 * w
    dot(c, one.x, one.y, one.r * shown * (0.72 + 0.4 * w))
  }
  c.globalAlpha = 0.3
  for (const one of plan.field) {
    const w = waveAt(rings, one.d)
    if (w >= 0.03) dot(c, one.x, one.y, (plan.pitch / 2) * Math.sqrt(0.2 * w))
  }
  c.globalAlpha = 1
  c.fillStyle = live
  dot(c, plan.point.x, plan.point.y, plan.point.r * (1 + 0.6 * Math.exp(-(t % RIPPLE.every) / 260)))
}

export function ArtifactDrawing({ scale, title, still = false, className, text }: ArtifactDrawingProps) {
  const t = { ...artifactDrawingText, ...text }
  const place = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const theme = useTheme()
  const reduced = useReducedMotion()
  const moving = !still && !reduced
  const [under, setUnder] = useState<{ readonly top: number; readonly small: boolean } | null>(null)
  useEffect(() => {
    const holder = place.current
    const element = canvas.current
    const context = element?.getContext('2d')
    if (!holder || !element || !context) return
    let plan: DrawingPlan | null = null
    let base: HTMLCanvasElement | null = null
    let started: number | null = null
    let last = -Infinity
    let frame = 0
    let seen = true
    const colours = () => {
      const css = getComputedStyle(element)
      return { ink: css.getPropertyValue('--ink-fill').trim() || '#141417', live: css.getPropertyValue('--live').trim() || '#2b3bff' }
    }
    let { ink, live } = colours()
    // Laid out again whenever its place changes size, carrying on from where it was.
    const lay = () => {
      const { width, height } = holder.getBoundingClientRect()
      if (width < 1 || height < 1) return
      const ratio = window.devicePixelRatio || 1
      element.width = Math.round(width * ratio)
      element.height = Math.round(height * ratio)
      context.setTransform(ratio, 0, 0, ratio, 0, 0)
      ;({ ink, live } = colours())
      plan = planOf(width, height, scale)
      base = baseOf(plan, ink, ratio)
      const laid = { top: plan.wordsTop, small: plan.small }
      setUnder((was) => (was !== null && was.top === laid.top && was.small === laid.small ? was : laid))
      if (!moving) draw(context, plan, base, STILL_AT, ink, live)
    }
    const watching = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(lay)
    watching?.observe(holder)
    lay()
    if (!moving) return () => watching?.disconnect()
    // Out of sight, or the window hidden: no frames.
    const sight =
      typeof IntersectionObserver === 'undefined'
        ? null
        : new IntersectionObserver((entries) => {
            seen = entries.some((entry) => entry.isIntersecting)
          })
    sight?.observe(holder)
    const tick = (at: number) => {
      frame = requestAnimationFrame(tick)
      if (!seen || document.hidden || plan === null || at - last < RIPPLE.frame) return
      last = at
      started ??= at
      draw(context, plan, base, at - started, ink, live)
    }
    frame = requestAnimationFrame(tick)
    return () => {
      watching?.disconnect()
      sight?.disconnect()
      cancelAnimationFrame(frame)
    }
  }, [scale, moving, theme])
  return (
    <div ref={place} className={cx(s.drawing, className)} data-scale={scale} aria-busy="true">
      <canvas ref={canvas} className={s.canvas} aria-hidden="true" />
      {scale === 'room' && under !== null && (
        <div className={s.words} data-small={under.small || undefined} style={{ top: under.top }}>
          <span className={s.kicker}>{t.kicker}</span>
          {title !== undefined && <span className={s.title}>{title}</span>}
        </div>
      )}
    </div>
  )
}
