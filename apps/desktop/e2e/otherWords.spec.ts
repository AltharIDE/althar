import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { backToWork, openFirstProject, say, startTask } from './driver/flows'

/*
 * Words that aren't English, where a person writes and reads them: Backspace and the arrows go by whole characters (a
 * family, a skin tone, a flag, a letter of a script written from the right), what is sent is what was written, a task is
 * named and renamed in any script, and is found by its words. What an input method does as it composes is no system's
 * to play here: docs/plans/native/other-words.md says how it was walked. The screenshots are test-results/other-words-*.png.
 */

const FAMILY = '👨‍👩‍👧‍👦'
const CODER = '👩🏽‍💻'

// The keys that go to a row's ends: a Mac's Home and End scroll, and never move the caret.
const [START, END] = process.platform === 'darwin' ? ['Meta+ArrowLeft', 'Meta+ArrowRight'] : ['Home', 'End']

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

test('writes over several rows, from either side, with marks a key each', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })

    // Home and End go to the ends of the row the caret is on, not of the paragraph, and pressed again stay there.
    const words = Array.from({ length: 60 }, (_, at) => `w${at}`)
    await box.click()
    await box.fill(words.join(' '))
    await page.keyboard.press(START)
    await page.keyboard.press(START)
    await page.keyboard.type('|')
    // The last row starts with a word of its own, not the first.
    await expect(box).toHaveValue(/^w0 .* \|w\d+ .*w59$/)
    await page.keyboard.press('ArrowUp')
    await page.keyboard.press(END)
    await page.keyboard.press(END)
    await page.keyboard.type('#')
    await expect(box).toHaveValue(/^w0 [^|]*w\d+ ?# ?.*\|w\d+ .*w59$/)

    // So they do in a paragraph that starts at its right, where Left goes on through the words and Right back.
    const arabic = Array.from({ length: 40 }, () => 'كلمة').join(' ')
    await box.fill(arabic)
    await page.keyboard.press(START)
    await page.keyboard.type('|')
    await expect(box).toHaveValue(/^كلمة .* \|كلمة/)
    await box.fill('אבגד')
    await page.keyboard.press('ArrowRight')
    await page.keyboard.type('|')
    await expect(box).toHaveValue('אבג|ד')
    await page.keyboard.press('ArrowLeft')
    await page.keyboard.type('#')
    await expect(box).toHaveValue('אבג|ד#')

    // A mark is typed by itself, and Backspace takes it by itself: an accent, a Thai tone, a Hindi vowel, a Hebrew point.
    for (const [whole, left] of [
      ['e\u0301', 'e'],
      ['ที\u0e48', 'ที'],
      ['ह\u093f', 'ह'],
      ['ש\u05c1', 'ש'],
    ] as const) {
      await box.fill(whole)
      await page.keyboard.press('Backspace')
      await expect(box).toHaveValue(left)
    }
    await box.fill('')

    // A long name in Arabic wraps on its card, within it.
    const name = 'إعادة محاولة الدفع مرة واحدة عند الفشل وشرح السبب للعميل'
    await startTask(page, name, '[lead:wait]')
    const card = page.getByRole('region', { name: 'The project’s work' }).getByRole('button', { name, exact: true })
    const [title, english] = [await card.boundingBox(), await page.getByRole('heading', { name: 'Needs you' }).boundingBox()]
    expect(title!.height).toBeGreaterThan(english!.height * 1.5)
    await page.screenshot({ path: 'test-results/other-words-rows.png' })
  } finally {
    await app.close()
  }
})

/** Parted where Shift and Right stop: a letter as a person counts them, however many it is written in. */
const LETTERS = [
  '👩🏽‍💻|🇭🇺|🏳️‍🌈|1️⃣|✍🏾|🧑🏿‍🤝‍🧑🏻|🏴󠁧󠁢󠁥󠁮󠁧󠁿|.|',
  'เ|ขี|ย|น|บั|น|ทึ|ก|ก|า|ร|เ|ป|ลี่|ย|น|แ|ป|ล|ง|จ|า|ก|ง|า|น| |ที่|ร|ว|ม|',
  'क्षि| |ह| |é|',
  'Z̷̢͔|a̸|l| |ế| |ḗ|',
  'コ|ー|ド|を|キ|ャ|ッ|シ|ュ|',
] as const

/** Parted where Control, or a Mac's Option, with Shift and Right stops: a word, one of a line with no space in it, or a run of signs. */
const WHOLE = [
  'เขียน|บันทึก|การ|เปลี่ยนแปลง|จาก|งาน| ที่|รวม|',
  'foo|().| =>| b|',
  '`|src|/|a|.|ts|`,|',
  "'|don’t|'| 1.5|%|",
  'a| 👍👍| b|',
] as const

test('goes through hard words a letter and a word at a time, and copies them as they were written', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
    await box.click()
    const goes = async (chord: string, parted: string) => {
      const whole = parted.replaceAll('|', '')
      await box.fill(whole)
      await page.keyboard.press(START)
      let gone = ''
      for (const part of parted.split('|').slice(0, -1)) {
        gone += part
        await page.keyboard.press(chord)
        await page.keyboard.press('ControlOrMeta+c')
        await expect.poll(() => app.clipboardText()).toBe(gone)
      }
      expect(gone).toBe(whole)
    }
    for (const letters of LETTERS) await goes('Shift+ArrowRight', letters)
    for (const words of WHOLE) await goes(process.platform === 'darwin' ? 'Alt+Shift+ArrowRight' : 'Control+Shift+ArrowRight', words)

    // The conversation alone, wide enough that no line wraps where a system without a script's font draws it in boxes:
    // between two Thai words there is no space to wrap at, and rows are read with one.
    await backToWork(page)
    // Said, and copied from the conversation: letter for letter. Its answer over, as what comes in moves the words along.
    const stop = page.getByRole('button', { name: /^Interrupt the/ })
    for (const words of ['لكل شريك من Kestrel API (كل 10).', ...LETTERS.map((letters) => letters.replaceAll('|', ''))]) {
      await say(page, `${words}\n[answers-after:1s]`)
      await expect(stop).toBeVisible()
      await expect(stop).toHaveCount(0)
      const said = page.getByRole('article', { name: /^You/ }).last().getByText(words)
      await said.scrollIntoViewIfNeeded()
      await page.still()
      await said.selectWords()
      await page.keyboard.press('ControlOrMeta+c')
      await expect.poll(() => app.clipboardText()).toContain(words)
    }
  } finally {
    await app.close()
  }
})
