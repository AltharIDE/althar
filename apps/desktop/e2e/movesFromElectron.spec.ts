import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, appKind, expect } from './driver/driver'
import { launchElectron } from './driver/electron'
import { openFirstProject, shown, startTask } from './driver/flows'
import { launchNative } from './driver/native'
import { isThere, movingEnv, fillElectron, written } from './moved'

/*
 * A person's move from the Electron app to the native one, on the profile they have: what they made, wrote and chose in the
 * one is there in the other, with nothing asked again.
 */

const closing = async (app: App, act: () => Promise<void>) => {
  try {
    await act()
  } finally {
    await app.close()
  }
}

test('opens on what the Electron app left: its project, tabs, draft, sign-in, settings and zoom', async () => {
  test.skip(appKind() === 'electron', 'the native app takes over from it')
  const home = mkdtempSync(join(tmpdir(), 'althar-moves-'))
  const env = movingEnv(home)
  const before = await launchElectron(home, env, { scheme: 'system' })
  await closing(before, () => fillElectron(before, home))
  const after = await launchNative(home, env, { scheme: 'system' })
  await closing(after, () => isThere(after, home))
})

test('listens at once with the speech model the Electron app downloaded', async () => {
  test.skip(appKind() === 'electron', 'the native app takes over from it')
  const home = mkdtempSync(join(tmpdir(), 'althar-moves-'))
  // A stand-in for the model, kept where the real one is (dictation.spec.ts).
  const env = { ALTHAR_FAKE_SPEECH: '1' }
  const stopIn = (app: App) => app.window.getByRole('button', { name: /^Stop dictating/ })
  const dictate = (app: App) => app.window.getByRole('button', { name: 'Dictate', exact: true }).click()
  const before = await launchElectron(home, env, {})
  await closing(before, async () => {
    await openFirstProject(before, repository(home))
    await dictate(before)
    await before.window.getByRole('group', { name: 'Dictation' }).getByRole('button', { name: 'Download' }).click()
    await expect(stopIn(before)).toBeVisible()
    await stopIn(before).click()
  })
  const after = await launchNative(home, env, {})
  await closing(after, async () => {
    const page = after.window
    await page.still()
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await dictate(after)
    await expect(stopIn(after)).toBeVisible()
    await expect(page.getByRole('group', { name: 'Dictation' }).getByRole('button', { name: 'Download' })).toHaveCount(0)
  })
})

test('goes back: the Electron app opens again on what was done in the native one', async () => {
  test.skip(appKind() === 'electron', 'the native app takes over from it')
  const home = mkdtempSync(join(tmpdir(), 'althar-moves-'))
  const draft = 'Written in Electron first'
  const box = (app: App) => app.window.getByRole('textbox', { name: /^Tell .* something/ })
  const toKestrel = async (app: App) => {
    await app.window.still()
    await app.window
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
  }
  const first = await launchElectron(home, {}, {})
  await closing(first, async () => {
    await openFirstProject(first, repository(home))
    await box(first).fill(draft)
    await expect.poll(() => written(home, draft)).toBe(true)
  })
  const native = await launchNative(home, {}, {})
  await closing(native, async () => {
    await toKestrel(native)
    await expect(box(native)).toHaveValue(draft)
    await box(native).fill('')
    await startTask(native.window, 'Read my planner')
    await expect(shown(native.window, 'Ready', { exact: true }).first()).toBeVisible()
  })
  const back = await launchElectron(home, {}, {})
  await closing(back, async () => {
    await toKestrel(back)
    await expect(shown(back.window, 'Read my planner').first()).toBeVisible()
    await expect(shown(back.window, 'Ready', { exact: true }).first()).toBeVisible()
    // Its window kept what it had: the draft as it was left there.
    await expect(box(back)).toHaveValue(draft)
  })
})
