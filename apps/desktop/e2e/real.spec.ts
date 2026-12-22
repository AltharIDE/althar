import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect } from './driver/driver'
import { openFirstProject, say } from './driver/flows'
import { agentName, byApp, launchReal, pickModel, realAgent as agent } from './driver/realAgent'

/*
 * The app with a real agent, as a process started from the runtime's utility
 * process: the path the fake agent, which runs in the runtime's own process,
 * never takes. The agent coordinates, told in plain words what to plan, and
 * leads the task it planned. It uses the agent's own sign-in on this
 * machine, so it runs only when asked: ALTHAR_REAL_AGENT=claude-code (or
 * codex), and ALTHAR_E2E_APP=native for the native app.
 */

test.skip(agent === undefined, 'Set ALTHAR_REAL_AGENT to run it against a real agent')

test('a real agent plans a task, leads it and answers', async () => {
  test.setTimeout(300_000)
  const name = agentName()
  const home = mkdtempSync(join(tmpdir(), 'althar-real-'))
  const repo = repository(home)
  const app = await launchReal(home)
  const { window: page } = app
  try {
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    // The coordinator on the agent, from the composer, told in plain words what to plan.
    await pickModel(page, /^Coordinator:/)
    await say(
      page,
      'Plan a task titled "Say hello", with no review. Its lead should reply with the single word "ready" and nothing else, and not run any tools or change any files.',
    )

    // Its plan, held to be looked at: led by the same agent, and with no review, should the coordinator have planned one.
    await page.getByRole('button', { name: 'Hold' }).click({ timeout: 120_000 })
    await pickModel(page, /^Lead for this task:/)
    const skip = page.getByRole('button', { name: 'Skip', exact: true })
    if ((await skip.count()) > 0) await skip.first().click()
    await page.getByRole('button', { name: 'Start', exact: true }).click()

    await page.getByRole('button', { name: /Open task/ }).click()
    await expect(page.getByRole('heading', { name: 'Say hello', level: 1 })).toBeVisible()
    await expect(page.getByText(/^ready\.?$/i)).toBeVisible({ timeout: 120_000 })
    // Its lead has finished: the task waits on the person.
    await expect(page.getByText('Ready to accept', { exact: true })).toBeVisible({ timeout: 60_000 })
    await page.screenshot({ path: `test-results/${byApp(`real-${agent}`)}.png` })

    // The plan's windows, read just now: the peek says no age, and Claude Code's are what its own sessions said, not the usage endpoint's.
    await page.getByRole('button', { name: /^Plan usage/ }).click()
    const peek = page.getByRole('dialog', { name: 'Plan usage' })
    await peek.getByRole('button', { name: new RegExp(`^${name}`) }).click()
    await expect(peek.getByText(/^read /)).toHaveCount(0)
    await peek.screenshot({ path: `test-results/${byApp(`real-${agent}-plan`)}.png` })
  } finally {
    await app.close()
  }
  // The store, once the app has let go of it.
  if (agent === 'claude-code') {
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    try {
      expect(store.prepare(`SELECT source FROM plan_usage_readings WHERE agent_id = 'claude-code'`).get()).toMatchObject({
        source: 'acp_extension',
      })
    } finally {
      store.close()
    }
  }
})
