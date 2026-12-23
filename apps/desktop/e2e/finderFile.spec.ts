import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'
import { standInEditor } from './support'

/*
 * A file a task changed, found in the finder and opened in the person's
 * editor, with Enter pressed as soon as it is offered: pressed while the
 * finder still reads, it is kept and done once what was typed is found. The
 * editor is a stand-in that writes down what it was asked to open.
 */

test('opens a file of the task in the editor from the finder, with Enter pressed at once', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const editor = standInEditor(home)
  const app = await launch(home, { PATH: editor.path })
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
    await expect.poll(() => editor.asked().replaceAll('\\', '/')).toContain('/change.txt')
  } finally {
    await app.close()
  }
})
