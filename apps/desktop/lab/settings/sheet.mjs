// A contact sheet of shots already taken, to scan many pages at once (not a 1× shot):
//   node lab/settings/sheet.mjs sheet-name a-althar-account a-althar-agents …   or by a start: node lab/settings/sheet.mjs a-althar --start=a-althar
// Writes lab/settings/shots/<sheet-name>.png, three shots a row, each 600 wide.
import { readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
const [name, ...rest] = process.argv.slice(2)
const start = rest.find((one) => one.startsWith('--start='))?.slice('--start='.length)
const shots =
  start === undefined
    ? rest
    : readdirSync(out)
        .filter((one) => one.startsWith(start) && one.endsWith('.png'))
        .map((one) => one.slice(0, -4))
        .sort()
const cells = shots
  .map((one) => `<figure><img src="${pathToFileURL(join(out, `${one}.png`)).href}"><figcaption>${one}</figcaption></figure>`)
  .join('')
const html = `<!doctype html><style>
body{margin:0;padding:16px;background:#ddd;font:12px system-ui;display:grid;grid-template-columns:repeat(3,600px);gap:16px;align-items:start}
figure{margin:0}img{width:600px;display:block;border:1px solid #bbb}figcaption{padding:4px 0}
</style>${cells}`
const browser = await chromium.launch()
const page = await browser.newPage({ viewport: { width: 1880, height: 600 }, deviceScaleFactor: 1 })
// From a file beside the shots, so the page may load them.
const file = join(out, `${name}.html`)
writeFileSync(file, html)
await page.goto(pathToFileURL(file).href, { waitUntil: 'load' })
await page.screenshot({ path: join(out, `${name}.png`), fullPage: true })
await browser.close()
rmSync(file)
process.stdout.write(`sheet ${name}: ${shots.length} shots\n`)
