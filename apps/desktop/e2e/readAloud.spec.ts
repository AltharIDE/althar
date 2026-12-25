import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { budget } from '@althar/testing/budget'
import { repository } from '../tests/repository'
import type { App } from './driver/app'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, showPanes, startTask } from './driver/flows'
import { readAloud } from './driver/readAloud'

/*
 * The main screens as a screen reader is given them, each held to one list, whichever app draws it: `readAloud/<screen>.txt`,
 * a line for each thing it stops at, in the order it reads them. A change of a screen changes its list: record it again
 * from Electron with ALTHAR_E2E_RECORD=1 and read the diff.
 */

test.skip(process.platform !== 'linux', 'the lists say what the app calls the computer and its keys on Linux')

const LISTS = join(import.meta.dirname, 'readAloud')
const recording = process.env.ALTHAR_E2E_RECORD === '1'

/** Holds what is read of the window, once it stands still, to the list of `screen`; from the line `from` on, where given. */
const reads = async (app: App, screen: string, from?: string) => {
  // Nothing says it is under the pointer.
  await app.window.mouse.move(640, 5)
  const list = join(LISTS, `${screen}.txt`)
  const wanted = existsSync(list) ? readFileSync(list, 'utf8').trimEnd().split('\n') : []
  let said: ReadonlyArray<string> = []
  let before = ''
  await expect(async () => {
    await app.window.still()
    const all = await readAloud(app)
    said = from === undefined ? all : all.slice(all.indexOf(from))
    const now = said.join('\n')
    const stands = now === before
    before = now
    expect(recording ? stands : now === wanted.join('\n')).toBe(true)
  })
    .toPass({ timeout: budget.medium, intervals: [300] })
    .catch(() => {})
  if (recording) {
    mkdirSync(LISTS, { recursive: true })
    writeFileSync(list, `${said.join('\n')}\n`)
  } else expect.soft(said, `what is read of ${screen}`).toEqual(wanted)
}

const started = async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', scripts: { dev: 'node server.js', test: 'node --test' } }))
  const app = await launch(home)
  await app.window.setSize(1280, 900)
  return { app, repo }
}

test('the start, a project, its task, Home and the finder are read the same in both apps', async () => {
  const { app, repo } = await started()
  const page = app.window
  try {
    // The second step, whose button takes the focus as it arrives.
    const next = page.getByRole('button', { name: 'Next', exact: true })
    await next.click()
    await expect(next).toBeFocused()
    await reads(app, 'start')
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await reads(app, 'project')

    await startTask(page, 'Add a retry to the checkout call')
    await expect(page.getByText('Ready', { exact: true }).first()).toBeVisible()
    await showPanes(page, { conversation: false, board: true })
    await reads(app, 'board')

    await page.keyboard.press('ControlOrMeta+k')
    const finder = page.getByRole('dialog', { name: 'Search' })
    const field = finder.getByRole('combobox')
    await expect(field).toBeVisible()
    await reads(app, 'finder')
    await field.fill('retry')
    await expect(finder.getByRole('option', { name: /Add a retry to the checkout/ }).first()).toBeVisible()
    await reads(app, 'finder-found')
    await field.press('Enter')
    await expect(finder).toBeHidden()
    await reads(app, 'task')

    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await reads(app, 'home')
    await tabs.getByRole('button', { name: 'New project' }).click()
    await reads(app, 'new-project')
    await page.getByRole('button', { name: 'Computers', exact: true }).first().click()
    await reads(app, 'computers-menu')
    await page.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
    await expect(page.getByRole('dialog')).toBeVisible()
    await reads(app, 'connect-a-workspace')
  } finally {
    await app.close()
  }
})

test('a file the coordinator names is read after the conversation, and its table by its rows, before the board it covers', async () => {
  const { app, repo } = await started()
  const page = app.window
  writeFileSync(
    join(repo, 'GUIDE.md'),
    [
      '# Refunds',
      '',
      '<table><caption>Limits</caption>',
      '<tr><th></th><th>Calls</th><th>Window</th></tr>',
      '<tr><th rowspan="2">Refunds</th><td>30</td><td>A minute</td></tr>',
      '<tr><td colspan="2">Shared by partners</td></tr>',
      '</table>',
      '',
    ].join('\n'),
  )
  execFileSync('git', ['add', '.'], { cwd: repo })
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=t@althar.test', 'commit', '-q', '-m', 'A guide'], { cwd: repo })
  try {
    await openFirstProject(app, repo)
    await showPanes(page, { conversation: true, board: true })
    await say(page, 'The limits are in `GUIDE.md`.')
    await page.getByRole('button', { name: 'Open GUIDE.md' }).last().click()
    const file = page.getByRole('complementary', { name: 'GUIDE.md' })
    await file.getByRole('radio', { name: 'Rendered' }).click()
    await expect(file.getByRole('heading', { name: 'Refunds' })).toBeVisible()
    // From the conversation's edge: what the coordinator answered isn't held.
    await reads(app, 'file-over-the-board', 'separator "width of the conversation"')
  } finally {
    await app.close()
  }
})

test('every page of the settings, a project’s and Althar’s, is read the same in both apps', async () => {
  const { app, repo } = await started()
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await page
      .getByRole('radiogroup', { name: 'View' })
      .getByRole('radio', { name: /^Settings/ })
      .click()
    const project = page.getByRole('navigation', { name: 'Project settings' })
    for (const name of ['General', 'Code and issues', 'Tasks', 'Rules', 'Running', 'Instructions', 'Notes']) {
      await project.getByRole('button', { name: new RegExp(`^${name}`) }).click()
      await reads(app, `project-settings-${name.toLowerCase().replaceAll(' ', '-')}`)
    }
    await project.getByRole('button', { name: 'Remove from Althar…' }).click()
    await expect(page.getByRole('dialog')).toBeVisible()
    await reads(app, 'remove-a-project')
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog')).toBeHidden()

    await page.getByRole('button', { name: /^Althar settings/ }).click()
    await expect(page.getByRole('button', { name: /^All settings/ })).toBeVisible()
    await reads(app, 'quick-settings')
    await page.getByRole('button', { name: /^All settings/ }).click()
    const settings = page.getByRole('navigation', { name: 'Settings', exact: true })
    for (const [name, list] of [
      ['Agents', 'agents'],
      ['MCP servers', 'mcp-servers'],
      ['Skills', 'skills'],
      ['Code hosts and trackers', 'code-hosts'],
      ['Tasks', 'tasks'],
      ['Pull requests', 'pull-requests'],
      ['Computers', 'computers'],
      ['Work on this computer', 'work'],
      ['Notifications', 'notifications'],
      ['Appearance', 'appearance'],
      ['Editor and browser', 'editor'],
      ['About Althar', 'about'],
    ] as const) {
      await settings
        .getByRole('button', { name: new RegExp(`^${name}`) })
        .first()
        .click()
      await reads(app, `settings-${list}`)
    }
  } finally {
    await app.close()
  }
})
