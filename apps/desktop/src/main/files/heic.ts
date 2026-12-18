import { execFile } from 'node:child_process'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ToJpeg } from './serveFile'

/*
 * A HEIC photo as a JPEG, made by macOS' own converter (`sips`), the one
 * reader of them every Mac has: Chromium draws none, and a library for them
 * would come under the LGPL. Elsewhere there is none, and the photo opens in
 * its own app. The photo goes through a folder of its own, removed after.
 */

const SIPS = '/usr/bin/sips'
/** How long a photo may take: one that takes longer is none the window waits for. */
const WITHIN = 20_000

/** Whether this computer reads HEIC photos. */
export const readsHeic = (platform: NodeJS.Platform = process.platform) => platform === 'darwin'

const run = (program: string, args: ReadonlyArray<string>) =>
  new Promise<void>((done, fail) => execFile(program, [...args], { timeout: WITHIN }, (error) => (error === null ? done() : fail(error))))

export const heicToJpeg =
  (platform: NodeJS.Platform = process.platform, convert: typeof run = run): ToJpeg =>
  async (bytes) => {
    if (!readsHeic(platform)) return null
    const folder = await mkdtemp(join(tmpdir(), 'althar-photo-'))
    try {
      const [from, to] = [join(folder, 'photo.heic'), join(folder, 'photo.jpg')]
      await writeFile(from, bytes)
      await convert(SIPS, ['-s', 'format', 'jpeg', '-s', 'formatOptions', '90', from, '--out', to])
      return new Uint8Array(await readFile(to))
    } catch {
      // Not a photo it reads: the viewer says it can't be drawn.
      return null
    } finally {
      await rm(folder, { recursive: true, force: true }).catch(() => undefined)
    }
  }
