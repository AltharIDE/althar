import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, still } from './support'

/*
 * The agents' telemetry in Settings › Agents, as a person has it: off until they turn it on, kept over a restart, and an
 * agent they connected themselves, which Althar knows no way to quiet, named under it. Each is drawn light and dark, kept
 * in test-results/telemetry.
 */

const AGENT = join(import.meta.dirname, '../../../packages/provider-adapters/src/testing/compatibilityAgentMain.ts')

test('keeps the agents’ telemetry off until the person turns it on, and names an agent it can’t turn it off for', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const opened = async (first: boolean) => {
    const { electronApp, page } = await launch(home)
    if (first) await openFirstProject(electronApp, page, repo)
    // The window has its tabs before it takes a key.
    await expect(page.getByRole('navigation', { name: 'Projects' }).getByText('kestrel')).toBeVisible()
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Agents' }).click()
    const settings = page.getByRole('main')
    const sends = settings.getByRole('switch', { name: 'Let agents send usage data to their makers' })
    await expect(sends).toBeVisible()
    const shoot = async (name: string) => {
      for (const scheme of ['light', 'dark'] as const) {
        await page.emulateMedia({ colorScheme: scheme })
        await still(page)
        await page.screenshot({ path: `test-results/telemetry/${name}-${scheme}.png`, scale: 'css', animations: 'disabled' })
      }
    }
    return { electronApp, settings, page, sends, shoot }
  }
  const { electronApp, settings, page, sends, shoot } = await opened(true)
  try {
    await expect(sends).toHaveAttribute('aria-checked', 'false')
    await expect(settings.getByText(/Althar can’t turn it off/)).toHaveCount(0)

    // An agent of the person's own, by its command: named once it is saved, before its check first starts it.
    await settings.getByRole('button', { name: 'Add command' }).click()
    const form = page.getByRole('dialog')
    await form.getByLabel('Name', { exact: true }).fill('Kestrel Agent')
    await form.getByLabel('Executable').fill('bun')
    await form.getByLabel('Arguments').fill(JSON.stringify([AGENT]))
    await form.getByLabel('Mode that asks before commands').fill('ask')
    await form.getByLabel('Mode for reading').fill('read')
    await form.getByRole('button', { name: 'Save connection' }).click()
    await expect(form).toHaveCount(0)
    const check = settings.getByRole('button', { name: 'Check compatibility' })
    await expect(check).toBeVisible()
    await expect(settings.getByText('Althar can’t turn it off for Kestrel Agent.')).toBeVisible()
    await shoot('unchecked')
    await check.click()
    await expect(settings.getByText(/^Available for work/)).toBeVisible()
    await expect(settings.getByText('Althar can’t turn it off for Kestrel Agent.')).toBeVisible()
    await shoot('off')

    await sends.click()
    await expect(sends).toHaveAttribute('aria-checked', 'true')
    await shoot('on')
  } finally {
    await electronApp.close()
  }

  const again = await opened(false)
  try {
    await expect(again.sends).toHaveAttribute('aria-checked', 'true')
  } finally {
    await again.electronApp.close()
  }
})
