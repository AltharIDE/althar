import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Locator, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, say, shown, sizeWindow, startTask, still, toConversation } from './support'

/*
 * A diagram opened bigger, in a real window with the fake agent
 * (`[lead:canvas]`, whose directions carry a flowchart). In a window with
 * room it is whole, at its own shape, larger than where it was opened from
 * and as large as the window has room for; in one too narrow to hold it
 * whole it is larger still and scrolls in its frame, every part of it in
 * reach, from the keyboard too. Escape closes it and gives the button that
 * opened it its focus back. The screenshots it takes are this change's own
 * evidence (test-results/diagram-bigger-*.png).
 */

const box = async (what: Locator) => {
  const at = await what.boundingBox()
  if (at === null) throw new Error('Not on screen.')
  return at
}

test('a diagram opens bigger: whole and as large as the window has room for, or larger and scrolling where it has none', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await sizeWindow(electronApp, page, 1440, 900)
    await openFirstProject(electronApp, page, repository(projects))
    await startTask(page, 'Redesign sign-in')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Draw the sign-in directions. [lead:canvas]')
    await expect(shown(page, /^canvas_publish: Published sign-in-page v1/)).toBeVisible()
    await page.getByRole('button', { name: 'Open Sign-in, three directions beside the conversation' }).click()
    const doc = page.getByRole('complementary', { name: 'Sign-in, three directions' })
    const small = doc.getByRole('img', { name: 'Diagram' }).locator('svg')
    await expect(small).toBeVisible()
    const bigger = doc.getByRole('button', { name: 'Open bigger' })
    const dialog = page.getByRole('dialog')
    const drawing = dialog.getByRole('img', { name: 'Diagram' })
    // The frame it is drawn in: what scrolls where the drawing is larger than the window.
    const frame = dialog.locator('[data-drawing]')

    const open = async (width: number, height: number) => {
      await sizeWindow(electronApp, page, width, height)
      const from = await box(small)
      await doc.getByRole('img', { name: 'Diagram' }).hover()
      await bigger.click()
      await expect(drawing.locator('svg')).toBeVisible()
      await still(page)
      const to = await box(drawing.locator('svg'))
      const around = await box(frame)
      // At its own shape, and the frame inside the window.
      expect(to.width / to.height).toBeCloseTo(from.width / from.height, 1)
      expect(around.x).toBeGreaterThanOrEqual(0)
      expect(around.y).toBeGreaterThanOrEqual(0)
      // The window is no smaller than Althar lets it be, so its room is read, not assumed.
      const room = await page.evaluate(() => ({ width: window.innerWidth, height: window.innerHeight }))
      expect(around.x + around.width).toBeLessThanOrEqual(room.width)
      expect(around.y + around.height).toBeLessThanOrEqual(room.height)
      return { from, to, around, room }
    }
    const close = async () => {
      // Escape closes it, and the button that opened it has its focus back.
      await page.keyboard.press('Escape')
      await expect(dialog).toHaveCount(0)
      await expect(bigger).toBeFocused()
    }

    // A window with room: whole, larger than it was, and as large as the room allows.
    const wide = await open(1440, 900)
    await page.screenshot({ path: 'test-results/diagram-bigger-wide.png', scale: 'css' })
    expect(wide.to.width / wide.from.width).toBeGreaterThanOrEqual(1.25)
    expect(wide.to.x).toBeGreaterThanOrEqual(wide.around.x)
    expect(wide.to.y).toBeGreaterThanOrEqual(wide.around.y)
    expect(wide.to.x + wide.to.width).toBeLessThanOrEqual(wide.around.x + wide.around.width)
    expect(wide.to.y + wide.to.height).toBeLessThanOrEqual(wide.around.y + wide.around.height)
    expect(await frame.evaluate((el) => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight)).toBe(true)
    // The frame is the drawing and the sheet's edge around it, and takes the window's width: no room is left unused.
    expect(wide.around.width - wide.to.width).toBeLessThanOrEqual(48)
    expect(wide.around.height - wide.to.height).toBeLessThanOrEqual(48)
    expect(wide.around.width).toBeGreaterThanOrEqual(wide.room.width - 80 - 1)
    // It has no size to zoom to: a click on it changes nothing.
    await drawing.click()
    expect(await box(drawing.locator('svg'))).toEqual(wide.to)
    await close()

    // A window with only a little more room than it was drawn at: still whole, by what room there is, never scrolling.
    const snug = await open(Math.round(wide.from.width * 1.15) + 80 + 48, 900)
    expect(snug.to.width / snug.from.width).toBeGreaterThan(1.05)
    expect(snug.to.width / snug.from.width).toBeLessThan(1.25)
    expect(snug.around.width).toBeGreaterThanOrEqual(snug.room.width - 80 - 1)
    expect(await frame.evaluate((el) => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight)).toBe(true)
    await close()

    // A window too narrow to hold it whole: larger still, in a frame the window's width, the rest of it a scroll away.
    const narrow = await open(820, 620)
    await page.screenshot({ path: 'test-results/diagram-bigger-narrow.png', scale: 'css' })
    expect(narrow.to.width / narrow.from.width).toBeGreaterThanOrEqual(1.25)
    expect(narrow.to.width).toBeGreaterThan(narrow.around.width)
    expect(narrow.around.width).toBeGreaterThanOrEqual(narrow.room.width - 80 - 1)
    expect(narrow.to.x).toBeGreaterThanOrEqual(narrow.around.x)
    // Only sideways: its scrollbar takes none of the room across it.
    expect(await frame.evaluate((el) => el.scrollHeight <= el.clientHeight)).toBe(true)
    // From the keyboard: the frame takes focus after Close, and the arrow brings the drawing's far side into it.
    await page.keyboard.press('Tab')
    await expect(frame).toBeFocused()
    for (let press = 0; press < 40; press++) await page.keyboard.press('ArrowRight')
    await expect
      .poll(async () => {
        const at = await box(drawing.locator('svg'))
        return Math.round(at.x + at.width)
      })
      .toBeLessThanOrEqual(Math.round(narrow.around.x + narrow.around.width))
    await close()
  } finally {
    await electronApp.close()
  }
})
