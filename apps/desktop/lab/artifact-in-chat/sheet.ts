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

/** The board: each card against its moments, Running and Needs you cut from the window; then dark and the narrowest window. */
const CARDS = { picture: 'Picture', marked: 'Marked', tile: 'Tile', today: 'Today' } as const
const MOMENTS = ['While its chat draws', 'Its chat asks you', 'On your answer']
const cut = (file: string, x = 333, y = 90, w = 632, h = 540, zoom = 0.62) =>
  `<div class="cut" style="width:${w * zoom}px;height:${h * zoom}px"><div style="width:${w}px;height:${h}px;zoom:${zoom};background:url('${file}') -${x}px -${y}px no-repeat"></div></div>`
const boardPage = () => `<!doctype html><html><head><meta charset="utf-8"><style>
  body { margin: 0; padding: 28px; background: #e9e5db; font: 13px/1.4 Inter, system-ui, sans-serif; color: #141417; }
  h1 { margin: 0 0 6px; font-size: 17px; font-weight: 650; }
  p.sub { margin: 0 0 18px; color: #45454c; }
  table { border-spacing: 16px 10px; margin: -10px -16px; }
  th { text-align: left; font-weight: 600; color: #45454c; padding: 0; }
  th.row { width: 90px; vertical-align: top; padding-top: 8px; }
  .cut { overflow: hidden; border-radius: 8px; box-shadow: 0 0 0 1px rgba(20,20,28,.12); }
</style></head><body><h1>The artifact on the board</h1><p class="sub">Running and Needs you, as each card has it</p><table>
  <tr><th></th>${MOMENTS.map((one) => `<th>${one}</th>`).join('')}</tr>
  ${Object.entries(CARDS)
    .map(
      ([key, name]) => `<tr><th class="row">${name}</th>${[1, 2, 3].map((m) => `<td>${cut(`board-${key}-${m}.png`)}</td>`).join('')}</tr>`,
    )
    .join('')}
</table></body></html>`
const boardMore = () => `<!doctype html><html><head><meta charset="utf-8"><style>
  body { margin: 0; padding: 28px; background: #e9e5db; font: 13px/1.4 Inter, system-ui, sans-serif; color: #141417; }
  h1 { margin: 0 0 18px; font-size: 17px; font-weight: 650; }
  table { border-spacing: 16px 10px; margin: -10px -16px; }
  th { text-align: left; font-weight: 600; color: #45454c; padding: 0; }
  th.row { width: 90px; vertical-align: top; padding-top: 8px; }
  .cut { overflow: hidden; border-radius: 8px; box-shadow: 0 0 0 1px rgba(20,20,28,.12); }
</style></head><body><h1>The artifact on the board: dark, and the app's narrowest window</h1><table>
  <tr><th></th><th>Asks you, dark</th><th>On your answer, dark</th><th>Asks you, 880 wide</th></tr>
  ${Object.entries(CARDS)
    .slice(0, 3)
    .map(
      ([key, name]) =>
        `<tr><th class="row">${name}</th><td>${cut(`board-${key}-2-dark.png`)}</td><td>${cut(`board-${key}-3-dark.png`)}</td><td>${cut(`board-${key}-2-880.png`, 222, 90, 440, 540)}</td></tr>`,
    )
    .join('')}
</table></body></html>`

const browser = await chromium.launch()
for (const [name, html] of [
  ['board', boardPage()],
  ['board-more', boardMore()],
] as const) {
  const file = join(shots, `sheet-${name}.html`)
  writeFileSync(file, html)
  const tab = await browser.newPage({ viewport: { width: 1400, height: 800 }, deviceScaleFactor: 1 })
  await tab.goto(pathToFileURL(file).href)
  await tab.waitForLoadState('load')
  await tab.screenshot({ path: join(shots, `sheet-${name}.png`), fullPage: true })
  await tab.close()
}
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
