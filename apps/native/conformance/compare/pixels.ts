/*
 * How far two frames differ, the way pixelmatch measures it (github.com/mapbox/pixelmatch, ISC): a pixel differs
 * when its colour distance in YIQ is over the threshold, unless it is anti-aliasing (a pixel between darker and
 * lighter neighbours, in either frame, at the edge of a flat area), which two engines are allowed to draw their own
 * way. Written out here rather than taken as a package, to read the same frames the PNG reader gives.
 */

import type { Picture } from './png'

/** The README's tolerance: a colour distance of 0.1 in YIQ, as pixelmatch's `threshold`. */
export const threshold = 0.1

const maxDelta = 35215 * threshold * threshold

const blend = (channel: number, alpha: number) => 255 + (channel - 255) * alpha

/*
 * The squared YIQ distance between pixel k of one frame and pixel m of another, signed by which is brighter (as
 * pixelmatch has it); with `brightnessOnly`, just the difference in brightness. Translucent pixels are put over white.
 */
const colourDelta = (one: Uint8Array, two: Uint8Array, k: number, m: number, brightnessOnly = false) => {
  let r1 = one[k]!
  let g1 = one[k + 1]!
  let b1 = one[k + 2]!
  const a1 = one[k + 3]!
  let r2 = two[m]!
  let g2 = two[m + 1]!
  let b2 = two[m + 2]!
  const a2 = two[m + 3]!
  if (a1 === a2 && r1 === r2 && g1 === g2 && b1 === b2) return 0
  if (a1 < 255) {
    r1 = blend(r1, a1 / 255)
    g1 = blend(g1, a1 / 255)
    b1 = blend(b1, a1 / 255)
  }
  if (a2 < 255) {
    r2 = blend(r2, a2 / 255)
    g2 = blend(g2, a2 / 255)
    b2 = blend(b2, a2 / 255)
  }
  const y1 = r1 * 0.29889531 + g1 * 0.58662247 + b1 * 0.11448223
  const y2 = r2 * 0.29889531 + g2 * 0.58662247 + b2 * 0.11448223
  const y = y1 - y2
  if (brightnessOnly) return y
  const i = r1 * 0.59597799 - g1 * 0.2741761 - b1 * 0.32180189 - (r2 * 0.59597799 - g2 * 0.2741761 - b2 * 0.32180189)
  const q = r1 * 0.21147017 - g1 * 0.52261711 + b1 * 0.31114694 - (r2 * 0.21147017 - g2 * 0.52261711 + b2 * 0.31114694)
  const delta = 0.5053 * y * y + 0.299 * i * i + 0.1957 * q * q
  return y1 > y2 ? -delta : delta
}

/** Whether a pixel has more than two neighbours of exactly its colour: it sits in a flat area. */
const hasManySiblings = (data: Uint8Array, x1: number, y1: number, width: number, height: number) => {
  const x0 = Math.max(x1 - 1, 0)
  const y0 = Math.max(y1 - 1, 0)
  const x2 = Math.min(x1 + 1, width - 1)
  const y2 = Math.min(y1 + 1, height - 1)
  const at = (y1 * width + x1) * 4
  let zeroes = x1 === x0 || x1 === x2 || y1 === y0 || y1 === y2 ? 1 : 0
  for (let x = x0; x <= x2; x += 1) {
    for (let y = y0; y <= y2; y += 1) {
      if (x === x1 && y === y1) continue
      const other = (y * width + x) * 4
      if (
        data[at] === data[other] &&
        data[at + 1] === data[other + 1] &&
        data[at + 2] === data[other + 2] &&
        data[at + 3] === data[other + 3]
      ) {
        zeroes += 1
      }
      if (zeroes > 2) return true
    }
  }
  return false
}

/** Whether a pixel of `data` is anti-aliasing: between its darkest and brightest neighbours, which sit in flat areas. */
const antialiased = (data: Uint8Array, x1: number, y1: number, width: number, height: number, other: Uint8Array) => {
  const x0 = Math.max(x1 - 1, 0)
  const y0 = Math.max(y1 - 1, 0)
  const x2 = Math.min(x1 + 1, width - 1)
  const y2 = Math.min(y1 + 1, height - 1)
  const at = (y1 * width + x1) * 4
  let zeroes = x1 === x0 || x1 === x2 || y1 === y0 || y1 === y2 ? 1 : 0
  let min = 0
  let max = 0
  let minX = 0
  let minY = 0
  let maxX = 0
  let maxY = 0
  for (let x = x0; x <= x2; x += 1) {
    for (let y = y0; y <= y2; y += 1) {
      if (x === x1 && y === y1) continue
      const delta = colourDelta(data, data, at, (y * width + x) * 4, true)
      if (delta === 0) {
        zeroes += 1
        if (zeroes > 2) return false
      } else if (delta < min) {
        min = delta
        minX = x
        minY = y
      } else if (delta > max) {
        max = delta
        maxX = x
        maxY = y
      }
    }
  }
  if (min === 0 || max === 0) return false
  return (
    (hasManySiblings(data, minX, minY, width, height) && hasManySiblings(other, minX, minY, width, height)) ||
    (hasManySiblings(data, maxX, maxY, width, height) && hasManySiblings(other, maxX, maxY, width, height))
  )
}

export interface Difference {
  /** Pixels that differ beyond the tolerance and aren't anti-aliasing. */
  readonly differing: number
  /** Each pixel: 0 the same, 1 anti-aliasing, 2 and up differing (the higher, the further apart, up to 255). */
  readonly map: Uint8Array
}

/** Compares two frames of one size, pixel by pixel. */
export const difference = (one: Picture, two: Picture): Difference => {
  const { width, height } = one
  const map = new Uint8Array(width * height)
  let differing = 0
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const at = (y * width + x) * 4
      const delta = colourDelta(one.data, two.data, at, at)
      if (Math.abs(delta) <= maxDelta) continue
      if (antialiased(one.data, x, y, width, height, two.data) || antialiased(two.data, x, y, width, height, one.data)) {
        map[y * width + x] = 1
      } else {
        // 35215 is the largest distance there is (black against white): the map's strength is how much of it this is.
        map[y * width + x] = 2 + Math.min(253, Math.round(Math.sqrt(Math.abs(delta) / 35215) * 253))
        differing += 1
      }
    }
  }
  return { differing, map }
}

/** A spot is a square this many CSS pixels a side: a glyph's worth of a line, or an icon. */
const spotSide = 10
/** What two text engines may set apart, or two rasterisers round: a spot is looked for this far round it, in CSS pixels. */
const spotReach = 2
/** How far apart a spot's mean colour may be, on any 0–255 channel. */
const spotSlack = 8

/** A part of the frame, in its pixels, that is another colour there, wherever near it is looked for. */
export interface Spot {
  readonly left: number
  readonly top: number
  readonly right: number
  readonly bottom: number
  /** How far apart its strongest square's means are, and those means on each side. */
  readonly apart: number
  readonly web: readonly [number, number, number]
  readonly native: readonly [number, number, number]
}

/** Each channel summed over the rectangle from the frame's corner, so a square's mean is four reads. */
const summed = ({ width, height, data }: Picture) => {
  const across = width + 1
  const sums = new Float64Array(across * (height + 1) * 3)
  for (let y = 0; y < height; y += 1) {
    const row = [0, 0, 0]
    for (let x = 0; x < width; x += 1) {
      for (let channel = 0; channel < 3; channel += 1) {
        row[channel]! += data[(y * width + x) * 4 + channel]!
        sums[((y + 1) * across + x + 1) * 3 + channel] = sums[(y * across + x + 1) * 3 + channel]! + row[channel]!
      }
    }
  }
  return (left: number, top: number, side: number): readonly [number, number, number] => {
    const [x0, y0] = [Math.min(Math.max(left, 0), width), Math.min(Math.max(top, 0), height)]
    const [x1, y1] = [Math.min(Math.max(left + side, 0), width), Math.min(Math.max(top + side, 0), height)]
    const area = Math.max(1, (x1 - x0) * (y1 - y0))
    const mean = (channel: number) =>
      (sums[(y1 * across + x1) * 3 + channel]! -
        sums[(y0 * across + x1) * 3 + channel]! -
        sums[(y1 * across + x0) * 3 + channel]! +
        sums[(y0 * across + x0) * 3 + channel]!) /
      area
    return [mean(0), mean(1), mean(2)]
  }
}

const farthest = (one: readonly [number, number, number], two: readonly [number, number, number]) =>
  Math.max(Math.abs(one[0] - two[0]), Math.abs(one[1] - two[1]), Math.abs(one[2] - two[2]))

/**
 * Where two frames of one size differ strongly in a small part, which a share of the whole hides: a ring that isn't
 * drawn, an icon in another ink, a light drawn twice. Each square's mean colour on one side is looked for on the other,
 * there and up to two pixels round it, and a spot is where neither side's is found. A mean tells ink from its place: words
 * set a pixel off, or cut by another rasteriser, have as much ink as they had, and are found beside where they were; a
 * thing missing, added or in another colour has not, wherever it is looked for. Squares that touch are one spot; the
 * strongest come first. `looked` says which squares to look at, by their corner and side.
 */
export const spots = (
  web: Picture,
  native: Picture,
  scale: number,
  looked: (left: number, top: number, side: number) => boolean = () => true,
): Spot[] => {
  const side = Math.round(spotSide * scale)
  const step = Math.max(1, Math.round(side / 2))
  const reach = Math.round(spotReach * scale)
  const { width, height } = web
  const [one, two] = [summed(web), summed(native)]
  const columns = Math.floor((width - side) / step) + 1
  const rows = Math.floor((height - side) / step) + 1
  const found = new Map<number, number>()
  for (let row = 0; row < rows; row += 1) {
    for (let column = 0; column < columns; column += 1) {
      const [left, top] = [column * step, row * step]
      if (!looked(left, top, side)) continue
      const [here, there] = [one(left, top, side), two(left, top, side)]
      if (farthest(here, there) <= spotSlack) continue
      let [least, back] = [Infinity, Infinity]
      for (let y = -reach; y <= reach; y += 1) {
        for (let x = -reach; x <= reach; x += 1) {
          least = Math.min(least, farthest(here, two(left + x, top + y, side)))
          back = Math.min(back, farthest(there, one(left + x, top + y, side)))
        }
      }
      const apart = Math.max(least, back)
      if (apart > spotSlack) found.set(row * columns + column, apart)
    }
  }
  const all: Spot[] = []
  for (const start of [...found.keys()]) {
    if (!found.has(start)) continue
    const waiting = [start]
    let strongest = start
    let apart = found.get(start)!
    let [first, last, above, below] = [Infinity, -Infinity, Infinity, -Infinity]
    found.delete(start)
    // Squares overlap by half, so two whose places are two apart still touch.
    const strength = new Map([[start, apart]])
    for (let at = waiting.pop(); at !== undefined; at = waiting.pop()) {
      const [row, column] = [Math.floor(at / columns), at % columns]
      ;[first, last] = [Math.min(first, column), Math.max(last, column)]
      ;[above, below] = [Math.min(above, row), Math.max(below, row)]
      if (strength.get(at)! > apart) [strongest, apart] = [at, strength.get(at)!]
      for (let y = Math.max(0, row - 2); y <= Math.min(rows - 1, row + 2); y += 1) {
        for (let x = Math.max(0, column - 2); x <= Math.min(columns - 1, column + 2); x += 1) {
          const next = y * columns + x
          const strong = found.get(next)
          if (strong === undefined) continue
          strength.set(next, strong)
          found.delete(next)
          waiting.push(next)
        }
      }
    }
    const [left, top] = [(strongest % columns) * step, Math.floor(strongest / columns) * step]
    all.push({
      left: first * step,
      top: above * step,
      right: last * step + side,
      bottom: below * step + side,
      apart,
      web: one(left, top, side),
      native: two(left, top, side),
    })
  }
  return all.toSorted((a, b) => b.apart - a.apart)
}

/*
 * The comparison's picture: the web frame, the native frame and their difference side by side. The difference is
 * the web frame faded nearly to white, anti-aliasing in yellow, real differences in red (darker as they're further
 * apart), and what isn't judged (outside the story, or text, which other rules hold) tinted blue.
 */
export const sideBySide = (web: Picture, native: Picture, map: Uint8Array | null, judged: Uint8Array | null): Picture => {
  const gap = 8
  const width = web.width + native.width + web.width + gap * 2
  const height = Math.max(web.height, native.height)
  const data = new Uint8Array(width * height * 4).fill(128)
  const put = (picture: Picture, left: number) => {
    for (let y = 0; y < picture.height; y += 1) {
      data.set(picture.data.subarray(y * picture.width * 4, (y + 1) * picture.width * 4), (y * width + left) * 4)
    }
  }
  put(web, 0)
  put(native, web.width + gap)
  const left = web.width + native.width + gap * 2
  for (let y = 0; y < web.height; y += 1) {
    for (let x = 0; x < web.width; x += 1) {
      const from = (y * web.width + x) * 4
      const to = (y * width + left + x) * 4
      const strength = map?.[y * web.width + x] ?? 0
      const brightness = (web.data[from] ?? 0) * 0.299 + (web.data[from + 1] ?? 0) * 0.587 + (web.data[from + 2] ?? 0) * 0.114
      const faded = Math.round(255 - (255 - brightness) * 0.1)
      if (judged && judged[y * web.width + x] === 0) data.set([faded - 40, faded - 20, 255, 255], to)
      else if (strength >= 2) data.set([Math.round(255 - ((strength - 2) / 253) * 120), 0, 0, 255], to)
      else if (strength === 1) data.set([255, 215, 0, 255], to)
      else data.set([faded, faded, faded, 255], to)
    }
  }
  return { width, height, data }
}
