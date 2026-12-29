import { createCanvas } from '@napi-rs/canvas'
import { afterEach, describe, expect, it, vi } from 'vite-plus/test'

import { officeImageBitmap } from '../../src/office/imageBitmap'
import { IMAGE_DIMENSIONS_HEADER_BYTES } from '../../src/office/imageSize'
import { colourAt, sizeOf } from '../support/pixels'

const red = createCanvas(12, 8)
const context = red.getContext('2d')
context.fillStyle = '#cc0000'
context.fillRect(0, 0, 12, 8)

const blobOf = (...parts: ReadonlyArray<Uint8Array>) => new Blob(parts.map((part) => new Uint8Array(part)))

/** A bitmap's first bytes: its size as it says it, and nothing drawn. */
const bmp = (header: 12 | 40, width: number, height: number) => {
  const bytes = new Uint8Array(60)
  bytes.set([0x42, 0x4d])
  const view = new DataView(bytes.buffer)
  view.setUint32(14, header, true)
  if (header === 12) {
    view.setUint16(18, width, true)
    view.setUint16(20, height, true)
  } else {
    view.setInt32(18, width, true)
    view.setInt32(22, height, true)
  }
  return bytes
}

/** What was handed to the decoder, in place of decoding it. */
const decoding = () => {
  const decode = vi.fn<(blob: Blob) => Promise<string>>(() => Promise.resolve('decoded'))
  vi.stubGlobal('createImageBitmap', decode)
  return decode
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('a picture in an Office file', () => {
  it('is decoded', async () => {
    const bitmap = await officeImageBitmap(blobOf(await red.encode('png')))
    expect(sizeOf(bitmap)).toEqual({ width: 12, height: 8 })
    expect(colourAt(bitmap, 6, 4)).toBe('#cc0000')
  })

  it('is decoded where its size stands far behind what a camera wrote before it', async () => {
    const photo = new Uint8Array(await red.encode('jpeg'))
    const notes = Array.from({ length: Math.ceil(IMAGE_DIMENSIONS_HEADER_BYTES / 65_000) }, () => {
      const note = new Uint8Array(65_002)
      note.set([0xff, 0xe2, 65_000 >> 8, 65_000 & 0xff])
      return note
    })
    expect(sizeOf(await officeImageBitmap(blobOf(photo.slice(0, 2), ...notes, photo.slice(2))))).toEqual({ width: 12, height: 8 })
  })

  it('is decoded as a BMP too, whichever way it says its size', async () => {
    const decode = decoding()
    for (const file of [bmp(12, 300, 200), bmp(40, 300, 200), bmp(40, 300, -200)]) await officeImageBitmap(blobOf(file))
    expect(decode).toHaveBeenCalledTimes(3)
  })

  it('is never decoded where it would take more memory than a preview may, or doesn’t say', async () => {
    const decode = decoding()
    const files = [
      bmp(40, 100_000, 100_000),
      bmp(40, -5, 10),
      bmp(40, 0, 10),
      bmp(12, 10, 0),
      new TextEncoder().encode('no picture'),
      new Uint8Array(),
    ]
    for (const file of files) await expect(officeImageBitmap(blobOf(file))).rejects.toThrow('pixel limit')
    expect(decode).not.toHaveBeenCalled()
  })
})
