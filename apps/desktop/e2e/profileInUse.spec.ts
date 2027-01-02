import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { expect, launch } from './driver/driver'
import { pastTheTour } from './driver/flows'

/*
 * A profile another runtime has open (DEV-115): the CLI, or another Althar.
 * The window says so and that Althar can open again once that one closes; the
 * runtime isn't restarted, no crash report is sent and no error dialog
 * shows; Try again opens the profile once it is free. A second launch of the
 * app brings the first forward and ends, while an Althar on a profile of its
 * own runs beside it.
 */

/**
 * How many times the main process has started the runtime, seen it exit, and heard from it that the profile is held,
 * from the app's log (which keeps every launch's).
 */
const runtimeLines = (home: string) => {
  const log = readFileSync(join(home, 'profile', 'logs', 'main.log'), 'utf8')
  const count = (line: string) => log.split(line).length - 1
  return {
    started: count('Runtime started'),
    exited: count('Runtime exited'),
    held: count('Profile is open in another Althar'),
  }
}

test('a profile another runtime has open is said, not crashed over, and Try again opens it once it is free', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-held-'))

  // A profile made by an earlier run, then held as the CLI holds it: exclusive, from its first statement until it closes.
  const before = await launch(home)
  await pastTheTour(before.window)
  await expect(before.window.getByText('Claude Code').first()).toBeVisible()
  await before.close()
  const earlier = runtimeLines(home)
  const other = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  other.exec('PRAGMA locking_mode = EXCLUSIVE')
  other.exec('BEGIN IMMEDIATE')
  other.exec('COMMIT')

  const app = await launch(home)
  const { window } = app
  let held = true
  try {
    await expect(window.getByRole('heading', { name: 'Althar is open somewhere else', level: 1 })).toBeVisible()
    await expect(window.getByRole('alert')).toContainText('Another copy of Althar is using this profile.')
    await expect(window.getByRole('alert')).toContainText('Close it, then try again.')
    await window.screenshot({ path: 'test-results/profile-in-use.png' })

    // Main makes none of the restarts it would have: the runtime started once, found the profile held, and hasn't exited.
    await expect.poll(() => runtimeLines(home).held).toBe(earlier.held + 1)
    expect(runtimeLines(home)).toEqual({ started: earlier.started + 1, exited: earlier.exited, held: earlier.held + 1 })
    await expect(window.getByRole('heading', { name: 'Althar is open somewhere else', level: 1 })).toBeVisible()

    // Still held: trying again says the same.
    await window.getByRole('button', { name: 'Try again' }).click()
    // The old runtime's exit and the new one's start are logged as each happens, in either order.
    await expect.poll(() => runtimeLines(home).exited).toBe(earlier.exited + 1)
    await expect.poll(() => runtimeLines(home).started).toBe(earlier.started + 2)
    // The new runtime has found it held, so letting go of it now can't let that one open it before Try again.
    await expect.poll(() => runtimeLines(home).held).toBe(earlier.held + 2)
    // Nothing else started or stopped meanwhile: the first runtime waited for Try again, and nothing restarted it.
    expect(runtimeLines(home)).toEqual({ started: earlier.started + 2, exited: earlier.exited + 1, held: earlier.held + 2 })
    await expect(window.getByRole('heading', { name: 'Althar is open somewhere else', level: 1 })).toBeVisible()

    // Closed, it opens.
    other.close()
    held = false
    await window.getByRole('button', { name: 'Try again' }).click()
    await pastTheTour(window)
    await expect(window.getByText('Claude Code').first()).toBeVisible()
  } finally {
    if (held) other.close()
    await app.close()
  }
})

test('a second launch on the same profile brings the first forward and ends, while another profile opens beside it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-twice-'))
  const app = await launch(home)
  const { window } = app
  try {
    await pastTheTour(window)
    await expect(window.getByText('Claude Code').first()).toBeVisible()
    await app.putAway()

    // The app as a person starts it again: on the same profile and window folder, it asks the first to come forward and exits.
    expect(await app.launchAgain()).toBe(0)
    await expect.poll(() => app.inFront()).toBe(true)
    // It never started a runtime of its own: the first still has the one it began with.
    expect(runtimeLines(home).started).toBe(1)

    // Another profile is another Althar: both are open together.
    const otherWorkspace = mkdtempSync(join(tmpdir(), 'althar-beside-'))
    const beside = await launch(otherWorkspace)
    try {
      await pastTheTour(beside.window)
      await expect(beside.window.getByText('Claude Code').first()).toBeVisible()
      await pastTheTour(window)
      await expect(window.getByText('Claude Code').first()).toBeVisible()
      // Two processes, neither having handed itself to the other.
      expect([app.running(), beside.running()]).toEqual([true, true])
    } finally {
      await beside.close()
    }
  } finally {
    await app.close()
  }
})
