import { createCanvas } from '@napi-rs/canvas'
import { onTestFinished, vi } from 'vite-plus/test'

import type { GridEvents, GridParts } from '../../src/sheet/grid'

/** The box a grid scrolls in, on a page that lays nothing out: as large as it is told, its canvas one that draws. */
export const gridBox = (width = 500, height = 300) => {
  const root = document.createElement('div')
  const space = document.createElement('div')
  const canvas = document.createElement('canvas')
  root.tabIndex = 0
  root.append(space, canvas)
  document.body.append(root)
  const drawn = createCanvas(1, 1)
  Object.defineProperties(canvas, {
    width: { get: () => drawn.width, set: (value: number) => void (drawn.width = value) },
    height: { get: () => drawn.height, set: (value: number) => void (drawn.height = value) },
    getContext: { value: (kind: '2d') => drawn.getContext(kind) },
  })
  const size = { width, height }
  Object.defineProperties(root, {
    clientWidth: { get: () => size.width },
    clientHeight: { get: () => size.height },
    scrollTo: {
      value: ({ left, top }: { readonly left: number; readonly top: number }) => {
        root.scrollLeft = left
        root.scrollTop = top
        root.dispatchEvent(new Event('scroll'))
      },
    },
    setPointerCapture: { value: () => {} },
  })
  const resized: Array<() => void> = []
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(listener: () => void) {
        resized.push(listener)
      }
      observe() {}
      disconnect() {}
    },
  )
  onTestFinished(() => {
    root.remove()
    vi.unstubAllGlobals()
  })

  const parts: GridParts = { root, space, canvas }
  const point = (type: string, x: number, y: number, more: PointerEventInit = {}) =>
    root.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, button: 0, clientX: x, clientY: y, ...more }))
  return {
    parts,
    size,
    /** The box is made another size. */
    resize: (to: Partial<typeof size>) => {
      Object.assign(size, to)
      for (const listener of resized) listener()
    },
    point,
    press: (x: number, y: number, more: PointerEventInit = {}) => {
      point('pointerdown', x, y, more)
      point('pointerup', x, y, more)
    },
    key: (key: string, more: KeyboardEventInit = {}) => {
      const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more })
      root.dispatchEvent(event)
      return event.defaultPrevented
    },
  }
}

/** What a grid tells the viewer. */
export const heard = () => ({
  onCell: vi.fn<GridEvents['onCell']>(),
  onNear: vi.fn<GridEvents['onNear']>(),
  onLink: vi.fn<GridEvents['onLink']>(),
  onSheet: vi.fn<GridEvents['onSheet']>(),
  onCopy: vi.fn<GridEvents['onCopy']>(),
  onTrouble: vi.fn<GridEvents['onTrouble']>(),
})

/** Where a cell of the usual size is in the box, past its headers: its middle. */
export const inCell = (row: number, col: number) => [52 + col * 64 + 32, 20 + row * 20 + 10] as const
