import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * What is written in the coordinator's composer is there again after the
 * workspace and back, in the built app; what was dictated is written down while
 * the person is on the home, and waits in the composer with a quiet line
 * saying so; and dictation that is still listening as they leave goes on, in
 * a pill on the home, from which it is sent. The speech process's stand-in takes a few seconds to
 * write anything down (ALTHAR_FAKE_SPEECH_SLOW), as a busy machine or a
 * long dictation would.
 */

const SLOW = 3_000

test('keeps the draft through the workspace and back, and dictation finishes while the person is away', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const app = await launch(home, { ALTHAR_FAKE_SPEECH: '1', ALTHAR_FAKE_SPEECH_SLOW: String(SLOW) })
  const page = app.window
  try {
    await openFirstProject(app, kestrel)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    const toHome = () => tabs.getByRole('button', { name: /^Home/ }).click()
    const toProject = () => tabs.getByRole('button', { name: /^kestrel/ }).click()

    // Written, then the workspace, then back: it is there, the cursor at its end.
    await box.click()
    await box.fill('Before the PR, look at why checkout is slow.')
    await page.screenshot({ path: 'test-results/drafts-1-written.png', animations: 'disabled' })
    await toHome()
    await expect(box).toBeHidden()
    await page.screenshot({ path: 'test-results/drafts-2-home.png', animations: 'disabled' })
    await toProject()
    await expect(box).toHaveValue('Before the PR, look at why checkout is slow.')
    await box.focus()
    await page.keyboard.type(' Soon')
    await expect(box).toHaveValue('Before the PR, look at why checkout is slow. Soon')
    await box.fill('Before the PR, look at why checkout is slow.')
    await page.screenshot({ path: 'test-results/drafts-3-back.png', animations: 'disabled' })

    // Dictation, the first time: the model comes down, and it listens.
    await page.getByRole('button', { name: 'Dictate', exact: true }).click()
    await page.getByRole('group', { name: 'Dictation' }).getByRole('button', { name: 'Download' }).click()
    const stop = page.getByRole('button', { name: /^Stop dictating/ })
    await expect(stop).toBeVisible()
    // Its clock runs. A look can come a second late, so any second from the second one will do.
    await expect(stop).toHaveAccessibleName(/^Stop dictating, 0:0[2-9]$/)
    await stop.click()
    const writing = page.getByRole('button', { name: 'Writing down what you said' })
    await expect(writing).toBeVisible()
    await page.screenshot({ path: 'test-results/drafts-4-writing.png', animations: 'disabled' })

    // Away while it is written down; it lands meanwhile, in the draft, which the pill that carries it to the home reads.
    const both = 'Before the PR, look at why checkout is slow. Also check the webhook retry path.'
    const card = page.getByRole('region', { name: 'To the coordinator · kestrel' })
    await toHome()
    await expect(box).toBeHidden()
    await expect(card.getByRole('textbox', { name: 'What you said' })).toHaveValue(both)
    await toProject()
    await expect(box).toHaveValue(both)
    await expect(page.getByText('Written down while you were away')).toBeVisible()
    await page.screenshot({ path: 'test-results/drafts-5-landed-while-away.png', animations: 'disabled' })

    // Away while it listens: it goes on listening, carried in a pill at the window's foot, saying whose it is.
    await box.fill('')
    await page.keyboard.press('Control+Shift+KeyD')
    await expect(stop).toHaveAccessibleName(/^Stop dictating, 0:0[1-9]$/)
    await toHome()
    await expect(box).toBeHidden()
    const pill = page.getByRole('group', { name: 'To the coordinator · kestrel' })
    await expect(pill).toBeVisible()
    await expect(pill).toContainText('0:03')
    const width = (await pill.boundingBox())?.width
    await pill.screenshot({ path: 'test-results/drafts-6-carried-on-home.png', animations: 'disabled' })
    // Its width holds as it goes on.
    await expect(pill).toContainText('0:04')
    expect((await pill.boundingBox())?.width).toBe(width)

    // Stopped from the pill: it is written down, and opens to read, change and send.
    await pill.getByRole('button', { name: /^Stop and write it down/ }).click()
    await expect(pill).toContainText('Writing it down…')
    await pill.screenshot({ path: 'test-results/drafts-7-writing-on-home.png', animations: 'disabled' })
    const said = card.getByRole('textbox', { name: 'What you said' })
    await expect(said).toHaveValue('Also check the webhook retry path.')
    await card.screenshot({ path: 'test-results/drafts-8-written-on-home.png', animations: 'disabled' })

    // Sent from the workspace, to the coordinator: there in its conversation, and the composer empty.
    await card.getByRole('button', { name: 'Send to the coordinator' }).click()
    await expect(card).toBeHidden()
    await toProject()
    await expect(page.getByText('Also check the webhook retry path.').first()).toBeVisible()
    await expect(box).toHaveValue('')
    await page.screenshot({ path: 'test-results/drafts-9-sent-from-home.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
