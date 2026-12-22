import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, planTask, toConversation } from './driver/flows'
import { labEnv, onLineOf, shootLab as shoot } from './driver/workerLab'

/*
 * Adding a worker to this computer from Settings › Computers, against a real Linux machine reached over SSH: a lab, not CI.
 * It runs only where ALTHAR_WORKER_LAB names a folder holding the lab: `sshtools` (OpenSSH wrappers for the lab's key,
 * known hosts and an SSH alias, `build-box`), `release.pub` (the key the lab's release is signed with), and in
 * ALTHAR_WORKER_LAB_MANIFEST the address of its manifest. The machine starts fresh: root over SSH, no Althar on it.
 * Each state is kept in test-results/worker-lab, a folder for each app, light and dark. Where ALTHAR_WORKER_LAB_AGENTS names a command, it runs
 * once the worker is added, in place of a person signing its agents in with an account of their own (the lab puts a
 * test agent there); then a task runs on the worker.
 */

const lab = process.env.ALTHAR_WORKER_LAB

test.skip(lab === undefined, 'A lab with a Linux machine over SSH: ALTHAR_WORKER_LAB')

test('adds a fresh Linux machine as a worker over SSH, picks its project and signs its agent in', async () => {
  test.setTimeout(40 * 60_000)
  mkdirSync(`test-results/worker-lab/${appKind()}`, { recursive: true })
  const home = mkdtempSync(join(tmpdir(), 'althar-lab-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home, {
    ...labEnv(lab!, process.env.ALTHAR_WORKER_LAB_MANIFEST ?? ''),
    ...(process.env.ALTHAR_WORKER_LAB_REAL === '1' ? { ALTHAR_FAKE_AGENTS: '0' } : {}),
  })
  const page = app.window
  const main = page.getByRole('main')
  try {
    await page.setSize(1180, 800)
    await openFirstProject(app, repository(projects))
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Computers' }).click()
    await expect(main.getByRole('heading', { name: 'Computers', level: 1 })).toBeVisible()

    // Add a worker: its SSH address, as for a workspace.
    await main.getByRole('button', { name: /^Add a worker/ }).click()
    const dialog = page.getByRole('dialog', { name: /^Add a worker to / })
    await dialog.getByLabel('SSH address').fill('build-box')
    await shoot(page, '1-address', dialog)
    await dialog.getByRole('button', { name: 'Add worker' }).click()

    // First time on it: its key, to trust.
    await expect(dialog.getByText('Is this build-box’s key?')).toBeVisible({ timeout: 60_000 })
    await shoot(page, '2-trust', dialog)
    await dialog.getByRole('button', { name: 'Trust and go on' }).click()

    // Installing, from the signed release.
    await expect(dialog.getByText(/Downloading|Sending from this computer/)).toBeVisible({ timeout: 120_000 })
    await shoot(page, '3-installing', dialog)

    // Started and connected: the dialog gives way to its sheet.
    await expect(dialog).toHaveCount(0, { timeout: 15 * 60_000 })
    await expect(main.getByRole('heading', { name: 'build-box' })).toBeVisible()
    await expect(main.getByText('Pick the projects it works on')).toBeVisible()
    await shoot(page, '4-added')

    // Its project, picked here.
    await main.getByRole('checkbox').first().click()
    await expect(main.getByText('Pick the projects it works on')).toHaveCount(0)

    // Codex signs in with a one-time code from its provider, said here: entered on another device, it signs the worker in.
    const agent = (name: string) => main.getByText(name, { exact: true }).first()
    const signedIn = async (name: string, timeout: number) => {
      await onLineOf(agent(name), main.getByText('Signed in', { exact: true }), { timeout })
    }
    await (await onLineOf(agent('Codex'), main.getByRole('button', { name: /^Sign in/ }))).click()
    const code = main.getByText(/^[A-Z0-9]{4}-[A-Z0-9]{4,5}$/).first()
    await expect(code).toBeVisible({ timeout: 120_000 })
    writeFileSync('test-results/worker-lab/code.txt', `${await code.textContent()}\n`)
    await shoot(page, '5-signing-in')
    const agents = process.env.ALTHAR_WORKER_LAB_AGENTS
    if (agents === undefined) {
      await signedIn('Codex', 15 * 60_000)
      return
    }
    await main.getByRole('button', { name: 'Cancel' }).click()
    execFileSync(agents, { stdio: 'inherit' })
    await signedIn('Codex', 120_000)
    await signedIn('Claude Code', 30_000)
    await shoot(page, '6-ready')

    // A task on it: planned, set to run on build-box, started; its lead answers from the worker.
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await tabs.getByRole('button', { name: 'Close Settings' }).click()
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await planTask(page, 'Say hello from the worker')
    // Held, so where it runs can be chosen before it starts.
    await page.getByRole('button', { name: 'Hold', exact: true }).last().click({ timeout: 120_000 })
    await page
      .getByRole('button', { name: /^Runs on: / })
      .last()
      .click()
    await page.getByRole('menuitemradio', { name: /build-box/ }).click()
    await expect(page.getByRole('button', { name: 'Runs on: build-box' }).last()).toBeVisible()
    await shoot(page, '7-runs-on')
    await page
      .getByRole('button', { name: /^Start( now)?$/ })
      .last()
      .click()
    // Its card, then its thread: the lead's answer comes from the worker.
    const task = page.getByRole('article', { name: 'Say hello from the worker' }).last()
    await task.getByRole('button', { name: /Open task/ }).click({ timeout: 120_000 })
    await toConversation(page)
    await expect(
      page
        .getByText(/Hello from build-box/)
        .filter({ visible: true })
        .first(),
    ).toBeVisible({ timeout: 5 * 60_000 })
    await shoot(page, '8-ran-on-worker')

    // A machine without SSH from here: a one-time code, and the line its person runs there.
    const withCode = process.env.ALTHAR_WORKER_LAB_CODE
    if (withCode === undefined) return
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Computers' }).click()
    const back = main.getByRole('button', { name: 'Computers', exact: true })
    if ((await back.count()) > 0) await back.click()
    await main.getByRole('button', { name: 'Add a worker', exact: true }).click()
    const codeDialog = page.getByRole('dialog', { name: /^Add a worker to / })
    await codeDialog.getByRole('radio', { name: 'With a code' }).click()
    const line = codeDialog.getByText(/althar-worker\.sh \| ALTHAR_RELEASE_BASE=\S+ sh -s -- join/)
    await expect(line).toBeVisible({ timeout: 60_000 })
    await shoot(page, '9-with-a-code', codeDialog)
    // Copied, as the person takes it there: the line is longer than what shows of it.
    await codeDialog.getByRole('button', { name: 'Copy', exact: true }).click()
    await expect.poll(() => app.clipboardText()).toMatch(/ join '\S+'$/)
    execFileSync(withCode, [await app.clipboardText()], { stdio: 'inherit', timeout: 10 * 60_000 })
    // Connected, the dialog gives way to its sheet, as one added over SSH does; back from it, both are listed.
    await expect(codeDialog).toHaveCount(0, { timeout: 120_000 })
    await expect(main.getByRole('heading', { name: 'laptop-box' })).toBeVisible()
    await main.getByRole('button', { name: 'Computers', exact: true }).click()
    await expect(main.getByRole('button', { name: /^laptop-box/ })).toBeVisible({ timeout: 120_000 })
    await expect(main.getByRole('button', { name: /^laptop-box/ })).toContainText(/Takes \d+ tasks? at/)
    await shoot(page, '10-two-workers')
  } finally {
    await app.close()
  }
})
