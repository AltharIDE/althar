import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { docx } from '@althar/documents/testing'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { launchWithFiles } from './driver/files'
import { backToWork, openFirstProject, projectSettings, say, startTask, toConversation } from './driver/flows'

/*
 * Words that are hard to draw, where otherWords.spec.ts doesn't go: a project renamed to them, dictation that heard them
 * among them, and a file named by them, opened and searched for them. The screenshots are test-results/hard-words-*.png.
 */

const LONG = 'RefundsForPartnersWhoNeverPickUpThePhone'.repeat(5)
const NAMES = {
  long: LONG,
  asian: '红隼商店ギフト파트너마다บันทึกการ',
  right: 'متجر العاسوق Kestrel API (10)',
  marks: '-"it\'s" 👩🏽‍💻 é 🇭🇺 Z̷̢͔a̸l̵g̶o̴',
} as const

test('renames a project to hard words, and writes hard words down among others', async () => {
  mkdirSync('test-results', { recursive: true })
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const heard = '退款只运行一次。บันทึก إعادة 👩🏽‍💻 é'
  const app = await launch(home, { ALTHAR_FAKE_SPEECH: '1', ALTHAR_FAKE_SPEECH_SAYS: heard })
  const page = app.window
  try {
    await page.setSize(1280, 800)
    await openFirstProject(app, repository(home))
    for (const [set, words] of Object.entries(NAMES)) {
      await projectSettings(page, 'General')
      const name = page.getByRole('textbox', { name: 'Name' })
      await name.fill(words)
      await name.press('Enter')
      const heading = page.getByRole('heading', { name: words, level: 1 })
      await expect(heading).toBeVisible()
      await expect(page.getByRole('button', { name: words }).first()).toBeVisible()
      const box = (await heading.boundingBox())!
      expect(box.x + box.width).toBeLessThan(1280)
      await page.still()
      await page.screenshot({ path: `test-results/hard-words-project-${set}.png`, animations: 'disabled' })
    }

    // Heard where the caret is, between words of another script.
    await backToWork(page)
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await page.getByRole('button', { name: 'Dictate', exact: true }).click()
    await page.getByRole('group', { name: 'Dictation' }).getByRole('button', { name: 'Download' }).click()
    const stop = page.getByRole('button', { name: /^Stop dictating/ })
    await expect(stop).toHaveAccessibleName(/0:0[1-9]/)
    await stop.click()
    await expect(box).toHaveValue(heard)
    for (const [before, after] of [
      ['支付', '失败'],
      ['قبل', 'بعد'],
      [LONG, 'once'],
      ['✍🏾', '🇭🇺'],
    ] as const) {
      await box.fill(after)
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+ArrowLeft' : 'Home')
      await page.keyboard.type(before)
      await box.press('ControlOrMeta+Shift+KeyD')
      await expect(stop).toBeVisible()
      await expect(stop).toHaveAccessibleName(/0:0[1-9]/)
      await page.screenshot({
        path: `test-results/hard-words-heard-${NAMES.long === before ? 'long' : before.length}.png`,
        animations: 'disabled',
      })
      await stop.click()
      await expect(box).toBeEditable()
      await expect(box).toHaveValue(`${before} ${heard} ${after}`)
    }
  } finally {
    await app.close()
  }
})

test('opens a file named by hard words, and finds them in it', async () => {
  mkdirSync('test-results', { recursive: true })
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { app, files } = await launchWithFiles(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await page.setSize(1280, 800)
    await startTask(page, 'Write up the refunds')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    const { path } = store.prepare('SELECT path FROM folders LIMIT 1').get() as { path: string }
    store.close()
    const says = Object.values(NAMES)
    const called = { long: `${LONG}.docx`, asian: '退款限制と返金.docx', right: 'حدود-الاسترداد-v2.docx', marks: "-it's 👨‍👩‍👧 límits.docx" }
    for (const name of Object.values(called)) writeFileSync(join(path, name), docx([...says, ...says]))
    await say(page, `points at ${Object.values(called).join('; ')}`)
    for (const [set, name] of Object.entries(called) as [keyof typeof called, string][]) {
      const card = page.getByRole('article', { name, exact: true })
      await card.scrollIntoViewIfNeeded()
      await card.getByRole('button', { name: 'View' }).click()
      const panel = page.getByRole('complementary', { name })
      await expect(panel).toBeVisible()
      const shown = await files.shownIn(panel)
      await expect(shown.getByText(NAMES.asian).first()).toBeAttached()
      await shown.getByRole('button', { name: 'Find', exact: true }).click()
      const find = shown.getByRole('textbox', { name: 'Find in this file' })
      await find.fill(NAMES[set])
      await expect(shown.getByText('1 of 2', { exact: true })).toBeVisible()
      await find.press('Enter')
      await expect(shown.getByText('2 of 2', { exact: true })).toBeVisible()
      await page.still()
      await page.screenshot({ path: `test-results/hard-words-file-${set}.png` })
      await find.press('Escape')
      await panel.getByRole('button', { name: 'Close the panel' }).click()
    }
  } finally {
    await files.close()
    await app.close()
  }
})
