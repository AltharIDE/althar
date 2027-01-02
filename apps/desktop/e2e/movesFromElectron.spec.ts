import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { completeDevicePairing, createDeviceKey, decodePairingCode } from '@althar/transport-node'
import { test } from '@playwright/test'
import { Effect } from 'effect'

import { author, repository } from '../tests/repository'
import { type App, appKind, expect } from './driver/driver'
import { launchElectron } from './driver/electron'
import { connectGitHub, openFirstProject, projectSettings, say, shown, startTask } from './driver/flows'
import { launchNative } from './driver/native'
import { DRAFT, isThere, movingEnv, fillElectron, written } from './moved'

/*
 * A person's move from the Electron app to the native one, on the profile they have: what they made, wrote and chose in the
 * one is there in the other, with nothing asked again.
 */

const freePort = () =>
  new Promise<number>((resolve, reject) => {
    const server = createServer()
    server.once('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      server.close(() => (address === null || typeof address === 'string' ? reject(new Error('No port')) : resolve(address.port)))
    })
  })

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

/** Kept in a folder of the person's own choosing, with a space and letters that aren't Latin. */
const elsewhere = (home: string) => join(home, 'Éva 山田')

/** A task with a pull request, one that is done, a schedule, a sign-in, a paired phone and a draft. */
const fillHistory = async (app: App, home: string) => {
  const page = app.window
  await openFirstProject(app, join(home, 'kestrel'))
  await connectGitHub(page)
  await say(page, 'Add a retry to the checkout call. [coordinator:plan] [lead:finish] [lead:edit] [review:findings]')
  await page.getByRole('button', { name: 'Start now' }).click()
  await expect(page.getByText('PR #1').first()).toBeVisible({ timeout: budget.large })
  await startTask(page, 'Read my planner')
  await expect(shown(page, 'Ready', { exact: true }).first()).toBeVisible()
  const views = page.getByRole('radiogroup', { name: 'View' })
  await views.getByRole('radio', { name: /^Automations/ }).click()
  await page.getByRole('button', { name: 'New automation' }).click()
  await page.getByPlaceholder('Name it').fill('Release notes')
  await page.getByPlaceholder('What should each run do?').fill('Write release notes from what merged.')
  await page.getByRole('button', { name: 'Turn on' }).click()
  await expect(page.getByText(/Runs next/)).toBeVisible()
  await page.getByRole('button', { name: 'Automations', exact: true }).click()
  await views.getByRole('radio', { name: 'Tasks' }).click()
  await page.getByRole('button', { name: 'Computers', exact: true }).click()
  await page.getByRole('menuitem', { name: 'Pair a phone…', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Pair a phone with This Mac' })
  await dialog.getByRole('button', { name: 'Let phones in' }).click()
  const said = await dialog.getByText(/^althar-pairing1\./).textContent()
  const code = decodePairingCode(`https://althar.ai/pair#${(said ?? '').slice('althar-pairing'.length)}`)
  await Effect.runPromise(Effect.scoped(Effect.flatMap(createDeviceKey, (key) => completeDevicePairing(code, key, 'iPhone'))))
  await expect(dialog.getByText('iPhone is paired')).toBeVisible()
  await dialog.getByRole('button', { name: 'Done' }).click()
  await page.getByRole('textbox', { name: /^Tell .* something/ }).fill(DRAFT)
}

/** All of it, wherever it is opened, with nothing asked again; `tasks` by their titles. */
const historyIsThere = async (app: App, tasks: ReadonlyArray<string>) => {
  const page = app.window
  await page.still()
  const kestrel = page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^kestrel/ })
  await kestrel.click()
  const views = page.getByRole('radiogroup', { name: 'View' })
  await expect(page.getByRole('textbox', { name: /^Tell .* something/ })).toHaveValue(DRAFT)
  await expect(shown(page, /PR #1/).first()).toBeVisible()
  for (const title of tasks) await expect(shown(page, title).first()).toBeVisible()
  await views.getByRole('radio', { name: /^Automations/ }).click()
  await page.getByRole('button', { name: 'Release notes' }).click()
  await expect(page.getByText(/Runs next/)).toBeVisible()
  await projectSettings(page, 'Code and issues')
  await expect(page.getByRole('region', { name: 'GitHub' })).toContainText('Connected as you')
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Computers' }).click()
  const phones = page.getByRole('main').getByRole('region', { name: 'Phones' })
  await expect(phones.getByText('iPhone', { exact: true })).toBeVisible()
  await kestrel.click()
  await views.getByRole('radio', { name: 'Tasks' }).click()
}

test('a whole history kept in a folder elsewhere is there in the native app, and in the Electron one again after', async () => {
  test.skip(appKind() === 'electron', 'the native app takes over from it')
  const home = mkdtempSync(join(tmpdir(), 'althar-moves-'))
  mkdirSync(elsewhere(home))
  const env = {
    ...movingEnv(home),
    ALTHAR_PROFILE: join(elsewhere(home), 'profile'),
    ALTHAR_PHONE_HOST: 'localhost',
    ALTHAR_PHONE_PORT: String(await freePort()),
    // As a desktop's session has it: with none, Chromium keeps nothing at such a path.
    ...(process.platform === 'linux' ? { LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } : {}),
  }
  const repo = repository(home)
  const git = (...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd: repo, env: { ...process.env, ...author } })
  git('remote', 'add', 'origin', 'https://github.test/kestrel/api.git')
  git('push', '-q', join(home, 'api.git'), 'main')
  const first = await launchElectron(home, env, {})
  await closing(first, async () => {
    await fillHistory(first, home)
    await expect.poll(() => written(elsewhere(home), DRAFT)).toBe(true)
  })
  const native = await launchNative(home, env, {})
  await closing(native, async () => {
    await historyIsThere(native, ['Read my planner'])
    await native.window.getByRole('textbox', { name: /^Tell .* something/ }).fill('')
    await startTask(native.window, 'Made in the native app')
    await expect(shown(native.window, 'Made in the native app').first()).toBeVisible()
  })
  const back = await launchElectron(home, env, {})
  await closing(back, () => historyIsThere(back, ['Read my planner', 'Made in the native app']))
})
