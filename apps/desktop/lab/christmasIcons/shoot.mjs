// The lab's screenshots, at 1×, into shots/: for each direction, its icons (large, in the Dock, at every size) and
// Settings light and dark. Needs the lab running (README.md). node lab/christmasIcons/shoot.mjs [ids…]
import { chromium } from '../../../../node_modules/.bun/playwright@1.65.1/node_modules/playwright/index.mjs'

const ids = process.argv.slice(2).length > 0 ? process.argv.slice(2) : ['today', 'a', 'b', 'c', 'd']
const browser = await chromium.launch()
const page = await browser.newPage({ viewport: { width: 1880, height: 2200 }, deviceScaleFactor: 1 })
page.on('pageerror', (error) => console.warn('[pageerror]', error.message))
for (const id of ids) {
  await page.goto(`http://localhost:6241/?look=${id}`)
  await page.waitForSelector('[data-ready]', { timeout: 120_000 })
  await page.waitForFunction(() => [...document.images].every((image) => image.complete && image.naturalWidth > 0), null, {
    timeout: 60_000,
  })
  for (const frame of page.frames().slice(1)) await frame.waitForSelector('[data-ready]', { timeout: 120_000 })
  await page.waitForTimeout(800)
  await page.locator('[data-shot="icons"]').screenshot({ path: `lab/christmasIcons/shots/${id}-icons.png` })
  await page.locator('[data-shot="settings"]').screenshot({ path: `lab/christmasIcons/shots/${id}-settings.png` })
  console.warn(id)
}
await browser.close()
