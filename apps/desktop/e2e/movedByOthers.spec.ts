import { execFileSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { apiClient, openLocalConnection } from '@althar/transport-node'
import { test } from '@playwright/test'
import { Effect } from 'effect'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { connectGitHub, openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * The task on show is moved by someone else while nothing else moves: another client renames it, stops it as it waits for
 * something outside Althar, and abandons and reopens it, and its change's check passes on the code host. Nobody presses,
 * points at or reads the window as each happens, so nothing but the change itself has it drawn again: what shows says it at
 * once, with no part left as it was.
 */

type Api = Effect.Success<ReturnType<typeof apiClient>>['api']

/** Another client of the workspace, as the command line is one. */
const other = <A, E>(home: string, does: (api: Api) => Effect.Effect<A, E>) =>
  Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* apiClient(yield* openLocalConnection(join(home, 'profile')))
        return yield* does(api)
      }),
    ),
  )

const commandId = () => `cmd_${randomUUID().replaceAll('-', '')}` as const

/** The one task of the one project. */
const theTask = (home: string) =>
  other(home, (api) =>
    Effect.gen(function* () {
      const [project] = (yield* api.ListProjects()).projects
      if (project === undefined) throw new Error('No project')
      const [task] = (yield* api.ListTasks({ projectId: project.id })).tasks
      if (task === undefined) throw new Error('No task')
      return task.id
    }),
  )

/** What the workspace last read of the pull request, from its store: the window isn't read for it. */
const checksKept = (home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    return JSON.stringify(
      store
        .prepare(`SELECT snapshot FROM external_links`)
        .all()
        .map((row) => JSON.parse(String(row.snapshot)) as unknown),
    )
  } finally {
    store.close()
  }
}

/** Still, with nothing on it that turns, and the pointer on nothing. */
const leftAlone = async (page: Win) => {
  await page.emulate({ reducedMotion: 'reduce' })
  await page.mouse.move(700, 895)
  await page.still()
}

test('a task on show says at once what another client does to it: its title, its state and what it waits for', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    await startTask(page, 'Watch the deployment', '[lead:wait-for-external]')
    await page.getByRole('button', { name: /Open task/ }).click()
    const header = page.getByRole('banner', { name: 'Watch the deployment' })
    await expect(header.getByText('Waiting', { exact: true })).toBeVisible()
    const taskId = await theTask(home)
    await leftAlone(page)

    expect(
      await page.staleAfter(() => other(home, (api) => api.RenameTask({ commandId: commandId(), taskId, title: 'Watch the release' }))),
    ).toBeNull()
    const renamed = page.getByRole('banner', { name: 'Watch the release' })
    await expect(page.getByRole('heading', { name: /Watch the release/, level: 1 })).toBeVisible()
    await expect(renamed.getByText('Waiting', { exact: true })).toBeVisible()

    expect(await page.staleAfter(() => other(home, (api) => api.StopTask({ commandId: commandId(), taskId })))).toBeNull()
    await expect(renamed.getByText('Stopped', { exact: true })).toBeVisible()
    await expect(renamed.getByText('Waiting', { exact: true })).toHaveCount(0)

    expect(await page.staleAfter(() => other(home, (api) => api.AbandonTask({ commandId: commandId(), taskId })))).toBeNull()
    await expect(renamed.getByText('Abandoned', { exact: true })).toBeVisible()
    await expect(renamed.getByText('Stopped', { exact: true })).toHaveCount(0)

    expect(await page.staleAfter(() => other(home, (api) => api.ReopenTask({ commandId: commandId(), taskId })))).toBeNull()
    await expect(renamed.getByText('Abandoned', { exact: true })).toHaveCount(0)
  } finally {
    await app.close()
  }
})

test('the outputs on show say that a check passed on the code host as it does', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const remote = join(home, 'api.git')
  const passes = join(home, 'checks-pass')
  execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  execFileSync('git', ['push', '-q', remote, 'main'], { cwd: repo })
  const app = await launch(home, {
    ALTHAR_FAKE_REMOTE: remote,
    ALTHAR_FAKE_CHECKS: JSON.stringify([{ name: 'test', state: 'running' }]),
    ALTHAR_FAKE_CHECKS_PASS: passes,
    ALTHAR_FAKE_RULES: JSON.stringify({ requiredChecks: ['test'], needs: [] }),
  })
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await connectGitHub(page)
    await say(page, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
    await page.getByRole('button', { name: 'Start now' }).click()
    await expect(page.getByText('PR #1')).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    const header = page.getByRole('banner', { name: 'Add a retry' })
    await expect(page.getByText('0 of 1 required checks passed')).toBeVisible()
    await expect(header.getByText('Checks running')).toBeVisible()
    await leftAlone(page)
    await page.screenshot({ path: 'test-results/moved-by-others-running.png' })
    expect(
      await page.staleAfter(async () => {
        writeFileSync(passes, '')
        await expect.poll(() => checksKept(home)).toMatch(/"state":"passed"/)
      }),
    ).toBeNull()
    await expect(page.getByText(/^The required check passed/)).toBeVisible()
    await expect(header.getByText('Ready to accept')).toBeVisible()
    await expect(page.getByText('0 of 1 required checks passed')).toHaveCount(0)
    await expect(header.getByText('Checks running')).toHaveCount(0)
    await page.screenshot({ path: 'test-results/moved-by-others-passed.png' })
  } finally {
    await app.close()
  }
})
