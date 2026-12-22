import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, expect, launch, type Win } from './driver/driver'
import { openFirstProject, shown, startTask } from './driver/flows'

/*
 * The computer sleeps while a step runs: its runtime, suspended with it, keeps the task through the wake, and a clean quit
 * after it carries the step on at the next launch (restarts.spec.ts has the other ways a step is stopped). On Electron's own
 * driver, as the sleep is told through its power monitor.
 */

/** The line carrying a step on, as the store keeps it, and as the thread says it in its quiet line. */
const CARRIED = 'Carried on after Althar restarted.'
const CARRIED_ON = 'Carried on after a restart'
const CRASHED = 'Althar stopped unexpectedly twice while this step ran.'

/** Runs `read` on the store in `workspace`, once the app has quit. */
const inStore = <A>(home: string, read: (store: DatabaseSync) => A): A => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  try {
    return read(store)
  } finally {
    store.close()
  }
}

/** What the store in `workspace` says of the restarts: the launches with no end recorded, the lines carrying the step on, and the calls on the person. */
const restarts = (home: string) =>
  inStore(home, (store) => ({
    unended: store.prepare('SELECT count(*) AS n FROM runtime_instances WHERE ended_at IS NULL').get()?.n,
    carried: store
      .prepare(`SELECT count(*) AS n FROM thread_items WHERE kind = 'notice' AND json_extract(content, '$.title') = ?`)
      .get(CARRIED)?.n,
    calls: store.prepare(`SELECT kind, state, json_extract(payload, '$.why') AS why FROM attention_requests WHERE kind = 'stuck'`).all(),
  }))

/** Quits as the person does, and waits for the app to go. */
const quit = async (app: App) => {
  await app.quit()
  await app.exited()
}

/**
 * The thread says the step was carried on this many times: a line for each, or, with nothing said between two, one line that
 * opens to a row for each.
 */
const expectCarriedOn = (window: Win, times: number) =>
  expect(async () => {
    const folds = window.getByRole('button', { name: CARRIED_ON, exact: true })
    for (const fold of await folds.all()) if ((await fold.getAttribute('aria-expanded')) === 'false') await fold.click()
    expect((await shown(window, CARRIED_ON).count()) - (await folds.count())).toBe(times)
  }).toPass()

/** Opens the task in a window whose app was opened again. */
const openTask = async (window: Win) => {
  await window.getByRole('navigation', { name: 'Projects' }).getByText('kestrel').click()
  // The project's tab shows where the person was: the task, or its work with a way into it.
  const open = shown(window, /Open task/).first()
  const carried = shown(window, CARRIED_ON).first()
  await expect(open.or(carried)).toBeVisible()
  if (await open.isVisible()) await open.click()
}

/** Starts a task whose lead works until stopped, and opens it. */
const working = async (app: App, home: string) => {
  await openFirstProject(app, repository(home))
  await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  await startTask(app.window, 'Keep the session alive', '[lead:wait]')
  await app.window.getByRole('button', { name: /Open task/ }).click()
  // Open once its own header is drawn, from what the runtime read: the card it was opened from says Implementing too, and
  // stays in view until the task's view replaces it, which a runtime suspended before that read would never let it do.
  await expect(app.window.getByRole('heading', { name: 'Keep the session alive', level: 1 })).toBeVisible()
  await expect(shown(app.window, 'Implementing', { exact: true }).first()).toBeVisible()
}

test('a suspended runtime keeps its task through wake and a later clean restart', async () => {
  test.skip(process.platform === 'win32', 'SIGSTOP and SIGCONT model process suspension on Unix')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const first = await launch(home)
  let paused: number | undefined
  try {
    await working(first, home)
    const pid = await first.runtimePid()
    expect(pid).toBeDefined()
    if (pid === undefined) throw new Error('The runtime must be running before suspension.')
    paused = pid
    process.kill(pid, 'SIGSTOP')
    await expect.poll(() => execFileSync('ps', ['-o', 'stat=', '-p', String(pid)], { encoding: 'utf8' }).trim()).toMatch(/T/)
    await first.power('suspend')
    // Main remains responsive while the runtime cannot process a turn. Waking resumes the same process and task.
    await expect(shown(first.window, 'Implementing', { exact: true }).first()).toBeVisible()
    await first.power('resume')
    process.kill(pid, 'SIGCONT')
    paused = undefined
    await expect.poll(() => first.runtimePid()).toBe(pid)
    await expect(shown(first.window, CARRIED_ON)).toHaveCount(0)
    await expect(shown(first.window, 'Implementing', { exact: true }).first()).toBeVisible()
  } finally {
    if (paused !== undefined) process.kill(paused, 'SIGCONT')
    await quit(first)
  }
  expect(restarts(home)).toEqual({ unended: 0, carried: 0, calls: [] })
  const again = await launch(home)
  try {
    await openTask(again.window)
    await expectCarriedOn(again.window, 1)
    await expect(shown(again.window, CRASHED)).toHaveCount(0)
  } finally {
    await quit(again)
  }
  expect(restarts(home)).toEqual({ unended: 0, carried: 1, calls: [] })
})
