import { resolveObjectURL } from 'node:buffer'
import { createCanvas, DOMMatrix, GlobalFonts, Image, ImageData, loadImage, Path2D, type Canvas } from '@napi-rs/canvas'
import { vi } from 'vite-plus/test'

/*
 * What a browser's worker and its window have and Node hasn't, on a canvas that really draws, so a test reads what was
 * painted.
 */

// PDF.js' own build for engines older than the app's, as Node's is: the same code, with what they lack.
// @ts-expect-error -- It is only typed by its main name.
vi.mock('pdfjs-dist', () => import('pdfjs-dist/legacy/build/pdf.min.mjs'))

const bitmaps = new WeakSet<object>()

/** A picture held apart from what it was made of, as a browser's is. */
class NodeImageBitmap {
  static [Symbol.hasInstance](value: unknown) {
    return typeof value === 'object' && value !== null && bitmaps.has(value)
  }
}

const bitmapOf = (source: Canvas | Image, width: number, height: number): ImageBitmap => {
  const canvas = createCanvas(width, height)
  canvas.getContext('2d').drawImage(source, 0, 0, width, height)
  bitmaps.add(canvas)
  return Object.assign(canvas, { close: () => undefined }) as never
}

class NodeOffscreenCanvas {
  constructor(width: number, height: number) {
    const canvas = createCanvas(width, height)
    return Object.assign(canvas, { transferToImageBitmap: () => bitmapOf(canvas, canvas.width, canvas.height) }) as never
  }
}

class NodeFontFace {
  constructor(
    readonly family: string,
    readonly source: ArrayBuffer | string,
    readonly descriptors: FontFaceDescriptors = {},
  ) {}
  get weight() {
    return this.descriptors.weight ?? 'normal'
  }
  get style() {
    return this.descriptors.style ?? 'normal'
  }
  load() {
    // Words are a face of the system's own, by its name: whichever it has stands for it.
    if (typeof this.source !== 'string') GlobalFonts.register(Buffer.from(this.source), this.family)
    return Promise.resolve(this)
  }
}

/** The window's image element, which reads an address and decodes SVG, as a worker can't. */
class NodeImage {
  src = ''
  readonly drawn = new Image()
  get naturalWidth() {
    return this.drawn.naturalWidth
  }
  get naturalHeight() {
    return this.drawn.naturalHeight
  }
  async decode() {
    const blob = resolveObjectURL(this.src)
    if (blob === undefined) throw new Error('No such address')
    this.drawn.src = Buffer.from(await blob.arrayBuffer())
    await this.drawn.decode()
  }
}

Object.assign(globalThis, {
  OffscreenCanvas: NodeOffscreenCanvas,
  ImageBitmap: NodeImageBitmap,
  FontFace: NodeFontFace,
  DOMMatrix,
  Image: NodeImage,
  ImageData,
  Path2D,
  createImageBitmap: async (source: Blob | NodeImage | Canvas, { resizeWidth, resizeHeight }: ImageBitmapOptions = {}) => {
    const drawn =
      source instanceof Blob
        ? await loadImage(Buffer.from(await source.arrayBuffer()))
        : source instanceof NodeImage
          ? source.drawn
          : source
    return bitmapOf(drawn, resizeWidth ?? drawn.width, resizeHeight ?? drawn.height)
  },
})
