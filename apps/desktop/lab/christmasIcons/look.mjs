// Takes a picture of a page of the lab once it says it's ready, and prints what it logged: for drawing the icons.
// node lab/christmasIcons/look.mjs '<path and query>' <out.png> [width] [height] [scale]
import { chromium } from '../../../../node_modules/.bun/playwright@1.65.1/node_modules/playwright/index.mjs'

const [path, out, width = '1280', height = '800', scale = '1'] = process.argv.slice(2)
const browser = await chromium.launch()
const page = await browser.newPage({ viewport: { width: Number(width), height: Number(height) }, deviceScaleFactor: Number(scale) })
page.on(
  'console',
  (message) => (message.type() === 'error' || message.type() === 'warning') && console.warn(`[${message.type()}]`, message.text()),
)
page.on('pageerror', (error) => console.warn('[pageerror]', error.message))
await page.goto(`http://localhost:6241${path}`)
await page.waitForSelector('[data-ready]', { timeout: 120_000 }).catch(() => console.warn('not ready in time'))
// Every picture decoded, and every frame of Settings ready, before the picture is taken.
await page
  .waitForFunction(() => [...document.images].every((image) => image.complete && image.naturalWidth > 0), null, { timeout: 60_000 })
  .catch(() => console.warn('pictures not loaded in time'))
for (const frame of page.frames().slice(1))
  await frame.waitForSelector('[data-ready]', { timeout: 120_000 }).catch(() => console.warn('a frame was not ready in time'))
await page.waitForTimeout(600)
await page.screenshot({ path: out, fullPage: true })
await browser.close()
