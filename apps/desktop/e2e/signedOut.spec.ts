import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * A signed-out agent's error, in a real window with the fake agent
 * (`[signed-out]`, `[lead:signed-out]`): it says so plainly, and Sign in
 * again opens Settings on that agent, its sign-in started; back on the
 * project, Try again gives the turn what the person said again. A plan
 * step whose lead is signed out asks at once, with Sign in again first. The
 * screenshots it takes are this change's own evidence
 * (test-results/signed-out-*.png).
 */

/** One element, at 1×. */
const shoot = (target: Loc, name: string) => target.screenshot({ path: `test-results/signed-out-${name}.png`, animations: 'disabled' })

/** The person's last message and what follows it, at 1×. */
const shootTurn = async (page: Win, thread: Loc, name: string) => {
  const from = await thread.getByRole('article', { name: /^You/ }).last().boundingBox()
  const to = await thread.getByRole('article').last().boundingBox()
  if (from === null || to === null) throw new Error('Nothing to shoot')
  const x = Math.min(from.x, to.x) - 20
  const right = Math.max(from.x + from.width, to.x + to.width) + 20
  const clip = { x, y: from.y - 16, width: right - x, height: to.y + to.height + 20 - (from.y - 16) }
  await page.screenshot({ path: `test-results/signed-out-${name}.png`, clip, animations: 'disabled' })
}

const opened = async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  await openFirstProject(app, repository(projects))
  return { app, page: app.window }
}

test('a signed-out coordinator leads to its sign-in in Settings, and back to trying again', async () => {
  const { app, page } = await opened()
  try {
    const conversation = page.getByRole('region', { name: 'Conversation' })
    await say(page, 'Why is checkout slow? [signed-out]')
    await expect(conversation.getByText(/is signed out\./)).toBeVisible()
    await page.still()
    await shootTurn(page, conversation, 'coordinator')

    await conversation.getByRole('button', { name: 'Sign in again' }).click()
    // Settings, on the agent, its sign-in started where its account is.
    await expect(page.getByRole('heading', { name: 'Agents', exact: true })).toBeVisible()
    const accounts = page.getByRole('list', { name: /accounts$/ })
    await expect(accounts.getByRole('button', { name: 'Cancel signing in' })).toBeVisible()
    await page.still()
    await shoot(page.getByRole('main'), 'settings')

    // Back on the project, where it was, Try again sends what the person said again.
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /kestrel/ })
      .first()
      .click()
    await conversation.getByRole('button', { name: 'Try again' }).click()
    // Still signed out, the fake agent fails a new turn with the same request. Each attempt remains its own turn.
    await expect(conversation.getByText(/is signed out\./)).toHaveCount(2)
    await expect(conversation.getByRole('button', { name: 'Sign in again' })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('a step whose lead is signed out asks at once, with Sign in again first', async () => {
  const { app, page } = await opened()
  try {
    await startTask(page, 'Fix the heading', '[lead:signed-out]')
    // Its card asks at once, Open task becoming Answer: pressed once it has, rather than whichever it is when looked at.
    await page.getByRole('button', { name: /^Answer/ }).click()
    const thread = page.getByRole('region', { name: 'Thread' })
    const face = page.getByRole('radiogroup', { name: 'Face' })
    await expect(thread.or(face).filter({ visible: true }).first()).toBeVisible()
    if (!(await thread.isVisible())) await toConversation(page)
    const call = thread.getByRole('button', { name: 'Sign in again' })
    await expect(call).toBeVisible()
    // Signed out, its lead can't be told anything.
    await expect(thread.getByRole('button', { name: 'Tell the lead' })).toHaveCount(0)
    await page.still()
    // Down to the call's own buttons, under the round, across the thread.
    const from = await thread.getByRole('article', { name: /^You/ }).last().boundingBox()
    const across = await thread.boundingBox()
    const to = await call.boundingBox()
    if (from === null || across === null || to === null) throw new Error('Nothing to shoot')
    const clip = { x: across.x, y: from.y - 16, width: across.width + 40, height: to.y + to.height + 28 - (from.y - 16) }
    await page.screenshot({ path: 'test-results/signed-out-step.png', clip, animations: 'disabled' })
  } finally {
    await app.close()
  }
})

test('an agent the person turned off is offered no sign-in, where its turn failed for one', async () => {
  const { app, page } = await opened()
  try {
    const conversation = page.getByRole('region', { name: 'Conversation' })
    await say(page, 'Why is checkout slow? [signed-out]')
    await conversation.getByRole('button', { name: 'Sign in again' }).click()
    const uses = page.getByRole('switch', { name: /^Use / }).first()
    await expect(uses).toBeChecked()
    await uses.click()
    await expect(uses).not.toBeChecked()

    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /kestrel/ })
      .first()
      .click()
    await expect(conversation.getByText(/is signed out\./)).toBeVisible()
    await expect(conversation.getByRole('button', { name: 'Try again' })).toBeVisible()
    await expect(conversation.getByRole('button', { name: /^Sign in/ })).toHaveCount(0)
    await page.still()
    await shootTurn(page, conversation, 'turned-off')
  } finally {
    await app.close()
  }
})
