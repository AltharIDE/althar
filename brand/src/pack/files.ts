import { mkdir, writeFile } from 'node:fs/promises'
import { dirname, resolve } from 'node:path'

import sharp from 'sharp'

import type { Raster, Written } from './catalog'

/** The folder the pack is written to. */
export const EXPORT = resolve(import.meta.dirname, '../../export')

/** Writes a file of the pack, making its folder; into `folder` instead of the export where a test gives one of its own. */
export async function write(file: string, content: string | Uint8Array, folder = EXPORT): Promise<void> {
  const target = resolve(folder, file)
  await mkdir(dirname(target), { recursive: true })
  await writeFile(target, content)
}

export const writeAll = (files: readonly Written[], folder = EXPORT): Promise<void[]> =>
  Promise.all(files.map((f) => write(f.file, f.content, folder)))

/** An SVG as a PNG `width` wide, drawn at a density that keeps its edges sharp. */
export async function png(svg: string, width: number, background?: string): Promise<Buffer> {
  const box = /viewBox="[\d.-]+ [\d.-]+ ([\d.]+) [\d.-]+"/.exec(svg)
  const units = Number(box?.[1] ?? width)
  let image = sharp(Buffer.from(svg), { density: Math.max(72, Math.ceil((72 * width) / units)) }).resize({ width })
  if (background) image = image.flatten({ background })
  return image.png({ compressionLevel: 9 }).toBuffer()
}

/** Each raster, as a PNG of the SVG it is made from among `files`. */
export async function rasterise(rasters: readonly Raster[], files: readonly Written[], folder = EXPORT): Promise<void> {
  const source = new Map(files.map((f) => [f.file, f.content]))
  for (const r of rasters) {
    const svg = source.get(r.from)
    if (svg === undefined) throw new Error(`${r.file}: no ${r.from} to make it from`)
    await write(r.file, await png(svg, r.width, r.background), folder)
  }
}
