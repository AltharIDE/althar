import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { stripVTControlCharacters } from 'node:util'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch, type Loc } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'
import { seedHistory, TURNS } from './driver/longHistory'

/*
 * A day in one conversation, as a person lives in it, in either app: rounds of questions, words copied across messages and
 * quoted, a change of mind undone, files added and taken off, messages queued behind a long answer and dropped, an answer
 * stopped, a message found again, and a task opened and left with the place and the draft kept. Each step is done whatever
 * became of the one before, so a run names all that went wrong, and the two apps' runs can be laid side by side.
 */

test('a day in a conversation: rounds, copying across, quoting, undoing, files, a queue, stopping, finding, and a task and back', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-day-'))
  const downloads = join(home, 'Downloads')
  mkdirSync(downloads)
  writeFileSync(join(downloads, 'refund-spec.pdf'), '%PDF-1.4 Refunds share the partner budget.\n')
  writeFileSync(join(downloads, 'errors.log'), 'error: payment call timed out after 30 s\n')
  const app = await launch(home)
  const page = app.window
  const wrong: string[] = []
  const step = async (name: string, run: () => Promise<void>) => {
    try {
      await run()
    } catch (error) {
      wrong.push(`${name}: ${stripVTControlCharacters(String(error)).slice(0, 500)}`)
      await page.screenshot({ path: `test-results/day-${appKind()}-${name.replaceAll(' ', '-')}.png` }).catch(() => {})
      await page.keyboard.press('Escape').catch(() => {})
    }
  }
  const talk = page.getByRole('region', { name: 'Conversation' })
  const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
  const stop = page.getByRole('button', { name: 'Interrupt the coordinator', exact: true })
  const queue = page.getByRole('region', { name: /queued/i })
  const settled = () => expect(stop).toHaveCount(0, { timeout: budget.large })
  const said = (words: string) => talk.getByText(words, { exact: false })
  /** To the thread's end, where what was read further up left it. */
  const toTheEnd = async () => {
    await page.still()
    const latest = page.getByRole('button', { name: /Latest/ })
    if ((await latest.count()) > 0) await latest.click()
    await expect(latest).toHaveCount(0)
  }
  /** A press at a part's first letter, or past its last. */
  const at = async (part: Loc, end: boolean) => {
    const place = (await part.boundingBox())!
    return { x: end ? place.x + place.width - 1 : place.x + 1, y: end ? place.y + place.height - 8 : place.y + 8 }
  }
  try {
    await openFirstProject(app, repository(home))
    await page.setSize(1280, 820)

    await step('rounds', async () => {
      for (let round = 1; round <= 6; round++) {
        await say(page, `Round ${round}, why is checkout slow? [streams:3]`)
        await expect(said(`Round ${round}, why is checkout slow?`)).toBeVisible()
        await expect(stop).toBeVisible()
        await settled()
      }
      // Followed to its end.
      await expect(said('Paragraph 3 of this answer').last()).toBeInViewport()
    })

    await step('copying across', async () => {
      const [first, last] = [said('Paragraph 2 of this answer').last(), said('Paragraph 3 of this answer').last()]
      const from = await at(first, false)
      await page.mouse.click(from.x, from.y)
      await page.keyboard.press('ControlOrMeta+a')
      await page.keyboard.press('ControlOrMeta+c')
      await expect.poll(() => app.clipboardText()).toContain('Round 1, why is checkout slow?')
      const whole = await app.clipboardText()
      expect(whole.match(/^Round \d, why/gm)).toHaveLength(6)
      expect(whole.match(/^Paragraph \d of this answer/gm)).toHaveLength(18)
      // Away from the first press, which this one so soon after it would double.
      await page.mouse.click(from.x + 200, from.y)
      await expect(page.getByRole('button', { name: 'Quote' })).toHaveCount(0)
      const to = await at(last, false)
      await page.mouse.move(from.x, from.y)
      await page.mouse.down()
      await page.mouse.move(to.x + 60, to.y, { steps: 8 })
      await page.mouse.up()
      await page.keyboard.press('ControlOrMeta+c')
      await expect.poll(() => app.clipboardText()).toMatch(/^Paragraph 2 of this answer[^\n]*\n\nParagraph/)
    })

    await step('quoting', async () => {
      await page.getByRole('button', { name: 'Quote' }).click()
      await expect(box).toHaveValue(/^> Paragraph 2 of this answer/)
      // Its code is code there too.
      await expect(box).toHaveValue(/wrap the handler in `withPartnerLimit`/)
      await expect(box).toBeFocused()
      await page.keyboard.type('Say more')
      await expect(box).toHaveValue(/Say more$/)
      // The composer grew under the thread, which is still at its end.
      await page.still()
      await expect(page.getByRole('button', { name: /Latest/ })).toHaveCount(0)
    })

    await step('undoing', async () => {
      await page.keyboard.press('ControlOrMeta+z')
      await expect(box).not.toHaveValue(/Say more$/)
      await expect(box).toHaveValue(/^> Paragraph 2/)
      await page.keyboard.press('ControlOrMeta+z')
      await expect(box).toHaveValue('')
      await page.keyboard.press('ControlOrMeta+Shift+z')
      await expect(box).toHaveValue(/^> Paragraph 2/)
      await box.fill('')
    })

    await step('files', async () => {
      await page.getByRole('button', { name: 'Add files' }).pickFiles([join(downloads, 'refund-spec.pdf'), join(downloads, 'errors.log')])
      await expect(page.getByRole('list', { name: '2 attachments to send' })).toBeVisible()
      await page.getByRole('button', { name: 'Remove errors.log' }).click()
      await expect(page.getByRole('list', { name: '1 attachment to send' })).toBeVisible()
      await page.keyboard.press('ControlOrMeta+z')
      await expect(page.getByRole('list', { name: '2 attachments to send' })).toBeVisible()
      await say(page, 'Both of these, please [streams:1]')
      const sent = page.getByRole('article', { name: 'You' }).filter({ hasText: 'Both of these, please' })
      await expect(sent.getByText('refund-spec.pdf')).toBeVisible()
      await expect(sent.getByText('errors.log')).toBeVisible()
      await expect(page.getByRole('list', { name: /to send/ })).toHaveCount(0)
      await settled()
    })

    await step('a queue', async () => {
      await say(page, 'A long one [streams:200]')
      // Under way: what is said now waits its turn.
      await said('Paragraph 4 of this answer').last().waitFor()
      for (const next of ['First after it', 'Second after it']) {
        await say(page, `${next} [streams:1]`)
        await expect(queue).toContainText(next)
      }
      await queue.getByRole('button', { name: /^Take “Second after it/ }).click()
      await expect(queue).not.toContainText('Second after it')
      // What is written of it goes on below as the person reads further up.
      await page.mouse.move(400, 300)
      await page.mouse.wheel(0, -500)
      await expect(page.getByRole('button', { name: /Latest/ })).toBeVisible()
      await page.getByRole('button', { name: /Latest/ }).click()
      await expect(page.getByRole('button', { name: /Latest/ })).toHaveCount(0)
    })

    await step('stopping', async () => {
      await stop.click()
      // What waited is sent next.
      await expect(page.getByRole('article', { name: 'You' }).filter({ hasText: 'First after it' })).toBeVisible()
      await expect(queue).toHaveCount(0)
      await settled()
      await expect(box).toHaveValue('')
    })

    await step('finding', async () => {
      await page.keyboard.press('ControlOrMeta+k')
      const dialog = page.getByRole('dialog', { name: 'Search' })
      const field = dialog.getByRole('combobox')
      await field.fill('"Round 2, why')
      await dialog.getByRole('option').first().waitFor()
      await field.press('Enter')
      await expect(dialog).toHaveCount(0)
      await expect(said('Round 2, why is checkout slow?')).toBeInViewport()
      // It has the focus, so a screen reader is there too, and the keys go on from it.
      await expect(page.getByRole('article', { name: 'You' }).filter({ hasText: 'Round 2, why' })).toBeFocused()
      await page.still()
      await page.screenshot({ path: `test-results/day-found-${appKind()}.png` })
    })

    await step('a task and back', async () => {
      await toTheEnd()
      await startTask(page, 'Add a retry to checkout')
      await expect(page.getByText('Ready', { exact: true }).first()).toBeVisible({ timeout: budget.large })
      await settled()
      await box.fill('Half a thought')
      await page.getByRole('button', { name: /Open task/ }).click()
      await toConversation(page)
      await expect(box).toHaveValue('')
      await say(page, 'And the docs?')
      await expect(page.getByRole('article', { name: 'You' }).filter({ hasText: 'And the docs?' })).toBeVisible()
      await page.getByRole('button', { name: 'Back to kestrel' }).click()
      await expect(said('Add a retry to checkout').first()).toBeVisible()
      await expect(box).toHaveValue('Half a thought')
    })
    expect(wrong).toEqual([])
  } finally {
    await app.close()
  }
})

test('a conversation 200 exchanges long: work unfolded and folded again, read back as more comes, and found at its start', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-day-'))
  let app = await launch(home)
  await openFirstProject(app, repository(home))
  await say(app.window, 'Hello [answers-after:0s]')
  await expect(app.window.getByRole('region', { name: 'Conversation' }).getByText(/Looked into it/)).toBeVisible()
  await app.close()
  seedHistory(home)
  app = await launch(home)
  const page = app.window
  const talk = page.getByRole('region', { name: 'Conversation' })
  const stop = page.getByRole('button', { name: 'Interrupt the coordinator', exact: true })
  const latest = page.getByRole('button', { name: /Latest/ })
  const topOf = async (part: Loc) => (await part.boundingBox())!.y
  try {
    await page.setSize(1280, 820)
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await expect(talk.getByText(`History turn ${TURNS}`, { exact: true })).toBeInViewport()

    // What it did, folded once it is done: opened at the thread's end it makes its room upwards, and folded gives it back.
    await say(page, 'Look into it [reads-after:2s]')
    await expect(stop).toBeVisible()
    await expect(stop).toHaveCount(0)
    await page.still()
    const work = talk.getByRole('button', { name: /^Worked for/ }).last()
    await expect(work).toHaveAttribute('aria-expanded', 'false')
    const folded = await topOf(work)
    await work.click()
    await expect(work).toHaveAttribute('aria-expanded', 'true')
    await page.still()
    expect(await topOf(work)).toBeLessThan(folded)
    await expect(latest).toHaveCount(0)
    await work.click()
    await expect(work).toHaveAttribute('aria-expanded', 'false')
    await page.still()
    expect(Math.abs((await topOf(work)) - folded)).toBeLessThan(2)

    // Read back over while a long answer comes in below: what is read stays where it is.
    await say(page, 'At length [streams:12]')
    await expect(stop).toBeVisible()
    const turn = talk.getByText(`History turn ${TURNS - 6}`, { exact: true })
    await page.mouse.move(400, 300)
    for (let turned = 0; turned < 20 && (await turn.count()) === 0; turned++) await page.mouse.wheel(0, -300)
    await expect(latest).toBeVisible()
    await turn.scrollIntoViewIfNeeded()
    await page.still()
    const read = await topOf(turn)
    await expect(stop).toBeVisible()
    await expect(stop).toHaveCount(0, { timeout: budget.large })
    expect(Math.abs((await topOf(turn)) - read)).toBeLessThan(2)

    // Found at its start, which was never read back to, and back at its end at a press.
    await page.keyboard.press('ControlOrMeta+k')
    const dialog = page.getByRole('dialog', { name: 'Search' })
    const field = dialog.getByRole('combobox')
    await field.fill('"Question 3')
    await dialog
      .getByRole('option', { name: /Question 3\b/ })
      .first()
      .waitFor()
    await field.press('Enter')
    await expect(dialog).toHaveCount(0)
    await expect(talk.getByText('Question 3', { exact: true })).toBeInViewport()
    await page.still()
    await latest.click()
    await expect(talk.getByText('Paragraph 12 of this answer')).toBeInViewport()
    await expect(latest).toHaveCount(0)
  } finally {
    await app.close()
  }
})
