// The tiled drawings' tests are T3 Code's own of this code (MIT): credits/t3code.txt.
import { createCanvas } from '@napi-rs/canvas'
import type { DisplayPage, DisplayPrimitive } from '@betteroffice/docx/layout/render'
import { describe, expect, it, vi } from 'vite-plus/test'

import { svg } from '../../src/testing/files'
import { pictureSizes, scaleTiledPictures, withIntrinsicTiles } from '../../src/word/document'
import { createBitmapImageResolver, intrinsicSource } from '../../src/word/images'
import { colourAt } from '../support/pixels'

type Shape = Extract<DisplayPrimitive, { kind: 'shape' }>
type Fill = NonNullable<Shape['fillPaint']>

const page = (primitives: ReadonlyArray<DisplayPrimitive>, more: Partial<DisplayPage> = {}): DisplayPage => ({
  pageIndex: 0,
  width: 720,
  height: 700,
  primitives: [...primitives],
  ...more,
})
const shape = (w: number, h: number, fillPaint?: Fill): Shape =>
  ({ kind: 'shape', x: 0, y: 0, w, h, geometryPath: [], ...(fillPaint === undefined ? {} : { fillPaint }) }) as Shape
const image = (relId: string, w: number, h: number, more: object = {}) =>
  ({ kind: 'image', relId, x: 0, y: 0, w, h, ...more }) as DisplayPrimitive
const picture = (more: Partial<Fill>): Fill => ({ kind: 'picture', ...more }) as Fill
const tile = (source: string, more: Partial<Fill> = {}) => picture({ pictureSrc: source, pictureFillMode: 'tile', ...more })
const fillOf = (primitive: DisplayPrimitive | undefined) => (primitive?.kind === 'shape' ? primitive.fillPaint : undefined)

/** A bitmap of this size, which says when it is given back. */
const bitmap = (width: number, height: number) => {
  const close = vi.fn<() => void>()
  return Object.assign(new OffscreenCanvas(1, 1).transferToImageBitmap(), { width, height, close })
}

/** The pictures of a document that holds these, by their place in it. */
const resolving = (...media: ReadonlyArray<{ readonly mimeType: string; readonly bytes: Uint8Array }>) =>
  createBitmapImageResolver((token) => media[Number(token.slice(6))] ?? null)
const drawing = (width: number, height: number) => ({
  mimeType: 'image/svg+xml',
  bytes: new TextEncoder().encode(svg('#7a3ff0', width, height)),
})
const photo = async (width: number, height: number, colour: string) => {
  const canvas = createCanvas(width, height)
  canvas.getContext('2d').fillStyle = colour
  canvas.getContext('2d').fillRect(0, 0, width, height)
  return { mimeType: 'image/png', bytes: new Uint8Array(await canvas.encode('png')) }
}

describe('how large a page shows a picture', () => {
  it('is its box at the screen’s density, as large as the largest place it is in', () => {
    const sizes = pictureSizes(
      page([image('media:0', 100, 50), image('media:0', 200, 100), shape(10, 10)], {
        header: { rId: 'h', kind: 'header', y: 0, height: 20, primitives: [image('media:1', 30, 30)] },
        footer: { rId: 'f', kind: 'footer', y: 680, height: 20, primitives: [image('media:2', 30, 30)] },
        noteAreas: [{ separatorPrimitives: [image('media:3', 30, 30)], primitives: [image('media:4', 30, 30)] }, {}],
      }),
      2,
    )
    expect(Object.fromEntries(sizes)).toEqual({
      'media:0': { width: 400, height: 200 },
      ...Object.fromEntries([1, 2, 3, 4].map((at) => [`media:${at}`, { width: 60, height: 60 }])),
    })
  })

  it('counts what is cropped away, and what its frame holds more of', () => {
    const half = { left: 0.25, right: 0.25, top: 0.5 }
    expect(pictureSizes(page([image('media:0', 100, 100, { crop: half })]), 1).get('media:0')).toEqual({ width: 200, height: 200 })
    expect(pictureSizes(page([image('media:0', 100, 100, { contentFrame: { x: 0, y: 0, w: 300, h: 150 } })]), 1).get('media:0')).toEqual({
      width: 300,
      height: 150,
    })
  })

  it('counts how a shape stretches the one that fills it', () => {
    const stretched = picture({
      pictureSrc: 'media:0',
      pictureFillMode: 'stretch',
      pictureStretchRect: { left: 0.25, right: 0.25 },
      pictureSrcRect: { left: 0.25, right: 0.25, top: 0.25, bottom: 0.25 },
    })
    const sizes = pictureSizes(page([shape(480, 240, stretched), shape(300, 150, picture({ pictureRelId: 'media:1' }))]), 2)
    expect(sizes.get('media:0')).toEqual({ width: 960, height: 960 })
    expect(sizes.get('media:1')).toEqual({ width: 600, height: 300 })
  })

  it('is at most what a page needs, and none where nothing of it shows', () => {
    expect(pictureSizes(page([image('media:0', 5000, 2500)]), 2).get('media:0')).toEqual({ width: 2560, height: 1280 })
    const unseen = [
      image('media:0', 100, 100, { crop: { left: 0.5, right: 0.5 } }),
      image('media:0', 0, 100),
      image('', 100, 100),
      shape(0, 10, picture({ pictureSrc: 'media:0' })),
      shape(10, 0, picture({ pictureSrc: 'media:0' })),
      shape(10, 10, picture({})),
      shape(10, 10, tile('media:0')),
    ]
    expect(pictureSizes(page(unseen), 1).size).toBe(0)
  })
})

describe("a document's pictures", () => {
  it('are decoded from the file, once', async () => {
    const media = [await photo(4, 2, '#cc0000')]
    const read = vi.fn<(token: string) => (typeof media)[number] | null>(() => media[0] ?? null)
    const images = createBitmapImageResolver(read)
    const drawn = await images.resolve('media:0')
    expect(colourAt(drawn as ImageBitmap, 1, 1)).toBe('#cc0000')
    expect(await images.resolve('media:0')).toBe(drawn)
    expect(read).toHaveBeenCalledTimes(1)
    expect(images.vectors(new Map())).toEqual([])
  })

  it('are a grey box where they don’t read, or aren’t there', async () => {
    const images = resolving({ mimeType: 'image/png', bytes: new Uint8Array([1, 2, 3]) })
    for (const source of ['media:0', 'media:9'])
      expect(colourAt((await images.resolve(source)) as ImageBitmap, 0, 0), source).toBe('#e6e6e6')
  })

  it('are read from the document alone, and never from an address', async () => {
    const asked = vi.spyOn(globalThis, 'fetch')
    const images = resolving()
    for (const source of ['https://example.com/pixel.png', 'file:///etc/passwd', 'media:01', '/media/image1.png'])
      expect(await images.resolve(source), source).toBeNull()
    expect(asked).not.toHaveBeenCalled()
    asked.mockRestore()
    const inline = await photo(2, 2, '#00cc00')
    const address = `data:image/png;base64,${Buffer.from(inline.bytes).toString('base64')}`
    expect(colourAt((await images.resolve(address)) as ImageBitmap, 0, 0)).toBe('#00cc00')
    expect(await images.resolve('data:image/png;base64,AAAA')).toBeNull()
  })

  it('are given back once they take more than is kept, those drawn longest ago first', async () => {
    const images = resolving(await photo(1, 1, '#111111'), await photo(1, 1, '#222222'), await photo(1, 1, '#333333'), drawing(10, 10))
    const drawn = await Promise.all(['media:0', 'media:1', 'media:2'].map(async (source) => (await images.resolve(source)) as ImageBitmap))
    await images.resolve('media:3')
    // Each as large as a camera's: three of them are more than is kept, and the drawing has none yet.
    const closed = drawn.map((one) => vi.spyOn(Object.assign(one, { width: 6000, height: 4000 }), 'close'))
    await images.resolve('media:0')
    images.trim()
    expect(closed.map((close) => close.mock.calls.length)).toEqual([0, 1, 0])
    expect(await images.resolve('media:0')).toBe(drawn[0])
    expect(await images.resolve('media:1')).not.toBe(drawn[1])
    const vast = bitmap(20_000, 20_000)
    await images.resolve(intrinsicSource('media:3'))
    images.provide([{ asset: intrinsicSource('media:3'), bitmap: vast }])
    images.trim()
    expect(vast.close).toHaveBeenCalled()
  })

  it('are a grey box nowhere where there is no canvas to draw it on', async () => {
    vi.stubGlobal(
      'OffscreenCanvas',
      class {
        getContext() {
          return null
        }
      },
    )
    const images = resolving()
    vi.unstubAllGlobals()
    expect(await images.resolve('media:0')).toBeNull()
  })
})

describe('a drawing in a document, which the window draws for the worker', () => {
  it('keeps one at its own size for where it repeats, beside the one at the size it is shown', async () => {
    const images = resolving(drawing(24, 24))
    const painted = withIntrinsicTiles(page([image('media:0', 240, 240), shape(400, 200, tile('media:0'))]))
    const repeated = fillOf(painted.primitives[1])?.pictureSrc ?? ''
    const sizes = pictureSizes(painted, 1)
    expect(sizes.get('media:0')).toEqual({ width: 240, height: 240 })
    expect(repeated).not.toBe('media:0')
    expect([await images.resolve('media:0'), await images.resolve(repeated)]).toEqual([null, null])

    const asked = images.vectors(sizes)
    expect(asked.map(({ size }) => size)).toEqual([{ width: 240, height: 240 }, undefined])
    const [sized, own] = [bitmap(240, 240), bitmap(24, 24)]
    images.provide([
      { asset: asked[0]!.asset, bitmap: sized },
      { asset: asked[1]!.asset, bitmap: own },
    ])
    expect(await images.resolve('media:0')).toBe(sized)
    expect(await images.resolve(repeated)).toBe(own)
    expect(images.vectors(sizes)).toEqual([])
  })

  it('is asked for again where it is shown larger, and stays as it is where that fails', async () => {
    const images = resolving(drawing(24, 24))
    const at = (side: number) => new Map([['media:0', { width: side, height: side }]])
    await images.resolve('media:0')
    const coarse = bitmap(240, 240)
    images.provide([{ asset: 'media:0', bitmap: coarse }])
    await images.resolve('media:0')
    expect(images.vectors(at(960)).map(({ size }) => size)).toEqual([{ width: 960, height: 960 }])
    images.provide([{ asset: 'media:0', bitmap: undefined }])
    expect(await images.resolve('media:0')).toBe(coarse)
    expect(images.vectors(at(480))).toHaveLength(1)

    const fine = bitmap(960, 960)
    images.provide([{ asset: 'media:0', bitmap: fine }])
    expect(coarse.close).toHaveBeenCalled()
    // One that comes after a finer one is given back.
    const late = bitmap(480, 480)
    images.provide([{ asset: 'media:0', bitmap: late }])
    expect(late.close).toHaveBeenCalled()
    expect(await images.resolve('media:0')).toBe(fine)
  })

  it('is a grey box, and asked for no more, where the window can’t draw it either', async () => {
    const images = resolving(drawing(24, 24))
    const own = intrinsicSource('media:0')
    await images.resolve('media:0')
    await images.resolve(own)
    expect(images.vectors(new Map()).map(({ asset }) => asset)).toEqual(['media:0', own])
    images.provide([
      { asset: 'media:0', bitmap: undefined },
      { asset: own, bitmap: undefined },
    ])
    for (const source of ['media:0', own]) expect(colourAt((await images.resolve(source)) as ImageBitmap, 0, 0)).toBe('#e6e6e6')
    expect(images.vectors(new Map())).toEqual([])
  })

  it('is given back where nobody asked for it, or it is there already', async () => {
    const images = resolving(drawing(24, 24), await photo(1, 1, '#000000'))
    const [stray, first, second] = [bitmap(1, 1), bitmap(24, 24), bitmap(24, 24)]
    images.provide([
      { asset: 'media:7', bitmap: stray },
      { asset: 'media:7', bitmap: undefined },
    ])
    expect(stray.close).toHaveBeenCalled()
    const own = intrinsicSource('media:0')
    await images.resolve(own)
    images.provide([
      { asset: own, bitmap: first },
      { asset: own, bitmap: second },
    ])
    expect([first.close.mock.calls.length, second.close.mock.calls.length]).toEqual([0, 1])
  })

  it('repeats at its own size where it was drawn smaller, leaving the page as it was', async () => {
    const images = resolving(drawing(4000, 2000))
    const painted = withIntrinsicTiles(
      page(
        [
          shape(400, 200, tile('media:0', { pictureTile: { scaleX: 0.25, scaleY: 0.25, offsetX: 12 } })),
          shape(10, 10),
          image('media:0', 1, 1),
        ],
        {
          header: {
            rId: 'h',
            kind: 'header',
            y: 0,
            height: 60,
            primitives: [shape(200, 40, picture({ pictureRelId: 'media:0', pictureFillMode: 'tile' }))],
          },
          footer: { rId: 'f', kind: 'footer', y: 600, height: 60, primitives: [shape(200, 40, picture({ pictureFillMode: 'tile' }))] },
          noteAreas: [{ separatorPrimitives: [shape(1, 1, tile('media:0'))], primitives: [shape(1, 1, tile('media:9'))] }, {}],
        },
      ),
    )
    const source = fillOf(painted.primitives[0])?.pictureSrc ?? ''
    await images.resolve(source)
    const [asked] = images.vectors(new Map())
    images.provide([{ asset: asked!.asset, bitmap: bitmap(2560, 1280), size: { width: 4000, height: 2000 } }])

    const scaled = scaleTiledPictures(painted, images.tileScale)
    const grown = 4000 / 2560
    expect(fillOf(scaled.primitives[0])?.pictureTile).toEqual({ scaleX: 0.25 * grown, scaleY: 0.25 * grown, offsetX: 12 })
    expect(fillOf(scaled.header?.primitives[0])?.pictureTile).toEqual({ scaleX: grown, scaleY: grown })
    expect(fillOf(scaled.noteAreas?.[0]?.separatorPrimitives?.[0])?.pictureTile).toEqual({ scaleX: grown, scaleY: grown })
    expect(fillOf(scaled.noteAreas?.[0]?.primitives?.[0])?.pictureTile).toBeUndefined()
    expect(fillOf(painted.primitives[0])?.pictureTile?.scaleX).toBe(0.25)
    expect(images.tileScale('media:0')).toEqual({ x: grown, y: grown })
  })
})
