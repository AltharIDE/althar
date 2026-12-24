import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { repository } from '../../tests/repository'
import { expect, launch } from './driver'
import { backToWork, openFirstProject, planTask, projectSettings } from './flows'

/**
 * Opens a project, set to ask about usage limits where given, and starts a
 * task led by Claude Code, without a review, whose lead reports at once,
 * with the agents out as `out` says. The coordinator that plans it runs on
 * an agent too: out of usage, it would move on, or wait, itself, and Althar
 * would know an agent is out before the task's lead tried it; with every
 * agent out, it couldn't plan at all. So it plans the task while they all
 * have usage, and the plan is held; Althar opened again with them out, the
 * person starts it.
 */
export const startWhileOut = async (
  out: string,
  { asks = false, waits = false }: { readonly asks?: boolean; readonly waits?: boolean } = {},
) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const planning = await launch(home)
  try {
    await openFirstProject(planning, repo)
    await expect(planning.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await planTask(planning.window, 'Add a retry to the checkout call')
    // This fixture needs the complete plan held across launch; holding the still-streaming draft is covered on its own.
    await expect(planning.window.getByRole('button', { name: 'Start now', exact: true })).toBeVisible()
    await planning.window.getByRole('button', { name: 'Hold' }).click()
    await expect(planning.window.getByRole('region', { name: 'Conversation' }).getByText('Held', { exact: true })).toBeVisible()
  } finally {
    await planning.close()
  }
  // Opened again on the home: its tab goes back to the project, where the plan waits.
  const app = await launch(home, { ALTHAR_FAKE_OUT: out })
  const page = app.window
  await page
    .getByRole('navigation', { name: 'Projects' })
    .getByRole('button', { name: /^kestrel/ })
    .click()
  await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  if (waits) {
    await projectSettings(page, 'Tasks')
    const limit = page.getByRole('combobox', { name: 'When an account runs out' })
    await limit.click()
    await page.getByRole('option', { name: 'Wait for the reset' }).click()
    await expect(limit).toHaveText('Wait for the reset')
    await backToWork(page)
  }
  if (asks) {
    await projectSettings(page, 'Tasks')
    const limit = page.getByRole('combobox', { name: 'When an account runs out' })
    await limit.click()
    await page.getByRole('option', { name: 'Ask me' }).click()
    await expect(limit).toHaveText('Ask me')
    await expect(page.getByText('Move it to a model with usage left, or wait for the reset')).toBeVisible()
    await limit.scrollIntoViewIfNeeded()
    await page.screenshot({ path: 'test-results/limit-ask-rules.png', animations: 'disabled' })
    await backToWork(page)
  }
  await page.getByRole('button', { name: 'Start', exact: true }).click()
  return { app, page, home }
}
