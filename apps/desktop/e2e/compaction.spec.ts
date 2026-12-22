import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say } from './driver/flows'

test('a full coordinator answers a follow-up and compacts on its own while idle', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home, { ALTHAR_FAKE_COMPACTION_IDLE_MS: '4000' })
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    const conversation = page.getByRole('region', { name: 'Conversation' })
    const answer = conversation.getByText('Looked into it: the payment call has no retry', { exact: false })
    await say(page, 'What is the project about? [answers-after:1s]')
    await expect(answer).toHaveCount(1)
    await say(page, 'What have we covered? [context:85]')
    const compacted = conversation.getByText('Compacted the context · 170k → 20k tokens')
    await expect(page.getByRole('button', { name: 'Context 85% used' })).toBeVisible()
    await say(page, 'And what needs attention next? [answers-after:1s]')
    await expect(answer).toHaveCount(2)
    await expect(compacted).toHaveCount(0)
    await expect(compacted).toBeVisible()
    await expect(page.getByRole('button', { name: 'Context 10% used' })).toBeVisible()
    await expect(conversation.getByText(/Started .*afresh|Started a fresh session/)).toHaveCount(0)
    await compacted.scrollIntoViewIfNeeded()
    await page.still()
    await page.screenshot({ path: 'test-results/coordinator-compaction.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
