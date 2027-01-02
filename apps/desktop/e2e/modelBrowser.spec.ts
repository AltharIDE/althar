import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { availableParallelism, tmpdir } from 'node:os'
import { join } from 'node:path'
import { Worker } from 'node:worker_threads'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * The full model picker, in a real window with every core kept busy: a model's default effort, and a model switched off,
 * show in the frame after the press. Each is timed in the window, from the press to the change on screen, and said on
 * the console. Here the runtime answers quickly, its store empty; that the press never waits on it, however long it takes, is
 * modelsBrowser.test.tsx's to show, with a runtime that answers only when told.
 */

// Threads die with the Playwright worker, including when a test times out and Playwright kills the worker.
const loaded = test.extend<{ cpuLoad: () => Promise<number> }>({
  cpuLoad: async ({ browserName: _browserName }, provideLoad) => {
    const workers: Array<Worker> = []
    try {
      await provideLoad(async () => {
        await Promise.all(
          Array.from({ length: availableParallelism() }, () => {
            const worker = new Worker(
              'const { parentPort } = require("node:worker_threads"); parentPort.postMessage("ready"); for (;;) {}',
              { eval: true },
            )
            workers.push(worker)
            return new Promise<void>((ready, failed) => worker.once('message', () => ready()).once('error', failed))
          }),
        )
        return workers.length
      })
    } finally {
      await Promise.all(workers.map((worker) => worker.terminate()))
    }
  },
})

/** Opens the full model picker from a preset's lead, in Settings › Tasks › Presets. */
const openBrowser = async (page: Win) => {
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await page
    .getByRole('navigation', { name: 'Settings' })
    .getByRole('button', { name: /^Tasks/ })
    .click()
  const presets = page.getByRole('main').getByRole('region', { name: 'Presets' })
  await presets.getByRole('button', { name: 'Tune' }).nth(4).click()
  await presets.getByRole('button', { name: 'Choose a model' }).click()
  await presets.getByRole('button', { name: /^Lead: / }).click()
  await page.getByRole('button', { name: /^All models/ }).click()
  return page.getByRole('dialog', { name: 'Models' })
}

loaded('the full model picker shows a default effort and a model switched off at once, with every core busy', async ({ cpuLoad }) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'light' }))
  const app = await launch(home, {}, { scheme: 'system' })
  const page = app.window
  try {
    await page.setSize(1180, 900)
    await openFirstProject(app, repository(home))
    const browser = await openBrowser(page)
    const first = browser.getByRole('combobox', { name: /^Default effort for / }).first()
    await expect(first).toBeVisible()
    const name = ((await first.getAttribute('aria-label')) ?? '').replace('Default effort for ', '')
    // By its name: switched off, its row moves below the ones in use.
    const effort = browser.getByRole('combobox', { name: `Default effort for ${name}`, exact: true })
    const was = (await effort.textContent()) ?? ''

    const cores = await cpuLoad()

    const shows = await page.timed(`Default effort for ${name}`, 'text')
    await effort.click()
    await expect(page.getByRole('option').first()).toBeVisible()
    const efforts = await Promise.all((await page.getByRole('option').all()).map(async (one) => ((await one.textContent()) ?? '').trim()))
    const other = efforts.findIndex((one) => !one.toLowerCase().includes(was.trim().toLowerCase()))
    const chosen = efforts[other] ?? ''
    await page.getByRole('option').nth(other).click()
    const effortMs = await shows()
    await expect(effort).toHaveText(chosen)

    const off = browser.getByRole('button', { name: `Don’t use ${name}` })
    const goes = await page.timed(`Don’t use ${name}`, 'pressed')
    await off.click()
    const offMs = await goes()
    await expect(off).toHaveAttribute('aria-pressed', 'true')
    await browser.screenshot({ path: 'test-results/model-browser-under-load.png', animations: 'disabled' })

    // One frame is at most about 16 ms at 60 Hz.
    process.stdout.write(
      `Under load (${cores} cores busy): default effort shown ${effortMs} ms after the press, switched off ${offMs} ms after\n`,
    )
    expect(effortMs).toBeLessThan(100)
    expect(offMs).toBeLessThan(100)

    // And the runtime took both: a fresh window, holding no change of its own, reads them back. Each try is a window of its
    // own, as one that read before a write was in never reads again once no agent is probing.
    await expect(async () => {
      await page.reload()
      const again = await openBrowser(page)
      await expect(again.getByRole('combobox', { name: `Default effort for ${name}`, exact: true })).toHaveText(chosen, {
        timeout: budget.small,
      })
      await expect(again.getByRole('button', { name: `Don’t use ${name}` })).toHaveAttribute('aria-pressed', 'true', {
        timeout: budget.small,
      })
    }).toPass({ timeout: budget.medium })
  } finally {
    await app.close()
  }
})
