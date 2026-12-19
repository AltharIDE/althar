import { describe, expect, it, vi } from 'vite-plus/test'

import { cappedVectorSize, intrinsicTileScale, rasterize, type VectorRequest } from '../../src/office/vectorPictures'
import { svg } from '../../src/testing/files'
import { colourAt, sizeOf } from '../support/pixels'

const drawing = (width: number, height: number, more: Partial<VectorRequest> = {}): VectorRequest => ({
  asset: 'drawing',
  blob: new Blob([svg('#7a3ff0', width, height)], { type: 'image/svg+xml' }),
  size: undefined,
  ...more,
})

const drawnAt = async (request: VectorRequest) => sizeOf((await rasterize(request)).bitmap)

describe('a drawing the worker cannot decode', () => {
  it('is drawn at the size it is shown at, and says its own', async () => {
    const drawn = await rasterize(drawing(240, 160, { size: { width: 480, height: 320 } }))
    expect(drawn).toMatchObject({ asset: 'drawing', size: { width: 240, height: 160 } })
    expect(sizeOf(drawn.bitmap)).toEqual({ width: 480, height: 320 })
    expect(colourAt(drawn.bitmap, 240, 160)).toBe('#7a3ff0')
  })

  it('is drawn at its own size where none is asked, as a fill that repeats is, up to the most a page needs', async () => {
    expect(await drawnAt(drawing(240, 160))).toEqual({ width: 240, height: 160 })
    expect(await drawnAt(drawing(5120, 2560))).toEqual({ width: 2560, height: 1280 })
    // Shown once and repeated elsewhere, it is as large as either needs.
    expect(await drawnAt(drawing(240, 160, { size: { width: 100, height: 400 }, tile: true }))).toEqual({ width: 240, height: 400 })
  })

  it('is none where it doesn’t read, and its address is given back either way', async () => {
    const revoked = vi.spyOn(URL, 'revokeObjectURL')
    expect(await rasterize({ ...drawing(1, 1), blob: new Blob(['<svg']) })).toEqual({ asset: 'drawing', bitmap: undefined })
    await rasterize(drawing(10, 10))
    expect(revoked).toHaveBeenCalledTimes(2)
    revoked.mockRestore()
  })

  it('is none where it says no size and none is asked, and as large as asked where one is', async () => {
    const size = { width: 30, height: 30 }
    const natural = vi.spyOn(globalThis.Image.prototype, 'naturalWidth', 'get').mockReturnValue(0)
    expect(await rasterize(drawing(10, 10))).toEqual({ asset: 'drawing', bitmap: undefined })
    const drawn = await rasterize(drawing(10, 10, { size }))
    expect(sizeOf(drawn.bitmap)).toEqual(size)
    expect(drawn).not.toHaveProperty('size')
    natural.mockRestore()
  })
})

it('keeps a drawing’s shape as it is made smaller, and never smaller than a pixel', () => {
  expect(cappedVectorSize({ width: 100, height: 50 })).toEqual({ width: 100, height: 50 })
  expect(cappedVectorSize({ width: 25_600, height: 2 })).toEqual({ width: 2560, height: 1 })
})

it('says how much larger a drawing repeats than it was drawn, where it was drawn smaller', () => {
  expect(intrinsicTileScale({ width: 5120, height: 2560 }, { width: 2560, height: 1280 })).toEqual({ x: 2, y: 2 })
  expect(intrinsicTileScale({ width: 24, height: 24 }, { width: 24, height: 24 })).toBeUndefined()
  expect(intrinsicTileScale({ width: 0, height: 24 }, { width: 24, height: 24 })).toBeUndefined()
  expect(intrinsicTileScale({ width: 24, height: 24 }, undefined)).toBeUndefined()
})
