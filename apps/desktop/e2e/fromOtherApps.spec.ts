import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { caretPhase } from './driver/hooks'
import { dropWords, pressMiddle, selectedWords, selectElsewhere } from './driver/otherApps'
import { settingsPortal } from './driver/settingsPortal'

/*
 * What a field takes from the rest of the person's system: words and links dragged in from another app, on Linux the words
 * selected there and the middle button that pastes them, and how fast its caret blinks.
 */

const homeOf = () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  return home
}

test('a link dragged in from another app lands in the words where it is let go', async () => {
  test.skip(appKind() === 'electron', 'the composer there keeps every drop for files, and loses words')
  const home = homeOf()
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await box.click()
    await box.pressSequentially(' has the numbers')
    // Before the first word, though the caret is after the last.
    await dropWords(app, box, 'https://example.com/refunds')
    await expect(box).toHaveValue('https://example.com/refunds has the numbers')
    // It is written on from there.
    await expect(box).toBeFocused()
    await box.pressSequentially('?all')
    await expect(box).toHaveValue('https://example.com/refunds?all has the numbers')
  } finally {
    await app.close()
  }
})

test('words selected are the primary selection, and the middle button pastes another app’s', async () => {
  test.skip(process.platform !== 'linux', 'only Linux has a primary selection')
  const home = homeOf()
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await box.click()
    await box.pressSequentially('refunds twice')
    await box.press('Shift+Home')
    await expect.poll(selectedWords).toBe('refunds twice')
    // Selected elsewhere since, so it is theirs that is pasted, where the button is pressed.
    await selectElsewhere('Checkout ')
    await pressMiddle(app, box)
    await expect(box).toHaveValue('Checkout refunds twice')
  } finally {
    await app.close()
  }
})

test('a caret blinks as the desktop has it, and as the person changes it there', async () => {
  test.skip(process.platform !== 'linux', 'a Linux desktop says it through its Settings portal')
  test.skip(appKind() === 'electron', 'Chromium asks GTK, which a test’s display has no settings for')
  const home = homeOf()
  const desktop = await settingsPortal('light')
  try {
    const app = await launch(home, desktop.env)
    try {
      const phase = () => caretPhase(app)
      await expect.poll(phase).toBe(600)
      desktop.blink(false)
      await expect.poll(phase).toBe(null)
      desktop.blink(800)
      await expect.poll(phase).toBe(400)
    } finally {
      await app.close()
    }
  } finally {
    desktop.close()
  }
})
