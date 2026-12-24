import { spawnSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { appKind, expect, launch } from './driver/driver'
import { toFirstProject } from './driver/flows'

/*
 * The system's own file picker, opened for the app by the desktop's portal, with nothing in its place: every other spec answers
 * for it. xdg-desktop-portal reads who asks from `/proc`, and refuses one it can't read, which an app that hid itself from
 * other processes was. It needs xdg-desktop-portal and its GTK half on a session bus of its own, which know the display, so CI
 * runs it apart (native-specs.yml) with ALTHAR_E2E_PORTAL=1. Run as root it proves nothing unless root's right to read any process
 * is taken away first (`setpriv --bounding-set=-sys_ptrace --inh-caps=-sys_ptrace`).
 */

test.skip(process.env.ALTHAR_E2E_PORTAL !== '1' || appKind() !== 'native', 'needs a desktop portal of its own, which Electron doesn’t ask')

/** The portal's own windows on the display. */
const pickers = (): ReadonlyArray<string> => {
  const found = spawnSync('xdotool', ['search', '--onlyvisible', '--class', 'xdg-desktop-portal-gtk'], { encoding: 'utf8' })
  if (found.error !== undefined) throw found.error
  return found.stdout.split('\n').filter((line) => line !== '')
}

test('the desktop’s portal opens its file picker for Althar', async () => {
  const app = await launch(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
  try {
    await toFirstProject(app.window)
    await app.window.getByRole('button', { name: /Choose a folder/ }).click()
    await expect.poll(() => pickers().length).toBe(1)
    // Called off, it is only called off: nothing failed.
    spawnSync('xdotool', ['key', '--window', pickers()[0]!, 'Escape'])
    await expect.poll(() => pickers().length).toBe(0)
    await expect(app.window.getByText('The file picker couldn’t be opened.')).toHaveCount(0)
    await expect(app.window.getByRole('button', { name: /Choose a folder/ })).toBeVisible()
  } finally {
    await app.close()
  }
})
