import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Locator, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject } from './support'

/*
 * Trello, as a person connects it where Althar's app is set up: in
 * Settings, under Code hosts and trackers, through the browser, beside the
 * Power-Up key and token. On the demo profile, given a client id as a build
 * is, its fake answers Atlassian's token endpoint and Trello as they would;
 * the spec plays the browser coming back to the loopback address. Shots:
 * test-results/trello-*.png.
 */

const shoot = (part: Locator, name: string) =>
  part.screenshot({ path: `test-results/trello-${name}.png`, scale: 'css', animations: 'disabled' })

test('connects Trello through Althar’s app in the browser, with no key, and says it renews itself', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page } = await launch(home, { ALTHAR_FAKE_CONNECTORS: 'demo', ALTHAR_TRELLO_CLIENT_ID: 'demo-trello' })
  try {
    // What the walk opens in the browser, kept rather than opened.
    await electronApp.evaluate(({ shell }) => {
      const opened: Array<string> = []
      Object.assign(globalThis, { __outside: opened })
      shell.openExternal = async (url) => void opened.push(url)
    })
    await openFirstProject(electronApp, page, repository(home))
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page
      .getByRole('navigation', { name: 'Settings' })
      .getByRole('button', { name: /^Code hosts and trackers/ })
      .click()
    const main = page.getByRole('main')
    const trackers = main.getByRole('region', { name: 'Trackers', exact: true })
    await trackers.getByRole('listitem').filter({ hasText: 'Trello' }).getByRole('button', { name: 'Connect' }).click()

    // Two ways in: Althar's app first, the Power-Up key beside it.
    const ways = main.getByRole('group', { name: 'Ways to connect Trello' })
    await expect(ways.getByRole('button', { name: /Continue with Trello/ })).toBeVisible()
    await expect(ways.getByRole('button', { name: /A Power-Up key and a token/ })).toBeVisible()
    await shoot(main, 'ways')

    await ways.getByRole('button', { name: /Continue with Trello/ }).click()
    await expect(main.getByText('Approve Althar on Trello')).toBeVisible()
    await expect(main.getByText('Sign in with your Trello account, then Accept.')).toBeVisible()
    await shoot(main, 'approve')

    // Atlassian's page, as the browser was sent to it; approved there, it comes back to this computer with a code.
    await expect
      .poll(() => electronApp.evaluate(() => (globalThis as { __outside?: Array<string> }).__outside ?? []))
      .toContainEqual(expect.stringMatching(/^https:\/\/auth\.atlassian\.com\/authorize\?/))
    const outside = await electronApp.evaluate(() => (globalThis as { __outside?: Array<string> }).__outside ?? [])
    const authorize = new URL(outside.find((url) => url.startsWith('https://auth.atlassian.com/authorize')) ?? '')
    expect(authorize.searchParams.get('client_id')).toBe('demo-trello')
    expect(authorize.searchParams.get('scope')).toBe('read:board:trello write:board:trello read:member:trello offline_access')
    const back = new URL(authorize.searchParams.get('redirect_uri') ?? '')
    back.search = new URLSearchParams({ code: 'demo-code', state: authorize.searchParams.get('state') ?? '' }).toString()
    const answered = await fetch(back)
    expect(await answered.text()).toContain('Signed in to Trello')

    await expect(main.getByText('Connected as balazsk')).toBeVisible()
    await expect(main.getByText('Reads your boards')).toBeVisible()
    await expect(main.getByText('A Power-Up API key')).toHaveCount(0)
    await expect(main.getByText('Through Althar’s Trello app; renews itself.')).toBeVisible()
    await shoot(main, 'connected')
  } finally {
    await electronApp.close()
  }
})
