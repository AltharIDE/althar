import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { asAnApp, film, isInFront, pressMark, pressNotice, pressOnScreen } from './driver/besideApp'
import { type App, appKind, expect, launch } from './driver/driver'
import { launchElectron } from './driver/electron'
import { callOffBox, onScreen, openFolder, systemBox } from './driver/fileManager'
import { openFirstProject, startTask, toFirstProject } from './driver/flows'

/*
 * What Althar shows outside its windows, on the system itself: a notification of a finished task, pressed where Windows or a Mac
 * shows it, and its mark in the tray or the menu bar. Every other spec catches the one and has no tray for the other. And its
 * launch as the screen shows it, up to a press by the screen's own pointer. A real Linux
 * desktop's are realDesktop.spec.ts's.
 */

test.skip(
  process.platform === 'linux' || appKind() === 'electron' || process.env.ALTHAR_E2E_FOREGROUND === undefined,
  'takes the screen of Windows or a Mac, where no one is at it',
)

const madeHome = () => {
  const home = realpathSync.native(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
  // Windows' picker opens on the person's Desktop, and puts a box over itself where they have none.
  for (const folder of ['Desktop', 'Documents']) mkdirSync(join(home, folder))
  return home
}

/** Another app in front: whoever is told of a task is in one, and Althar's mark is in a Mac's menu bar only then. */
const toAnotherApp = async (app: App, home: string) => {
  const folder = join(home, 'Refund notes')
  mkdirSync(folder)
  writeFileSync(join(folder, 'refunds.log'), 'error: refund timed out after 30 s\n')
  await pressOnScreen(openFolder(app, folder, 'refunds.log').empty)
  await expect.poll(() => isInFront(app)).toBe(false)
}

test('the system shows a finished task, and a press on it brings Althar to that task', async () => {
  const home = madeHome()
  const build = await asAnApp()
  const app = await launch(home, {}, build === undefined ? {} : { build })
  const { window } = app
  try {
    await openFirstProject(app, repository(home))
    await toAnotherApp(app, home)
    const title = 'Add a retry to the checkout call'
    const pressed = pressNotice(title, 'test-results/real-edge-notice.png')
    await Promise.all([startTask(window, title), pressed])
    await expect.poll(() => isInFront(app)).toBe(true)
    await expect(window.getByRole('heading', { name: title, level: 1 })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('Althar’s mark is in the system’s tray, and a press on it opens its sheet and closes it', async () => {
  const home = madeHome()
  const app = await launch(home, { ALTHAR_FAKE_TRAY: '' })
  try {
    await openFirstProject(app, repository(home))
    await toAnotherApp(app, home)
    expect(await app.sheetMade()).toBe(false)
    await pressMark(app, 'test-results/real-edge-mark.png')
    await expect.poll(() => app.sheetMade()).toBe(true)
    await pressMark(app, 'test-results/real-edge-mark-again.png')
    await expect.poll(() => app.sheetMade()).toBe(false)
  } finally {
    await app.close()
  }
})

test('Electron’s Althar launches on the screen, filmed for the native one to be seen beside', async () => {
  const filmed = film('test-results/real-launch-electron', 30)
  const app = await launchElectron(madeHome(), {}, {})
  try {
    await filmed
    await app.window.still()
  } finally {
    await app.close()
  }
})

test('Althar launches on the screen, and its first button takes the screen’s own pointer', async () => {
  const filmed = film('test-results/real-launch', 30)
  const app = await launch(madeHome(), { ALTHAR_LAUNCH: 'play' })
  const { window } = app
  try {
    await filmed
    await toFirstProject(window)
    const choose = window.getByRole('button', { name: /Choose a folder/ })
    await window.still()
    const at = await choose.boundingBox()
    if (at === null) throw new Error('The button is nowhere')
    await pressOnScreen(onScreen(app, [at.x + at.width / 2, at.y + at.height / 2]))
    await expect.poll(() => systemBox(app)).not.toBe('')
    callOffBox(app)
    await expect.poll(() => systemBox(app)).toBe('')
    await expect(choose).toBeVisible()
  } finally {
    await app.close()
  }
})
