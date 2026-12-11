import { type RefObject, useEffect } from 'react'

/*
 * PROTOTYPE (heroLab): the wall's boards (Wall.tsx), pushed as cards on a
 * desk are. The pointer, sliding over one, carries it some of the way it
 * moves, and turns it about where it touched it (pushed by a corner, it
 * swings; through its middle, it only slides); let go, it glides on and
 * comes to rest. However hard it's pushed, it stays near where it was laid.
 * Once the pointer leaves the wall, each eases back to its place. Only with
 * a mouse, and never where motion is asked to be reduced.
 */

/** How much of the pointer's speed a board takes while it slides over it. */
const CARRY = 0.22
/** How quickly a board takes it up, each time the pointer moves. */
const GRIP = 0.45
/** How much it turns, for where it was touched and the way the pointer went. */
const SWING = 0.022
/** What it keeps of its speed each frame, gliding. */
const GLIDE = 0.88
/** How far it may go from its place, in px and degrees, before it's held back. */
const REACH = 56
const TURN = 12

interface Card {
  el: HTMLElement
  /** How it was laid down, in degrees. */
  turn: number
  x: number
  y: number
  a: number
  vx: number
  vy: number
  va: number
}

/** Boards and notes on the stage marked `data-push` are pushed by the pointer sliding over them. */
export function usePush(box: RefObject<HTMLDivElement | null>) {
  useEffect(() => {
    const stage = box.current
    if (!stage || !matchMedia('(hover: hover) and (pointer: fine)').matches || matchMedia('(prefers-reduced-motion: reduce)').matches)
      return
    const cards = new Map<HTMLElement, Card>()
    let last: { x: number; y: number; t: number } | undefined
    let home = false
    let frame = 0
    let before = 0

    const held = (v: number, at: number, limit: number, dt: number) =>
      Math.abs(at) > limit ? v - (at - Math.sign(at) * limit) * 0.004 * dt : v
    const step = (now: number) => {
      const dt = Math.min(32, before ? now - before : 16)
      before = now
      const keep = GLIDE ** (dt / 16)
      let moving = false
      for (const c of cards.values()) {
        if (home) {
          const back = 1 - 0.9 ** (dt / 16)
          c.x -= c.x * back
          c.y -= c.y * back
          c.a -= c.a * back
          c.vx = c.vy = c.va = 0
        } else {
          c.vx = held(c.vx, c.x, REACH, dt) * keep
          c.vy = held(c.vy, c.y, REACH, dt) * keep
          c.va = held(c.va, c.a, TURN, dt) * keep
          c.x += c.vx * dt
          c.y += c.vy * dt
          c.a += c.va * dt
        }
        const still = Math.abs(c.vx) + Math.abs(c.vy) < 0.004 && Math.abs(c.va) < 0.001
        if (home && Math.abs(c.x) + Math.abs(c.y) + Math.abs(c.a) < 0.3) {
          c.el.style.transform = ''
          delete c.el.dataset.pushed
          cards.delete(c.el)
          continue
        }
        if (!still || home) moving = true
        c.el.style.transform = `translate(${c.x.toFixed(2)}px, ${c.y.toFixed(2)}px) rotate(${(c.turn + c.a).toFixed(3)}deg)`
      }
      frame = moving ? requestAnimationFrame(step) : 0
      if (!frame) before = 0
    }
    const run = () => {
      if (!frame) frame = requestAnimationFrame(step)
    }

    const move = (e: PointerEvent) => {
      if (e.pointerType !== 'mouse') return
      const was = last
      last = { x: e.clientX, y: e.clientY, t: e.timeStamp }
      if (!was || e.timeStamp <= was.t) return
      const el = e.target instanceof Element ? e.target.closest<HTMLElement>('[data-push]') : null
      if (!el || !stage.contains(el)) return
      const dt = Math.min(48, e.timeStamp - was.t)
      const vx = (e.clientX - was.x) / dt
      const vy = (e.clientY - was.y) / dt
      let c = cards.get(el)
      if (!c) {
        c = { el, turn: Number.parseFloat(el.style.getPropertyValue('--turn')) || 0, x: 0, y: 0, a: 0, vx: 0, vy: 0, va: 0 }
        cards.set(el, c)
      }
      const r = el.getBoundingClientRect()
      const nx = (e.clientX - r.left - r.width / 2) / (r.width / 2)
      const ny = (e.clientY - r.top - r.height / 2) / (r.height / 2)
      c.vx += (vx * CARRY - c.vx) * GRIP
      c.vy += (vy * CARRY - c.vy) * GRIP
      c.va += ((nx * vy - ny * vx) * SWING - c.va) * GRIP
      el.dataset.pushed = ''
      home = false
      run()
    }
    const leave = () => {
      last = undefined
      home = true
      run()
    }

    stage.addEventListener('pointermove', move)
    stage.addEventListener('pointerleave', leave)
    return () => {
      stage.removeEventListener('pointermove', move)
      stage.removeEventListener('pointerleave', leave)
      cancelAnimationFrame(frame)
      for (const c of cards.values()) {
        c.el.style.transform = ''
        delete c.el.dataset.pushed
      }
    }
  }, [box])
}
