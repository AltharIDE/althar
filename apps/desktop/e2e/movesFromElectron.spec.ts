import { execFileSync } from 'node:child_process'
import { mkdtempSync, readdirSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, appKind, expect } from './driver/driver'
import { ELECTRON, launchElectron } from './driver/electron'
import { connectGitHub, openFirstProject, projectSettings, shown, startTask } from './driver/flows'
import { launchNative } from './driver/native'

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
  const draft = 'Look at the checkout next'
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', remote])
  const env = { ALTHAR_FAKE_REMOTE: remote }
  const before = await launchElectron(home, env, { scheme: 'system' })
  await closing(before, async () => {
    const page = before.window
    const repo = repository(home)
    execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
    await openFirstProject(before, repo)
    await connectGitHub(page)
    await startTask(page, 'Read my planner')
    await expect(shown(page, 'Ready', { exact: true }).first()).toBeVisible()
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    const sections = page.getByRole('navigation', { name: 'Settings' })
    await sections.getByRole('button', { name: 'Notifications' }).click()
    await page.getByRole('main').getByRole('switch', { name: 'A task is ready for you' }).click()
    await sections.getByRole('button', { name: 'Appearance' }).click()
    await page.getByRole('main').getByRole('radio', { name: 'Dark' }).click()
    await expect.poll(() => page.appearance()).toBe('dark')
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await page.getByRole('textbox', { name: /^Tell .* something/ }).fill(draft)
    const electron = ELECTRON.get(before)
    if (electron === undefined) throw new Error('Not Electron')
    const window = await electron.electronApp.browserWindow(electron.page)
    await window.evaluate((one) => one.webContents.setZoomLevel(1))
    await page.screenshot({ path: 'test-results/moves-electron.png' })
    // Chromium writes what the window keeps some seconds behind, and loses what it hasn't written as Althar quits.
    const kept = join(home, 'profile', 'window', 'Local Storage', 'leveldb')
    const written = () => readdirSync(kept).some((name) => readFileSync(join(kept, name)).includes(draft))
    await expect.poll(written).toBe(true)
  })
  const after = await launchNative(home, env, { scheme: 'system' })
  await closing(after, async () => {
    const page = after.window
    await page.still()
    // The first screen is Home, as at any launch: no tour, and its tabs as they were.
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await expect(tabs.getByRole('button', { name: /^Settings/ })).toBeVisible()
    await page.screenshot({ path: 'test-results/moves-native.png' })
    const close = page.getByRole('button', { name: 'Close the window' })
    const bar = await page.getByRole('banner').filter({ has: close }).boundingBox()
    // 120% has no step of its own: the nearest.
    expect(1280 / (bar?.width ?? 0)).toBeCloseTo(1.25, 2)
    // As it was made again: the driver's pointer goes by the window's own pixels.
    await page.keyboard.press('ControlOrMeta+0')
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    expect(await page.appearance()).toBe('dark')
    await expect(page.getByRole('textbox', { name: /^Tell .* something/ })).toHaveValue(draft)
    await expect(shown(page, 'Ready', { exact: true }).first()).toBeVisible()
    expect(JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8'))).toMatchObject({ notifyReady: false })
    await projectSettings(page, 'Code and issues')
    await expect(page.getByRole('region', { name: 'GitHub' }).getByRole('button', { name: 'Connect GitHub' })).toHaveCount(0)
    await expect(page.getByRole('region', { name: 'GitHub' })).toContainText('Connected as you')
    await page.screenshot({ path: 'test-results/moves-native-code.png' })
  })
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
  const written = () => {
    const kept = join(home, 'profile', 'window', 'Local Storage', 'leveldb')
    return readdirSync(kept).some((name) => readFileSync(join(kept, name)).includes(draft))
  }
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
    await expect.poll(written).toBe(true)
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
