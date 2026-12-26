import { execFileSync } from 'node:child_process'
import { mkdtempSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect as playwrightExpect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { backToWork, openFirstProject, projectSettings, say } from './driver/flows'

/*
 * A project after it is made, on the shared driver: renamed and drawn in
 * another ink in place, a repository added, its host connected from where its
 * work goes, and left out, a note of the coordinator's said anew, and the
 * project removed, the person's folders left exactly as they were. What the
 * page's own elements say of it (its mark's ink, a note's code) is
 * project.spec.ts.
 */

/** What the repositories page calls the folders on this computer, as the system it runs on is named: Linux's, as CI runs. */
const HERE = process.platform === 'darwin' ? 'On this Mac' : process.platform === 'win32' ? 'On this PC' : 'On this computer'

/** Every file under a folder with what it holds: how the person left it. */
const asLeft = (folder: string): string =>
  readdirSync(folder, { recursive: true })
    .map(String)
    .toSorted((a, b) => a.localeCompare(b))
    .filter((path) => statSync(join(folder, path)).isFile())
    .map((path) => `${path}:${readFileSync(join(folder, path)).toString('hex')}`)
    .join('\n')

test('renames a project, adds and leaves out a repository, and removes it, all without a restart', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const web = repository(home, 'kestrel-web')
  // Its work goes to the fake GitHub, which isn't connected yet.
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/web.git'], { cwd: web })
  const app = await launch(home)
  const page = app.window
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  try {
    await openFirstProject(app, kestrel)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    const before = [asLeft(kestrel), asLeft(web)]

    // Its header's ⋯ says what it is made of, and never where it is.
    await page.getByRole('button', { name: 'More', exact: true }).click()
    await expect(page.getByRole('menu', { name: 'More' }).getByRole('menuitem', { name: /^kestrel/ })).toHaveCount(1)
    await page.keyboard.press('Escape')
    await expect(page.getByText(kestrel)).toHaveCount(0)

    // Renamed in place: the header and the tab say it at once.
    await projectSettings(page, 'General')
    const name = page.getByRole('textbox', { name: 'Name' })
    await name.fill('Refunds v2')
    await page.screenshot({ path: 'test-results/kept-project-rename.png', animations: 'disabled' })
    await name.press('Enter')
    await expect(page.getByRole('heading', { name: 'Refunds v2', level: 1 })).toBeVisible()
    await expect(tabs.getByRole('button', { name: /^Refunds v2/ })).toBeVisible()

    // Drawn in another ink, and it is kept. Its dot may be off the strip's window, where a click lands on what is beside
    // it, so it is chosen from the keys: the strip is one stop, and the arrows choose round it.
    const colours = page.getByRole('radiogroup', { name: 'Colour' })
    const rose = colours.getByRole('radio', { name: /^Rose/ })
    const chosen = colours.getByRole('radio', { checked: true })
    for (let turns = 0; turns < 12 && !(await rose.isChecked()); turns++) {
      const was = colours.getByRole('radio', { name: (await chosen.getAttribute('aria-label')) ?? '', exact: true })
      // A key let go sooner than the next dot has the focus, as no finger does, moves the focus alone: pressed again.
      await expect
        .poll(async () => {
          if (await was.isChecked()) await chosen.press('ArrowRight')
          return was.isChecked()
        })
        .toBe(false)
    }
    await expect(page.getByRole('radio', { name: /^Rose/ })).toBeChecked()
    await page.screenshot({ path: 'test-results/kept-project-settings-general.png', animations: 'disabled' })

    // Tasks: each switch says when it acts. Leads resolve conflicts unless the person turns it off (ADR-092).
    await projectSettings(page, 'Tasks')
    await expect(page.getByRole('switch', { name: 'Resolve merge conflicts automatically' })).toBeChecked()
    await expect(page.getByRole('switch', { name: 'Move issues along with their tasks' })).toBeChecked()
    await page.screenshot({ path: 'test-results/kept-project-settings-tasks.png', animations: 'disabled' })

    // A repository added, with its role, and where its work goes; GitHub connected from there; then left out again.
    await projectSettings(page, 'Code and issues')
    await expect(page.getByRole('heading', { name: 'Code and issues', level: 2 })).toBeVisible()
    await app.chooseFolder(web)
    await page.getByRole('button', { name: 'Add a folder' }).click()
    const here = page.getByRole('list', { name: HERE })
    // The name, first in its card; its folder, which ends the same, follows.
    await expect(here.getByText('kestrel-web', { exact: true }).first()).toBeVisible()
    // It fans into GitHub, where its work goes; kestrel's own work stays here: it has no remote.
    const github = page.getByRole('region', { name: 'GitHub' })
    await expect(github.getByText('Not connected')).toBeVisible()
    await expect(page.getByText(/^Its work goes to kestrel\/web on GitHub\./)).toBeAttached()
    await expect(page.getByText(/^Its work stays on /)).toBeAttached()
    await page.screenshot({ path: 'test-results/kept-project-repositories.png', animations: 'disabled' })
    // GitHub's own walk, over the page: a token, pasted, and what it can do. The fake GitHub has no kestrel/web, which the check
    // says; connected as it is, the walk closes.
    await github.getByRole('button', { name: 'Connect GitHub' }).click()
    const connecting = page.getByRole('dialog', { name: 'GitHub' })
    await connecting
      .getByRole('group', { name: 'Ways to connect GitHub' })
      .getByRole('button', { name: /Make a token/ })
      .click()
    await connecting.getByRole('button', { name: 'Paste it myself' }).click()
    await connecting.getByLabel('Paste it').fill('github_pat_e2e')
    await connecting.getByRole('button', { name: 'Check' }).click()
    await expect(connecting.getByRole('heading', { name: 'It doesn’t reach every repository' })).toBeVisible()
    await expect(connecting.getByText('It doesn’t see kestrel/web.')).toBeVisible()
    await connecting.getByRole('button', { name: 'Connect as it is' }).click()
    await expect(connecting).toHaveCount(0)
    // The page hears it, and says who Althar is there.
    await expect(github.getByText('Connected as you')).toBeVisible()
    await page.screenshot({ path: 'test-results/kept-project-repositories-connected.png', animations: 'disabled' })
    // Its own page: the branch its new tasks work toward, and leaving it out.
    await here.getByRole('button', { name: /^kestrel-web/ }).click()
    await expect(page.getByRole('button', { name: /^Work toward in kestrel-web: / })).toBeVisible()
    await page.screenshot({ path: 'test-results/kept-project-repository.png', animations: 'disabled' })
    await page.getByRole('button', { name: 'Leave kestrel-web out of the project' }).click()
    await expect(here.getByText('kestrel-web', { exact: true })).toHaveCount(0)
    // The last one stays: its page has no way to leave it out.
    await here.getByRole('button', { name: /^kestrel/ }).click()
    await expect(page.getByRole('button', { name: /^Leave/ })).toHaveCount(0)
    // Back to its work.
    await backToWork(page)
    await expect(page.getByRole('textbox', { name: 'Tell the coordinator something' })).toBeVisible()

    // On the home, by its new name.
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await expect(page.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^Refunds v2/ })).toBeVisible()
    await tabs.getByRole('button', { name: /^Refunds v2/ }).click()

    // Removed, from the foot of its settings' side: it says what happens first, then the window goes home, without its tab.
    await projectSettings(page, 'General')
    await page.getByRole('navigation', { name: 'Project settings' }).getByRole('button', { name: 'Remove from Althar…' }).click()
    const remove = page.getByRole('dialog', { name: 'Remove Refunds v2 from Althar?' })
    await expect(remove.getByText(/Its folders.* stay\./)).toBeVisible()
    await page.screenshot({ path: 'test-results/kept-project-remove.png', animations: 'disabled' })
    await remove.getByRole('button', { name: 'Remove project' }).click()
    await expect(remove).toBeHidden()
    await expect(tabs.getByRole('button', { name: /^Refunds v2/ })).toBeHidden()
    // With no project left, the welcome again, past the tour already seen.
    await expect(page.getByRole('heading', { name: 'Your agents', level: 1 })).toBeVisible()
    playwrightExpect([asLeft(kestrel), asLeft(web)]).toEqual(before)
  } finally {
    await app.close()
  }
})

test('says a note the coordinator kept in the person’s own words, in place, shown as markdown and kept so', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, kestrel)
    // The person decides something in conversation, and the coordinator keeps it.
    await say(page, 'Release from `main` on Tuesdays, **never on a Friday**. [coordinator:keep-note]')
    await expect(page.getByText(/^Kept as note_/)).toBeVisible()

    // In the project's settings, its code and emphasis show as markdown has them.
    await projectSettings(page, 'Notes')
    const notes = page.getByRole('region', { name: 'Notes' })
    await expect(notes.getByText('Release from main on Tuesdays, never on a Friday.')).toBeVisible()

    // Changed where it is: its pencil, the words as they were said, then Enter.
    await notes.getByRole('button', { name: /^Edit “Release from/ }).click()
    const field = notes.getByRole('textbox', { name: 'Note' })
    await expect(field).toHaveValue('Release from `main` on Tuesdays, **never on a Friday**.')
    await field.fill('Release from `main` on Tuesdays and Thursdays, as [the runbook](https://example.test/runbook) says.')
    await field.press('Enter')
    await expect(field).toBeHidden()
    await expect(notes.getByRole('link', { name: 'the runbook' })).toBeVisible()
    await page.screenshot({ path: 'test-results/kept-project-note-edited.png', animations: 'disabled' })

    // Read afresh from Althar, it says the new words, as they were said.
    await page.reload()
    await projectSettings(page, 'Notes')
    await expect(notes.getByRole('link', { name: 'the runbook' })).toBeVisible()
    await expect(notes.getByText(/^Release from main on Tuesdays and Thursdays, as the runbook.* says\.$/)).toBeVisible()
    await notes.getByRole('button', { name: /^Edit “Release from/ }).click()
    await expect(notes.getByRole('textbox', { name: 'Note' })).toHaveValue(
      'Release from `main` on Tuesdays and Thursdays, as [the runbook](https://example.test/runbook) says.',
    )
  } finally {
    await app.close()
  }
})
