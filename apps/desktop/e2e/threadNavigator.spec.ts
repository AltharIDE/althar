import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say } from './driver/flows'

/*
 * A conversation's navigator, in a real window: a tick for each message the
 * person sent, down the thread's edge once it is longer than its view. The
 * one being read is marked, pointing at one shows the message and the start
 * of its answer, and pressing one goes to it.
 */

test('a long conversation has a tick for each message, which shows it and goes to it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1280, 800)
    await openFirstProject(app, repository(projects, 'kestrel'))
    const conversation = page.getByRole('region', { name: 'Conversation' })
    const navigator = page.getByRole('navigation', { name: 'Conversation navigation' })
    const asked = ['Why is checkout slow?', 'And refunds?', 'And gift cards?', 'And subscriptions?', 'And receipts?']
    const answers = conversation.getByText('Looked into it: the payment call has no retry')
    for (const [at, words] of asked.entries()) {
      await say(page, `${words} [answers-after:1s]`)
      await expect(conversation.getByText(words)).toBeVisible()
      // Each answered before the next is asked, or they would be sent together.
      await expect(answers).toHaveCount(at + 1)
      await expect(page.getByRole('button', { name: 'Interrupt the coordinator' })).toHaveCount(0)
    }
    await expect(navigator.getByRole('button')).toHaveCount(asked.length)
    const first = navigator.getByRole('button', { name: /^Go to message 1: Why is checkout slow\?/ })

    // The person's own message, and the start of what answered it.
    const said = conversation.getByRole('article', { name: /^You/ }).filter({ hasText: 'Why is checkout slow?' })
    await expect(said).not.toBeInViewport()
    await expect(first).not.toHaveAttribute('aria-current', 'location')
    await first.hover()
    const preview = page.getByRole('tooltip').filter({ hasText: 'Why is checkout slow?' })
    await expect(preview).toContainText('Looked into it: the payment call has no retry')
    await page.screenshot({ path: `test-results/navigator-${app.kind}.png` })

    await first.click()
    await expect(said).toBeInViewport()
    await expect(first).toHaveAttribute('aria-current', 'location')
    // It has gone where it was asked to, and stays there.
    await page.still()
    await expect(said).toBeInViewport()
  } finally {
    await app.close()
  }
})
