import { useEffect, useRef } from 'react'

import { useLab } from '../../state'
import s from './Above.module.css'

/*
 * Words printed as the launch prints Althar's mark: a halftone of dots in the ink around them, each dot as large as
 * the letters cover its cell, coming up from the first letter to the last, and then the mark's cobalt point as their
 * full stop. With motion reduced they're simply there.
 */

interface Dot {
  readonly x: number
  readonly y: number
  readonly r: number
  /** When it starts to grow, in ms. */
  readonly at: number
}

const GROW = 380
const easeOut = (x: number) => 1 - (1 - x) ** 3
const clamp = (x: number) => Math.min(1, Math.max(0, x))

export function PrintedWords({ text, size = 60 }: { text: string; size?: number }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  // Drawn again in the other theme: its ink and cobalt are the theme's.
  const { dark } = useLab()

  useEffect(() => {
    let frame = 0
    let gone = false
    void document.fonts.ready.then(() => {
      const element = canvas.current
      const context = element?.getContext('2d')
      if (gone || !element || !context) return
      const css = getComputedStyle(element)
      const family = css.getPropertyValue('--font-display').trim() || 'sans-serif'
      const ink = css.getPropertyValue('--ink-fill').trim() || '#141417'
      const live = css.getPropertyValue('--live').trim() || '#2b3bff'
      const font = `620 ${size}px ${family}`

      // The words, set once off screen, read back as how much of each cell they cover.
      const set = document.createElement('canvas').getContext('2d', { willReadFrequently: true })
      if (!set) return
      set.font = font
      const wide = set.measureText(text).width
      const width = Math.ceil(wide + size * 0.32)
      const height = Math.ceil(size * 1.2)
      set.canvas.width = width
      set.canvas.height = height
      set.font = font
      set.fillStyle = '#000'
      set.fillText(text, 0, size)
      const cover = set.getImageData(0, 0, width, height).data
      const step = Math.max(3, Math.round(size / 15))
      const dots: Dot[] = []
      for (let y = step / 2; y < height; y += step)
        for (let x = step / 2; x < width; x += step) {
          let sum = 0
          for (const [dx, dy] of [
            [-0.25, -0.25],
            [0.25, -0.25],
            [-0.25, 0.25],
            [0.25, 0.25],
            [0, 0],
          ] as const) {
            const px = Math.min(width - 1, Math.round(x + dx * step))
            const py = Math.min(height - 1, Math.round(y + dy * step))
            sum += cover[(py * width + px) * 4 + 3]! / 255
          }
          const share = sum / 5
          if (share < 0.06) continue
          const wobble = Math.sin(x * 12.9898 + y * 78.233) * 43758.5453
          dots.push({ x, y, r: (step / 2) * Math.sqrt(share) * 1.08, at: (x / width) * 640 + (wobble - Math.floor(wobble)) * 140 })
        }
      const point = { x: wide + size * 0.16, y: size - size * 0.085, r: size * 0.085 }

      const ratio = window.devicePixelRatio || 1
      element.width = Math.round(width * ratio)
      element.height = Math.round(height * ratio)
      element.style.width = `${width}px`
      element.style.height = `${height}px`
      const end = 640 + 140 + GROW + 420
      const draw = (t: number) => {
        context.setTransform(ratio, 0, 0, ratio, 0, 0)
        context.clearRect(0, 0, width, height)
        context.fillStyle = ink
        for (const dot of dots) {
          const grown = easeOut(clamp((t - dot.at) / GROW))
          if (grown <= 0) continue
          context.beginPath()
          context.arc(dot.x, dot.y, Math.max(0.35, dot.r * grown), 0, Math.PI * 2)
          context.fill()
        }
        const lit = easeOut(clamp((t - (end - 420)) / 360))
        if (lit > 0) {
          context.fillStyle = live
          context.beginPath()
          context.arc(point.x, point.y, point.r * lit, 0, Math.PI * 2)
          context.fill()
        }
      }
      if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
        draw(end)
        return
      }
      let start: number | null = null
      const tick = (now: number) => {
        start ??= now
        draw(now - start)
        if (now - start < end) frame = requestAnimationFrame(tick)
      }
      frame = requestAnimationFrame(tick)
    })
    return () => {
      gone = true
      cancelAnimationFrame(frame)
    }
  }, [text, size, dark])

  return <canvas ref={canvas} className={s.words} role="img" aria-label={text} />
}
