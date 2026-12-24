import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { backToWork, openFirstProject, projectSettings, shown, startTask } from './driver/flows'

/*
 * A project made in a tab of its own, named first and then given its folders,
 * and one removed from Althar, which comes back as its folder is added again.
 */

test('makes a project in a tab of its own: named first, then its folders, found here and chosen, and made into its tab', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  // Where people keep code: Northwind's repositories, on GitHub and GitLab, and one of nobody's.
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const northwind = repository(projects, 'northwind-app')
  execFileSync('git', ['remote', 'add', 'origin', 'git@github.com:northwind-co/app.git'], { cwd: northwind })
  const ops = repository(home, 'northwind-ops')
  execFileSync('git', ['remote', 'add', 'origin', 'git@gitlab.com:northwind/ops.git'], { cwd: ops })
  repository(projects, 'dotfiles')
  const app = await launch(home)
  const page = app.window
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  try {
    await openFirstProject(app, kestrel)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    // The + opens a tab of its own, named as it is typed; a folder of this computer's, what it has named like it.
    await tabs.getByRole('button', { name: 'New project' }).click()
    const name = page.getByRole('textbox', { name: 'Name' })
    await expect(name).toBeFocused()
    await name.fill('Northwind')
    await expect(tabs.getByRole('button', { name: /^Northwind/ })).toHaveAttribute('aria-current', 'page')
    await page
      .getByRole('radiogroup', { name: 'Where its code comes from' })
      .getByRole('radio', { name: /^A folder/ })
      .click()
    await expect(page.getByRole('heading', { name: /named like Northwind/ })).toBeVisible()
    await page.getByRole('button', { name: 'Add northwind-app' }).click()
    // Each folder a card on the page's side, which leaves it out where there are several.
    const folders = page.getByRole('region', { name: 'Its folders' })
    await expect(folders.getByText('northwind-app', { exact: true })).toBeVisible()
    // One from anywhere, by the picker.
    await app.chooseFolder(ops)
    await page.getByRole('button', { name: 'Add a folder…' }).click()
    await expect(folders.getByText('northwind-ops', { exact: true })).toBeVisible()
    const read = page.getByRole('region', { name: 'What Althar read' })
    await expect(read.getByText(/is on GitLab, which isn’t connected/)).toBeVisible()
    await expect(read.getByRole('button', { name: 'Connect GitHub' })).toBeVisible()
    await expect(folders.getByRole('button', { name: 'Leave out' })).toHaveCount(2)
    await page.still()
    await page.screenshot({ path: 'test-results/new-project.png' })

    // Away and back, it is as it was.
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await tabs.getByRole('button', { name: /^Northwind/ }).click()
    await expect(folders.getByRole('button', { name: 'Leave out' })).toHaveCount(2)

    // Made, its tab is the project's, open on its conversation. While it is being made, nothing of its setup moves.
    const release = await page.holdRuntime('OpenProject')
    await page.getByRole('button', { name: /^Create Northwind/ }).click()
    await expect(page.getByRole('radio', { name: /^Start empty/ })).toBeDisabled()
    await expect(page.getByRole('button', { name: 'Add a folder…' })).toBeDisabled()
    await release()
    await expect(page.getByRole('heading', { name: 'Northwind', level: 1 })).toBeVisible()
    await expect(tabs.getByRole('button', { name: /^Northwind/ })).toHaveAttribute('aria-current', 'page')
    await expect(page.getByRole('textbox', { name: /^Tell .* something/ })).toBeVisible()
    await page.screenshot({ path: 'test-results/new-project-made.png' })

    // Another, left with Escape: nothing is made, and the tab before it has the window.
    await page.keyboard.press('ControlOrMeta+n')
    await expect(page.getByRole('textbox', { name: 'Name' })).toBeFocused()
    await page.keyboard.type('Scratch')
    await page.keyboard.press('Escape')
    await expect(page.getByRole('heading', { name: 'Northwind', level: 1 })).toBeVisible()
    await expect(tabs.getByRole('button', { name: /^Scratch/ })).toHaveCount(0)
    // Home's, Althar's own, and the projects': kestrel and Northwind.
    await expect(tabs.getByRole('listitem')).toHaveCount(4)
  } finally {
    await app.close()
  }
})

test('brings a removed project back as its folder is added again: as it was, with its task, its conversation saying so', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const ops = repository(home, 'ops')
  const app = await launch(home)
  const page = app.window
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  /** A new project in a tab of its own, from a folder chosen, as the person makes one, up to Create. */
  const chosen = async (name: string, path: string) => {
    await tabs.getByRole('button', { name: 'New project' }).click()
    await page.getByRole('textbox', { name: 'Name' }).fill(name)
    await page
      .getByRole('radiogroup', { name: 'Where its code comes from' })
      .getByRole('radio', { name: /^A folder/ })
      .click()
    await app.chooseFolder(path)
    await page.getByRole('button', { name: 'Choose a folder…' }).click()
    await expect(page.getByRole('region', { name: 'Its folders' }).getByText(basename(path), { exact: true })).toBeVisible()
  }
  try {
    await openFirstProject(app, kestrel)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    // A task its lead finished, and another project, so the window keeps its tabs once kestrel goes.
    await startTask(page, 'Add a retry to the checkout call')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await chosen('Ops', ops)
    await page.getByRole('button', { name: /^Create Ops/ }).click()
    await expect(page.getByRole('heading', { name: 'Ops', level: 1 })).toBeVisible()

    // Removed from its settings: the dialog says adding its folder again brings it back.
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await projectSettings(page, 'General')
    await page.getByRole('navigation', { name: 'Project settings' }).getByRole('button', { name: 'Remove from Althar…' }).click()
    const remove = page.getByRole('dialog', { name: 'Remove kestrel from Althar?' })
    await expect(remove.getByText(/Its conversation and tasks go until you add its folder again\./)).toBeVisible()
    await page.screenshot({ path: 'test-results/project-back-remove.png', animations: 'disabled' })
    await remove.getByRole('button', { name: 'Remove project' }).click()
    await expect(tabs.getByRole('button', { name: /^kestrel/ })).toBeHidden()

    // Its folder added as a new project, under another name: the tab says kestrel comes back instead, before Create, and it
    // does, as it was, the tab opening on it.
    await chosen('Payments', kestrel)
    await expect(
      page.getByText('kestrel was removed from Althar. It comes back as it was, with its own name, colour and settings.'),
    ).toBeVisible()
    await page.screenshot({ path: 'test-results/project-back-readd.png', animations: 'disabled' })
    await page.getByRole('button', { name: /^Bring back kestrel/ }).click()
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await expect(tabs.getByRole('button', { name: /^kestrel/ })).toHaveAttribute('aria-current', 'page')
    await expect(tabs.getByRole('button', { name: /^Payments/ })).toHaveCount(0)
    // Open on its work, not on the settings it was removed from.
    await expect(page.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name: /^Tasks/ })).toBeChecked()
    await backToWork(page)
    await expect(shown(page, 'Back in Althar: you added its folder again.')).toBeVisible()
    await expect(shown(page, 'Add a retry to the checkout call').first()).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/project-back.png', animations: 'disabled' })
    // Home's, Althar's own, and the projects': Ops and kestrel, once each.
    await expect(tabs.getByRole('listitem')).toHaveCount(4)
  } finally {
    await app.close()
  }
})

test('says how the computer stands from the first project’s own tab on, not only once it is made', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  const meter = page.getByRole('button', { name: /^CPU \d+%, MEM \d+%$/ })
  try {
    // The home stays with no project where there is a chat with none: the only project goes.
    await openFirstProject(app, repository(home, 'kestrel'))
    await expect(meter).toBeVisible()
    await tabs.getByRole('button', { name: /^Home/ }).click()
    const ask = page.getByRole('textbox', { name: /^Ask / })
    await ask.click()
    await ask.fill('Which of these reads best?')
    await page.keyboard.press('Enter')
    await expect(page.getByRole('button', { name: 'Back to Home' })).toBeVisible()
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await projectSettings(page, 'General')
    await page.getByRole('navigation', { name: 'Project settings' }).getByRole('button', { name: 'Remove from Althar…' }).click()
    await page.getByRole('dialog', { name: 'Remove kestrel from Althar?' }).getByRole('button', { name: 'Remove project' }).click()
    await expect(tabs.getByRole('button', { name: /^kestrel/ })).toHaveCount(0)
    await expect(meter).toHaveCount(0)

    await page.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: 'New project' }).click()
    await page.getByRole('textbox', { name: 'Name' }).fill('Northwind')
    await expect(tabs.getByRole('button', { name: /^Northwind/ })).toBeVisible()
    await expect(meter).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/new-project-first-bar.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
