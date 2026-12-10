// Writes the knitted set's new icons into the app: node lab/christmasIcons/exportIcons.mjs (the lab running).
import { writeFile } from 'node:fs/promises'
import { chromium } from '../../../../node_modules/.bun/playwright@1.65.1/node_modules/playwright/index.mjs'

const browser = await chromium.launch()
const page = await browser.newPage()
await page.goto('http://localhost:6241/export.html')
await page.waitForSelector('[data-ready]', { state: 'attached', timeout: 120_000 })
const icons = await page.evaluate(() => window.icons)
for (const [id, { svg, png }] of Object.entries(icons)) {
  await writeFile(`resources/icons/${id}.svg`, svg)
  await writeFile(`resources/icons/${id}.png`, Buffer.from(png, 'base64'))
  console.warn(id, svg.length)
}
await browser.close()
