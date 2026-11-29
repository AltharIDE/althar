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
  readonly steps?: ReadonlyArray<{ readonly card?: string; readonly key?: string; readonly room?: string; readonly wait?: number }>
}

const SHOTS: ReadonlyArray<Shot> = [
  // Tasks, with one ready to view: Artifacts' violet dot.
  { name: '1-tasks-one-ready', query: 'm=2' },
  // Artifacts with several new: every card one size, the new ones saying so in violet; and the table.
  { name: '2-several', query: 'm=3&w=artifacts' },
  { name: '2-several-list', query: 'm=3&w=artifacts', steps: [{ key: 'list' }] },
  // One still drawing.
  { name: '3-drawing', query: 'm=4&w=artifacts' },
  // Opened and back: its mark gone (after its morph), the others still new.
  { name: '4-back', query: 'm=3&w=artifacts', steps: [{ card: 'App Store and Play screenshots' }, { key: 'Escape' }, { wait: 1500 }] },
  // Crowded, with Needs you.
  { name: '5-needs-you', query: 'm=5' },
  // Dark.
  { name: '6-dark-tasks', query: 'm=5&theme=dark' },
  { name: '6-dark-artifacts', query: 'm=3&w=artifacts&theme=dark' },
  // The app's narrowest window.
  { name: '7-880-tasks', query: 'm=5&size=880', width: 880 },
  { name: '7-880-artifacts', query: 'm=3&w=artifacts&size=880', width: 880 },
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
    await page.waitForTimeout(step.wait ?? 700)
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
  await page.goto(`${LAB}?${query.replace(/^&/, '')}${dark ? '&theme=dark' : ''}`)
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
if (wanted('0-sheet'))
  await sheet(browser, '0-sheet', 'The views’ switch on Tasks, through the five moments', [{ label: 'Light', query: '' }], false)
if (wanted('0-sheet-dark')) await sheet(browser, '0-sheet-dark', 'Dark', [{ label: 'Dark', query: '' }], true)
await browser.close()
