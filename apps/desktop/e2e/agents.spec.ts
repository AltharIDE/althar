import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { deviceWords } from '@althar/ui/device'
import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, pastTheTour } from './driver/flows'

/*
 * Every agent Althar runs, as the window shows them all: Claude Code and
 * Codex scripted, on this computer, and the rest of the registry as it is,
 * none of them here (ALTHAR_FAKE_EVERY_AGENT). The first screen gives those
 * on this computer their rows and the rest a tile each under them; Settings
 * has a module for each on this computer, and the rest under More agents, each
 * with its way to have it.
 */

const here = deviceWords(process.platform).this

test('shows every agent: those on this computer first, the rest to download or install', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const app = await launch(home, { ALTHAR_FAKE_EVERY_AGENT: '1' })
  const page = app.window
  try {
    // The first screen: the two installed agents and native Copilot in rows, the other eight in tiles.
    await pastTheTour(page)
    const rows = page.getByRole('list', { name: `Agents on ${here}` })
    await expect(rows.getByRole('listitem').filter({ hasText: 'Claude Code' }).first()).toBeVisible()
    const away = page.getByRole('list', { name: `Agents not on ${here}` })
    await expect(away.getByRole('listitem')).toHaveCount(8)
    await expect(away.getByRole('listitem').first()).toContainText('OpenCode')
    await expect(away.getByRole('button', { name: /^Download GitHub Copilot CLI, / })).toBeVisible()
    await expect(away.getByRole('button', { name: 'How to install Junie' })).toBeVisible()
    // Native Copilot starts with sign-in, including the enterprise form, without a separate download step.
    const copilot = rows.getByRole('listitem').filter({ hasText: 'GitHub Copilot' }).first()
    await copilot.getByRole('button', { name: 'Sign in', exact: true }).click()
    await expect(copilot.getByRole('button', { name: 'Continue with GitHub', exact: true })).toBeVisible()
    await expect(copilot.getByText('GitHub will ask you to authorize Althar. Usage is on your Copilot subscription.')).toBeVisible()
    await copilot.getByRole('button', { name: 'Use a GitHub Enterprise address…' }).click()
    await copilot.getByRole('textbox', { name: 'GitHub Enterprise address' }).fill('http://company.ghe.com')
    await copilot.getByRole('button', { name: 'Continue', exact: true }).click()
    await expect(copilot.getByText('Enter your GitHub Enterprise hostname, such as company.ghe.com.')).toBeVisible()
    await copilot.getByRole('button', { name: 'Cancel signing in' }).click()
    await page.still()
    await page.screenshot({ path: 'test-results/agents-start.png', animations: 'disabled' })

    // Settings, once there is a project: a module for each on this computer, the rest under More agents to install.
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Agents' }).click()
    const settings = page.getByRole('main')
    const agents = settings.getByRole('list', { name: 'Agents', exact: true })
    const modules = agents.getByRole('listitem')
    await expect(modules).toHaveCount(3)
    await expect(modules.first().getByRole('button').first()).toHaveAccessibleName(/^Claude Code/)
    await expect(modules.nth(1).getByRole('button').first()).toHaveAccessibleName(/^Codex/)
    const toInstall = settings.getByRole('list', { name: 'Agents to install' })
    await expect(toInstall.getByRole('listitem')).toHaveCount(8)
    await expect(toInstall.getByRole('button', { name: 'Download GitHub Copilot CLI' })).toBeVisible()
    await expect(toInstall.getByRole('button', { name: 'How to install Junie' })).toBeVisible()
    await page.screenshot({ path: 'test-results/agents-settings.png', animations: 'disabled' })

    // Another, from the registry, whatever it lists now: searched, and left as it was.
    await settings.getByRole('button', { name: 'Browse agents' }).click()
    const picker = page.getByRole('dialog', { name: 'Connect an agent' })
    await expect(picker).toBeVisible()
    const search = picker.getByRole('searchbox', { name: 'Search agents' })
    await search.fill('no agent is called this')
    await expect(search).toHaveValue('no agent is called this')
    await page.screenshot({ path: 'test-results/agents-settings-registry.png', animations: 'disabled' })
    // Escape lets go of what was searched, then closes it.
    await page.keyboard.press('Escape')
    await expect(search).toHaveValue('')
    await page.keyboard.press('Escape')
    await expect(picker).toHaveCount(0)
    // Or by its own command, in a form that says what is missing.
    await settings.getByRole('button', { name: 'Add command' }).click()
    const form = page.getByRole('dialog', { name: 'Add an agent command' })
    await form.getByRole('button', { name: 'Save connection' }).click()
    await expect(form.getByText('Give this connection a name.')).toBeVisible()
    await form.getByRole('button', { name: 'Close' }).last().click()
    await expect(form).toHaveCount(0)

    await agents.getByRole('button', { name: /^Claude Code/ }).click()
    await expect(settings.getByRole('heading', { name: 'Claude Code', level: 2 })).toBeVisible()
    await page.screenshot({ path: 'test-results/agents-settings-claude-code.png', animations: 'disabled' })
    await settings.getByRole('button', { name: 'All agents' }).click()

    // One Althar can fetch: its size and where from, and the download.
    await toInstall.getByRole('button', { name: /^Google Antigravity/ }).click()
    await expect(settings.getByText(/Google Antigravity 1\.3\.0, from Google/)).toBeVisible()
    await expect(settings.getByRole('button', { name: 'Download Google Antigravity' })).toBeVisible()
    // Nothing yet of the models it may use: it says once it is here.
    await expect(settings.getByText('Models', { exact: true })).toHaveCount(0)
    await expect(settings.getByText('No models yet')).toHaveCount(0)
    await page.screenshot({ path: 'test-results/agents-settings-antigravity.png', animations: 'disabled' })
    await settings.getByRole('button', { name: 'All agents' }).click()

    // One only its own installer puts here: its maker's page on installing it.
    await toInstall.getByRole('button', { name: /^Junie/ }).click()
    await expect(settings.getByRole('heading', { name: 'Junie', level: 2 })).toBeVisible()
    await expect(settings.getByRole('button', { name: 'Install it yourself' })).toBeVisible()
    await page.screenshot({ path: 'test-results/agents-settings-junie.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
