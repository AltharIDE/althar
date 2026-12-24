import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import type { Loc } from './driver/app'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'
import { drawsWithLessMotion, movesByItself } from './driver/moving'
import { settingsPortal } from './driver/settingsPortal'
import { askForLessMotion, leaveMotionAs, asksForLessMotion } from './driver/systemMotion'

const homeOf = () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  return home
}

test('with less motion nothing loops while an agent works, on any screen, and it holds from the moment it is asked', async () => {
  const home = homeOf()
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await startTask(page, 'Cache the rates', '[lead:wait]')
    // At work, its card says so by moving. Asked for here: a Mac's runner has less motion turned on in its own settings.
    await page.emulate({ reducedMotion: 'no-preference' })
    await expect.poll(() => movesByItself(app), { timeout: budget.medium }).toBe(true)
    await page.emulate({ reducedMotion: 'reduce' })
    await expect.poll(() => movesByItself(app)).toBe(false)
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    for (const name of [/^Home/, /^Althar/]) {
      await tabs.getByRole('button', { name }).click()
      await page.still()
      await expect.poll(() => movesByItself(app)).toBe(false)
    }
    await page.emulate({ reducedMotion: 'no-preference' })
    await expect.poll(() => movesByItself(app)).toBe(true)
  } finally {
    await app.close()
  }
})

test('with less motion what opens is where it stays from the first', async () => {
  const home = homeOf()
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await page.emulate({ reducedMotion: 'reduce' })
    /** Opens by `press`, and is at once where it is once all is still. */
    const lands = async (press: () => Promise<void>, opened: Loc) => {
      await press()
      await expect(opened).toBeVisible()
      const first = await opened.boundingBox()
      await page.still()
      expect(await opened.boundingBox()).toEqual(first)
    }
    const button = (name: string | RegExp) => page.getByRole('button', { name, exact: true }).first()
    await lands(() => button(/^New terminal/).click(), button('Lower'))
    await button('Lower').click()
    await lands(() => page.keyboard.press('ControlOrMeta+k'), page.getByRole('dialog', { name: 'Search' }))
    await page.keyboard.press('Escape')
    await lands(() => button('Run').click(), page.getByRole('menu'))
    await page.keyboard.press('Escape')
    await lands(() => button('Collapse Up next').click(), page.getByRole('heading', { name: 'Running', exact: true }))
  } finally {
    await app.close()
  }
})

test('takes less motion from the desktop, and gives it back as the person changes it there', async () => {
  test.skip(process.platform !== 'linux', 'a Linux desktop says it through its Settings portal')
  test.skip(appKind() === 'electron', 'Chromium asks GTK, which a test’s display has no settings for')
  const home = homeOf()
  const desktop = await settingsPortal('light')
  try {
    const app = await launch(home, desktop.env)
    try {
      await openFirstProject(app, repository(home))
      await startTask(app.window, 'Cache the rates', '[lead:wait]')
      await expect.poll(() => movesByItself(app), { timeout: budget.medium }).toBe(true)
      desktop.animate(false)
      await expect.poll(() => movesByItself(app)).toBe(false)
      desktop.animate(true)
      await expect.poll(() => movesByItself(app)).toBe(true)
    } finally {
      await app.close()
    }
  } finally {
    desktop.close()
  }
})

test('takes less motion from a Mac’s or Windows’ own setting, and gives it back as the person changes it there', async () => {
  test.skip(process.platform === 'linux', 'a Linux desktop says it through its Settings portal, above')
  test.skip(process.env.CI !== 'true', 'it turns the whole computer’s own setting')
  const home = homeOf()
  const before = asksForLessMotion()
  try {
    askForLessMotion(false)
    const app = await launch(home)
    try {
      await openFirstProject(app, repository(home))
      await startTask(app.window, 'Cache the rates', '[lead:wait]')
      await expect.poll(() => movesByItself(app), { timeout: budget.medium }).toBe(true)
      askForLessMotion(true)
      await expect.poll(() => movesByItself(app)).toBe(false)
      askForLessMotion(false)
      await expect.poll(() => movesByItself(app)).toBe(true)
      // Asked for before it opens, it opens so.
      askForLessMotion(true)
    } finally {
      await app.close()
    }
    const again = await launch(home)
    try {
      await expect.poll(() => drawsWithLessMotion(again)).toBe(true)
    } finally {
      await again.close()
    }
  } finally {
    leaveMotionAs(before)
  }
})
