import { useEffect, useRef } from 'react'

import { useLab } from '../../state'
import s from './FrontPage.module.css'

/*
 * A picture printed as a newspaper prints it, as Althar's mark is printed at the launch: dots of ink on a grid turned
 * 45°, each as large as its spot is dark (on dark paper, in light ink), and where the picture is cobalt or violet, a dot
 * of that instead, a second ink. Drawn once on a canvas, and again in the other theme.
 */

const CELL = 3.6
const TURN = Math.PI / 4

export function Halftone({ src, ratio, label }: { src: string; ratio: number; label: string }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const { dark } = useLab()
  useEffect(() => {
    const element = canvas.current
    if (element === null) return
    const image = new Image()
    let gone = false
    const draw = () => {
      if (gone) return
      const width = element.clientWidth
      const height = Math.round(width / ratio)
      const scale = window.devicePixelRatio || 1
      element.width = Math.round(width * scale)
      element.height = Math.round(height * scale)
      // The picture, covering the frame, read once.
      const source = document.createElement('canvas')
      source.width = width
      source.height = height
      const reader = source.getContext('2d', { willReadFrequently: true })!
      const cover = Math.max(width / image.width, height / image.height)
      reader.drawImage(
        image,
        (width - image.width * cover) / 2,
        (height - image.height * cover) / 2,
        image.width * cover,
        image.height * cover,
      )
      const pixels = reader.getImageData(0, 0, width, height).data
      const css = getComputedStyle(element)
      const ink = css.getPropertyValue('--t-1').trim()
      const live = css.getPropertyValue('--live').trim()
      const signal = css.getPropertyValue('--signal').trim()
      const context = element.getContext('2d')!
      context.setTransform(scale, 0, 0, scale, 0, 0)
      context.clearRect(0, 0, width, height)
      const reach = Math.hypot(width, height)
      const [cx, cy] = [width / 2, height / 2]
      for (let u = -reach / 2; u < reach / 2; u += CELL)
        for (let v = -reach / 2; v < reach / 2; v += CELL) {
          const x = cx + u * Math.cos(TURN) - v * Math.sin(TURN)
          const y = cy + u * Math.sin(TURN) + v * Math.cos(TURN)
          if (x < 0 || y < 0 || x >= width || y >= height) continue
          // The cell's colour: nine points of it, averaged.
          let [r, g, b, n] = [0, 0, 0, 0]
          for (const ox of [-1, 0, 1])
            for (const oy of [-1, 0, 1]) {
              const px = Math.min(width - 1, Math.max(0, Math.round(x + (ox * CELL) / 3)))
              const py = Math.min(height - 1, Math.max(0, Math.round(y + (oy * CELL) / 3)))
              const at = (py * width + px) * 4
              r += pixels[at]!
              g += pixels[at + 1]!
              b += pixels[at + 2]!
              n += 1
            }
          ;[r, g, b] = [r / n, g / n, b / n]
          const light = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255
          const blue = b > r + 50 && b > g + 30
          const violet = blue && r > g + 30
          // The paper stays paper; what is darker than it takes ink, more than its share. On dark paper the same, in light ink.
          const tone = blue ? 0.55 + (1 - light) * 0.5 : Math.min(1, Math.max(0, (0.93 - light) / 0.72)) ** 0.75
          const radius = (CELL / 2) * Math.sqrt(tone) * 1.12
          if (radius < 0.3) continue
          context.fillStyle = violet ? signal : blue ? live : ink
          context.beginPath()
          context.arc(x, y, radius, 0, Math.PI * 2)
          context.fill()
        }
    }
    image.onload = draw
    image.src = src
    return () => {
      gone = true
    }
  }, [src, ratio, dark])
  return <canvas ref={canvas} className={s.halftone} style={{ aspectRatio: ratio }} role="img" aria-label={label} />
}
