import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc } from './driver/driver'
import { openFirstProject, say } from './driver/flows'
import { watchWords } from './driver/hooks'
import { heldAgent } from './firstWordAgent'


/** What the agent is thinking where its reply will start. */
const thinkingIn = (thread: Loc) => thread.getByRole('status').filter({ hasText: 'Thinking' })

const opened = async (env: Record<string, string> = {}) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const held = heldAgent(home)
  const app = await launch(home, { ...held.env, ...env })
  await openFirstProject(app, repository(projects))
  return { app, page: app.window, home, gates: held.gates }
}


for (let n = 0; n < 6; n++)
  test(`the words said after a turn ends, ${n}`, async () => {
    test.setTimeout(240_000)
    const { app, page, gates } = await opened()
    const wrong: Array<string> = []
    try {
      const conversation = page.getByRole('region', { name: 'Conversation' })
      for (let round = 0; round < 12; round++) {
        const marker = round % 2 === 0 ? '[answers-after:6s]' : '[thinks-after:4s]'
        gates.close(marker)
        const seen = await watchWords(app, 'Queued')
        await say(page, `Why is it slow, ${round}? ${marker}`)
        await expect(thinkingIn(conversation)).toBeVisible()
        await expect.poll(() => gates.waiting(marker)).toBe(true)
        await page.still()
        const said = await seen()
        if (said.length > 0) wrong.push(`round ${round}`, ...said.filter((line) => line !== 'Queued'), `${said.filter((line) => line === 'Queued').length} frames`)
        else wrong.push(`round ${round} right`)
        gates.open(marker)
        await expect.poll(() => conversation.getAttribute('aria-busy')).toBeNull()
      }
    } finally {
      await app.close()
    }
    console.log(['TRIAL', ...wrong].join('\nTRIAL '))
  })
