// Shoots the lab's states, at 1×, into lab/tasks-artifacts/shots (the lab running on 6241):
// node lab/tasks-artifacts/shoot.ts [name-prefix…]. Chromium can't start in an agent's sandbox on a Mac; run it outside.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'

import { type Browser, chromium, type Page } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const LAB = 'http://localhost:6241/'

interface Shot {
  readonly name: string
  readonly query: string
  readonly width?: number
  readonly height?: number
  /** What to press before the picture, in order: a card by its title, a key. */
  readonly steps?: ReadonlyArray<{ readonly card?: string; readonly key?: string; readonly room?: string }>
}

const SHOTS: ReadonlyArray<Shot> = [
  // The views, each way, on the home view with one artifact ready to view.
  { name: '1-a-tasks', query: 'c=a&i=y&m=2' },
  { name: '1-b-tasks', query: 'c=b&i=y&m=2' },
  { name: '1-c-tasks', query: 'c=c&i=y&m=2' },
  // The cards, each mark, with several new.
  { name: '2-x-several', query: 'c=a&i=x&m=3&w=artifacts' },
  { name: '2-y-several', query: 'c=a&i=y&m=3&w=artifacts' },
  { name: '2-z-several', query: 'c=a&i=z&m=3&w=artifacts' },
  { name: '2-y-several-list', query: 'c=a&i=y&m=3&w=artifacts', steps: [{ key: 'list' }] },
  // One still drawing.
  { name: '3-y-drawing', query: 'c=a&i=y&m=4&w=artifacts' },
  // Opening one sees it: open, back, and the home view after.
  { name: '4-open', query: 'c=a&i=y&m=3&w=artifacts', steps: [{ card: 'App Store and Play screenshots' }] },
  { name: '4-back', query: 'c=a&i=y&m=3&w=artifacts', steps: [{ card: 'App Store and Play screenshots' }, { key: 'Escape' }] },
  {
    name: '4-all-seen',
    query: 'c=a&i=y&m=2&w=artifacts',
    steps: [{ card: 'App Store and Play screenshots' }, { key: 'Escape' }, { room: 'Tasks' }],
  },
  // Crowded, with Needs you.
  { name: '5-a-needs-you', query: 'c=a&i=y&m=5' },
  { name: '5-c-needs-you', query: 'c=c&i=y&m=5' },
  // Dark.
  { name: '6-dark-tasks', query: 'c=a&i=y&m=5&theme=dark' },
  { name: '6-dark-artifacts', query: 'c=a&i=y&m=3&w=artifacts&theme=dark' },
  { name: '6-dark-z', query: 'c=a&i=z&m=3&w=artifacts&theme=dark' },
  // The app's narrowest window.
  { name: '7-a-880', query: 'c=a&i=y&m=5&size=880', width: 880 },
  { name: '7-b-880', query: 'c=b&i=y&m=5&size=880', width: 880 },
  { name: '7-y-880', query: 'c=a&i=y&m=3&w=artifacts&size=880', width: 880 },
]

const ready = async (page: Page) => {
  await page.locator('[data-lab-window]').waitFor()
  await page.waitForTimeout(1200)
}

const press = async (page: Page, steps: NonNullable<Shot['steps']>) => {
  for (const step of steps) {
    if (step.card !== undefined) await page.getByRole('button', { name: step.card }).first().click()
    if (step.room !== undefined) await page.getByRole('radio', { name: new RegExp(`^${step.room}`) }).click()
    if (step.key === 'list') await page.getByRole('radio', { name: 'List' }).click()
    else if (step.key !== undefined) await page.keyboard.press(step.key)
    await page.waitForTimeout(700)
  }
}

const window_ = async (browser: Browser, shot: Shot) => {
  const page = await browser.newPage({ viewport: { width: shot.width ?? 1280, height: shot.height ?? 800 }, deviceScaleFactor: 1 })
  await page.goto(`${LAB}?${shot.query}`)
  await ready(page)
  if (shot.steps !== undefined) await press(page, shot.steps)
  await page.locator('[data-lab-window]').screenshot({ path: join(out, `${shot.name}.png`) })
  await page.close()
}

/* ---- The sheet: the header's right end, every way, every moment ------ */

const MOMENTS = ['Nothing new', 'One ready', 'Several', 'One drawing', 'With Needs you'] as const

const headerOf = async (browser: Browser, query: string, dark: boolean): Promise<string> => {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 })
  await page.goto(`${LAB}?${query}${dark ? '&theme=dark' : ''}`)
  await ready(page)
  const shot = await page.screenshot({ clip: { x: 640, y: 46, width: 640, height: 42 } })
  await page.close()
  return `data:image/png;base64,${shot.toString('base64')}`
}

const sheet = async (
  browser: Browser,
  name: string,
  title: string,
  rows: ReadonlyArray<{ label: string; query: string }>,
  dark: boolean,
) => {
  const cells: Array<{ row: string; moment: string; src: string }> = []
  for (const row of rows)
    for (const [i, moment] of MOMENTS.entries())
      cells.push({ row: row.label, moment, src: await headerOf(browser, `${row.query}&m=${i + 1}`, dark) })
  const page = await browser.newPage({ viewport: { width: 1400, height: 400 }, deviceScaleFactor: 1 })
  const ink = dark ? '#ece8df' : '#1d1b18'
  const paper = dark ? '#191816' : '#f4f1ea'
  await page.setContent(`<html><body style="margin:0;padding:24px 28px;background:${paper};color:${ink};font:13px/1.4 -apple-system,Inter,sans-serif">
    <h1 style="font-size:16px;font-weight:600;margin:0 0 16px">${title}</h1>
    <table style="border-collapse:separate;border-spacing:0 6px">${rows
      .map(
        (row) =>
          `<tr><td colspan="2" style="padding:14px 0 2px;font-weight:600">${row.label}</td></tr>` +
          MOMENTS.map((moment) => {
            const cell = cells.find((one) => one.row === row.label && one.moment === moment)
            return `<tr><td style="width:120px;opacity:.6;vertical-align:middle">${moment}</td><td><img src="${cell?.src ?? ''}" style="display:block;border-radius:6px;box-shadow:0 0 0 1px rgba(128,120,100,.25)"></td></tr>`
          }).join(''),
      )
      .join('')}</table></body></html>`)
  await page.screenshot({ path: join(out, `${name}.png`), fullPage: true })
  await page.close()
}

const only = process.argv.slice(2)
const wanted = (name: string) => only.length === 0 || only.some((prefix) => name.startsWith(prefix))

const browser = await chromium.launch()
for (const shot of SHOTS) if (wanted(shot.name)) await window_(browser, shot)
if (wanted('0-sheet-views'))
  await sheet(
    browser,
    '0-sheet-views',
    'The views, each way (mark Y), on the home view',
    [
      { label: 'A · Swapped', query: 'c=a&i=y' },
      { label: 'B · Two words, two icons', query: 'c=b&i=y' },
      { label: 'C · Automations in ⋯', query: 'c=c&i=y' },
    ],
    false,
  )
if (wanted('0-sheet-marks'))
  await sheet(
    browser,
    '0-sheet-marks',
    'The Artifacts segment, each mark (views A), on the home view',
    [
      { label: 'X · Dot', query: 'c=a&i=x' },
      { label: 'Y · Dot, live while drawing (Z draws the segment as Y)', query: 'c=a&i=y' },
    ],
    false,
  )
if (wanted('0-sheet-dark')) await sheet(browser, '0-sheet-dark', 'Dark: views A, mark Y', [{ label: 'A · Y', query: 'c=a&i=y' }], true)
await browser.close()
