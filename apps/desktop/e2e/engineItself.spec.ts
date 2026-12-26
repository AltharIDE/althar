import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readdirSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect } from './driver/driver'
import { openFirstProject, startTask, toConversation } from './driver/flows'
import { launchWithPage } from './driver/page'

/*
 * The native app's browser engine as a person's Mac gets it: downloaded by the app itself from where it is published, checked,
 * unpacked into a profile that never had one, and started by the helper beside the app. Every other spec is given one fetched
 * before it. On a Mac, where what a program downloads may be kept from running; its package is tried so too (smoke.ts).
 */

const SERVER = `require('node:http').createServer((_, res) => {
  res.setHeader('content-type', 'text/html')
  res.end('<title>Refunds</title><body style="margin:0;background:#1c8a35">')
}).listen(0, function () { console.log('  Local:   http://localhost:' + this.address().port + '/') })
`

test('downloads its engine itself the first time a page opens, and draws the page on it', async () => {
  test.skip(appKind() !== 'native' || process.platform !== 'darwin', 'a Mac’s native app: 140 MB for one page')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.js' } }))
  writeFileSync(join(repo, 'serve.js'), SERVER)
  execFileSync('git', ['add', '.'], { cwd: repo })
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=t@althar.test', 'commit', '-q', '-m', 'Serve'], { cwd: repo })
  const given = process.env.ALTHAR_NATIVE_WEB
  delete process.env.ALTHAR_NATIVE_WEB
  const { app, inside } = await launchWithPage(home)
  if (given !== undefined) process.env.ALTHAR_NATIVE_WEB = given
  const { window: page } = app
  try {
    const web = join(home, 'profile', 'web')
    const engines = () => (existsSync(web) ? readdirSync(web).filter((name) => name.startsWith('cef-')) : [])
    expect(engines()).toEqual([])
    await openFirstProject(app, repo)
    await startTask(page, 'Fix the refunds banner')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Run npm run dev' }).click()
    await page.keyboard.press('Escape')
    await page
      .getByRole('button', { name: /^Open localhost:\d+$/ })
      .last()
      .click()
    await expect.poll(() => inside.drawn(), { timeout: budget.large }).not.toBeNull()
    await expect.poll(() => inside.run<string>('document.title'), { timeout: budget.large }).toBe('Refunds')
    await inside.screenshot('test-results/engine-itself.png')
    expect(engines()).not.toEqual([])
  } finally {
    await app.close()
  }
})
