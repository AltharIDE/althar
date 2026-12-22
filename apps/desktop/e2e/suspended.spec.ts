import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { type ElectronApplication, expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, shown, startTask } from './support'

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
const quit = async (electronApp: ElectronApplication) => {
  const exited = new Promise<void>((resolve) => electronApp.process().once('exit', () => resolve()))
  await electronApp.evaluate(({ app }) => app.quit())
  await exited
}

/** The runtime's process, as Electron lists it. */
const runtimePid = (electronApp: ElectronApplication) =>
  electronApp.evaluate(
    ({ app }) => app.getAppMetrics().find((metric) => metric.type === 'Utility' && metric.name === 'Althar runtime')?.pid,
  )

/**
 * The thread says the step was carried on this many times: a line for each, or, with nothing said between two, one line that
 * opens to a row for each.
 */
const expectCarriedOn = (page: Page, times: number) =>
  expect(async () => {
    const folds = page.getByRole('button', { name: CARRIED_ON, exact: true })
    for (const fold of await folds.all()) if ((await fold.getAttribute('aria-expanded')) === 'false') await fold.click()
    expect((await shown(page, CARRIED_ON).count()) - (await folds.count())).toBe(times)
  }).toPass()

/** Opens the task in a window whose app was opened again. */
const openTask = async (page: Page) => {
  await page.getByRole('navigation', { name: 'Projects' }).getByText('kestrel').click()
  // The project's tab shows where the person was: the task, or its work with a way into it.
  const open = shown(page, /Open task/).first()
  const carried = shown(page, CARRIED_ON).first()
  await expect(open.or(carried)).toBeVisible()
  if (await open.isVisible()) await open.click()
}

/** Starts a task whose lead works until stopped, and opens it. */
const working = async (electronApp: ElectronApplication, page: Page, home: string) => {
  await openFirstProject(electronApp, page, repository(home))
  await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  await startTask(page, 'Keep the session alive', '[lead:wait]')
  await page.getByRole('button', { name: /Open task/ }).click()
  // Open once its own header is drawn, from what the runtime read: the card it was opened from says Implementing too, and
  // stays in view until the task's view replaces it, which a runtime suspended before that read would never let it do.
  await expect(page.getByRole('heading', { name: 'Keep the session alive', level: 1 })).toBeVisible()
  await expect(shown(page, 'Implementing', { exact: true }).first()).toBeVisible()
}

test('a suspended runtime keeps its task through wake and a later clean restart', async () => {
  test.skip(process.platform === 'win32', 'SIGSTOP and SIGCONT model process suspension on Unix')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const first = await launch(home)
  let paused: number | undefined
  try {
    await working(first.electronApp, first.page, home)
    const pid = await runtimePid(first.electronApp)
    expect(pid).toBeDefined()
    if (pid === undefined) throw new Error('The runtime must be running before suspension.')
    paused = pid
    process.kill(pid, 'SIGSTOP')
    await expect.poll(() => execFileSync('ps', ['-o', 'stat=', '-p', String(pid)], { encoding: 'utf8' }).trim()).toMatch(/T/)
    await first.electronApp.evaluate(({ powerMonitor }) => powerMonitor.emit('suspend'))
    // Main remains responsive while the runtime cannot process a turn. Waking resumes the same process and task.
    await expect(shown(first.page, 'Implementing', { exact: true }).first()).toBeVisible()
    await first.electronApp.evaluate(({ powerMonitor }) => powerMonitor.emit('resume'))
    process.kill(pid, 'SIGCONT')
    paused = undefined
    await expect.poll(() => runtimePid(first.electronApp)).toBe(pid)
    await expect(shown(first.page, CARRIED_ON)).toHaveCount(0)
    await expect(shown(first.page, 'Implementing', { exact: true }).first()).toBeVisible()
  } finally {
    if (paused !== undefined) process.kill(paused, 'SIGCONT')
    await quit(first.electronApp)
  }
  expect(restarts(home)).toEqual({ unended: 0, carried: 0, calls: [] })
  const again = await launch(home)
  try {
    await openTask(again.page)
    await expectCarriedOn(again.page, 1)
    await expect(shown(again.page, CRASHED)).toHaveCount(0)
  } finally {
    await quit(again.electronApp)
  }
  expect(restarts(home)).toEqual({ unended: 0, carried: 1, calls: [] })
})
