import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask } from './driver/flows'

/*
 * Words that aren't English, where a person writes and reads them: Backspace and the arrows go by whole characters (a
 * family, a skin tone, a flag, a letter of a script written from the right), what is sent is what was written, a task is
 * named and renamed in any script, and is found by its words. What an input method does as it composes is no system's
 * to play here: docs/plans/native/other-words.md says how it was walked. The screenshots are test-results/other-words-*.png.
 */

const FAMILY = '👨‍👩‍👧‍👦'
const CODER = '👩🏽‍💻'

test('writes, sends, names and finds in Chinese, Japanese, Korean, Arabic, Hebrew and emoji, by whole characters', async () => {
  mkdirSync('test-results', { recursive: true })
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })

    // Backspace takes one character as a person counts them, whatever it is made of.
    await box.click()
    await box.fill(`a${CODER}🇭🇺🇯🇵${FAMILY}`)
    for (const left of [`a${CODER}🇭🇺🇯🇵`, `a${CODER}🇭🇺`, `a${CODER}`, 'a']) {
      await page.keyboard.press('Backspace')
      await expect(box).toHaveValue(left)
    }

    // The arrows step over one whole, and in a script written from the right Right goes on through its words.
    await box.fill(`${CODER}🇭🇺b`)
    await page.keyboard.press('Home')
    await page.keyboard.press('ArrowRight')
    await page.keyboard.type('1')
    await page.keyboard.press('ArrowRight')
    await page.keyboard.type('2')
    await expect(box).toHaveValue(`${CODER}1🇭🇺2b`)
    await box.fill('שלום עולם')
    await page.keyboard.press('Backspace')
    await expect(box).toHaveValue('שלום עול')
    await box.fill('')

    // What is sent is what was written.
    for (const words of [
      '退款逻辑只运行一次。再試行は一度だけ。한 번만',
      'إعادة المحاولة مرة واحدة فقط',
      'נסה שוב פעם אחת',
      `${FAMILY} ${CODER} 🇭🇺`,
    ]) {
      await say(page, words)
      await expect(page.getByRole('article', { name: /^You/ }).last()).toContainText(words)
    }
    await page.screenshot({ path: 'test-results/other-words-thread.png' })

    // A task named in Chinese, then renamed in Arabic: on its own screen and its card.
    await startTask(page, '支付失败后重试一次', '[lead:wait]')
    const board = page.getByRole('region', { name: 'The project’s work' })
    await board.getByRole('button', { name: '支付失败后重试一次', exact: true }).click()
    await page.getByRole('button', { name: 'Rename: 支付失败后重试一次' }).first().click()
    await page.keyboard.press('ControlOrMeta+a')
    await page.keyboard.type('إعادة الدفع 支付')
    await page.keyboard.press('Enter')
    await expect(page.getByRole('button', { name: 'Rename: إعادة الدفع 支付' }).first()).toBeVisible()
    await page.screenshot({ path: 'test-results/other-words-task.png' })
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    await expect(board.getByRole('button', { name: 'إعادة الدفع 支付', exact: true })).toBeVisible()
    await page.screenshot({ path: 'test-results/other-words-board.png' })

    // Found by a word of it.
    await page.keyboard.press('ControlOrMeta+k')
    const finder = page.getByRole('dialog').last()
    await page.keyboard.type('支付')
    await expect(finder.getByText('إعادة الدفع').first()).toBeVisible()
    await page.screenshot({ path: 'test-results/other-words-finder.png' })
  } finally {
    await app.close()
  }
})
