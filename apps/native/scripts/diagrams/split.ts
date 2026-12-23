/*
 * What a page that draws diagrams shares, the gallery's (inPage.ts) and the app's (live.ts): the kit's own drawing of a mermaid block
 * (packages/ui/src/thread/Markdown/drawDiagram.ts), split into its shapes, which the native kit paints as a picture,
 * and its words, which it sets as text of its own (crates/kit-reads/src/markdown/diagram.rs).
 */

import type { Drawn } from '../../../../packages/ui/src/thread/Markdown/drawDiagram'

/** A line of a diagram's words: where its box stands in the drawing, in the drawing's own pixels. */
export interface DiagramWords {
  text: string
  x: number
  y: number
  width: number
  height: number
  size: number
  weight: number
  color: string
  italic?: true
}

export interface NativeDiagram {
  svg: string
  width: number
  height: number
  words: DiagramWords[]
}

const ink = document.createElement('canvas').getContext('2d', { willReadFrequently: true })!
/** A colour as #rrggbbaa, whatever space it was written in: painted, then read back. */
const hex = (color: string) => {
  ink.clearRect(0, 0, 1, 1)
  ink.fillStyle = color
  ink.fillRect(0, 0, 1, 1)
  return `#${[...ink.getImageData(0, 0, 1, 1).data].map((channel) => channel.toString(16).padStart(2, '0')).join('')}`
}

const round = (value: number) => Math.round(value * 1000) / 1000

/** The lines of a `<text>`, each run of words on one band, as they are laid out. */
const linesOf = (text: SVGTextElement, from: DOMRect): DiagramWords[] => {
  const lines: DiagramWords[] = []
  const walker = document.createTreeWalker(text, NodeFilter.SHOW_TEXT)
  const range = document.createRange()
  for (let node = walker.nextNode() as Text | null; node; node = walker.nextNode() as Text | null) {
    const parent = node.parentElement!
    const style = getComputedStyle(parent)
    if (style.fill === 'none' || style.visibility !== 'visible') continue
    if (!/\S/.test(node.data)) {
      const last = lines.at(-1)
      if (last) last.text += ' '
      continue
    }
    range.selectNodeContents(node)
    const box = range.getBoundingClientRect()
    if (box.width === 0) continue
    const said: DiagramWords = {
      text: node.data,
      x: box.left - from.left,
      y: box.top - from.top,
      width: box.width,
      height: box.height,
      size: Number.parseFloat(style.fontSize),
      weight: Number(style.fontWeight),
      color: hex(style.fill),
      ...(style.fontStyle === 'italic' ? { italic: true as const } : {}),
    }
    const last = lines.at(-1)
    const same =
      last && Math.abs(last.y - said.y) < 1 && last.color === said.color && last.weight === said.weight && last.italic === said.italic
    if (same) {
      last.text += said.text
      last.width = said.x + said.width - last.x
    } else lines.push(said)
  }
  return lines
    .map((line) => ({ ...line, text: line.text.replace(/\s+/g, ' ').trim() }))
    .filter((line) => line.text !== '')
    .map((line) => ({ ...line, x: round(line.x), y: round(line.y), width: round(line.width), height: round(line.height) }))
}

/**
 * Says on each shape of an arrow's head what the page's rules paint it with: mermaid finds some by the end of their id
 * (`[id$="-arrowhead"]`), a selector the reader of the native kit's pictures doesn't know, and leaves them in ink.
 */
const paintHeads = (svg: SVGSVGElement) => {
  for (const shape of svg.querySelectorAll<SVGElement>('marker *')) {
    const { fill, stroke } = getComputedStyle(shape)
    shape.style.fill = fill === 'none' ? fill : hex(fill)
    shape.style.stroke = stroke === 'none' ? stroke : hex(stroke)
  }
}

/** A drawing of the kit's, split into its shapes and its words, measured where it is laid out in this page. */
export const split = (drawn: Drawn): NativeDiagram => {
  const stage = document.createElement('div')
  stage.style.cssText = 'position: absolute; left: 0; top: 0'
  stage.innerHTML = drawn.svg
  document.body.append(stage)
  try {
    const svg = stage.querySelector('svg')!
    svg.style.display = 'block'
    const from = svg.getBoundingClientRect()
    const words: DiagramWords[] = []
    for (const text of svg.querySelectorAll<SVGTextElement>('text')) {
      /* words turned or stretched stay in the picture: only upright ones are set as text */
      const at = text.getScreenCTM()!
      if (Math.abs(at.b) > 0.001 || Math.abs(at.c) > 0.001 || Math.abs(at.a - 1) > 0.001 || Math.abs(at.d - 1) > 0.001) continue
      words.push(...linesOf(text, from))
      text.remove()
    }
    paintHeads(svg)
    svg.removeAttribute('style')
    /* mermaid numbers its drawings as they come: the same drawing is the same text whichever came first */
    const id = svg.id
    const shapes = new XMLSerializer().serializeToString(svg).replaceAll(id, 'diagram')
    return { svg: shapes, width: drawn.width, height: drawn.height, words }
  } finally {
    stage.remove()
  }
}
