// Lays each print's shots at every size side by side, captioned, as one picture: shots/sheet-<print>.png.
// node lab/artifact-in-chat/sheet.ts, after shoot.ts. Chromium can't start in an agent's sandbox on a Mac; run it outside.
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { chromium } from '@playwright/test'

const shots = join(import.meta.dirname, 'shots')

const NAMES = { spill: 'Spill', press: 'Press', ripple: 'Ripple', inks: 'Two inks', rain: 'Rain' } as const

const tiles = (z: string) => [
  { file: `room-${z}-1920.png`, words: 'Room, a 1920 × 1200 screen' },
  { file: `room-${z}-1280.png`, words: 'Room, a 1280 window' },
  { file: `room-${z}-880.png`, words: 'Room, 880: the app’s narrowest window' },
  { file: `room-${z}-720.png`, words: 'Room under 760 wide: stacked, the canvas short' },
  { file: `room-${z}-dark.png`, words: 'Dark' },
  { file: `room-${z}-still.png`, words: 'Reduced motion: its still' },
  { file: `b1-${z}.png`, words: 'In the thread, its picture while drawing' },
  { file: `b1-${z}-880.png`, words: 'In the thread, at 880' },
]

const page = (z: keyof typeof NAMES) => `<!doctype html><html><head><meta charset="utf-8"><style>
  body { margin: 0; padding: 28px; background: #e9e5db; font: 13px/1.4 Inter, system-ui, sans-serif; color: #141417; }
  h1 { margin: 0 0 18px; font-size: 17px; font-weight: 650; }
  .grid { display: grid; grid-template-columns: repeat(4, 400px); gap: 22px 18px; }
  figure { margin: 0; display: flex; flex-direction: column; gap: 7px; }
  .frame { display: grid; place-items: center; height: 280px; border-radius: 8px; background: #dcd8cd; overflow: hidden; }
  img { max-width: 400px; max-height: 280px; display: block; box-shadow: 0 0 0 1px rgba(20,20,28,.12); }
  figcaption { color: #45454c; }
</style></head><body><h1>Print · ${NAMES[z]}, at every size</h1><div class="grid">${tiles(z)
  .map((tile) => `<figure><div class="frame"><img src="${tile.file}"></div><figcaption>${tile.words}</figcaption></figure>`)
  .join('')}</div></body></html>`

const browser = await chromium.launch()
for (const z of Object.keys(NAMES) as Array<keyof typeof NAMES>) {
  const html = join(shots, `sheet-${z}.html`)
  writeFileSync(html, page(z))
  const tab = await browser.newPage({ viewport: { width: 1730, height: 800 }, deviceScaleFactor: 1 })
  await tab.goto(pathToFileURL(html).href)
  await tab.waitForLoadState('load')
  await tab.screenshot({ path: join(shots, `sheet-${z}.png`), fullPage: true })
  await tab.close()
}
await browser.close()
