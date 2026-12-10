// Screenshots of the home lab, at 1×, into lab/home/shots (git-ignored), with the lab running on port 6197:
//   node lab/home/shoot.mjs            every shot, light and dark
//   node lab/home/shoot.mjs a c-       only those (by the start of their names)
// Chromium needs to run outside a sandbox.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const say = (...words) => process.stdout.write(`${words.join(' ')}\n`)
const only = process.argv.slice(2)
const wanted = (name) => only.length === 0 || only.some((one) => name.startsWith(one))

const DISK = 'look around my computer and see what space we can free up'

/** Ask on the page's first composer, and wait for the answer. */
const ask = (words) => [
  ['fill', 'textarea', words],
  ['press', 'Enter'],
  ['wait', 9500],
]

/** Each shot: its name, the address's choices, what's done first, its height, and whether it's taken dark too. */
const SHOTS = [
  { name: '0-today', query: 'd=today' },
  { name: 'a-home', query: 'd=a', dark: true },
  { name: 'a-chat', query: 'd=a', steps: ask(DISK) },
  { name: 'e-home', query: 'd=e', dark: true },
  { name: 'e-quiet', query: 'd=e&quiet=1', dark: true },
  {
    name: 'e-where',
    query: 'd=e',
    steps: [
      ['click', 'button:has-text("No project")'],
      ['wait', 400],
    ],
  },
  {
    name: 'e-project',
    query: 'd=e',
    steps: [
      ['click', 'button:has-text("No project")'],
      ['wait', 300],
      ['click', '[role="menuitemradio"]:has-text("althar")'],
      ['wait', 400],
    ],
  },
  { name: 'e-chat', query: 'd=e', steps: ask(DISK) },
  {
    name: 'e-sent',
    query: 'd=e',
    steps: [
      ['click', 'button:has-text("No project")'],
      ['wait', 300],
      ['click', '[role="menuitemradio"]:has-text("meridian")'],
      ['wait', 300],
      ['fill', 'textarea', 'why does the checkout test flake on CI?'],
      ['press', 'Enter'],
      ['wait', 2500],
    ],
  },
  { name: 'e-narrow', query: 'd=e&narrow=1' },
  { name: 'f-greeting', query: 'd=f', dark: true },
  { name: 'm-ideas', query: 'd=m', dark: true },
  {
    name: 'm-another',
    query: 'd=m',
    steps: [
      ['click', 'button[aria-label="Another idea"]'],
      ['wait', 1400],
    ],
  },
  {
    name: 'm-taken',
    query: 'd=m',
    steps: [
      ['click', 'span[role="button"]'],
      ['wait', 300],
    ],
  },
  {
    name: 'm-project',
    query: 'd=m',
    steps: [
      ['click', 'button:has-text("No project")'],
      ['wait', 300],
      ['click', '[role="menuitemradio"]:has-text("meridian")'],
      ['wait', 1400],
    ],
  },
  { name: 'u-drafted', query: 'd=u', dark: true },
  { name: 'g-sheet', query: 'd=g', dark: true },
  { name: 'h-pencil', query: 'd=h', dark: true },
  { name: 'i-blueprint', query: 'd=i', dark: true },
  { name: 'y-window', query: 'd=y', dark: true },
  { name: 'j-paper', query: 'd=j', dark: true },
  { name: 'k-screen', query: 'd=k', dark: true },
  { name: 'l-glow', query: 'd=l', dark: true },
  { name: 'l-quiet', query: 'd=l&quiet=1', dark: true },
]

const browser = await chromium.launch()
for (const shot of SHOTS) {
  for (const dark of shot.dark ? [false, true] : [false]) {
    const name = `${shot.name}${dark ? '-dark' : ''}`
    if (!wanted(name)) continue
    // As the person's Mac has it: British English, London's time.
    const page = await browser.newPage({
      viewport: { width: 1280, height: shot.height ?? 800 },
      deviceScaleFactor: 1,
      locale: 'en-GB',
      timezoneId: 'Europe/London',
    })
    page.on('pageerror', (error) => say('page error:', name, error.message))
    await page.goto(`http://localhost:6197/?${shot.query}&dark=${dark ? 1 : 0}&shot=1`, { waitUntil: 'domcontentloaded', timeout: 90_000 })
    await page.waitForTimeout(2200)
    for (const [kind, a, b] of shot.steps ?? []) {
      if (kind === 'fill') await page.locator(a).first().fill(b)
      if (kind === 'press') await page.keyboard.press(a)
      if (kind === 'click') await page.locator(a).first().click()
      if (kind === 'wait') await page.waitForTimeout(a)
    }
    // Nothing pointed at: no hover left on what was last pressed.
    await page.mouse.move(2, (shot.height ?? 800) - 2)
    await page.waitForTimeout(250)
    await page.screenshot({ path: join(out, `${name}.png`) })
    say('shot', name)
    await page.close()
  }
}
await browser.close()
