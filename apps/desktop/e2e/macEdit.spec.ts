import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { processOf } from './driver/frame'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * Substitutions and Speech of a Mac's Edit menu, pressed in the menu bar itself, and the words typed by the keyboard: what
 * AppKit does with a field's words, which no driver of the app's own can stand for.
 */

const script = (does: string) => execFileSync('osascript', ['-e', does], { encoding: 'utf8' }).trim()

test('a Mac’s Edit menu curls the quotes typed once it is asked to, and reads aloud what is selected', async () => {
  test.skip(process.platform !== 'darwin' || appKind() !== 'native', 'A Mac’s menu bar, whose items Electron’s own tests have')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, { ALTHAR_E2E_FOREGROUND: '1' })
  const { window: page } = app
  const to = (does: string) =>
    script(`tell application "System Events" to tell (first process whose unix id is ${processOf(app)})\n${does}\nend tell`)
  const choose = (menu: string, item: string) =>
    to(`click menu item "${item}" of menu 1 of menu item "${menu}" of menu "Edit" of menu bar 1`)
  // A Mac keeps it for the app: off again for whoever runs this next, however this ends.
  let on = false
  const quotes = () => {
    choose('Substitutions', 'Smart Quotes')
    on = !on
  }
  try {
    await openFirstProject(app, repository(home))
    to('set frontmost to true')
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await box.click()
    const types = async (words: string) => {
      for (const key of words) {
        script(`tell application "System Events" to keystroke ${key === '"' ? 'quote' : `"${key}"`}`)
        await page.still()
      }
    }
    await types('say "a"')
    await expect(box).toHaveValue('say "a"')
    quotes()
    await types(' "b"')
    await expect(box).toHaveValue('say "a" “b”')
    quotes()
    await types(' "c"')
    await expect(box).toHaveValue('say "a" “b” "c"')
    choose('Speech', 'Start Speaking')
    await expect.poll(() => script('do shell script "pgrep -fl speech || true"')).toMatch(/speech/i)
    choose('Speech', 'Stop Speaking')
  } finally {
    if (on) quotes()
    await app.close()
  }
})
