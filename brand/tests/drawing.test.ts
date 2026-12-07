import { mkdtemp, readFile, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import sharp from 'sharp'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { decompress } from 'wawoff2'
import { removeTree } from '@althar/testing'

import { AVATAR_SIZE, AVATAR_STYLES, avatarSvg } from '../src/assets/avatar'
import { BASELINE, BORE, BOUNDS, GRID, SECTION } from '../src/drawing/geometry'
import { fontFile, openFont } from '../src/drawing/fonts'
import { num, svgDocument } from '../src/drawing/svg'
import { ico } from '../src/pack/ico'
import { png, rasterise, writeAll } from '../src/pack/files'
import { RUNNING } from '../src/assets/emoji'
import { EM, outline } from '../src/assets/lockup'

/* The numbers other drawings are built on, and what turns them into files: if one is wrong, everything placed or written by it is quietly off. */

describe('the mark', () => {
  it('covers the bounds the lockups and avatars are placed by', async () => {
    const unit = 100
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${GRID} ${GRID}"><path fill-rule="evenodd" d="${SECTION}${BORE}"/></svg>`
    const { data, info } = await sharp(Buffer.from(svg), { density: 72 * unit })
      .resize(GRID * unit)
      .ensureAlpha()
      .raw()
      .toBuffer({ resolveWithObject: true })
    let [minX, minY, maxX, maxY] = [info.width, info.height, 0, 0]
    for (let y = 0; y < info.height; y++) {
      for (let x = 0; x < info.width; x++) {
        if ((data[(y * info.width + x) * 4 + 3] ?? 0) > 127) {
          ;[minX, minY, maxX, maxY] = [Math.min(minX, x), Math.min(minY, y), Math.max(maxX, x), Math.max(maxY, y)]
        }
      }
    }
    expect([minX / unit, minY / unit, (maxX + 1) / unit, (maxY + 1) / unit].map((v) => Math.round(v * 10) / 10)).toEqual(
      [BOUNDS.x, BOUNDS.y, BOUNDS.x + BOUNDS.width, BOUNDS.y + BOUNDS.height].map((v) => Math.round(v * 10) / 10),
    )
    expect(BOUNDS.y + BOUNDS.height).toBeCloseTo(BASELINE, 5)
  })
})

describe('the wordmark', () => {
  it('is set as the browser sets it: Inter at 650, tracked tight', async () => {
    const { left, right, top } = await outline('Althar')
    /* 300px of Inter at 650 with -0.045em tracking spans 2.543em in Chromium, with capitals 0.727em tall */
    expect((right - left) / EM).toBeCloseTo(2.55, 1)
    expect(top / EM).toBeCloseTo(0.727, 1)
  })

  it('moves the pen past a space without counting it as ink', async () => {
    const [word, before, after] = await Promise.all([outline('Al'), outline(' Al'), outline('Al ')])
    expect(before.left).toBeGreaterThan(word.left)
    expect(before.right - before.left).toBeCloseTo(word.right - word.left, 5)
    expect(after.right).toBeCloseTo(word.right, 5)
  })
})

describe('the fonts', () => {
  it('opens a font file once, however often it is asked for', () => {
    const file = fontFile('@fontsource-variable/inter/files/inter-latin-opsz-normal.woff2')
    expect(openFont(file)).toBe(openFont(file))
  })

  it('opens a TrueType file as it is, and a WOFF2 file unpacked, as the same face', async () => {
    const packed = fontFile('@fontsource-variable/inter/files/inter-latin-wght-normal.woff2')
    const folder = await mkdtemp(join(tmpdir(), 'althar-brand-'))
    try {
      const unpacked = join(folder, 'inter.ttf')
      await writeFile(unpacked, await decompress(await readFile(packed)))
      const [a, b] = await Promise.all([openFont(packed), openFont(unpacked)])
      expect(b.familyName).toBe(a.familyName)
      expect(Object.keys(b.variationAxes)).toEqual(Object.keys(a.variationAxes))
    } finally {
      await removeTree(folder)
    }
  })
})

describe('SVG', () => {
  it('writes a number as short as it reads, and never as -0', () => {
    expect([num(1.5), num(2.004), num(2.345, 1), num(-0.001), num(12)]).toEqual(['1.5', '2', '2.3', '0', '12'])
  })

  it('names a drawing with a title, and hides one without from a screen reader as decoration', () => {
    expect(svgDocument([0, 0, 24, 24], '', 'Althar')).toContain('role="img" aria-label="Althar"><title>Althar</title>')
    expect(svgDocument([0, 0, 24, 24], '')).toBe('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" aria-hidden="true"></svg>\n')
  })
})

describe('the avatars', () => {
  it('keep the mark inside the circle that fits the square, where a place cuts one', () => {
    for (const style of Object.values(AVATAR_STYLES)) {
      const [, origin, scale] = /translate\(([\d.]+) [\d.]+\) scale\(([\d.]+)\)/.exec(avatarSvg(style)) ?? []
      const [o, k, centre] = [Number(origin), Number(scale), AVATAR_SIZE / 2]
      for (const [gx, gy] of [
        [BOUNDS.x, BOUNDS.y],
        [BOUNDS.x + BOUNDS.width, BOUNDS.y],
        [BOUNDS.x, BOUNDS.y + BOUNDS.height],
        [BOUNDS.x + BOUNDS.width, BOUNDS.y + BOUNDS.height],
      ]) {
        expect(Math.hypot(o + (gx ?? 0) * k - centre, o + (gy ?? 0) * k - centre)).toBeLessThan(centre * 0.8)
      }
    }
  })
})

describe('the favicon', () => {
  it('is an icon file around one PNG', () => {
    const png = Buffer.from([1, 2, 3, 4])
    const out = Buffer.from(ico(png, 32))
    expect([out.readUInt16LE(2), out.readUInt16LE(4), out.readUInt8(6), out.readUInt32LE(14), out.readUInt32LE(18)]).toEqual([
      1, 1, 32, 4, 22,
    ])
    expect(out.subarray(22)).toEqual(png)
  })

  it('says a side of 256 as 0, as the format reads it', () => {
    const out = Buffer.from(ico(Buffer.from([1]), 256))
    expect([out.readUInt8(6), out.readUInt8(7)]).toEqual([0, 0])
  })
})

describe('the PNGs', () => {
  let folder: string
  beforeEach(async () => {
    folder = await mkdtemp(join(tmpdir(), 'althar-brand-'))
  })
  afterEach(async () => {
    await removeTree(folder)
  })

  it('are written beside their drawing, at the width each names, into the folder they are given', async () => {
    const files = [{ file: 'emoji/running.svg', content: RUNNING }]
    await writeAll(files, folder)
    await rasterise([{ file: 'emoji/running.png', from: 'emoji/running.svg', width: 128 }], files, folder)
    expect(await readFile(join(folder, 'emoji/running.svg'), 'utf8')).toBe(RUNNING)
    const { format, width, height } = await sharp(join(folder, 'emoji/running.png')).metadata()
    expect({ format, width, height }).toEqual({ format: 'png', width: 128, height: 128 })
  })

  it('are refused where their drawing is missing', async () => {
    await expect(rasterise([{ file: 'web/icon-192.png', from: 'web/favicon.svg', width: 192 }], [], folder)).rejects.toThrow(
      'web/icon-192.png: no web/favicon.svg to make it from',
    )
  })

  it('keep their transparency, unless drawn on a ground', async () => {
    const [clear, grounded] = await Promise.all([png(RUNNING, 32), png(RUNNING, 32, '#ffffff')])
    expect((await sharp(clear).metadata()).hasAlpha).toBe(true)
    expect((await sharp(grounded).metadata()).hasAlpha).toBe(false)
  })

  it('come out at the width asked for from an SVG without a viewBox', async () => {
    const square = '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>'
    expect((await sharp(await png(square, 64)).metadata()).width).toBe(64)
  })
})
