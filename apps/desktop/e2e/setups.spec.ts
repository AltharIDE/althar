import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { backToWork, launch, openFirstProject, projectSettings, still } from './support'

/*
 * A repository's setup changed in the project's settings, in a real window
 * (ADR-080): opened from Running's list into the steps of a task's folder,
 * a line added to each where it goes and kept as the person leaves it, still
 * there once the window reads the project afresh, and an edit the runtime
 * refuses said in a line and put back as it was. The screenshots are this
 * change's own evidence (test-results/setups-*.png).
 */

test('changes a repository’s setup in Running: kept, read back, and a refused edit put back', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    await projectSettings(page, 'Running')
    const open = async () => {
      await page
        .getByRole('list', { name: 'Setup and teardown' })
        .getByRole('button', { name: /^kestrel/ })
        .click()
      await expect(page.getByRole('main').getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    }
    await expect(page.getByRole('list', { name: 'Setup and teardown' })).toContainText('Nothing to set up')
    await open()
    const setup = page.getByRole('main')
    const commands = page.getByRole('region', { name: 'Then it runs, in order' })
    const files = page.getByRole('region', { name: 'Copied in from your checkout' })
    await expect(page.getByText('An agent records one as it first sets a task up')).toBeVisible()
    await still(page)
    await setup.screenshot({ path: '../../test-results/setups-empty.png', scale: 'css' })

    // Observe completion without reading the profile database, which the runtime holds exclusively.
    await page.evaluate(() => {
      const state = window as unknown as { setupsKept: number }
      state.setupsKept = 0
      const pending = new Set<string>()
      const watched = new WeakSet<MessagePort>()
      const packets = (value: unknown): Record<string, unknown>[] =>
        Array.isArray(value)
          ? value.flatMap(packets)
          : typeof value === 'object' && value !== null
            ? [value as Record<string, unknown>]
            : []
      // oxlint-disable-next-line typescript/unbound-method -- applied to the port it was called on
      const post = MessagePort.prototype.postMessage
      MessagePort.prototype.postMessage = function (this: MessagePort, ...args: Parameters<MessagePort['postMessage']>) {
        for (const packet of packets(args[0])) {
          if (packet._tag !== 'Request' || packet.tag !== 'SetRepository') continue
          pending.add(String(packet.id))
          if (watched.has(this)) continue
          watched.add(this)
          const answered = (event: MessageEvent<unknown>) => {
            for (const reply of packets(event.data)) {
              if (reply._tag !== 'Exit' || !pending.delete(String(reply.requestId))) continue
              if ((reply.exit as { _tag?: string } | undefined)?._tag === 'Success') state.setupsKept += 1
              if (state.setupsKept === 4) {
                MessagePort.prototype.postMessage = post
                this.removeEventListener('message', answered)
              }
            }
          }
          this.addEventListener('message', answered)
        }
        post.apply(this, args)
      } as MessagePort['postMessage']
    })

    // Each line goes in with Enter, and the field stays open for the next; Escape leaves it.
    await commands.getByRole('button', { name: 'Add a command' }).click()
    const command = commands.getByRole('textbox', { name: 'Add a command' })
    await command.fill('bun install --frozen-lockfile')
    await command.press('Enter')
    await command.fill('bunx playwright install chromium')
    await command.press('Enter')
    await command.press('Escape')
    await files.getByRole('button', { name: 'Add a file' }).click()
    const file = files.getByRole('textbox', { name: 'Add a file' })
    await file.fill('.env')
    await file.press('Enter')
    await file.fill('.env.local')
    await file.press('Enter')
    await file.press('Escape')
    const kept = async () => {
      await expect(commands.locator('code')).toHaveText(['bun install --frozen-lockfile', 'bunx playwright install chromium'])
      await expect(files.locator('code')).toHaveText(['.env', '.env.local'])
    }
    await kept()
    await expect(page.getByText('Yours: an agent asks before it changes it')).toBeVisible()

    // A reload follows every successful reply, rather than just their optimistic values in the window.
    await expect.poll(() => page.evaluate(() => (window as unknown as { setupsKept: number }).setupsKept)).toBe(4)

    // Away to the work and back, then read afresh: the window starts over and asks the runtime.
    await backToWork(page)
    await projectSettings(page, 'Running')
    await expect(page.getByRole('list', { name: 'Setup and teardown' })).toContainText('2 commands · 2 files copied')
    await open()
    await kept()
    await page.reload()
    await projectSettings(page, 'Running')
    await open()
    await kept()
    await still(page)
    await setup.screenshot({ path: '../../test-results/setups-kept.png', scale: 'css' })

    // A file outside the repository is refused, said, and the lines go back to what was kept.
    await files.getByRole('button', { name: 'Add a file' }).click()
    await file.fill('../secrets.env')
    await file.press('Enter')
    await file.press('Escape')
    await expect(page.getByRole('alert')).toBeVisible()
    await expect(files.locator('code')).toHaveText(['.env', '.env.local'])
    await still(page)
    await setup.screenshot({ path: '../../test-results/setups-refused.png', scale: 'css' })
  } finally {
    await electronApp.close()
  }
})
