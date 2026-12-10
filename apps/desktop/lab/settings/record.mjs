// A GIF of something moving in the settings lab, at 1×, into lab/settings/shots (git-ignored), with the lab running on
// port 6236 and ffmpeg on the path:
//   node lab/settings/record.mjs b-orbit "look=b&section=general&header=orbit" --of="[data-header]" --for=8 --speed=3
//   node lab/settings/record.mjs b-pass "look=b&section=general&header=pass" --of="[data-header]" --sweep
// --of: the part of the page to record; --for: seconds; --speed: how much faster it plays than it ran; --sweep: the
// pointer goes across the part and back as it records.
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { execFileSync } from 'node:child_process'
import { chromium } from '@playwright/test'

const [name, query, ...rest] = process.argv.slice(2)
const flag = (key, fallback) => rest.find((one) => one.startsWith(`--${key}=`))?.slice(key.length + 3) ?? fallback
const of = flag('of', 'body')
const seconds = Number(flag('for', '6'))
const speed = Number(flag('speed', '1'))
const sweep = rest.includes('--sweep')

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const frames = mkdtempSync(join(tmpdir(), 'lab-gif-'))
const browser = await chromium.launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 1 })
await page.goto(`http://localhost:6236/?${query}`, { waitUntil: 'domcontentloaded', timeout: 90_000 })
const part = page.locator(of).first()
await part.waitFor()
await page.waitForTimeout(1200)
const box = await part.boundingBox()
const started = Date.now()
let count = 0
while (Date.now() - started < seconds * 1000) {
  if (sweep && box !== null) {
    // across and back once, a little inside the part
    const t = (Date.now() - started) / (seconds * 1000)
    const along = t < 0.5 ? t * 2 : 2 - t * 2
    await page.mouse.move(box.x + box.width * (0.3 + along * 0.4), box.y + box.height * (0.25 + along * 0.5))
  }
  await part.screenshot({ path: join(frames, `${String(count).padStart(4, '0')}.png`) })
  count += 1
}
await browser.close()
const rate = Math.max(1, Math.round((count / seconds) * speed))
const gif = join(out, `${name}.gif`)
execFileSync('ffmpeg', [
  '-y',
  '-loglevel',
  'error',
  '-framerate',
  String(rate),
  '-i',
  join(frames, '%04d.png'),
  '-filter_complex',
  '[0:v]split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4',
  gif,
])
rmSync(frames, { recursive: true, force: true })
process.stdout.write(`recorded ${name}: ${count} frames, played at ${rate} a second\n`)
