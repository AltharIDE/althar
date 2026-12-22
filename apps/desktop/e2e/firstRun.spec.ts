import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect as playwrightExpect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import type { Win } from './driver/app'
import { expect, launch } from './driver/driver'

/*
 * The first run, as someone new to Althar has it, on the shared driver: the
 * tour, the agents, the first project of a repository found where people keep
 * code, where its code is and a tracker, and the project opened, its empty
 * conversation asking for what isn't connected. That nothing in the welcome is
 * drawn outside its card, at each size and in each theme, is welcome.spec.ts.
 */

/** Every service Althar connects, as a person's own install offers them, and every agent, one of them signed out. */
const ENV = { ALTHAR_FAKE_CONNECTORS: 'demo', ALTHAR_FAKE_EVERY_AGENT: '1', ALTHAR_FAKE_SIGNED_OUT: 'codex' }

const SHOTS = 'test-results/first-run'

const shoot = async (page: Win, name: string) => {
  await page.still()
  await page.screenshot({ path: `${SHOTS}/${name}.png` })
}

test('walks a first run from the tour to the project, which asks for its code host and a tracker, and goes to the home after', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  repository(projects)
  mkdirSync(SHOTS, { recursive: true })
  let app = await launch(home, ENV)
  let page = app.window
  try {
    // The tour: four pages, each a scene of the real components, walked with Next. With reduced motion each arrives as it
    // ends, as the kit's scenes do, so each is shot played out. Accounts are off, as a release has them: no door before it
    // (account.spec.ts meets the door with them on).
    await page.emulate({ reducedMotion: 'reduce' })
    const pages = [
      ['projects', 'Work happens in projects'],
      ['coordinator', 'Meet the coordinator'],
      ['makers', 'Agents from different makers'],
      ['review', 'Reviewed before you see it'],
    ] as const
    const makers: string[] = []
    for (const [name, title] of pages) {
      await expect(page.getByRole('heading', { name: title, level: 1 })).toBeVisible()
      // Every agent Althar runs, a mark each, named.
      if (name === 'makers')
        for (const mark of await page.getByRole('list', { name: 'The agents Althar runs' }).getByRole('img').all())
          makers.push((await mark.getAttribute('aria-label')) ?? '')
      await shoot(page, `1-tour-${name}`)
      await page.getByRole('button', { name: name === 'review' ? 'Set up Althar' : 'Next' }).click()
    }

    await page.emulate({ reducedMotion: 'no-preference' })

    // The agents on this computer, and those Althar can fetch; one ready is enough.
    await expect(page.getByRole('heading', { name: 'Your agents', level: 1 })).toBeVisible()
    await expect(page.getByRole('switch', { name: 'Crash reports' })).toBeVisible()
    const rows = page.getByRole('list', { name: /^Agents on / })
    const away = page.getByRole('list', { name: /^Agents not on / })
    await expect(rows.getByRole('listitem').filter({ hasText: 'Claude Code' }).getByText('Signed in')).toBeVisible()
    const codex = rows.getByRole('listitem').filter({ hasText: 'Codex' }).first()
    await expect(codex.getByRole('button', { name: 'Sign in' })).toBeVisible()
    await expect(away.getByRole('listitem').first()).toContainText('OpenCode')
    // The makers' page named every agent here, on this computer or not, and none else.
    playwrightExpect(makers.length).toBeGreaterThan(4)
    for (const name of makers) await expect(rows.or(away).getByText(name, { exact: true }).first()).toBeAttached()
    await shoot(page, '2-agents')
    // Codex's own account signs in again, in its row, named.
    await codex.getByRole('button', { name: 'Sign in' }).click()
    await expect(page.getByRole('group', { name: 'Signing main in' })).toBeVisible()
    await shoot(page, '2-agents-signing-in')
    await page.getByRole('group', { name: 'Signing main in' }).getByRole('button', { name: 'Cancel signing in' }).click()
    await expect(page.getByRole('group', { name: 'Signing main in' })).toHaveCount(0)
    await page.getByRole('button', { name: /^Continue/ }).click()

    // The first project, of the repository found: the field that finds one has the focus, and Return ticks what it found.
    const found = page.getByRole('list', { name: 'Repositories for the project' })
    await expect(page.getByRole('searchbox')).toBeFocused()
    await shoot(page, '3-project')
    await page.keyboard.type('kest')
    await expect(found.getByRole('checkbox')).toHaveCount(1)
    await page.keyboard.press('Enter')
    await expect(found.getByRole('checkbox', { name: /kestrel/ })).toBeChecked()
    await expect(page.getByRole('textbox', { name: 'Project name' })).toHaveValue('kestrel')
    await shoot(page, '3-project-found')
    // The folder's way fills the room the ways are given: the field and what it finds stand apart, not packed at its top.
    const field = await page.getByRole('searchbox').boundingBox()
    const tick = await found.getByRole('checkbox').boundingBox()
    playwrightExpect((tick?.y ?? 0) - ((field?.y ?? 0) + (field?.height ?? 0))).toBeGreaterThan(48)
    await page.getByRole('button', { name: /Make the project/ }).click()

    // Made, the welcome stays: where its code is, then a tracker, each can wait.
    await expect(page.getByRole('heading', { name: 'Pull requests', level: 1 })).toBeVisible()
    await expect(page.getByRole('list', { name: 'Code hosts' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Back', exact: true })).toHaveCount(0)
    await shoot(page, '4-code')
    // A host's walk in, in the welcome's card, from the same left edge as the way back to the hosts.
    await page
      .getByRole('list', { name: 'Code hosts' })
      .getByRole('listitem')
      .filter({ hasText: 'GitHub' })
      .getByRole('button', { name: /^Connect/ })
      .click()
    await expect(page.getByRole('heading', { name: 'Connect GitHub' })).toBeVisible()
    await shoot(page, '4-code-github')
    await page.getByRole('button', { name: 'Back to code hosts' }).click()
    await expect(page.getByRole('list', { name: 'Code hosts' })).toBeVisible()
    await page.getByRole('button', { name: 'Not now' }).click()
    await expect(page.getByRole('list', { name: 'Trackers' })).toBeVisible()
    await shoot(page, '5-issues')
    await page.getByRole('button', { name: 'Open kestrel' }).click()

    // The project, ready for its first message, its conversation asking for what the welcome didn't connect.
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    const card = page.getByRole('region', { name: 'Before the first pull request' })
    await expect(card).toBeVisible()
    await page.still()
    await card.screenshot({ path: `${SHOTS}/6-project-card.png` })
    await page.screenshot({ path: `${SHOTS}/6-project.png` })

    // The card's walk in, in place of its rows: GitHub's ways in, a token's step, a company's own server, and back to its rows.
    const shootTheCard = async (name: string) => {
      await page.still()
      await card.screenshot({ path: `${SHOTS}/7-card-${name}.png` })
    }
    const back = card.getByRole('button', { name: 'Back', exact: true })
    await shootTheCard('rows')
    await card.getByRole('button', { name: 'Connect' }).first().click()
    await page.getByRole('menuitem', { name: 'GitHub' }).click()
    await expect(card.getByRole('heading', { name: 'Connect GitHub' })).toBeVisible()
    await shootTheCard('github')
    await card.getByRole('button', { name: /^Make a token/ }).click()
    await expect(card.getByRole('heading', { name: 'Connect GitHub' })).toHaveCount(0)
    await shootTheCard('token')
    await back.click()
    await card.getByRole('button', { name: 'On a company’s own server' }).click()
    await expect(card.getByRole('heading', { name: 'Connect GitHub' })).toHaveCount(0)
    await shootTheCard('server')
    await back.click()
    await expect(card.getByRole('heading', { name: 'Connect GitHub' })).toBeVisible()
    await back.click()
    await expect(card.getByRole('button', { name: 'Connect' }).first()).toBeVisible()
  } finally {
    await app.close()
  }

  // Opened again: the workspace, and no welcome.
  app = await launch(home, ENV)
  page = app.window
  try {
    await expect(page.getByRole('complementary', { name: 'Projects' })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Your agents', level: 1 })).toHaveCount(0)
  } finally {
    await app.close()
  }
})
