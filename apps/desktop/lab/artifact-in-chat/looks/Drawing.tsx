import { useEffect, useRef, useState } from 'react'

import { DOTS } from '../../../../../packages/ui/src/foundations/HalftoneMark/halftone'
import { useTheme } from '../../../../../packages/ui/src/lib/theme'
import type { Print } from '../state'
import s from './Drawing.module.css'

/*
 * An artifact's first minutes, while its chat draws the first version and
 * nothing is published: the room's empty canvas, and the same look small in
 * the picture in the thread that started it. Print: the mark as the brand
 * prints it, a halftone, becoming the boards to come. Five ways:
 *
 * Spill   the mark's dots spill out into boards and set, then gather back.
 * Press   a cobalt roller passes over the mark and prints the boards behind
 *         it, then rolls back over them and sets the mark again.
 * Ripple  rings go out from the cobalt point across a field of dots; the
 *         boards glint as each ring passes.
 * Inks    two plates, ink and cobalt, each on a screen of its own angle,
 *         slide into register as a print does, corner marks and all.
 * Rain    the mark crumbles and its dots rain down; the boards stack up
 *         from the bottom, then lift away and the mark sets again.
 *
 * Every one lays itself out again whenever its place changes size: a row of
 * boards where it is wide, two by two where it is tall, its dots and the
 * mark scaled to the boards, the words under them; and carries on from
 * where it was. With motion reduced, or the lab's Still, each is its still.
 */

export type Scale = 'room' | 'card'

interface Box {
  readonly x: number
  readonly y: number
  readonly w: number
  readonly h: number
}

/** A dot of a screen: where, how big once printed, whether a headline's, and a little unevenness. */
interface Dot {
  readonly x: number
  readonly y: number
  readonly r: number
  readonly band: boolean
  /** How far from the middle, 0 to 1 of the furthest. */
  readonly d: number
  /** How far down the art, 0 to 1. */
  readonly down: number
  readonly j: number
}

/** One of the mark's dots, with the place in the boards it travels to. */
interface Speck {
  readonly mx: number
  readonly my: number
  readonly mr: number
  readonly to: number
  readonly j: number
}

interface Plan {
  readonly width: number
  readonly height: number
  readonly art: Box
  readonly pitch: number
  readonly point: { readonly x: number; readonly y: number; readonly r: number }
  /** The boards' dots, on the ink screen. */
  readonly dots: ReadonlyArray<Dot>
  /** Ripple: the field's dots around the boards. */
  readonly field: ReadonlyArray<Dot>
  /** Inks: the cobalt plate's dots, on a screen of its own. */
  readonly cobalt: ReadonlyArray<Dot>
  readonly specks: ReadonlyArray<Speck>
  readonly taken: ReadonlySet<number>
  readonly ink: string
  readonly live: string
  readonly dark: boolean
  /** Where the words go under the boards, in the room; and whether the place is small. */
  readonly wordsTop: number
  readonly small: boolean
}

/* ---- Laying it out ---------------------------------------------------- */

/** Boards in units: portrait frames and one landscape, as a set of directions often is. */
const P = { w: 0.46, h: 1 }
const L = { w: 1.25, h: 0.78 }
const GAP = 0.12

/** The boards in a box: a row of four where that lets them be larger, two by two where that does. */
const arrange = (art: Box, most: number): ReadonlyArray<Box> => {
  const rowW = P.w * 3 + L.w + GAP * 3
  const rowU = Math.min(art.w / rowW, art.h / P.h, most)
  const gridW = P.w + L.w + GAP
  const gridH = P.h * 2 + GAP
  const gridU = Math.min(art.w / gridW, art.h / gridH, most)
  if (rowU >= gridU * 0.92) {
    const u = rowU
    let x = art.x + (art.w - rowW * u) / 2
    const middle = art.y + art.h / 2
    return [P, P, L, P].map((one) => {
      const box = { x, y: middle - (one.h * u) / 2, w: one.w * u, h: one.h * u }
      x += (one.w + GAP) * u
      return box
    })
  }
  const u = gridU
  const left = art.x + (art.w - gridW * u) / 2
  const top = art.y + (art.h - gridH * u) / 2
  const row = (y: number, first: typeof P, second: typeof P) => [
    { x: left, y: y + ((P.h - first.h) * u) / 2, w: first.w * u, h: first.h * u },
    { x: left + (first.w + GAP) * u, y: y + ((P.h - second.h) * u) / 2, w: second.w * u, h: second.h * u },
  ]
  return [...row(top, P, L), ...row(top + (P.h + GAP) * u, L, P)]
}

/** How dark a board is at a point of it: its headline, a block, a button, the rest pale; darker toward the foot. */
const toneAt = (board: Box, x: number, y: number) => {
  const down = (y - board.y) / board.h
  const across = (x - board.x) / board.w
  const band = down > 0.07 && down < 0.17 && across > 0.1 && across < 0.8
  const button = down > 0.8 && down < 0.88 && across > 0.12 && across < 0.5
  const block = down > 0.26 && down < 0.76 && across > 0.1 && across < 0.9
  return { band: band || button, tone: band ? 0.85 : button ? 0.7 : block ? 0.38 + down * 0.3 : 0.1 + down * 0.1 }
}

const jitterOf = (i: number, n: number) => {
  const v = Math.sin(i * 12.9898 + n * 78.233 + 2.3) * 43758.5453
  return v - Math.floor(v)
}

/** A screen of dots over a box, turned `angle`°, keeping those `keep` gives a tone. */
const screen = (
  box: Box,
  pitch: number,
  angle: number,
  centre: { x: number; y: number },
  far: number,
  keep: (x: number, y: number) => { tone: number; band: boolean } | null,
) => {
  const a = (angle * Math.PI) / 180
  const reach =
    Math.ceil(Math.hypot(box.w, box.h) / pitch / 2 + Math.hypot(box.x + box.w / 2 - centre.x, box.y + box.h / 2 - centre.y) / pitch) + 2
  const out: Array<Dot> = []
  for (let i = -reach; i <= reach; i++)
    for (let k = -reach; k <= reach; k++) {
      const x = centre.x + (i * Math.cos(a) - k * Math.sin(a)) * pitch
      const y = centre.y + (i * Math.sin(a) + k * Math.cos(a)) * pitch
      if (x < box.x - pitch || x > box.x + box.w + pitch || y < box.y - pitch || y > box.y + box.h + pitch) continue
      const kept = keep(x, y)
      if (kept === null) continue
      out.push({
        x,
        y,
        r: (pitch / 2) * Math.sqrt(kept.tone) * 0.95,
        band: kept.band,
        d: Math.min(1, Math.hypot(x - centre.x, y - centre.y) / far),
        down: Math.min(1, Math.max(0, (y - box.y) / box.h)),
        j: jitterOf(out.length, 1),
      })
    }
  return out
}

const planOf = (width: number, height: number, scale: Scale, print: Print, colours: { ink: string; live: string; dark: boolean }): Plan => {
  const small = scale === 'card' || height < 360 || width < 440
  // Small, room enough round the boards for Two inks' corner marks.
  const pad = scale === 'card' ? (print === 'inks' ? 24 : 16) : Math.max(20, Math.min(width, height) * 0.08)
  const words = scale === 'card' ? 0 : small ? 46 : 76
  const between = scale === 'card' ? 0 : small ? 14 : 30
  const room = { x: pad, y: pad, w: width - pad * 2, h: Math.max(40, height - pad * 2 - words - between) }
  // Never so large they shout: a board is at most this tall, a share of the place's own.
  const most = scale === 'card' ? 200 : Math.min(300, height * 0.42)
  const placed = arrange(room, most)
  const top = Math.min(...placed.map((one) => one.y))
  const bottom = Math.max(...placed.map((one) => one.y + one.h))
  // The boards and the words under them, as one group, in the middle of the place.
  const group = bottom - top + between + words
  const shift = Math.max(pad, (height - group) / 2) - top
  const boards = placed.map((one) => ({ ...one, y: one.y + shift }))
  const art = { x: Math.min(...boards.map((one) => one.x)), y: top + shift, w: 0, h: bottom - top }
  const right = Math.max(...boards.map((one) => one.x + one.w))
  const artBox = { ...art, w: right - art.x }
  const unit = Math.max(...boards.map((one) => one.h))
  const pitch = scale === 'card' ? Math.max(2.4, Math.min(4.4, unit * 0.034)) : Math.max(3.4, Math.min(9, unit * 0.031))
  const centre = { x: artBox.x + artBox.w / 2, y: artBox.y + artBox.h / 2 }
  const far = Math.hypot(artBox.w, artBox.h) / 2
  const boardOf = (x: number, y: number) => boards.find((one) => x > one.x && x < one.x + one.w && y > one.y && y < one.y + one.h)
  const dots = screen(artBox, pitch, 15, centre, far, (x, y) => {
    const on = boardOf(x, y)
    return on === undefined ? null : toneAt(on, x, y)
  })
  // Ripple's field: every point of the place around the boards, faint until a ring passes; clear of the words under them.
  const fieldBottom = scale === 'card' ? height : artBox.y + artBox.h + between - 6
  const field =
    print === 'ripple'
      ? screen({ x: 0, y: 0, w: width, h: fieldBottom }, pitch, 15, centre, far, (x, y) =>
          boardOf(x, y) === undefined ? { tone: 0.02, band: false } : null,
        )
      : []
  // Inks' cobalt plate: the headlines and buttons, on a screen turned 75°, as a second colour is.
  const cobalt =
    print === 'inks'
      ? screen(artBox, pitch, 75, centre, far, (x, y) => {
          const on = boardOf(x, y)
          if (on === undefined) return null
          return toneAt(on, x, y).band ? { tone: 0.8, band: true } : null
        })
      : []
  // The mark at the middle, as large as the boards; its dots each take a place in the boards, the nearest first.
  const markSize = scale === 'card' ? Math.max(30, Math.min(56, unit * 0.4)) : Math.max(56, Math.min(150, unit * 0.5))
  const k = markSize / 24
  const ox = centre.x - 12 * k
  const oy = centre.y - 13 * k
  const inked = dots.map((one, i) => ({ one, i })).filter(({ one }) => print !== 'inks' || !one.band)
  inked.sort((p, q) => p.one.d - q.one.d)
  const taken = new Set<number>()
  const specks = DOTS.map((dot, i) => {
    const to = inked[Math.floor((i / DOTS.length) * inked.length)]?.i ?? 0
    taken.add(to)
    return { mx: ox + dot.x * k, my: oy + dot.y * k, mr: Math.max(dot.r * k, 0.5), to, j: dot.jitter[0] }
  })
  return {
    width,
    height,
    art: artBox,
    pitch,
    point: { x: ox + 12 * k, y: oy + 14.4 * k, r: Math.max(2, 1.05 * k) },
    dots,
    field,
    cobalt,
    specks,
    taken,
    ...colours,
    wordsTop: artBox.y + artBox.h + between,
    small,
  }
}

/* ---- Drawing it --------------------------------------------------------- */

const clamp = (x: number) => Math.min(1, Math.max(0, x))
const ease = (x: number) => 1 - (1 - clamp(x)) ** 3
const overshoot = (x: number) => {
  const c = 1.9
  const y = clamp(x) - 1
  return 1 + (c + 1) * y ** 3 + c * y ** 2
}
const bounce = (x: number) => {
  const n = 7.5625
  const d = 2.75
  let t = clamp(x)
  if (t < 1 / d) return n * t * t
  if (t < 2 / d) return n * (t -= 1.5 / d) * t + 0.75
  if (t < 2.5 / d) return n * (t -= 2.25 / d) * t + 0.9375
  return n * (t -= 2.625 / d) * t + 0.984375
}

type Context = CanvasRenderingContext2D

const dot = (c: Context, x: number, y: number, r: number) => {
  if (r < 0.25) return
  c.beginPath()
  c.arc(x, y, r, 0, Math.PI * 2)
  c.fill()
}

const point = (c: Context, plan: Plan, grow = 1) => {
  c.globalAlpha = 1
  c.fillStyle = plan.live
  dot(c, plan.point.x, plan.point.y, plan.point.r * grow)
}

/** The mark set, each dot `amount` of itself. */
const mark = (c: Context, plan: Plan, amount: (speck: Speck) => number, alpha = 0.85) => {
  c.fillStyle = plan.ink
  c.globalAlpha = alpha
  for (const speck of plan.specks) dot(c, speck.mx, speck.my, speck.mr * amount(speck))
}

/** Spill: the mark's dots spill out into the boards and set, the rest printing in where they are; then they gather back. */
const SPILL = { gather: 1400, spill: 1700, hold: 2200, back: 1500 } as const
const spill = (c: Context, plan: Plan, t: number) => {
  const cycle = SPILL.gather + SPILL.spill + SPILL.hold + SPILL.back
  const phase = t % cycle
  const out =
    phase < SPILL.gather
      ? 0
      : phase < SPILL.gather + SPILL.spill
        ? (phase - SPILL.gather) / SPILL.spill
        : phase < SPILL.gather + SPILL.spill + SPILL.hold
          ? 1
          : 1 - (phase - SPILL.gather - SPILL.spill - SPILL.hold) / SPILL.back
  const going = phase < SPILL.gather + SPILL.spill + SPILL.hold
  const lift = plan.pitch * 3.5
  c.fillStyle = plan.ink
  plan.dots.forEach((one, i) => {
    if (plan.taken.has(i)) return
    const lag = one.d * (going ? 0.7 : 0.28)
    const e = ease((out - lag) / (1 - lag))
    c.globalAlpha = 0.4 + 0.35 * e
    dot(c, one.x, one.y, one.r * e)
  })
  c.globalAlpha = 0.8
  for (const speck of plan.specks) {
    const to = plan.dots[speck.to]!
    const delay = speck.j * (going ? 0.35 : 0.14)
    const e = ease((out - delay) / (1 - delay))
    const x = speck.mx + (to.x - speck.mx) * e
    const y = speck.my + (to.y - speck.my) * e - Math.sin(Math.PI * e) * lift
    dot(c, x, y, Math.max(0.4, speck.mr + (to.r - speck.mr) * e))
  }
  point(c, plan, 1 + 0.25 * Math.sin((t / 900) * Math.PI) * (out > 0 ? 1 : 0))
}

/** Press: a cobalt roller passes over the mark, lifting it, and prints the boards behind it; then rolls back. */
const PRESS = { rest: 900, sweep: 2200, hold: 1600, back: 1800, after: 300 } as const
const press = (c: Context, plan: Plan, t: number) => {
  const cycle = PRESS.rest + PRESS.sweep + PRESS.hold + PRESS.back + PRESS.after
  const phase = t % cycle
  const from = plan.art.x - plan.pitch * 6
  const to = plan.art.x + plan.art.w + plan.pitch * 6
  const smooth = (x: number) => clamp(x) * clamp(x) * (3 - 2 * clamp(x))
  const forward = phase - PRESS.rest
  const backward = forward - PRESS.sweep - PRESS.hold
  const rx =
    forward < 0
      ? from
      : forward < PRESS.sweep
        ? from + (to - from) * smooth(forward / PRESS.sweep)
        : backward < 0
          ? to
          : backward < PRESS.back
            ? to - (to - from) * smooth(backward / PRESS.back)
            : from
  const rolling = (forward >= 0 && forward < PRESS.sweep) || (backward >= 0 && backward < PRESS.back)
  const reach = plan.pitch * 5
  c.fillStyle = plan.ink
  for (const one of plan.dots) {
    const e = overshoot((rx - one.x) / reach)
    c.globalAlpha = 0.45 + 0.3 * clamp(e)
    dot(c, one.x, one.y, one.r * Math.max(0, e))
  }
  mark(c, plan, (speck) => 1 - clamp((rx - speck.mx) / (plan.pitch * 3)))
  point(c, plan)
  if (!rolling) return
  // The roller: a cobalt edge, with the ink it lays fading off behind it.
  const goingRight = forward < PRESS.sweep
  const trail = plan.pitch * 9
  const top = plan.art.y - plan.pitch * 3
  const tall = plan.art.h + plan.pitch * 6
  const gradient = c.createLinearGradient(rx, 0, goingRight ? rx - trail : rx + trail, 0)
  gradient.addColorStop(0, plan.live)
  gradient.addColorStop(1, 'transparent')
  c.globalAlpha = 0.14
  c.fillStyle = gradient
  c.fillRect(goingRight ? rx - trail : rx, top, trail, tall)
  c.globalAlpha = 0.9
  c.fillStyle = plan.live
  c.fillRect(rx - 1, top, 2, tall)
}

/** Ripple: rings go out from the cobalt point across a field of dots; the boards glint as each ring passes. */
const RIPPLE = { every: 1800, crossing: 3200, intro: 1500 } as const
const ripple = (c: Context, plan: Plan, t: number) => {
  const width = 0.08
  const rings: Array<number> = []
  for (let n = Math.floor(t / RIPPLE.every); n >= 0 && t - n * RIPPLE.every < RIPPLE.crossing; n--)
    rings.push((t - n * RIPPLE.every) / RIPPLE.crossing)
  const wave = (d: number) => {
    let v = 0
    for (const r of rings) v += Math.exp(-(((d - r * 1.25) / width) ** 2)) * (1 - r)
    return Math.min(1, v)
  }
  const shown = ease(t / RIPPLE.intro)
  c.fillStyle = plan.ink
  for (const one of plan.field) {
    const w = wave(one.d)
    if (w < 0.03) continue
    c.globalAlpha = 0.3
    dot(c, one.x, one.y, (plan.pitch / 2) * Math.sqrt(0.2 * w))
  }
  for (const one of plan.dots) {
    const w = wave(one.d)
    c.globalAlpha = 0.45 + 0.35 * w
    dot(c, one.x, one.y, one.r * shown * (0.72 + 0.4 * w))
  }
  point(c, plan, 1 + 0.6 * Math.exp(-(t % RIPPLE.every) / 260))
}

/** Inks: the ink plate and the cobalt plate, out of register, slide into it; the corner marks meet; then they part. */
const INKS = { in: 600, settle: 1800, hold: 2200, part: 1000, gone: 800 } as const
const inks = (c: Context, plan: Plan, t: number) => {
  const phase = t % (INKS.in + INKS.settle + INKS.hold + INKS.part + INKS.gone)
  const off = plan.pitch * 2.4
  const settled = phase - INKS.in
  const parting = settled - INKS.settle - INKS.hold
  const spring = (x: number) => 1 - Math.exp(-5 * x) * Math.cos(9 * x)
  // How far out of register, 1 to 0 on a spring; then parting again.
  const apart =
    settled < 0 ? 1 : settled < INKS.settle ? 1 - spring(settled / INKS.settle) : parting < 0 ? 0 : 0.6 * ease(parting / INKS.part)
  const alpha = phase < INKS.in ? ease(phase / INKS.in) : parting > INKS.part ? 1 - ease((parting - INKS.part) / INKS.gone) : 1
  const inkAt = { x: -off * apart, y: -off * 0.6 * apart }
  const cobaltAt = { x: off * 1.2 * apart, y: off * 0.8 * apart }
  const over: GlobalCompositeOperation = plan.dark ? 'screen' : 'multiply'
  c.fillStyle = plan.ink
  c.globalAlpha = 0.72 * alpha
  for (const one of plan.dots) if (!one.band) dot(c, one.x + inkAt.x, one.y + inkAt.y, one.r)
  c.globalCompositeOperation = over
  c.fillStyle = plan.live
  c.globalAlpha = 0.9 * alpha
  for (const one of plan.cobalt) dot(c, one.x + cobaltAt.x, one.y + cobaltAt.y, one.r)
  // Corner marks: a ring and a cross at each corner of the art, one in each ink, meeting as the plates register.
  const r = Math.max(4, Math.min(9, plan.pitch * 1.3))
  const out = r * 2.6
  const corners = [
    { x: plan.art.x - out, y: plan.art.y - out },
    { x: plan.art.x + plan.art.w + out, y: plan.art.y - out },
    { x: plan.art.x - out, y: plan.art.y + plan.art.h + out },
    { x: plan.art.x + plan.art.w + out, y: plan.art.y + plan.art.h + out },
  ]
  const register = (at: { x: number; y: number }, colour: string) => {
    c.strokeStyle = colour
    c.lineWidth = 1
    c.globalAlpha = 0.8 * alpha
    for (const corner of corners) {
      const x = corner.x + at.x
      const y = corner.y + at.y
      c.beginPath()
      c.arc(x, y, r, 0, Math.PI * 2)
      c.moveTo(x - r * 1.6, y)
      c.lineTo(x + r * 1.6, y)
      c.moveTo(x, y - r * 1.6)
      c.lineTo(x, y + r * 1.6)
      c.stroke()
    }
  }
  c.globalCompositeOperation = 'source-over'
  register(inkAt, plan.ink)
  c.globalCompositeOperation = over
  register(cobaltAt, plan.live)
  c.globalAlpha = alpha
  c.fillStyle = plan.live
  dot(c, plan.point.x + cobaltAt.x, plan.point.y + cobaltAt.y, plan.point.r)
  c.globalCompositeOperation = 'source-over'
}

/** Rain: the mark crumbles and its dots rain down, the boards stacking from the bottom; then they lift away and the mark sets again. */
const RAIN = { rest: 700, fall: 3000, hold: 1500, lift: 1400 } as const
const rain = (c: Context, plan: Plan, t: number) => {
  const phase = t % (RAIN.rest + RAIN.fall + RAIN.hold + RAIN.lift)
  const falling = phase - RAIN.rest
  const lifting = phase - RAIN.rest - RAIN.fall - RAIN.hold
  const lift = lifting < 0 ? 0 : ease(lifting / RAIN.lift)
  const sky = plan.art.y - plan.pitch * 4
  c.fillStyle = plan.ink
  plan.dots.forEach((one, i) => {
    if (plan.taken.has(i)) return
    // The bottom first, then upward, as a pile grows.
    const p = (falling - ((1 - one.down) * 1500 + one.j * 500)) / 900
    if (p <= 0) return
    const from = sky - one.j * plan.art.h * 0.6
    const y = from + (one.y - from) * bounce(p) - lift * plan.pitch * (3 + one.j * 6)
    c.globalAlpha = (0.45 + 0.3 * clamp(p)) * (1 - lift) * clamp(p * 4)
    dot(c, one.x, y, one.r)
  })
  c.globalAlpha = 0.8 * (1 - lift)
  for (const speck of plan.specks) {
    const to = plan.dots[speck.to]!
    const p = (falling - speck.j * 260) / 1100
    const x = speck.mx + (to.x - speck.mx) * ease(p)
    const y = speck.my + (to.y - speck.my) * bounce(p) - lift * plan.pitch * (3 + speck.j * 6)
    dot(c, x, y, speck.mr + (to.r - speck.mr) * clamp(p))
  }
  // The mark sets again as the boards lift away.
  if (lifting > RAIN.lift * 0.5) mark(c, plan, () => ease((lifting - RAIN.lift * 0.5) / (RAIN.lift * 0.5)))
  point(c, plan)
}

const DRAW: Readonly<Record<Print, (c: Context, plan: Plan, t: number) => void>> = { spill, press, ripple, inks, rain }

/** When each is still, as reduced motion shows it: its own moment, so each still says which it is. */
const STILL: Readonly<Record<Print, number>> = {
  // the last of the mark's dots still on their way out
  spill: SPILL.gather + SPILL.spill * 0.72,
  // the roller part way across, the boards printed behind it, the mark half lifted
  press: PRESS.rest + PRESS.sweep * 0.58,
  // a ring half way out
  ripple: RIPPLE.intro + 900,
  // the plates just out of register, the corner marks doubled
  inks: INKS.in + INKS.settle * 0.1,
  // the bottom set, the rest still falling
  rain: RAIN.rest + 1500,
}

/* ---- The look ------------------------------------------------------------ */

export interface DrawingProps {
  readonly print: Print
  readonly scale: Scale
  readonly still: boolean
  /** In the room: what it is, and what its chat is at. */
  readonly title?: string
  readonly now?: string | null
}

export function Drawing({ print, scale, still, title, now }: DrawingProps) {
  const holder = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const theme = useTheme()
  const [words, setWords] = useState<{ top: number; small: boolean } | null>(null)
  useEffect(() => {
    const place = holder.current
    const element = canvas.current
    const context = element?.getContext('2d')
    if (!place || !element || !context) return
    let plan: Plan | null = null
    let started: number | null = null
    let frame = 0
    const draw = (t: number) => {
      if (plan === null) return
      context.clearRect(0, 0, plan.width, plan.height)
      DRAW[print](context, plan, t)
    }
    // Laid out again whenever its place changes size, carrying on from where it was.
    const lay = () => {
      const { width, height } = place.getBoundingClientRect()
      if (width < 1 || height < 1) return
      const ratio = window.devicePixelRatio || 1
      element.width = Math.round(width * ratio)
      element.height = Math.round(height * ratio)
      context.setTransform(ratio, 0, 0, ratio, 0, 0)
      const css = getComputedStyle(element)
      plan = planOf(width, height, scale, print, {
        ink: css.getPropertyValue('--ink-fill').trim() || '#141417',
        live: css.getPropertyValue('--live').trim() || '#2b3bff',
        dark: theme === 'dark',
      })
      const laid = { top: plan.wordsTop, small: plan.small }
      setWords((was) => (was !== null && was.top === laid.top && was.small === laid.small ? was : laid))
      if (still) draw(STILL[print])
    }
    const watching = new ResizeObserver(lay)
    watching.observe(place)
    lay()
    if (!still) {
      const tick = (at: number) => {
        started ??= at
        draw(at - started)
        frame = requestAnimationFrame(tick)
      }
      frame = requestAnimationFrame(tick)
    }
    return () => {
      watching.disconnect()
      cancelAnimationFrame(frame)
    }
  }, [print, scale, still, theme])
  return (
    <div ref={holder} className={s.drawing} data-scale={scale} data-print={print} aria-busy="true">
      <canvas ref={canvas} className={s.print} aria-hidden="true" />
      {scale === 'room' && words !== null && (
        <div className={s.words} data-small={words.small || undefined} style={{ top: words.top }}>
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
