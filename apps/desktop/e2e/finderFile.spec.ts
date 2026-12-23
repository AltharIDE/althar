import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'
import { appPath } from './support'

/*
 * A file a task changed, found in the finder and opened in the person's
 * editor, with Enter pressed as soon as it is offered: pressed while the
 * finder still reads, it is kept and done once what was typed is found. The
 * editor is a stand-in that writes down what it was asked to open.
 */

test('opens a file of the task in the editor from the finder, with Enter pressed at once', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const [projects, bin, log] = [join(home, 'Projects'), join(home, 'bin'), join(home, 'opened.log')]
  mkdirSync(projects)
  mkdirSync(bin)
  // Linux and Windows find it as Cursor, Windows by a script's ending; a Mac starts whichever editor it has with `open`.
  for (const name of ['open', 'cursor']) writeFileSync(join(bin, name), `#!/bin/sh\nprintf '%s\\n' "$*" >> '${log}'\n`, { mode: 0o755 })
  writeFileSync(join(bin, 'cursor.cmd'), `@echo %*>> "${log}"\r\n`)
  const app = await launch(home, { PATH: `${bin}${delimiter}${appPath(home)}` })
  const { window } = app
  try {
    await openFirstProject(app, repository(projects))
    await startTask(window, 'Add a retry to checkout', '[lead:finish] [lead:edit]')
    await expect(window.getByText('Ready', { exact: true }).first()).toBeVisible()
    await window.getByRole('button', { name: /Open task/ }).click()

    await window.keyboard.press('ControlOrMeta+k')
    const finder = window.getByRole('dialog', { name: 'Search' })
    await finder.getByRole('combobox').fill('change.txt')
    await finder.getByRole('option', { name: /^change\.txt/ }).waitFor()
    await window.keyboard.press('Enter')
    await expect(finder).toHaveCount(0)
    await expect.poll(() => (existsSync(log) ? readFileSync(log, 'utf8').replaceAll('\\', '/') : '')).toContain('/change.txt')
  } finally {
    await app.close()
  }
})
