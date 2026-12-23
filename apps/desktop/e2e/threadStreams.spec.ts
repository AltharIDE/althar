import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { budget } from '@althar/testing/budget'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask } from './driver/flows'

/** Some of everything an answer is written with, longer than the window. */
const ANSWER = `I looked at the retry, and there are **two** things to change before it is safe.

## What happens now

${Array.from({ length: 12 }, (_, i) => `${i + 1}. Step ${i + 1} of the call to the provider, which is made *once more* when it times out.`).join('\n')}

\`\`\`ts
export const pay = async (order: Order) => provider.charge(order.total, { key: order.id })
\`\`\`

| Case | Now | After |
| --- | --- | --: |
| Times out once | charged twice | 1 |
| Declined | tried again | 1 |

- [ ] Add the key
- [x] Read the limits

The answer ends here.`

test('an answer is followed as it is written, and what is read above it stays where it is', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const turns = join(home, 'turns.json')
  const app = await launch(home, { ALTHAR_FAKE_AGENT_SCRIPT: turns })
  const page = app.window
  const latest = page.getByRole('button', { name: /Latest/ })
  const ends = page.getByText('The answer ends here.')
  try {
    await page.setSize(1280, 760)
    await openFirstProject(app, repository(home))
    await startTask(page, 'First task')
    await page.getByRole('region', { name: 'The project’s work' }).getByRole('button', { name: 'First task', exact: true }).click()
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /^Conversation/ })
      .click()

    // Left at its end, it is followed to its last word.
    writeFileSync(turns, JSON.stringify({ lead: [[{ writes: ANSWER, every: 8 }]] }))
    await say(page, 'Explain the retry.')
    await expect(ends).toBeInViewport()
    await expect(latest).toHaveCount(0)
    await expect(page.getByRole('columnheader', { name: 'After' })).toHaveCount(1)

    // Scrolled up while the next is written, what is read keeps its place until it has ended.
    writeFileSync(turns, JSON.stringify({ lead: [[{ writes: ANSWER.replace('ends here', 'ends again'), every: 12 }]] }))
    await say(page, 'And once more.')
    const heading = page.getByRole('heading', { name: 'What happens now' })
    await expect(heading).toHaveCount(2)
    const read = page.getByText('Step 9 of the call to the provider').first()
    const top = async () => Math.round((await read.boundingBox())?.y ?? Number.NaN)
    await page.mouse.move(640, 300)
    await expect(async () => {
      await page.mouse.wheel(0, -200)
      expect((await top()) > 100).toBe(true)
    }).toPass()
    await expect(latest).toBeVisible()
    // Until the wheel's own motion has come to rest.
    await expect.poll(async () => (await top()) - (await top())).toBe(0)
    const at = await top()
    const seen = new Set<number>()
    await expect
      .poll(
        async () => {
          seen.add(await top())
          return page.getByRole('button', { name: 'Stop', exact: true }).count()
        },
        { timeout: budget.medium },
      )
      .toBe(0)
    expect([...seen]).toEqual([at])
    await latest.click()
    await expect(page.getByText('The answer ends again.')).toBeInViewport()
  } finally {
    await app.close()
  }
})
