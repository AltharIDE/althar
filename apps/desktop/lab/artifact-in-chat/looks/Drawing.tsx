import { useEffect, useRef } from 'react'

import { HalftoneMark, Light } from '@althar/ui'

import { DOTS } from '../../../../../packages/ui/src/foundations/HalftoneMark/halftone'
import { useTheme } from '../../../../../packages/ui/src/lib/theme'
import type { Look } from '../state'
import s from './Drawing.module.css'

/*
 * An artifact's first minutes, while its chat draws the first version and
 * nothing is published: the room's empty canvas, and the same look small in
 * the thread that started it. Three looks, each from Althar's own brand:
 *
 * X · Light: the launch's light stands at the foot, drifting, and the mark
 *     comes up out of it as a halftone, as the window opens.
 * Y · Drafting: a drafting sheet; the scale ruler (the mark is its section)
 *     slides along under a cobalt pen that rules in boards, one by one.
 * Z · Print: the mark, as a halftone, spills its dots out into boards, which
 *     set as a print does, then gathers them back.
 *
 * With motion reduced, or the lab's Still, each is its still: the light
 * standing, the sheet half ruled, the print set.
 */

export type Scale = 'room' | 'card' | 'thumb'

/** Boards on the ground, as fractions of the row they make: generic, as the chat hasn't said what it draws yet. */
const BOARDS = [
  { w: 0.46, h: 1 },
  { w: 0.46, h: 1 },
  { w: 1.25, h: 0.78 },
  { w: 0.46, h: 1 },
] as const

/** The boards laid out in a box: centred, a gap between, as tall as `tall` of it. */
const layout = (width: number, height: number, tall: number, gap: number) => {
  const units = BOARDS.reduce((sum, one) => sum + one.w, 0)
  const unit = Math.min((height * tall) / 1, (width * 0.86 - gap * (BOARDS.length - 1)) / units)
  const total = units * unit + gap * (BOARDS.length - 1)
  let x = (width - total) / 2
  const middle = height / 2
  return BOARDS.map((one) => {
    const box = { x, y: middle - (one.h * unit) / 2, w: one.w * unit, h: one.h * unit }
    x += one.w * unit + gap
    return box
  })
}

export interface DrawingProps {
  readonly look: Look
  readonly scale: Scale
  readonly still: boolean
  /** In the room: what it is, and what its chat is at. */
  readonly title?: string
  readonly now?: string | null
}

export function Drawing({ look, scale, still, title, now }: DrawingProps) {
  return (
    <div className={s.drawing} data-look={look} data-scale={scale} data-still={still || undefined} aria-busy="true">
      {look === 'x' ? (
        <LightLook scale={scale} still={still} />
      ) : look === 'y' ? (
        <Drafting scale={scale} still={still} />
      ) : (
        <Print scale={scale} still={still} />
      )}
      {scale === 'room' && (
        <div className={s.words}>
          <span className={s.kicker}>First version</span>
          {title !== undefined && <span className={s.title}>{title}</span>}
          {now != null && (
            <span className={s.now} data-moving={!still || undefined}>
              {now}
            </span>
          )}
        </div>
      )}
    </div>
  )
}

/* ---- X · Light ---------------------------------------------------------- */

function LightLook({ scale, still }: { scale: Scale; still: boolean }) {
  const mark = scale === 'room' ? 128 : scale === 'card' ? 44 : 18
  return (
    <div className={s.lightLook}>
      <Light height={scale === 'room' ? 0.5 : scale === 'card' ? 0.62 : 0.8} motion={still ? 'still' : 'drift'} />
      <div className={s.markPlace}>
        <HalftoneMark size={mark} rise={!still} />
      </div>
    </div>
  )
}

/* ---- Y · Drafting --------------------------------------------------------- */

const DRAFT = { each: 1100, hold: 1600, fade: 700 } as const

function Drafting({ scale, still }: { scale: Scale; still: boolean }) {
  const host = useRef<HTMLDivElement>(null)
  const svg = useRef<SVGSVGElement>(null)
  useEffect(() => {
    const root = host.current
    const drawing = svg.current
    if (root === null || drawing === null) return
    const { width, height } = root.getBoundingClientRect()
    if (width < 1 || height < 1) return
    drawing.setAttribute('viewBox', `0 0 ${width} ${height}`)
    const tall = scale === 'room' ? 0.4 : scale === 'card' ? 0.62 : 0.7
    const gap = scale === 'room' ? 22 : scale === 'card' ? 12 : 3
    const boxes = layout(width, height * (scale === 'room' ? 0.86 : 1), tall, gap)
    const ns = 'http://www.w3.org/2000/svg'
    drawing.replaceChildren()
    const cycle = DRAFT.each * boxes.length + DRAFT.hold + DRAFT.fade
    const runs: Animation[] = []
    const lines = scale !== 'thumb'
    // The ruler, under the boards: the scale ruler's long face, with its ticks.
    const rulerY = boxes[0]!.y + Math.max(...boxes.map((b) => b.h)) + (scale === 'room' ? 26 : 9)
    const ruler = document.createElementNS(ns, 'g')
    ruler.setAttribute('class', s.ruler ?? '')
    const rulerLength = scale === 'room' ? 220 : 90
    if (scale !== 'thumb') {
      const bar = document.createElementNS(ns, 'rect')
      bar.setAttribute('x', '0')
      bar.setAttribute('y', String(rulerY))
      bar.setAttribute('width', String(rulerLength))
      bar.setAttribute('height', scale === 'room' ? '16' : '8')
      bar.setAttribute('rx', '2')
      ruler.append(bar)
      for (let t = 0; t <= rulerLength; t += scale === 'room' ? 8 : 6) {
        const tick = document.createElementNS(ns, 'line')
        const long = t % (scale === 'room' ? 40 : 30) === 0
        tick.setAttribute('x1', String(t + 2))
        tick.setAttribute('x2', String(t + 2))
        tick.setAttribute('y1', String(rulerY))
        tick.setAttribute('y2', String(rulerY + (long ? (scale === 'room' ? 8 : 4) : scale === 'room' ? 4 : 2)))
        ruler.append(tick)
      }
      drawing.append(ruler)
    }
    const pen = document.createElementNS(ns, 'circle')
    pen.setAttribute('r', scale === 'room' ? '4' : scale === 'card' ? '2.5' : '1.4')
    pen.setAttribute('class', s.pen ?? '')
    boxes.forEach((box, i) => {
      const group = document.createElementNS(ns, 'g')
      const outline = document.createElementNS(ns, 'path')
      const d = `M ${box.x} ${box.y} h ${box.w} v ${box.h} h ${-box.w} Z`
      const length = 2 * (box.w + box.h)
      outline.setAttribute('d', d)
      outline.setAttribute('class', s.outline ?? '')
      outline.style.strokeDasharray = `${length}`
      outline.style.strokeDashoffset = `${length}`
      group.append(outline)
      // Its headline and a block, scribbled in once it is ruled.
      const marks: Array<SVGElement> = []
      if (lines) {
        const pad = Math.max(4, box.w * 0.12)
        const rows = [
          { x: box.x + pad, y: box.y + pad, w: box.w * 0.7, h: Math.max(2, box.h * 0.035) },
          { x: box.x + pad, y: box.y + pad + box.h * 0.07, w: box.w * 0.45, h: Math.max(2, box.h * 0.035) },
          { x: box.x + pad, y: box.y + box.h * 0.3, w: box.w - pad * 2, h: box.h * 0.6 - pad },
        ]
        rows.forEach((row, r) => {
          const one = document.createElementNS(ns, 'rect')
          one.setAttribute('x', String(row.x))
          one.setAttribute('y', String(row.y))
          one.setAttribute('width', String(row.w))
          one.setAttribute('height', String(row.h))
          one.setAttribute('rx', String(r === 2 ? Math.min(8, row.w * 0.06) : 1))
          one.setAttribute('class', r === 2 ? (s.block ?? '') : (s.scribble ?? ''))
          group.append(one)
          marks.push(one)
        })
      }
      drawing.append(group)
      const start = (i * DRAFT.each) / cycle
      const end = ((i + 1) * DRAFT.each) / cycle
      const fadeAt = (cycle - DRAFT.fade) / cycle
      if (still) {
        // Half ruled: the boards before the last whole, the last half way round.
        const part = i < boxes.length - 1 ? 0 : 0.55
        outline.style.strokeDashoffset = `${length * part}`
        for (const mark of marks) mark.style.opacity = i < boxes.length - 1 ? '1' : '0'
        return
      }
      runs.push(
        outline.animate(
          [
            { strokeDashoffset: length, opacity: 1, offset: 0 },
            { strokeDashoffset: length, opacity: 1, offset: start },
            { strokeDashoffset: 0, opacity: 1, offset: end },
            { strokeDashoffset: 0, opacity: 1, offset: fadeAt },
            { strokeDashoffset: 0, opacity: 0, offset: 1 },
          ],
          { duration: cycle, iterations: Infinity, easing: 'linear' },
        ),
      )
      for (const [r, mark] of marks.entries())
        runs.push(
          mark.animate(
            [
              { opacity: 0, transform: 'scaleX(0.2)', offset: 0 },
              { opacity: 0, transform: 'scaleX(0.2)', offset: Math.min(fadeAt, end + r * 0.02) },
              { opacity: 1, transform: 'scaleX(1)', offset: Math.min(fadeAt, end + 0.05 + r * 0.02) },
              { opacity: 1, transform: 'scaleX(1)', offset: fadeAt },
              { opacity: 0, transform: 'scaleX(1)', offset: 1 },
            ],
            { duration: cycle, iterations: Infinity, easing: 'cubic-bezier(0.23, 1, 0.32, 1)' },
          ),
        )
    })
    // The pen goes round each board as it is ruled; the ruler slides under the one being ruled.
    drawing.append(pen)
    const corners = boxes.flatMap((box, i) => {
      const at = (f: number) => (i * DRAFT.each + f * DRAFT.each) / cycle
      const length = 2 * (box.w + box.h)
      const a = box.w / length
      const b = (box.w + box.h) / length
      const c = (2 * box.w + box.h) / length
      return [
        { transform: `translate(${box.x}px, ${box.y}px)`, offset: at(0) },
        { transform: `translate(${box.x + box.w}px, ${box.y}px)`, offset: at(a) },
        { transform: `translate(${box.x + box.w}px, ${box.y + box.h}px)`, offset: at(b) },
        { transform: `translate(${box.x}px, ${box.y + box.h}px)`, offset: at(c) },
        { transform: `translate(${box.x}px, ${box.y}px)`, offset: at(1) },
      ]
    })
    const last = boxes.at(-1)!
    if (still) {
      // The pen where the last board's ruling stopped; the ruler under it.
      pen.style.transform = `translate(${last.x + last.w}px, ${last.y + last.h * 0.6}px)`
      ruler.style.transform = `translateX(${last.x + last.w / 2 - rulerLength / 2}px)`
    } else {
      runs.push(
        pen.animate(
          [
            ...corners,
            { transform: `translate(${last.x}px, ${last.y}px)`, offset: (cycle - DRAFT.fade) / cycle },
            { transform: `translate(${boxes[0]!.x}px, ${boxes[0]!.y}px)`, offset: 1 },
          ],
          {
            duration: cycle,
            iterations: Infinity,
            easing: 'linear',
          },
        ),
      )
      runs.push(
        ruler.animate(
          [
            { transform: `translateX(${boxes[0]!.x + boxes[0]!.w / 2 - rulerLength / 2}px)`, offset: 0 },
            ...boxes.flatMap((box, i) => [
              {
                transform: `translateX(${box.x + box.w / 2 - rulerLength / 2}px)`,
                offset: (i * DRAFT.each + DRAFT.each * 0.18) / cycle,
                easing: 'linear',
              },
              {
                transform: `translateX(${box.x + box.w / 2 - rulerLength / 2}px)`,
                offset: ((i + 1) * DRAFT.each) / cycle,
                easing: 'cubic-bezier(0.22, 0.61, 0.24, 1)',
              },
            ]),
            {
              transform: `translateX(${boxes.at(-1)!.x + boxes.at(-1)!.w / 2 - rulerLength / 2}px)`,
              offset: (cycle - DRAFT.fade) / cycle,
              easing: 'cubic-bezier(0.22, 0.61, 0.24, 1)',
            },
            { transform: `translateX(${boxes[0]!.x + boxes[0]!.w / 2 - rulerLength / 2}px)`, offset: 1 },
          ],
          { duration: cycle, iterations: Infinity, easing: 'linear' },
        ),
      )
    }
    return () => runs.forEach((run) => run.cancel())
  }, [scale, still])
  return (
    <div ref={host} className={s.sheet}>
      <svg ref={svg} className={s.draft} aria-hidden="true" />
    </div>
  )
}

/* ---- Z · Print ------------------------------------------------------------ */

const PRINT = { gather: 1400, spill: 1700, hold: 2200, back: 1500 } as const

interface Speck {
  /** Where it sits in the mark, and in the boards, in px. */
  readonly mx: number
  readonly my: number
  readonly mr: number
  readonly bx: number
  readonly by: number
  readonly br: number
  /** Whether it is the mark's, travelling, or the boards' own, printing in place. */
  readonly travels: boolean
  readonly delay: number
}

const ease = (x: number) => 1 - (1 - x) ** 3
const clamp = (x: number) => Math.min(1, Math.max(0, x))

function Print({ scale, still }: { scale: Scale; still: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const theme = useTheme()
  useEffect(() => {
    const element = canvas.current
    const context = element?.getContext('2d')
    if (!element || !context) return
    const box = element.getBoundingClientRect()
    if (box.width < 1 || box.height < 1) return
    const ratio = window.devicePixelRatio || 1
    element.width = Math.round(box.width * ratio)
    element.height = Math.round(box.height * ratio)
    context.setTransform(ratio, 0, 0, ratio, 0, 0)
    const css = getComputedStyle(element)
    const ink = css.getPropertyValue('--ink-fill').trim() || '#141417'
    const live = css.getPropertyValue('--live').trim() || '#2b3bff'
    const width = box.width
    const height = box.height * (scale === 'room' ? 0.86 : 1)
    // The mark at the middle, as large as the look's scale.
    const markSize = scale === 'room' ? 120 : scale === 'card' ? 56 : 26
    const k = markSize / 24
    const ox = width / 2 - 12 * k
    const oy = height / 2 - 13 * k
    const boxes = layout(width, height, scale === 'room' ? 0.44 : 0.66, scale === 'room' ? 22 : scale === 'card' ? 12 : 3)
    const pitch = scale === 'room' ? 7 : scale === 'card' ? 4.6 : 2.4
    // The boards' lattice, turned 15° as the mark's is: a dot as dark as the board is there, lit from the upper left.
    const angle = (15 * Math.PI) / 180
    const lattice: Array<{ x: number; y: number; r: number; d: number }> = []
    const reach = Math.ceil(Math.hypot(width, height) / pitch)
    for (let a = -reach; a < reach; a++)
      for (let b = -reach; b < reach; b++) {
        const x = width / 2 + (a * Math.cos(angle) - b * Math.sin(angle)) * pitch
        const y = height / 2 + (a * Math.sin(angle) + b * Math.cos(angle)) * pitch
        const on = boxes.find((one) => x > one.x && x < one.x + one.w && y > one.y && y < one.y + one.h)
        if (on === undefined) continue
        const down = (y - on.y) / on.h
        const across = (x - on.x) / on.w
        // A headline band near the top, a block below it: the frame's own tones.
        const band = down > 0.08 && down < 0.16 && across > 0.12 && across < 0.8
        const block = down > 0.3 && down < 0.9 && across > 0.12 && across < 0.88
        const tone = band ? 0.85 : block ? 0.4 + down * 0.3 : 0.12 + down * 0.12
        lattice.push({ x, y, r: (pitch / 2) * Math.sqrt(tone) * 0.95, d: Math.hypot(x - width / 2, y - height / 2) })
      }
    const far = Math.max(...lattice.map((one) => one.d), 1)
    // Each of the mark's dots takes a place in the boards; the rest of the boards' dots print where they are.
    const order = lattice.map((_, i) => i).sort((p, q) => lattice[p]!.d - lattice[q]!.d)
    const taken = new Set<number>()
    const specks: Array<Speck> = DOTS.map((dot, i) => {
      const at = order[Math.floor((i / DOTS.length) * order.length)] ?? 0
      taken.add(at)
      const to = lattice[at]!
      return {
        mx: ox + dot.x * k,
        my: oy + dot.y * k,
        mr: Math.max(dot.r * k, 0.5),
        bx: to.x,
        by: to.y,
        br: to.r,
        travels: true,
        delay: dot.jitter[0] * 0.35,
      }
    })
    lattice.forEach((one, i) => {
      if (taken.has(i)) return
      specks.push({ mx: one.x, my: one.y, mr: 0, bx: one.x, by: one.y, br: one.r, travels: false, delay: (one.d / far) * 0.7 })
    })
    const point = { x: ox + 12 * k, y: oy + 14.4 * k, r: 1.05 * k }
    const cycle = PRINT.gather + PRINT.spill + PRINT.hold + PRINT.back
    /** How far into the boards each speck is at `t` ms: 0 the mark, 1 the boards. */
    const draw = (t: number) => {
      const phase = t % cycle
      context.clearRect(0, 0, width, box.height)
      context.fillStyle = ink
      const out =
        phase < PRINT.gather
          ? 0
          : phase < PRINT.gather + PRINT.spill
            ? (phase - PRINT.gather) / PRINT.spill
            : phase < PRINT.gather + PRINT.spill + PRINT.hold
              ? 1
              : 1 - (phase - PRINT.gather - PRINT.spill - PRINT.hold) / PRINT.back
      const going = phase < PRINT.gather + PRINT.spill + PRINT.hold
      for (const speck of specks) {
        const local = clamp((out - speck.delay * (going ? 1 : 0.4)) / (1 - speck.delay * (going ? 1 : 0.4)))
        const e = ease(local)
        if (speck.travels) {
          const x = speck.mx + (speck.bx - speck.mx) * e
          // An arc on the way, so the dots spill rather than slide.
          const y = speck.my + (speck.by - speck.my) * e - Math.sin(Math.PI * e) * (scale === 'room' ? 26 : 8)
          const r = speck.mr + (speck.br - speck.mr) * e
          context.globalAlpha = 0.8
          context.beginPath()
          context.arc(x, y, Math.max(0.4, r), 0, Math.PI * 2)
          context.fill()
        } else {
          const r = speck.br * e
          if (r < 0.2) continue
          context.globalAlpha = 0.4 + 0.35 * e
          context.beginPath()
          context.arc(speck.bx, speck.by, r, 0, Math.PI * 2)
          context.fill()
        }
      }
      // The point stays where the mark was, cobalt, and breathes while the boards print.
      const breath = 1 + 0.25 * Math.sin((t / 900) * Math.PI) * (out > 0 ? 1 : 0)
      context.globalAlpha = 1
      context.fillStyle = live
      context.beginPath()
      context.arc(point.x, point.y, point.r * breath, 0, Math.PI * 2)
      context.fill()
    }
    if (still) {
      draw(PRINT.gather + PRINT.spill + PRINT.hold / 2)
      return
    }
    let frame = 0
    let start: number | null = null
    const tick = (now: number) => {
      start ??= now
      draw(now - start)
      frame = requestAnimationFrame(tick)
    }
    frame = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(frame)
  }, [scale, still, theme])
  return <canvas ref={canvas} className={s.print} aria-hidden="true" />
}
