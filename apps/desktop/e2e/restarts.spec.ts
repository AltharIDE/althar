import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, expect, launch, type Win } from './driver/driver'
import { openFirstProject, shown, startTask } from './driver/flows'

/*
 * A step Althar stopped while it ran, through the app's own quit and its own
 * start of a runtime that died (main.ts): quitting and opening Althar again
 * carries the step on by itself, however soon; the runtime killed twice while
 * the step runs pauses it, with a card that says so and offers only what
 * fits. The lead is the scripted fake, which works until it is stopped
 * (`[lead:wait]`). The running app keeps its store locked, so the store is
 * read only once it has quit. The screenshots are this change's own evidence
 * (test-results/restarts-*.png).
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

/**
 * The thread says the step was carried on this many times: a line for each, or, with nothing said between two, one line that
 * opens to a row for each.
 */
const expectCarriedOn = (page: Win, times: number) =>
  expect
    .poll(async () => {
      const folds = page.getByRole('button', { name: CARRIED_ON, exact: true })
      for (const fold of await folds.all()) if ((await fold.getAttribute('aria-expanded')) === 'false') await fold.click()
      return (await shown(page, CARRIED_ON).count()) - (await folds.count())
    })
    .toBe(times)

/** Opens the task in a window whose app was opened again. */
const openTask = async (page: Win) => {
  await page.getByRole('navigation', { name: 'Projects' }).getByText('kestrel').click()
  // The project's tab shows where the person was: the task, or its work with a way into it.
  const open = shown(page, /Open task/).first()
  const carried = shown(page, CARRIED_ON).first()
  await expect(open.or(carried)).toBeVisible()
  if (await open.isVisible()) await open.click()
}

/** Starts a task whose lead works until stopped, and opens it. */
const working = async (app: App, home: string) => {
  const page = app.window
  await openFirstProject(app, repository(home))
  await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  await startTask(page, 'Keep the session alive', '[lead:wait]')
  await page.getByRole('button', { name: /Open task/ }).click()
  // Open once its own header is drawn, from what the runtime read: the card it was opened from says Implementing too, and
  // stays in view until the task's view replaces it, which a runtime suspended before that read would never let it do.
  await expect(page.getByRole('heading', { name: 'Keep the session alive', level: 1 })).toBeVisible()
  await expect(shown(page, 'Implementing', { exact: true }).first()).toBeVisible()
}

test('Quitting and opening Althar again twice in a row carries the step on each time, asking nothing', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const first = await launch(home)
  try {
    await working(first, home)
  } finally {
    await first.close()
  }
  for (const times of [1, 2]) {
    const app = await launch(home)
    const page = app.window
    try {
      await expect(page.getByRole('textbox', { name: 'Ask anything' })).toBeVisible()
      await expect(page.getByRole('region', { name: 'Needs you' })).toHaveCount(0)
      await openTask(page)
      await expectCarriedOn(page, times)
      await expect(shown(page, CRASHED)).toHaveCount(0)
    } finally {
      await app.close()
    }
    expect(restarts(home)).toEqual({ unended: 0, carried: times, calls: [] })
  }
})

test('A runtime killed twice while the step runs pauses it, offering only what fits; one an earlier version paused carries on at the next launch', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const first = await launch(home)
  try {
    const page = first.window
    await working(first, home)
    // Killed once: the app starts the runtime again, and it carries the step on.
    await first.crashRuntime()
    await expect(shown(page, CARRIED_ON)).toBeVisible()
    // Killed again soon after: it waits on the person.
    await first.crashRuntime()
    await expect(shown(page, CRASHED).first()).toBeVisible()
    // Its ways out, each once: those that fit, and no other that a stuck step can have.
    for (const name of [/^Start .+ again$/, 'Continue with another model', 'Abandon this step', 'Report this'])
      await expect(page.getByRole('button', { name, exact: true })).toHaveCount(1)
    await expect(page.getByRole('button', { name: /^(Try again|Sign in|Fix it)/ })).toHaveCount(0)
    await page.still()
    await page.screenshot({ path: 'test-results/restarts-crashed.png' })
  } finally {
    await first.close()
  }
  expect(restarts(home)).toMatchObject({ carried: 1, calls: [{ kind: 'stuck', state: 'open', why: 'restarted' }] })

  // An earlier version paused it the same way, though it couldn't tell crashes from quits: the next launch carries it on.
  inStore(home, (store) => store.exec("UPDATE thread_items SET content = json_remove(content, '$.crashed') WHERE kind = 'notice'"))
  const app = await launch(home)
  const page = app.window
  try {
    await expect(page.getByRole('textbox', { name: 'Ask anything' })).toBeVisible()
    await expect(page.getByRole('region', { name: 'Needs you' })).toHaveCount(0)
    await openTask(page)
    await expectCarriedOn(page, 2)
    await expect(shown(page, CRASHED)).toHaveCount(0)
  } finally {
    await app.close()
  }
  expect(restarts(home)).toEqual({ unended: 0, carried: 2, calls: [{ kind: 'stuck', state: 'withdrawn', why: 'restarted' }] })
})
