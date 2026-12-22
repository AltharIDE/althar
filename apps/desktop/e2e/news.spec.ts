import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * Althar's own tab, in a real window: after an update from 0.8.0 it has its
 * quiet dot; opened, What's new says the jump and the dot goes; Coming next
 * is a press away; and once closed, the quick settings' version line opens
 * it again. The screenshots are this change's evidence (test-results/news-*.png).
 */

test('Althar’s tab: news after an update, What’s new and Coming next, and the version line back to it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    // The window last looked at 0.8.0's news: this Althar is an update from it. Written only once the window has kept the
    // version of its first launch, which it does once its runtime says it (useNews): written before, it would go under that.
    await expect.poll(() => page.kept('althar.news')).not.toBeNull()
    await page.keep('althar.news', JSON.stringify({ seen: '0.8.0' }))
    await page.reload()

    const nav = page.getByRole('navigation', { name: 'Projects' })
    const tab = nav.getByRole('button', { name: 'Althar, what’s new in this version' })
    await expect(tab).toBeVisible()
    await page.still()
    const bar = (await nav.boundingBox())!
    await page.screenshot({ path: 'test-results/news-tab.png', clip: { x: 0, y: 0, width: bar.x + bar.width, height: bar.y + bar.height } })

    await tab.click()
    await expect(page.getByLabel(/^Updated from 0\.8\.0 to /)).toBeVisible()
    await expect(nav.getByRole('button', { name: 'Althar', exact: true })).toHaveAttribute('aria-current', 'page')
    await page.still()
    await page.screenshot({ path: 'test-results/news-whats-new.png' })

    // At the page's foot.
    const coming = page.getByRole('button', { name: 'See what’s coming next' })
    await coming.scrollIntoViewIfNeeded()
    await coming.click()
    await expect(page.getByRole('heading', { level: 1, name: 'Shape what’s next' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/news-coming-next.png' })

    // Closed, it's gone; the version line in the quick settings opens it again.
    await nav.getByRole('button', { name: 'Close Althar' }).click()
    await expect(nav.getByRole('button', { name: 'Althar', exact: true })).toHaveCount(0)
    await page.getByRole('button', { name: 'Althar settings' }).click()
    await page.getByRole('dialog', { name: 'Quick settings' }).getByRole('button', { name: 'What’s new' }).click()
    await expect(nav.getByRole('button', { name: 'Althar', exact: true })).toHaveAttribute('aria-current', 'page')
  } finally {
    await app.close()
  }
})
