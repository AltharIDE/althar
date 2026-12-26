import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { author, repository } from '../tests/repository'
import { expect } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'
import { launchWithPage } from './driver/page'

/* A link in what an agent says: one to this computer opens beside the conversation, any other in the person's
 * browser; and Open on what a task runs, beside it wherever links open. */

test('a link of a message’s opens beside its conversation where it is to this computer, else in the browser', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { app, inside } = await launchWithPage(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    // Nothing answers there: its panel shows, and says so.
    await say(page, 'Compare https://example.com/refunds with http://localhost:9/refunds')
    await expect(page.getByRole('button', { name: 'Copy' }).first()).toBeVisible()
    const panel = page.getByRole('complementary', { name: 'Page' })
    await page.getByRole('link', { name: 'https://example.com/refunds' }).last().click()
    await expect.poll(() => inside.outside()).toEqual(['https://example.com/refunds'])
    await expect(panel).toHaveCount(0)
    await page.getByRole('link', { name: 'http://localhost:9/refunds' }).last().click()
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue('localhost:9/refunds')
    expect(await inside.outside()).toEqual(['https://example.com/refunds'])
  } finally {
    await app.close()
  }
})

/** A dev server on a free port that says where it answers, as Vite does. */
const SERVER = `require('node:http').createServer((_, res) => res.end('kestrel')).listen(0, function () {
  console.log('  Local:   http://localhost:' + this.address().port + '/')
})
`

test('Open on a run, among a task’s parts, opens beside its conversation even where links go to the browser', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.js' } }))
  writeFileSync(join(repo, 'serve.js'), SERVER)
  const git = (...args: Array<string>) => execFileSync('git', args, { cwd: repo, env: { ...process.env, ...author } })
  git('add', '.')
  git('commit', '-q', '-m', 'Serve')
  const { app, inside } = await launchWithPage(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await page.getByRole('button', { name: /^Althar settings/ }).click()
    await page.getByRole('button', { name: /^All settings/ }).click()
    await page
      .getByRole('navigation', { name: 'Settings' })
      .getByRole('button', { name: /[Ee]ditor/ })
      .click()
    const links = page.getByRole('radiogroup', { name: 'Links from threads' })
    await links.getByRole('radio', { name: /[Bb]rowser/ }).click()
    await expect(links.getByRole('radio', { name: /[Bb]rowser/ })).toBeChecked()
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await startTask(page, 'Serve the prototype', '[lead:finish]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Run npm run dev' }).click()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('button', { name: /^Run\s*1 running$/ })).toBeVisible()
    await page.getByRole('button', { name: /^Parts/ }).click()
    const parts = page.getByRole('dialog', { name: 'Parts' })
    await parts.getByRole('button', { name: /^localhost:\d+/ }).click()
    await page.still()
    await page.screenshot({ path: 'test-results/page-link-run.png' })
    await parts.getByRole('button', { name: 'Open', exact: true }).click()
    await expect(page.getByRole('complementary', { name: 'Page' })).toBeVisible()
    expect(await inside.outside()).toEqual([])
  } finally {
    await app.close()
  }
})
