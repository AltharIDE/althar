import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * An aside whose lead starts to change the repository is work, and leaves for
 * the board by itself: its card is there, the coordinator's conversation is
 * back in its place, which says so, and its pill is gone. (How it flies there is
 * flight.rs' and Asides.tsx'.)
 */

test('an aside that starts changing files leaves for the board, and the coordinator’s conversation comes back', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1280, 800)
    await openFirstProject(app, repository(projects, 'kestrel'))
    await page.getByRole('button', { name: 'New aside' }).click()
    const composer = page.getByRole('textbox', { name: /^Ask on the side/ })
    await composer.fill('Why is checkout slow?')
    await composer.press('Enter')
    await expect(page.getByRole('button', { name: 'Make it a task' })).toBeVisible()
    const pill = page.getByRole('tab', { name: 'Why is checkout slow?' })
    await expect(pill).toBeVisible()

    const reply = page.getByRole('textbox', { name: 'Reply', exact: true })
    await reply.fill('Then fix it. [lead:write]')
    await reply.press('Enter')

    await expect(page.getByText('1 needs you')).toBeVisible()
    const waits = page.getByRole('region', { name: 'Needs you' })
    await expect(waits.getByRole('button', { name: 'Why is checkout slow?' })).toBeVisible()
    await expect(page.getByText('An aside became a task:')).toBeVisible()
    await expect(page.getByRole('textbox', { name: 'Tell the coordinator something' })).toBeVisible()
    await expect(pill).toHaveCount(0)
  } finally {
    await app.close()
  }
})
