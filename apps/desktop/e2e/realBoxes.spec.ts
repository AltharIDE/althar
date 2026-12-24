import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, appKind, expect, launch } from './driver/driver'
import { callOffBox, chooseInBox, pictureScreen, systemBox } from './driver/fileManager'
import { openFirstProject, openMadeProject, toFirstProject, workingLead } from './driver/flows'

/*
 * The system's own boxes over the app, opened by what a person presses and answered by the keys of the screen: its picker for a
 * folder and for files, and its question before Althar quits. Every other spec has the driver answer in their place, so an app that
 * ended as it asked for one went unseen. Linux's picker is the desktop portal's (filePortal.spec.ts).
 */

test.skip(
  process.platform === 'linux' || appKind() === 'electron' || process.env.ALTHAR_E2E_FOREGROUND === undefined,
  'takes the screen’s keys on Windows or a Mac, where no one is at it',
)

/** Presses what opens a box, and waits for it: the press itself may be heard only once the box is gone. */
const opens = async (app: App, press: () => Promise<void>, picture: string) => {
  const pressed = press()
  await expect.poll(() => systemBox(app)).not.toBe('')
  pictureScreen(`test-results/real-box-${picture}.png`)
  return async () => {
    await expect.poll(() => systemBox(app)).toBe('')
    await pressed
  }
}

test('the system’s picker opens for a folder and for files, does nothing when it is called off, and gives what is chosen', async () => {
  const home = realpathSync.native(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
  // Windows' picker opens on the person's Desktop, and puts a box over itself where they have none.
  for (const folder of ['Projects', 'Desktop', 'Documents']) mkdirSync(join(home, folder))
  const checkout = repository(join(home, 'Projects'))
  const log = join(home, 'refunds.log')
  writeFileSync(log, 'error: refund timed out after 30 s\n')
  const app = await launch(home)
  const page = app.window
  try {
    await toFirstProject(page)
    const folder = page.getByRole('button', { name: /Choose a folder/ })
    let gone = await opens(app, () => folder.click(), 'folder')
    callOffBox(app)
    await gone()
    await expect(folder).toBeVisible()
    await expect(page.getByText('The file picker couldn’t be opened.')).toHaveCount(0)

    gone = await opens(app, () => folder.click(), 'folder-again')
    chooseInBox(app, checkout)
    pictureScreen('test-results/real-box-folder-chosen.png')
    await gone()
    const found = page.getByRole('list', { name: 'Repositories for the project' }).getByRole('checkbox', { checked: true })
    await expect(found.first()).toBeVisible()
    await page.getByRole('button', { name: /Make the project/ }).click()
    await openMadeProject(page)

    const files = page.getByRole('button', { name: 'Add files' })
    const added = page.getByRole('list', { name: '1 attachment to send' })
    gone = await opens(app, () => files.click(), 'files')
    callOffBox(app)
    await gone()
    await expect(added).toHaveCount(0)
    gone = await opens(app, () => files.click(), 'files-again')
    chooseInBox(app, log)
    pictureScreen('test-results/real-box-files-chosen.png')
    await gone()
    await expect(added.getByText('refunds.log', { exact: true })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('the system’s own box asks before Althar quits with a lead at work, and called off leaves it at work', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, { ALTHAR_QUIT_WITHOUT_ASKING: '0', ALTHAR_SYSTEM_BOXES: '1' })
  try {
    await openFirstProject(app, repository(home))
    await workingLead(app.window, home)
    const gone = await opens(app, () => app.quit(), 'quit')
    callOffBox(app)
    await gone()
    await expect(app.window.getByText('Running', { exact: true }).first()).toBeVisible()
  } finally {
    // It would ask again: ended without its say.
    await app.close().catch(() => undefined)
  }
})
