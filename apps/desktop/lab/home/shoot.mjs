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

/** Each shot: its name, the address's choices, what's done first, its height, and whether it's taken dark too. */
const SHOTS = [
  { name: '0-today', query: 'd=today', dark: true },
  { name: '0-today-quiet', query: 'd=today&quiet=1' },
  { name: 'a-home', query: 'd=a' },
  {
    name: 'a-chat',
    query: 'd=a',
    steps: [
      ['fill', 'textarea', DISK],
      ['press', 'Enter'],
      ['wait', 9500],
    ],
    dark: true,
  },
  { name: 'a-quiet', query: 'd=a&quiet=1' },
  { name: 'b-home', query: 'd=b', dark: true },
  {
    name: 'b-chat',
    query: 'd=b',
    steps: [
      ['click', "button[aria-label='New chat']"],
      ['wait', 400],
      ['fill', 'textarea', 'why is my mac so slow today?'],
      ['press', 'Enter'],
      ['wait', 6500],
    ],
  },
  {
    name: 'c-sheet',
    query: 'd=c&to=/projects/p_althar',
    steps: [
      ['click', '[data-lab-ask]'],
      ['wait', 500],
      ['fill', "[role='dialog'] textarea", DISK],
      ['press', 'Enter'],
      ['wait', 9500],
    ],
    dark: true,
  },
  {
    name: 'c-ask',
    query: 'd=c',
    steps: [
      ['click', '[data-lab-ask]'],
      ['wait', 600],
    ],
  },
  { name: 'd-day', query: 'd=d', height: 1180, dark: true },
  { name: 'e-start', query: 'd=e', height: 860, dark: true },
  {
    name: 'e-sent',
    query: 'd=e',
    steps: [
      ['fill', 'textarea', 'The sidebar flickers as the window resizes: find out why and fix it'],
      ['press', 'Enter'],
      ['wait', 2600],
    ],
  },
  {
    name: 'e-started',
    query: 'd=e',
    steps: [
      ['click', "li:has-text('DEV-512') button:has-text('Start')"],
      ['wait', 300],
    ],
    height: 860,
  },
  { name: 'f-mac', query: 'd=f', height: 1240, dark: true },
  {
    name: 'f-cleared',
    query: 'd=f',
    steps: [
      ['click', "li:has-text('Worktrees of 31') button:has-text('Clear')"],
      ['click', "li:has-text('Agents’ caches') button:has-text('Clear')"],
      ['wait', 500],
    ],
    height: 1240,
  },
  { name: 'g-sky', query: 'd=g', dark: true },
  { name: 'g-quiet', query: 'd=g&quiet=1' },
  { name: 'h-front', query: 'd=h', height: 1300, dark: true },
  { name: 'h-top', query: 'd=h', dark: true },
  { name: 'i-rest', query: 'd=i', height: 900, dark: true },
  {
    name: 'i-disk',
    query: 'd=i',
    steps: [
      ['click', "button:has-text('See what can go')"],
      ['wait', 9500],
    ],
    dark: true,
  },
  {
    name: 'i-cleared',
    query: 'd=i',
    steps: [
      ['click', "button:has-text('See what can go')"],
      ['wait', 9500],
      ['click', "button:has-text('Clear 75 GB')"],
      ['wait', 7500],
    ],
  },
  {
    name: 'i-slow',
    query: 'd=i',
    steps: [
      ['click', "button:has-text('Why so busy')"],
      ['wait', 6000],
    ],
    dark: true,
  },
  { name: 'j-river', query: 'd=j', dark: true },
  { name: 'j-narrow', query: 'd=j&narrow=1' },
  { name: 'g-narrow', query: 'd=g&narrow=1' },
  {
    name: 'j-merged',
    query: 'd=j',
    steps: [
      ['click', "button:has-text('Accept and merge')"],
      ['click', "button:has-text('Allow once')"],
      ['wait', 400],
    ],
  },
  {
    name: 'a-narrow',
    query: 'd=a&narrow=1',
    steps: [
      ['fill', 'textarea', DISK],
      ['press', 'Enter'],
      ['wait', 9500],
    ],
  },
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
