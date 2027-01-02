import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'
import { breakNative } from './driver/hooks'
import { posthog } from './fakePosthog'

/*
 * A failure in the native app's own code on its window's thread: it ends what it was in, and Althar goes on, its runtime with
 * it. A press that failed leaves its window as it is; a screen that can't be drawn opens again where it was, with what was
 * typed; one that can't be drawn then either says so, and opens Home. Each is reported. Electron's window goes on after an
 * error in a handler as well, and its page is its own process.
 */

test('a failure in the app’s own code ends the press or the screen it was in, and Althar goes on', async () => {
  test.skip(appKind() !== 'native', 'Electron’s window is a process of its own')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const fake = await posthog()
  const app = await launch(home, { ALTHAR_FAKE_POSTHOG: fake.url })
  const page = app.window
  const runtimes = () => readFileSync(join(home, 'native.log'), 'utf8').split('stage=runtime-entry').length - 1
  const said = () => JSON.stringify(fake.events.filter((event) => event.event === '$exception'))
  try {
    await page.setSize(1300, 860)
    await openFirstProject(app, repository(home))
    await startTask(page, 'First task')
    await page.getByRole('region', { name: 'The project’s work' }).getByRole('button', { name: 'First task', exact: true }).click()
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /^Conversation/ })
      .click()
    const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
    await box.click()
    await box.fill('What I was typing')
    const started = runtimes()

    // A press, and a task of the window's: it stands as it was, and hears the next.
    await breakNative(app, 'press')
    await breakNative(app, 'task')
    await expect(box).toHaveValue('What I was typing')
    await expect.poll(said).toContain('a press broke')
    await expect.poll(said).toContain('index out of bounds')

    // What the conversation says can't be drawn, once: it is back, where it was, with what was typed.
    await breakNative(app, 'draw 1')
    await expect.poll(said).toContain('char boundary')
    await expect(page.getByRole('heading', { name: 'This screen stopped working' })).toHaveCount(0)
    await expect(box).toHaveValue('What I was typing')

    // Each time: it says so instead of trying for ever, and offers Home.
    await breakNative(app, 'draw 1000')
    const broke = page.getByRole('heading', { name: 'This screen stopped working' })
    await expect(broke).toBeVisible()
    await page.screenshot({ path: 'test-results/broken.png' })
    await page.getByRole('button', { name: 'Go to Home' }).click()
    await expect(broke).toHaveCount(0)
    await expect(page.getByRole('navigation', { name: 'Projects' })).toBeVisible()
    await page.screenshot({ path: 'test-results/broken-home.png' })
    expect(runtimes()).toBe(started)
  } finally {
    await app.close()
    await fake.close()
  }
})

test('a window that can’t be drawn from its first frame says so, and Althar isn’t left without one', async () => {
  test.skip(appKind() !== 'native', 'Electron’s window is a process of its own')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    // As it stands, and again as it opens in its place.
    await breakNative(app, 'window 1000')
    const broke = page.getByRole('heading', { name: 'This screen stopped working' })
    await expect(broke).toBeVisible()
    await breakNative(app, 'window 0')
    await page.getByRole('button', { name: 'Go to Home' }).click()
    await expect(broke).toHaveCount(0)
    await expect(page.getByRole('navigation', { name: 'Projects' })).toBeVisible()
  } finally {
    await app.close()
  }
})
