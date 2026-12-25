import { existsSync, mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { agentHomeIn, seedOpenCode } from './agentHome'
import { expect, launch, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * Settings › MCP servers and Settings › Skills, in the real app, with a workspace of the profile's own for the person's
 * agents: with no server, one line, and where they come from under its ⓘ; a server added to the one agent its form
 * presses, in that agent's own file; opened in place of the page, with that file's lines and back to its module; removed
 * after saying so, and the line again. Skills with none says where they come from, and what Althar does and doesn't ship.
 */

const toSettings = async (page: Win, section: string) => {
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await page
    .getByRole('navigation', { name: 'Settings' })
    .getByRole('button', { name: new RegExp(`^${section}`) })
    .click()
}

test('shows with none where servers come from, adds one to an agent’s own file, opens it, and removes it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await toSettings(page, 'MCP servers')
    const main = page.getByRole('main')

    // With none: one line, each agent's own file under its ⓘ, the servers often added, and the switch for the agents outside Althar.
    await expect(main.getByText('No MCP servers yet')).toBeVisible()
    await main.getByRole('button', { name: 'Where your agents keep their servers' }).hover()
    for (const file of ['~/.claude.json', '~/.codex/config.toml', '~/.config/opencode/opencode.json'])
      await expect(page.getByText(file, { exact: true }).first()).toBeVisible()
    for (const name of ['github', 'linear', 'figma', 'notion', 'playwright'])
      await expect(main.getByRole('button', { name: `Add ${name}` })).toBeVisible()
    await expect(main.getByRole('switch', { name: 'Same servers everywhere' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/tools-mcp-empty.png', animations: 'disabled' })

    // Add one often added, filled in; written into OpenCode's own file alone, the one agent pressed.
    await main.getByRole('button', { name: 'Add playwright' }).click()
    const dialog = page.getByRole('dialog', { name: 'Add an MCP server' })
    await expect(dialog.getByRole('textbox', { name: 'Name' })).toHaveValue('playwright')
    const agents = dialog.getByRole('group', { name: 'Add it to' })
    for (const name of ['Claude Code', 'Codex']) {
      const mark = agents.getByRole('button', { name })
      if ((await mark.getAttribute('aria-pressed')) === 'true') await mark.click()
      await expect(mark).toHaveAttribute('aria-pressed', 'false')
    }
    // A command that ends at once, so opening the server below doesn't start anything the machine has to fetch.
    await dialog.getByRole('textbox', { name: 'Command' }).fill('node -v')
    const opencode = agents.getByRole('button', { name: 'OpenCode' })
    if ((await opencode.getAttribute('aria-pressed')) !== 'true') await opencode.click()
    await page.still()
    await page.screenshot({ path: 'test-results/tools-mcp-add.png', animations: 'disabled' })
    await dialog.getByRole('button', { name: 'Add', exact: true }).click()
    await expect(dialog).toBeHidden()
    const file = join(agentHomeIn(home), '.config', 'opencode', 'opencode.json')
    await expect.poll(() => readFileSync(file, 'utf8')).toContain('"playwright"')

    // A module now; the line is gone.
    await expect(main.getByText('No MCP servers yet')).toHaveCount(0)
    const tile = main.getByRole('button', { name: /^playwright/ })
    await expect(tile).toBeVisible()

    // Opened in place of the page: OpenCode's own file with the server's lines, and back to its module.
    await tile.click()
    await expect(main.getByRole('heading', { name: 'playwright' })).toBeVisible()
    await expect(main.getByText('~/.config/opencode/opencode.json').first()).toBeVisible()
    await expect(main.getByText('"node"').first()).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/tools-mcp-opened.png', animations: 'disabled' })
    await main.getByRole('button', { name: 'MCP servers' }).click()
    await expect(tile).toBeFocused()

    // Removed, after it says which agent it comes out of; the line again, and the file without it.
    await tile.click()
    await main.getByRole('button', { name: 'Remove…' }).click()
    const asking = page.getByRole('dialog', { name: 'Remove playwright?' })
    await expect(asking).toContainText('OpenCode')
    await asking.getByRole('button', { name: 'Remove' }).click()
    await expect(asking).toBeHidden()
    await expect(main.getByText('No MCP servers yet')).toBeVisible()
    await expect.poll(() => readFileSync(file, 'utf8')).not.toContain('"playwright"')
  } finally {
    await app.close()
  }
})

test('shows an agent’s own server as a module, its switch giving it to every role or none, and keeps it across a visit elsewhere', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  seedOpenCode(home, { context7: { type: 'local', command: ['npx', '-y', '@upstash/context7-mcp'] } })
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await toSettings(page, 'MCP servers')
    const main = page.getByRole('main')
    const toggle = main.getByRole('switch', { name: 'context7' })
    await expect(toggle).toBeChecked()
    await expect(main.getByRole('button', { name: /^context7/ })).toBeVisible()
    await toggle.click()
    await expect(toggle).not.toBeChecked()
    await page
      .getByRole('navigation', { name: 'Settings' })
      .getByRole('button', { name: /^Skills/ })
      .click()
    await page
      .getByRole('navigation', { name: 'Settings' })
      .getByRole('button', { name: /^MCP servers/ })
      .click()
    await expect(main.getByRole('switch', { name: 'context7' })).not.toBeChecked()
  } finally {
    await app.close()
  }
})

test('gives the agents the same servers after saying what each gets, and takes them back out of each', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  seedOpenCode(home, { context7: { type: 'local', command: ['npx', '-y', '@upstash/context7-mcp'] } })
  const app = await launch(home)
  const page = app.window
  const claudes = join(agentHomeIn(home), '.claude.json')
  const has = () => existsSync(claudes) && readFileSync(claudes, 'utf8').includes('context7')
  try {
    await openFirstProject(app, repository(home))
    await toSettings(page, 'MCP servers')
    const same = page.getByRole('main').getByRole('switch', { name: 'Same servers everywhere' })
    await expect(same).not.toBeChecked()

    // It says first, and nothing is written yet: what each agent gets, where, and what it leaves alone.
    await same.click()
    const asking = page.getByRole('dialog', { name: 'Give your agents the same servers?' })
    const claude = asking.getByRole('listitem').filter({ hasText: 'Claude Code' })
    await expect(claude.getByText('~/.claude.json')).toBeVisible()
    await expect(claude.getByText('Adds context7')).toBeVisible()
    await expect(asking.getByRole('listitem').filter({ hasText: 'OpenCode' }).getByText('Nothing to add')).toBeVisible()
    await expect(asking.getByText('A server already in an agent, set up as you set it, on or off.')).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/tools-mcp-same.png', animations: 'disabled' })
    expect(has()).toBe(false)
    await asking.getByRole('button', { name: 'Turn on' }).click()
    await expect(same).toBeChecked()
    await expect.poll(has).toBe(true)

    // Off again, what it added taken back out of the agent it went to.
    await same.click()
    const stopping = page.getByRole('dialog', { name: 'Stop giving them the same servers?' })
    await stopping.getByRole('button', { name: 'Take them out' }).click()
    await expect(same).not.toBeChecked()
    await expect.poll(has).toBe(false)
  } finally {
    await app.close()
  }
})

test('says with no skill where skills come from, and offers Add from GitHub and Same skills everywhere', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await toSettings(page, 'Skills')
    const main = page.getByRole('main')
    await expect(main.getByText('No skills yet')).toBeVisible()
    await main.getByRole('button', { name: 'Where your agents keep their skills' }).hover()
    for (const folder of ['~/.claude/skills', '~/.agents/skills', '~/.config/opencode/skills'])
      await expect(page.getByText(folder, { exact: true }).first()).toBeVisible()
    await expect(main.getByRole('button', { name: 'Add from GitHub' })).toBeVisible()
    await expect(main.getByRole('switch', { name: 'Same skills everywhere' })).toBeVisible()
    // Althar ships none of its own.
    await expect(main.getByText(/superpowers|agent-skills|catalog/i)).toHaveCount(0)
    await page.still()
    await page.screenshot({ path: 'test-results/tools-skills-empty.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
