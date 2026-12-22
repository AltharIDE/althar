import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, shown, startTask, toConversation } from './driver/flows'

/*
 * Files and folders added to a message, in a real window with the fake
 * agents (ADR-064): picked with Add files, dropped, or copied in the file
 * manager and pasted; shown as chips with their sizes before they go, sent
 * with what the person says, copied where the agent reads, and opened by the
 * agent from the link in its prompt (the fake opens each by its path, as an
 * agent does with its own tools, and says its first line or a folder's
 * files: `saw files: …`). The coordinator's composer takes them as a task's
 * does.
 */

const composer = (page: Win) => page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })

/** Drops files on disk on a part of the window, as from the Finder. */
const drop = async (page: Win, target: Loc, paths: ReadonlyArray<string>) => {
  const letGo = await target.dragFiles(paths)
  await expect(page.getByText('Drop to add to your message')).toBeVisible()
  await letGo()
  await expect(page.getByText('Drop to add to your message')).toHaveCount(0)
}

test('sends a PDF, a log and a folder to the coordinator and to a lead, which open them from where Althar copied them', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  // The person's own files, outside every folder an agent reads.
  const downloads = join(home, 'Downloads')
  mkdirSync(join(downloads, 'fixtures'), { recursive: true })
  writeFileSync(join(downloads, 'refund-spec.pdf'), '%PDF-1.4 Refunds share the partner budget.\n')
  writeFileSync(join(downloads, 'checkout-errors.log'), 'error: payment call timed out after 30 s\nretrying once\n')
  writeFileSync(join(downloads, 'fixtures', 'card-declined.json'), '{"status":402}')
  writeFileSync(join(downloads, 'fixtures', 'timeout.json'), '{"status":504}')
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    // The coordinator: a PDF picked with Add files, which its sandboxed reader opens from its own folder.
    await composer(page).click()
    await page.getByRole('button', { name: 'Add files' }).pickFiles([join(downloads, 'refund-spec.pdf')])
    // The chip's own name, beside the "Reading refund-spec.pdf" line: exact, or both match.
    await expect(page.getByRole('list', { name: '1 attachment to send' }).getByText('refund-spec.pdf', { exact: true })).toBeVisible()
    await startTask(page, 'Fix the refunds layout')
    await expect(
      shown(page, /saw files: refund-spec\.pdf \(linked, application\/pdf, 43 B\): %PDF-1\.4 Refunds share/).first(),
    ).toBeVisible()
    await expect(page.getByRole('list', { name: /to send/ })).toHaveCount(0)

    // The task's lead: a log dropped, and a folder copied in the file manager and pasted.
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await expect(page.getByText(/Checkout retries once when the payment call fails/).first()).toBeVisible()
    await drop(page, composer(page), [join(downloads, 'checkout-errors.log')])
    await app.pasteFile(composer(page), join(downloads, 'fixtures'))
    const tray = page.getByRole('list', { name: '2 attachments to send' })
    await expect(tray.getByText('checkout-errors.log')).toBeVisible()
    await expect(tray.getByText('2 files · 28 B')).toBeVisible()
    await composer(page).fill('Why does checkout fail? The log and the fixtures it ran on.')
    await page.screenshot({ path: 'test-results/files-tray.png' })
    await composer(page).press('Enter')
    // What the lead was sent: a link to each copy, which it opened.
    await expect(
      page.getByText(/saw files: checkout-errors\.log \(linked, text\/plain, 55 B\): error: payment call timed out/),
    ).toBeVisible()
    await expect(page.getByText(/fixtures \(linked folder\): card-declined\.json, timeout\.json/)).toBeVisible()
    const sent = page.getByRole('article', { name: 'You' }).filter({ hasText: 'Why does checkout fail?' }).filter({ visible: true })
    await expect(sent.getByText('checkout-errors.log')).toBeVisible()
    await expect(sent.getByText('2 files · 28 B')).toBeVisible()
    await sent.scrollIntoViewIfNeeded()
    await page.still()
    await page.screenshot({ path: 'test-results/files-sent.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
