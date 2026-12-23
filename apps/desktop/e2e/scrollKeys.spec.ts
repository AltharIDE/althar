import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, projectSettings, say } from './driver/flows'

/*
 * What scrolls answers the keys, as a page does: in Settings, in the conversation and in a dialog, pressed in and then scrolled by
 * End, Home, Page Down, an arrow and Space; and what is typed in keeps its keys.
 */

const top = async (part: Loc) => (await part.boundingBox())?.y ?? Number.NaN

/** Whether `part` is drawn in the window, 640 px high: the thread draws only what is near. */
const inView = async (part: Loc) => {
  if ((await part.count()) === 0) return false
  const y = await top(part)
  return y > 0 && y < 640
}

/** Waits until `part` has come to rest. */
const settled = async (part: Loc) => {
  let last = Number.NaN
  await expect
    .poll(async () => {
      const now = await top(part)
      const still = now === last
      last = now
      return still
    })
    .toBe(true)
}

/** Presses `key`, and waits until `part` has moved that way and come to rest. */
const moves = async (window: Win, key: string, part: Loc, way: 'up' | 'down') => {
  const before = await top(part)
  await window.keyboard.press(key)
  await expect.poll(async () => ((await top(part)) - before) * (way === 'up' ? -1 : 1), { message: key }).toBeGreaterThan(20)
  await settled(part)
}

test('the keys scroll the conversation, Settings and a dialog, and what is typed keeps them', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home, {})
  const { window } = app
  try {
    await window.setSize(1100, 640)
    await openFirstProject(app, repository(projects))
    for (const n of [1, 2]) await say(window, `Question ${n}: what does the checkout retry do?`)
    // The person's own, not the reply's echo of it, which is drawn alone while the thread is far from its start.
    const words = window
      .getByRole('article', { name: 'You' })
      .getByText('Question 1: what does the checkout retry do?', { exact: true })
      .first()
    await expect(window.getByText(/^read_turn says whether/).first()).toBeVisible()

    // The conversation, the pointer pressed on its words.
    await window
      .getByText(/^echo: You are the coordinator/)
      .first()
      .click()
    // From its end, wherever the press on them scrolled it to.
    await window.keyboard.press('End')
    await expect.poll(() => inView(words)).toBe(false)
    await window.keyboard.press('Home')
    await expect.poll(() => inView(words)).toBe(true)
    await settled(words)
    const start = await top(words)
    await window
      .getByText(/^echo: You are the coordinator/)
      .first()
      .click()
    await moves(window, 'ArrowDown', words, 'up')
    expect(start - (await top(words))).toBeCloseTo(40, 0)
    await moves(window, 'ArrowUp', words, 'down')
    await moves(window, 'Space', words, 'up')
    await moves(window, 'Shift+Space', words, 'down')
    expect(await top(words)).toBeCloseTo(start, 0)

    // In the composer they are its own.
    const composer = window.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
    await composer.click()
    await window.keyboard.type('two words')
    await window.keyboard.press('Home')
    await window.keyboard.press('ArrowDown')
    await expect(composer).toHaveText('two words')
    expect(await top(words)).toBeCloseTo(start, 0)

    await window.setSize(1100, 460, { below: true })
    await projectSettings(window, 'Tasks')
    const heading = window.getByRole('heading', { name: 'Tasks' }).first()
    await heading.click()
    const page = await top(heading)
    await moves(window, 'End', heading, 'up')
    await moves(window, 'Home', heading, 'down')
    expect(await top(heading)).toBeCloseTo(page, 0)
    await moves(window, 'PageDown', heading, 'up')
    await moves(window, 'PageUp', heading, 'down')
    // Pressed on nothing, the button that opened the section has let the focus go, and Space isn't its press.
    await moves(window, 'Space', heading, 'up')
    await moves(window, 'Shift+Space', heading, 'down')
    await expect(window.getByRole('navigation', { name: 'Project settings' })).toBeVisible()

    // A dialog longer than the window, once what it sends is open, whose field has the focus until its words are pressed.
    await window.getByRole('button', { name: /^Althar settings/ }).click()
    await window.getByRole('dialog', { name: 'Quick settings' }).getByRole('button', { name: 'Report a problem' }).click()
    const report = window.getByRole('dialog', { name: 'Report a problem' })
    await expect(report.getByRole('textbox').first()).toBeFocused()
    const title = report.getByRole('heading', { name: 'Report a problem' })
    await report.getByRole('button', { name: /^See what.s sent/ }).click()
    await expect(report.getByText('System', { exact: true })).toBeVisible()
    await title.click()
    await moves(window, 'End', title, 'up')
    await moves(window, 'Home', title, 'down')
  } finally {
    await app.close()
  }
})
