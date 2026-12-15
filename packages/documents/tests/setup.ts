import { createCanvas, DOMMatrix, GlobalFonts, Image, ImageData, loadImage, Path2D } from '@napi-rs/canvas'

/** What a browser's worker has and Node hasn't, on a canvas that really draws, so a test reads what was painted. */
class NodeOffscreenCanvas {
  constructor(width: number, height: number) {
    const canvas = createCanvas(width, height)
    return Object.assign(canvas, {
      transferToImageBitmap: () => Object.assign(canvas, { close: () => undefined }),
    }) as never
  }
}

class NodeFontFace {
  constructor(
    readonly family: string,
    readonly source: ArrayBuffer,
  ) {}
  load() {
    GlobalFonts.register(Buffer.from(this.source), this.family)
    return Promise.resolve(this)
  }
}

Object.assign(globalThis, {
  OffscreenCanvas: NodeOffscreenCanvas,
  FontFace: NodeFontFace,
  DOMMatrix,
  Image,
  ImageData,
  Path2D,
  createImageBitmap: async (source: Blob) =>
    Object.assign(await loadImage(Buffer.from(await source.arrayBuffer())), { close: () => undefined }),
})
