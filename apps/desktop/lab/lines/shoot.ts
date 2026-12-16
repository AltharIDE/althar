import { chromium } from '@playwright/test'

/*
 * The lab's screenshots, off the page as it runs (README.md):
 *   node lab/lines/shoot.ts [only]
 * Each is a query, and what to open in it: the header a click opens, by its words.
 */
const only = process.argv[2]
const SHOTS: ReadonlyArray<readonly [name: string, query: string, opens: ReadonlyArray<string | RegExp>]> = [
  ['1-chat-over-today', 'd=today&p=chat&m=over', []],
  ['1-chat-over-a', 'd=a&p=chat&m=over', [/^Queued/]],
  ['1-chat-over-b', 'd=b&p=chat&m=over', [/^Merged #1572/]],
  ['1-chat-over-c', 'd=c&p=chat&m=over', [/^Worked for 48s/]],
  ['1-chat-over-d', 'd=d&p=chat&m=over', []],
  ['1-chat-over-e', 'd=e&p=chat&m=over', [/^Merged #1571 and/, /^Merged #1572/]],
  ['2-task-over-today', 'd=today&p=task&m=over', []],
  ['2-task-over-a', 'd=a&p=task&m=over', [/^Lost the/]],
  ['2-task-over-b', 'd=b&p=task&m=over', [/^Reconnected/]],
  ['2-task-over-c', 'd=c&p=task&m=over', [/^Worked for 14m/]],
  ['2-task-over-d', 'd=d&p=task&m=over', [/^Worked for 14m/]],
  ['2-task-over-e', 'd=e&p=task&m=over', [/^Worked for 14m/, /^Reconnected/]],
  ['3-chat-live-c', 'd=c&p=chat&m=live', []],
  ['3-chat-live-d', 'd=d&p=chat&m=live', []],
  ['3-chat-live-e', 'd=e&p=chat&m=live', []],
  ['3-task-live-b', 'd=b&p=task&m=live', []],
  ['3-task-live-d', 'd=d&p=task&m=live', []],
  ['3-task-live-e', 'd=e&p=task&m=live', []],
  ['3-task-merging-e', 'd=e&p=task&m=over&at=10', []],
  ['4-chat-stuck-today', 'd=today&p=chat&m=stuck', []],
  ['4-chat-stuck-a', 'd=a&p=chat&m=stuck', []],
  ['4-chat-stuck-c', 'd=c&p=chat&m=stuck', []],
  ['4-chat-stuck-d', 'd=d&p=chat&m=stuck', []],
  ['4-chat-stuck-e', 'd=e&p=chat&m=stuck', []],
  ['4-chat-stuck-b', 'd=b&p=chat&m=stuck', ['What led to it']],
  ['4-task-stuck-today', 'd=today&p=task&m=stuck', []],
  ['4-task-stuck-e', 'd=e&p=task&m=stuck', []],
  ['5-dark-chat-e', 'd=e&p=chat&m=over&dark=1', [/^Merged #1571 and/, /^Merged #1572/]],
  ['5-dark-task-e', 'd=e&p=task&m=stuck&dark=1', ['What led to it']],
  ['6-narrow-e', 'd=e&p=chat&m=over&narrow=1', []],
  ['7-every-line', 'k=1', []],
]

const browser = await chromium.launch()
const page = await browser.newPage({ viewport: { width: 900, height: 860 } })
const errors = new Set<string>()
page.on('pageerror', (error) => errors.add(error.message))
page.on('console', (message) => {
  if (message.type() === 'error') errors.add(message.text())
})
for (const [name, query, opens] of SHOTS) {
  if (only !== undefined && !name.includes(only)) continue
  await page.goto(`http://localhost:6227/?${query}`)
  await page.waitForTimeout(700)
  for (const words of opens) {
    const button = page.locator('[data-lab-window]').getByRole('button', { name: words }).last()
    await button.click({ timeout: 3000 }).catch(() => errors.add(`${name}: nothing to open by ${String(words)}`))
    await page.waitForTimeout(450)
  }
  await page.mouse.move(5, 400)
  await page.screenshot({ path: new URL(`./shots/${name}.png`, import.meta.url).pathname })
}
await browser.close()
for (const error of errors) console.error(error)
