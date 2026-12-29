import { createCanvas } from '@napi-rs/canvas'
import { describe, expect, it } from 'vite-plus/test'

import { readImageDimensions } from '../../src/office/imageSize'

const picture = createCanvas(30, 20)
const ascii = (text: string) => [...text].map((letter) => letter.charCodeAt(0))
const be16 = (value: number) => [value >> 8, value & 0xff]
const be32 = (value: number) => [...be16(value >>> 16), ...be16(value & 0xffff)]
const le16 = (value: number) => [value & 0xff, value >> 8]
const le32 = (value: number) => [...le16(value & 0xffff), ...le16(value >>> 16)]

/** A picture's note of which way up it was taken, as a camera writes it. */
const turned = (orientation: number, little = true) => {
  const [word, long] = little ? [le16, le32] : [be16, be32]
  return [
    ...ascii(little ? 'II' : 'MM'),
    ...word(42),
    ...long(8),
    // Two notes: one of something else, and the turn.
    ...word(2),
    ...word(0x0100),
    ...word(3),
    ...long(1),
    ...word(640),
    ...word(0),
    ...word(0x0112),
    ...word(3),
    ...long(1),
    ...word(orientation),
    ...word(0),
  ]
}

const chunk = (type: string, data: ReadonlyArray<number>) => [...be32(data.length), ...ascii(type), ...data, 0, 0, 0, 0]
const png = (...chunks: ReadonlyArray<ReadonlyArray<number>>) =>
  new Uint8Array([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10, ...chunk('IHDR', [...be32(30), ...be32(20), 8, 6, 0, 0, 0]), ...chunks.flat()])

const segment = (marker: number, data: ReadonlyArray<number>) => [0xff, marker, ...be16(data.length + 2), ...data]
const frame = segment(0xc0, [8, ...be16(20), ...be16(30), 3])
const exif = (orientation: number, little?: boolean) => segment(0xe1, [...ascii('Exif'), 0, 0, ...turned(orientation, little)])
const jpeg = (...segments: ReadonlyArray<ReadonlyArray<number>>) =>
  new Uint8Array([0xff, 0xd8, ...segments.flat(), ...Array<number>(10).fill(0)])

const webp = (type: string, data: ReadonlyArray<number>) =>
  new Uint8Array([...ascii('RIFF'), ...le32(0), ...ascii(`WEBP${type}`), ...le32(0), ...data])

const lying = { width: 30, height: 20 }
const standing = { width: 20, height: 30 }

describe("a picture's size, before it is decoded", () => {
  it('is read off real pictures of each kind', async () => {
    for (const type of ['png', 'jpeg', 'webp', 'gif'] as const)
      expect(readImageDimensions(new Uint8Array(await picture.encode(type as 'png'))), type).toEqual(lying)
  })

  it('is read off each way a WebP is written', () => {
    expect(readImageDimensions(webp('VP8 ', [0, 0, 0, 0x9d, 1, 0x2a, ...le16(30), ...le16(20)]))).toEqual(lying)
    expect(readImageDimensions(webp('VP8L', [0x2f, ...le32(29 | (19 << 14))]))).toEqual(lying)
    expect(readImageDimensions(webp('VP8X', [0, 0, 0, 0, 29, 0, 0, 19, 0, 0]))).toEqual(lying)
    expect(readImageDimensions(webp('ALPH', Array<number>(20).fill(0)))).toBeNull()
    for (const type of ['VP8 ', 'VP8L', 'VP8X']) expect(readImageDimensions(webp(type, [0, 0])), type).toBeNull()
  })

  it.each([
    [1, lying],
    [3, lying],
    [6, standing],
    [8, standing],
  ])('is the one it is seen at, taken with the camera turned (%i)', (orientation, seen) => {
    expect(readImageDimensions(jpeg(exif(orientation), frame))).toEqual(seen)
    expect(readImageDimensions(jpeg(frame, exif(orientation, false)))).toEqual(seen)
    expect(readImageDimensions(png(chunk('tEXt', [1]), chunk('eXIf', turned(orientation))))).toEqual(seen)
  })

  it('is found past what a JPEG says before it', () => {
    // Filler bytes, a mark with nothing after it, and a table that only looks like a frame.
    expect(readImageDimensions(jpeg([0xff, 0xff, 0x01], segment(0xc4, Array<number>(12).fill(9)), [0xff], frame))).toEqual(lying)
  })

  it('is unmoved by a note that breaks off, or is of no camera', () => {
    const note = turned(6)
    for (const broken of [
      note.slice(0, 6),
      note.slice(0, 9),
      note.slice(0, 30),
      [...ascii('XX'), ...note.slice(2)],
      turned(6).slice(0, 12),
    ])
      expect(readImageDimensions(png(chunk('eXIf', broken)))).toEqual(lying)
    expect(readImageDimensions(jpeg(segment(0xe1, ascii('http://ns.adobe.com/xap')), frame))).toEqual(lying)
    expect(readImageDimensions(png(chunk('IDAT', [1]), chunk('eXIf', note)))).toEqual(lying)
  })

  it.each([
    ['nothing', new Uint8Array()],
    ['words', new TextEncoder().encode('These are only words, not a picture of any kind.')],
    ['a PNG that starts with something else', new Uint8Array([0x89, 0x50, 0x4e, 0x47, ...Array<number>(30).fill(0)])],
    ['a picture of no size', png().map((byte, at) => (at >= 16 && at < 24 ? 0 : byte))],
    ['a JPEG that ends before it says', jpeg(segment(0xd9, []), frame)],
    ['a JPEG that loses its way', jpeg([0x00], frame)],
    ['a JPEG with a part of no length', jpeg([0xff, 0xe0, 0, 0], frame)],
    ['a sound', new Uint8Array([...ascii('RIFF'), ...le32(0), ...ascii('WAVEfmt '), ...Array<number>(20).fill(0)])],
  ])('is unknown for %s', (_, bytes) => {
    expect(readImageDimensions(bytes)).toBeNull()
  })
})
