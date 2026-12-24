import type { Box } from '../compare/case'
import type { Picture } from '../compare/png'

/*
 * How far two pictures of a window are apart as a person sees them, for putting thousands of steps in an order worth
 * looking through; compare/pixels.ts is what judges. A pixel is the same where one beside it is, so a letter set a
 * fraction of a pixel along is; what is left is gathered into spots, and one that is only further up or down the
 * window, as a thread scrolled a little otherwise, is none.
 */

/** How far a channel is apart before a pixel is. */
const APART = 48
const CELL = 16
/** How many pixels a cell has apart before it is part of a spot, and a spot before it is one. */
const CELL_LEAST = 6
const SPOT_LEAST = 30
/** How far up or down a spot is looked for. */
const MOVED = 48

export interface Spot {
  readonly pixels: number
  readonly box: Box
}

const apart = (one: Picture, two: Picture, a: number, b: number) =>
  Math.max(
    Math.abs(one.data[a]! - two.data[b]!),
    Math.abs(one.data[a + 1]! - two.data[b + 1]!),
    Math.abs(one.data[a + 2]! - two.data[b + 2]!),
  )

/** Whether the pixel at `x`, `y` of `one` has none like it at or beside its place in `two`. */
const alone = (one: Picture, two: Picture, x: number, y: number) => {
  const at = (y * one.width + x) * 4
  for (let down = Math.max(0, y - 1); down <= Math.min(two.height - 1, y + 1); down += 1)
    for (let along = Math.max(0, x - 1); along <= Math.min(two.width - 1, x + 1); along += 1)
      if (apart(one, two, at, (down * two.width + along) * 4) <= APART) return false
  return true
}

/** Whether what is in `box` of `one` is in `two` a little further up or down. */
const moved = (one: Picture, two: Picture, box: Box, pixels: number) => {
  for (let by = 1; by <= MOVED; by += 1)
    for (const down of [by, -by]) {
      if (box.y + down < 0 || box.y + box.height + down > two.height) continue
      let count = 0
      for (let y = box.y; y < box.y + box.height && count < pixels * 0.35; y += 1)
        for (let x = box.x; x < box.x + box.width; x += 1)
          if (apart(one, two, (y * one.width + x) * 4, ((y + down) * two.width + x) * 4) > APART) count += 1
      if (count < pixels * 0.35) return true
    }
  return false
}

/** Where `one` and `two`, of one size, are apart, the largest first; what is in one of `leaves` isn't looked at. */
export const spotsApart = (one: Picture, two: Picture, leaves: ReadonlyArray<Box> = []): ReadonlyArray<Spot> => {
  const [wide, high] = [Math.ceil(one.width / CELL), Math.ceil(one.height / CELL)]
  const cells = new Uint16Array(wide * high)
  for (let y = 0; y < one.height; y += 1)
    for (let x = 0; x < one.width; x += 1) {
      const at = (y * one.width + x) * 4
      if (apart(one, two, at, at) <= APART) continue
      if (leaves.some((box) => x >= box.x && x < box.x + box.width && y >= box.y && y < box.y + box.height)) continue
      if (alone(one, two, x, y) || alone(two, one, x, y)) cells[Math.floor(y / CELL) * wide + Math.floor(x / CELL)]! += 1
    }
  const seen = new Uint8Array(cells.length)
  const spots: Spot[] = []
  for (let start = 0; start < cells.length; start += 1) {
    if (seen[start] === 1 || cells[start]! < CELL_LEAST) continue
    seen[start] = 1
    const left = [start]
    let [pixels, x0, y0, x1, y1] = [0, wide, high, 0, 0]
    for (let cell = left.pop(); cell !== undefined; cell = left.pop()) {
      const [x, y] = [cell % wide, Math.floor(cell / wide)]
      pixels += cells[cell]!
      ;[x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x + 1), Math.max(y1, y + 1)]
      for (let down = Math.max(0, y - 1); down <= Math.min(high - 1, y + 1); down += 1)
        for (let along = Math.max(0, x - 2); along <= Math.min(wide - 1, x + 2); along += 1) {
          const next = down * wide + along
          if (seen[next] === 1 || cells[next]! < CELL_LEAST) continue
          seen[next] = 1
          left.push(next)
        }
    }
    const [x, y] = [x0 * CELL, y0 * CELL]
    const box = { x, y, width: Math.min(one.width, x1 * CELL) - x, height: Math.min(one.height, y1 * CELL) - y }
    if (pixels >= SPOT_LEAST && !moved(one, two, box, pixels)) spots.push({ pixels, box })
  }
  return spots.toSorted((a, b) => b.pixels - a.pixels)
}
