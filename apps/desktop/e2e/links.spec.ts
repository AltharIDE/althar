import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type ElectronApplication, expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, sizeWindow, still } from './support'

/*
 * A link that opens Althar on a project with a task drafted (althar://new),
 * in the built app: handed to it running, as a second launch on Windows and
 * Linux hands its arguments to the first, its words go under what the
 * project's composer holds, and nothing is sent; a link to a project Althar
 * hasn't says so over the window, with New project; and Althar started on a
 * link opens on the project with it drafted. Each shot is taken light and
 * dark (test-results/links-*.png).
 */

/** A second launch of Althar on `link`, as Windows and Linux hand its arguments to the one running. */
const openedAgain = (electronApp: ElectronApplication, link: string) =>
  electronApp.evaluate(({ app }, argv) => void app.emit('second-instance', {}, argv, ''), ['althar', link])

/** The window light, then dark, as the system's scheme is. */
const shoot = async (page: Page, name: string) => {
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme })
    await expect(page.locator('html')).toHaveAttribute('data-theme', scheme)
    await still(page)
    await page.screenshot({ path: `test-results/links-${name}-${scheme}.png`, scale: 'css', animations: 'disabled' })
  }
  await page.emulateMedia({ colorScheme: 'light' })
}

test('drafts a link’s task under what the composer holds, says so of a project Althar hasn’t, and opens on one it started with', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  execFileSync('git', ['remote', 'add', 'origin', 'git@github.com:acme/kestrel.git'], { cwd: kestrel })
  const first = await launch(home)
  try {
    const { electronApp, page } = first
    await openFirstProject(electronApp, page, kestrel)
    await sizeWindow(electronApp, page, 1100, 720)
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await box.click()
    await box.fill('Before the PR, look at why checkout is slow.')

    // On the home, a link to the project by its repository: back on its conversation, under what was written, not sent.
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    await expect(box).toBeHidden()
    await openedAgain(
      electronApp,
      'althar://new?project=acme/kestrel&text=Fix%20the%20flaky%20checkout%20test%0A%0AIt%20fails%20one%20run%20in%20ten.',
    )
    await expect(box).toHaveValue('Before the PR, look at why checkout is slow.\n\nFix the flaky checkout test\n\nIt fails one run in ten.')
    await expect(box).toBeFocused()
    await shoot(page, 'drafted')

    // A link to a project Althar hasn't: said over the window, with New project; nothing drafted.
    await openedAgain(electronApp, 'althar://new?project=github.com/meridian/checkout&text=Fix%20it')
    const refused = page.getByRole('dialog', { name: 'This project isn’t in Althar' })
    await expect(refused).toContainText('github.com/meridian/checkout')
    await expect(refused.getByRole('button', { name: 'New project' })).toBeVisible()
    await shoot(page, 'unknown')
    await refused.getByRole('button', { name: 'Close' }).click()
    await expect(refused).toBeHidden()
    await expect(box).toHaveValue('Before the PR, look at why checkout is slow.\n\nFix the flaky checkout test\n\nIt fails one run in ten.')
  } finally {
    await first.electronApp.close()
  }

  // Started on a link, as the system starts Althar when it isn't running: it opens on the project, the task drafted there too.
  const { electronApp, page } = await launch(
    home,
    {},
    { switches: ['althar://new?project=acme/kestrel&text=Then%20the%20webhook%20retries'] },
  )
  try {
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await expect(box).toHaveValue(/It fails one run in ten\.\n\nThen the webhook retries$/)
  } finally {
    await electronApp.close()
  }
})
