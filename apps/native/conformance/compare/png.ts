/*
 * PNG in and out, as plain RGBA, so the comparison needs nothing beyond Bun. It reads what the two sides write
 * (Chromium's screenshots and the gallery's frames): 8 or 16 bits a channel, grey, RGB, palette, with or without
 * alpha, not interlaced. It writes 8-bit RGBA.
 */

import { deflateSync, inflateSync } from 'node:zlib'

export interface Picture {
  readonly width: number
  readonly height: number
  /** RGBA, 8 bits a channel, row after row. */
  readonly data: Uint8Array
}

const signature = Uint8Array.from([137, 80, 78, 71, 13, 10, 26, 10])

const crcTable = (() => {
  const table = new Uint32Array(256)
  for (let n = 0; n < 256; n += 1) {
    let c = n
    for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
    table[n] = c >>> 0
  }
  return table
})()

const crc32 = (bytes: Uint8Array) => {
  let c = 0xffffffff
  for (const byte of bytes) c = crcTable[(c ^ byte) & 0xff]! ^ (c >>> 8)
  return (c ^ 0xffffffff) >>> 0
}

const paeth = (a: number, b: number, c: number) => {
  const p = a + b - c
  const pa = Math.abs(p - a)
  const pb = Math.abs(p - b)
  const pc = Math.abs(p - c)
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c
}

const channelsOf: Readonly<Record<number, number>> = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 }

export const decodePng = (file: Uint8Array, name = 'the picture'): Picture => {
  if (!signature.every((byte, at) => file[at] === byte)) throw new Error(`${name} isn't a PNG`)
  const view = new DataView(file.buffer, file.byteOffset, file.byteLength)
  let width = 0
  let height = 0
  let depth = 8
  let colour = 6
  let palette: Uint8Array | null = null
  let transparency: Uint8Array | null = null
  const data: Uint8Array[] = []
  for (let at = 8; at < file.length;) {
    const length = view.getUint32(at)
    const type = String.fromCharCode(...file.subarray(at + 4, at + 8))
    const body = file.subarray(at + 8, at + 8 + length)
    if (type === 'IHDR') {
      width = view.getUint32(at + 8)
      height = view.getUint32(at + 12)
      depth = body[8]!
      colour = body[9]!
      if (body[12] !== 0) throw new Error(`${name} is interlaced, which this reader doesn't read`)
    } else if (type === 'PLTE') palette = body
    else if (type === 'tRNS') transparency = body
    else if (type === 'IDAT') data.push(body)
    else if (type === 'IEND') break
    at += 12 + length
  }
  const channels = channelsOf[colour]
  if (channels === undefined) throw new Error(`${name} has a colour type PNG doesn't have (${colour})`)
  const bitsPerPixel = channels * depth
  const bytesPerPixel = Math.max(1, bitsPerPixel >> 3)
  const stride = Math.ceil((width * bitsPerPixel) / 8)
  const raw = inflateSync(Buffer.concat(data))
  const rows = new Uint8Array(stride * height)
  // Undo each row's filter, against the row above as it was before filtering.
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (stride + 1)]!
    const source = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1))
    const row = rows.subarray(y * stride, (y + 1) * stride)
    const above = y > 0 ? rows.subarray((y - 1) * stride, y * stride) : new Uint8Array(stride)
    for (let x = 0; x < stride; x += 1) {
      const left = x >= bytesPerPixel ? row[x - bytesPerPixel]! : 0
      const up = above[x]!
      const corner = x >= bytesPerPixel ? above[x - bytesPerPixel]! : 0
      const value = source[x]!
      row[x] =
        filter === 0
          ? value
          : filter === 1
            ? value + left
            : filter === 2
              ? value + up
              : filter === 3
                ? value + ((left + up) >> 1)
                : value + paeth(left, up, corner)
    }
  }
  const sample = (row: number, index: number): number => {
    // The index-th sample of a row, scaled to 8 bits.
    if (depth === 8) return rows[row * stride + index]!
    if (depth === 16) return rows[row * stride + index * 2]!
    const perByte = 8 / depth
    const byte = rows[row * stride + Math.floor(index / perByte)]!
    const shift = 8 - depth * ((index % perByte) + 1)
    const value = (byte >> shift) & ((1 << depth) - 1)
    return colour === 3 ? value : Math.round((value * 255) / ((1 << depth) - 1))
  }
  const out = new Uint8Array(width * height * 4)
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const to = (y * width + x) * 4
      if (colour === 3) {
        const entry = sample(y, x)
        out[to] = palette?.[entry * 3] ?? 0
        out[to + 1] = palette?.[entry * 3 + 1] ?? 0
        out[to + 2] = palette?.[entry * 3 + 2] ?? 0
        out[to + 3] = transparency?.[entry] ?? 255
      } else if (colour === 0 || colour === 4) {
        const grey = sample(y, x * channels)
        out[to] = grey
        out[to + 1] = grey
        out[to + 2] = grey
        out[to + 3] = colour === 4 ? sample(y, x * channels + 1) : 255
      } else {
        out[to] = sample(y, x * channels)
        out[to + 1] = sample(y, x * channels + 1)
        out[to + 2] = sample(y, x * channels + 2)
        out[to + 3] = colour === 6 ? sample(y, x * channels + 3) : 255
      }
    }
  }
  return { width, height, data: out }
}

const chunk = (type: string, body: Uint8Array) => {
  const out = new Uint8Array(12 + body.length)
  const view = new DataView(out.buffer)
  view.setUint32(0, body.length)
  out.set(new TextEncoder().encode(type), 4)
  out.set(body, 8)
  view.setUint32(8 + body.length, crc32(out.subarray(4, 8 + body.length)))
  return out
}

export const encodePng = ({ width, height, data }: Picture): Uint8Array => {
  const header = new Uint8Array(13)
  const view = new DataView(header.buffer)
  view.setUint32(0, width)
  view.setUint32(4, height)
  header.set([8, 6, 0, 0, 0], 8)
  // Each row filtered against its left neighbour (Sub): flat areas, most of a frame, then compress to almost nothing.
  const stride = width * 4
  const raw = new Uint8Array((stride + 1) * height)
  for (let y = 0; y < height; y += 1) {
    raw[y * (stride + 1)] = 1
    for (let x = 0; x < stride; x += 1) {
      const value = data[y * stride + x]!
      const left = x >= 4 ? data[y * stride + x - 4]! : 0
      raw[y * (stride + 1) + 1 + x] = (value - left) & 0xff
    }
  }
  const parts = [signature, chunk('IHDR', header), chunk('IDAT', deflateSync(raw)), chunk('IEND', new Uint8Array(0))]
  return Buffer.concat(parts)
}
