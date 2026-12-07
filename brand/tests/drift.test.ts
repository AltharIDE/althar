import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'

import sharp from 'sharp'
import { describe, expect, it } from 'vitest'

import { drawnFrom } from '../src/pages/aurora'
import { BANNERS } from '../src/pages/banners'
import { DRAWINGS } from '../src/pages/drawings'
import { REELS } from '../src/pages/reels'
import { SCREENSHOTS, storyUrl } from '../src/pages/screenshots'
import { CARD, PREVIEWS, SCREENS, THEMES, WALLPAPERS } from '../src/pages/wallpapers'
import { catalog } from '../src/pack/catalog'
import { BORE, SECTION } from '../src/drawing/geometry'
import { COBALT, INK, PAPER, VIOLET } from '../src/drawing/palette'

/*
 * What the pack keeps in step with the rest of the repository. The mark is
 * drawn in places that can't import it (another package's component, a
 * favicon, a card's HTML); the colours are the interface's; the app icons,
 * and the avatar it shows as co-author, are the desktop app's; export/ is
 * what the code draws, and the wallpapers what the launch draws. Each of
 * these goes wrong silently when one side changes alone.
 *
 * What a browser draws (the banners, wallpapers, screenshots, reels and
 * drawings) is written by the export scripts, and nothing redraws it in a
 * test: it is held to being in export/ under the name the scripts give it,
 * at the size it is drawn, and to the README's tables saying those sizes.
 */

const repo = resolve(import.meta.dirname, '../..')
const read = (path: string): string => readFileSync(resolve(repo, path), 'utf8')
/* Drawn once: it sets the lockups' names in Inter, which takes most of this file's time. */
const drawn = catalog()

const COPIES = [
  'packages/ui/src/foundations/Logo/logoPaths.ts',
  'packages/ui/.storybook/theme.ts',
  'packages/ui/.storybook/public/favicon.svg',
  'apps/site/public/favicon.svg',
]

describe('the pack and the repository', () => {
  it('draws the mark as every copy of it does', () => {
    for (const path of COPIES) {
      expect(read(path), path).toContain(SECTION)
      /* Storybook's theme draws the section alone, as a tile */
      if (!path.endsWith('theme.ts')) expect(read(path), path).toContain(BORE)
    }
  })

  it("uses the interface's colours", () => {
    const tokens = read('packages/ui/src/styles/tokens.css')
    const token = (name: string): string => new RegExp(`--${name}:\\s*(#[0-9a-fA-F]{6})`).exec(tokens)?.[1]?.toLowerCase() ?? ''
    expect({ cobalt: token('live'), violet: token('signal'), ink: token('t-1'), paper: token('n-2') }).toEqual({
      cobalt: COBALT,
      violet: VIOLET,
      ink: INK,
      paper: PAPER,
    })
  })

  it("has the desktop app's icons", () => {
    for (const name of [
      'cobalt',
      'cobalt-dark',
      'paper',
      'ink',
      'solid',
      'solid-dark',
      'first-snow',
      'silent-night',
      'jumper',
      'fireside',
      'gingerbread',
      'cocoa',
    ]) {
      expect(read(`brand/export/app-icon/${name}.svg`), name).toBe(read(`apps/desktop/resources/icons/${name}.svg`))
    }
  })

  it("has Althar's face as GitHub shows it on a commit: the AltharAi account's picture, the ink avatar", () => {
    expect(read('brand/export/avatar/avatar-ink.svg')).toBe(read('apps/desktop/resources/faces/althar-ai.svg'))
  })

  it('has the wallpapers as the launch and their page draw them now: after changing either, run bun run export:wallpapers', () => {
    expect(JSON.parse(read('brand/wallpapers/drawn-from.json'))).toEqual(drawnFrom())
  })

  it('has every drawing as the code draws it: after changing one, run bun run export', async () => {
    const { files } = await drawn
    for (const f of files) expect(read(`brand/export/${f.file}`), f.file).toBe(f.content)
  })
})

describe('the catalog', () => {
  it('names each file it writes once', async () => {
    const { files, rasters } = await drawn
    const names = [...files, ...rasters].map((f) => f.file)
    expect(names.length).toBeGreaterThan(0)
    expect(new Set(names).size).toBe(names.length)
  })

  it('makes every PNG from an SVG it draws', async () => {
    const { files, rasters } = await drawn
    const svgs = new Set(files.map((f) => f.file))
    for (const r of rasters) expect(svgs.has(r.from), r.file).toBe(true)
  })
})

const exported = (file: string): string => resolve(repo, 'brand/export', file)
const readme = read('brand/README.md')
const size = async (file: string): Promise<[number | undefined, number | undefined]> => {
  const { width, height } = await sharp(exported(file)).metadata()
  return [width, height]
}

describe('the banners', () => {
  it('are in the pack at the size each is drawn, at each width an avatar asks for', async () => {
    for (const b of BANNERS) {
      const [w, h] = [b.width * b.scale, b.height * b.scale]
      if (b.sizes) for (const width of b.sizes) expect(await size(`${b.folder}/${b.file}-${width}.png`)).toEqual([width, (width * h) / w])
      else expect(await size(`${b.folder}/${b.file}.png`), b.file).toEqual([w, h])
    }
  })

  it("are in the README's table at the size each is drawn", () => {
    for (const b of BANNERS.filter((b) => b.folder === 'banner'))
      expect(readme).toContain(`| \`${b.file}.png\` | ${b.width * b.scale} × ${b.height * b.scale} |`)
  })
})

describe('the wallpapers', () => {
  it('are drawn for each screen in each theme, and previewed from screens there are', () => {
    expect(WALLPAPERS.map((w) => w.file).toSorted()).toEqual(
      SCREENS.flatMap((s) => THEMES.map((theme) => `aurora-${theme}-${s.key}.jpg`)).toSorted(),
    )
    for (const p of PREVIEWS) expect(SCREENS.map((s) => s.key)).toContain(p.from)
  })

  it('are in the pack at their screen’s size, with their previews and the card', async () => {
    for (const w of WALLPAPERS) expect(await size(`wallpaper/${w.file}`), w.file).toEqual([w.width, w.height])
    for (const p of PREVIEWS)
      for (const theme of THEMES) expect((await size(`wallpaper/aurora-${theme}-${p.from}-preview.jpg`))[0]).toBe(p.width)
    expect(await size('wallpaper/aurora-card.png')).toEqual([CARD.width, CARD.height])
  })

  it("are in the README's table at their screen's size", () => {
    for (const s of SCREENS)
      expect(readme).toContain(`| \`aurora-light-${s.key}.jpg\`, \`aurora-dark-${s.key}.jpg\` | ${s.width} × ${s.height} |`)
  })
})

describe('the screenshots, reels and drawings', () => {
  it('are in the pack, each reel and drawing in each of its themes', () => {
    const files = [
      ...SCREENSHOTS.map((s) => `screenshots/${s.file}.png`),
      ...REELS.flatMap((r) => (r.themes ?? ['light']).map((theme) => `reels/${r.file}${theme === 'dark' ? '-dark' : ''}.gif`)),
      ...DRAWINGS.flatMap((d) => [`drawings/${d.file}.jpg`, `drawings/${d.file}-dark.jpg`]),
    ]
    expect(files.filter((file) => !existsSync(exported(file)))).toEqual([])
  })

  it("draw the landing page's own drawings", () => {
    for (const d of DRAWINGS)
      expect(existsSync(resolve(repo, `apps/site/src/home/bodies/desktop/styled/d-${d.file}.html`)), d.file).toBe(true)
  })

  it('open each story in the light, or in the dark when asked', () => {
    expect(storyUrl('http://localhost:6006', 'screens-home--busy')).toBe(
      'http://localhost:6006/iframe.html?id=screens-home--busy&viewMode=story',
    )
    expect(storyUrl('http://localhost:6006', 'screens-home--busy', 'dark')).toBe(
      'http://localhost:6006/iframe.html?id=screens-home--busy&viewMode=story&globals=theme:dark',
    )
  })
})
