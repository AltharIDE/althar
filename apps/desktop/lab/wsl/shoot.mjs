// Screenshots of the WSL lab, light, into lab/wsl/shots (git-ignored), with the lab running on port 6198:
//   node lab/wsl/shoot.mjs            every shot, at 1×
//   SCALE=2 node lab/wsl/shoot.mjs    at 2×, for a person to look at
//   node lab/wsl/shoot.mjs a b-       only those (by the start of their names)
// Chromium needs to run outside a sandbox. Where Playwright's own browser isn't installed, CHROMIUM names one.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const say = (...words) => process.stdout.write(`${words.join(' ')}\n`)
const only = process.argv.slice(2)
const wanted = (name) => only.length === 0 || only.some((one) => name.startsWith(one))
const scale = Number(process.env.SCALE ?? 1)

const menu = [
  ['click', 'button[aria-label*="Computers"]'],
  ['wait', 500],
]
const connect = [...menu, ['click', 'text=Connect a home…'], ['wait', 700], ['click', 'text=Set one up'], ['wait', 800]]
const folder = [
  ['click', 'text=A folder'],
  ['wait', 400],
  ['click', 'button:has-text("Choose a folder")'],
  ['wait', 900],
]

/** Each shot: its name, the address's choices, and what's done first. */
const SHOTS = [
  { name: '0-today-menu', query: 'd=today', steps: menu },
  { name: 'a1-ways', query: 'd=a', steps: connect },
  { name: 'a2-pick', query: 'd=a', steps: [...connect, ['click', 'button:has-text("Continue")'], ['wait', 900]] },
  { name: 'a3-crowded', query: 'd=a&many=1&dialog=1' },
  {
    name: 'a3-wsl1',
    query: 'd=a&many=1&dialog=1',
    steps: [
      ['click', '[role=radio]:has-text("Ubuntu-20.04")'],
      ['wait', 400],
    ],
  },
  { name: 'a4-setting', query: 'd=a&ubuntu=setting&at=2&dialog=1' },
  { name: 'a5-done', query: 'd=a&ubuntu=home&dialog=1' },
  { name: 'a6-no-distro', query: 'd=a&none=1&dialog=1' },
  { name: 'b1-menu', query: 'd=b', steps: menu },
  { name: 'b2-crowded', query: 'd=b&many=1', steps: menu },
  { name: 'b3-setting', query: 'd=b', steps: [...menu, ['click', '[role=menuitem]:has-text("Ubuntu")'], ['wait', 2200]] },
  { name: 'c1-offer', query: 'd=c&to=/new', steps: folder },
  { name: 'c2-setting', query: 'd=c&to=/new', steps: [...folder, ['click', 'button:has-text("Set up Ubuntu")'], ['wait', 2300]] },
  { name: 'd1-folder', query: 'd=d&to=/new', steps: folder },
  { name: 'd2-home', query: 'd=d' },
  { name: 'u1-home', query: 'd=a&ubuntu=home&wsl=1' },
  { name: 'u2-menu', query: 'd=a&ubuntu=home&wsl=1', steps: menu },
  { name: 'u3-board', query: 'd=a&ubuntu=home&wsl=1&to=/projects/p_api' },
  { name: 'u4-manage', query: 'd=a&ubuntu=home&wsl=1', steps: [...menu, ['click', 'text=Manage homes…'], ['wait', 900]] },
  { name: 'n1-narrow-menu', query: 'd=b&many=1&narrow=1', steps: menu },
  { name: 'n2-narrow-ubuntu', query: 'd=a&ubuntu=home&wsl=1&narrow=1', steps: menu },
]

const browser = await chromium.launch(process.env.CHROMIUM === undefined ? {} : { executablePath: process.env.CHROMIUM })
for (const shot of SHOTS) {
  if (!wanted(shot.name)) continue
  // As the person's PC has it: British English, London's time.
  const page = await browser.newPage({
    viewport: { width: 1280, height: 800 },
    deviceScaleFactor: scale,
    locale: 'en-GB',
    timezoneId: 'Europe/London',
  })
  page.on('pageerror', (error) => say('page error:', shot.name, error.message))
  await page.goto(`http://localhost:6198/?${shot.query}&dark=0&shot=1`, { waitUntil: 'domcontentloaded', timeout: 90_000 })
  await page.waitForTimeout(3000)
  for (const [kind, a] of shot.steps ?? []) {
    if (kind === 'click') await page.locator(a).first().click({ timeout: 10_000 })
    if (kind === 'wait') await page.waitForTimeout(a)
  }
  // Nothing pointed at: no hover left on what was last pressed.
  await page.mouse.move(2, 798)
  await page.waitForTimeout(250)
  await page.screenshot({ path: join(out, `${shot.name}.png`) })
  say('shot', shot.name)
  await page.close()
}
await browser.close()
