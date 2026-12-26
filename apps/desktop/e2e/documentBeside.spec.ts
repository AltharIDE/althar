import { appendFileSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * What a task's thread shows of what is outside it, in a real window with the fake agent: a document beside the
 * conversation, with the pictures it names, the files it links to opened over it and what the task changed in it marked;
 * and a task its lead started, as a chip that says how it stands and opens it.
 */

const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='

test('draws a document beside the thread with its pictures, links and changes, and a task its lead started as it stands', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await page.setSize(1440, 900)
    await startTask(page, 'Write up the refunds')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    const { path } = store.prepare('SELECT path FROM folders LIMIT 1').get() as { path: string }
    store.close()
    mkdirSync(join(path, 'docs'))
    writeFileSync(join(path, 'docs', 'plan.png'), Buffer.from(PICTURE, 'base64'))
    writeFileSync(join(path, 'docs', 'notes.md'), '# Notes\n\nPartners were asked.\n')
    writeFileSync(join(path, 'docs', 'guide.md'), '# Refund guide\n\n![The plan](plan.png)\n\nWho was asked is in [the notes](notes.md).\n')
    appendFileSync(join(path, 'README.md'), '\nRefunds share the partner budget.\n')
    await say(page, 'points at docs/guide.md; README.md')

    const open = async (name: string) => {
      await page.getByRole('article', { name, exact: true }).getByRole('button', { name: 'Read in the panel' }).focus()
      await page.keyboard.press('Enter')
      const panel = page.getByRole('complementary', { name })
      await expect(panel).toBeVisible()
      return panel
    }

    // Its picture is beside it, and what it links to opens over it, with the way back.
    const guide = await open('guide.md')
    await expect(guide.getByRole('heading', { name: 'Refund guide' })).toBeVisible()
    await expect(guide.getByRole('img', { name: 'The plan' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/document-beside.png' })
    await guide.getByRole('button', { name: 'the notes' }).click()
    const notes = page.getByRole('complementary', { name: 'notes.md' })
    await expect(notes.getByText('Partners were asked.')).toBeVisible()
    await notes.getByRole('button', { name: 'Back' }).click()
    await expect(guide.getByRole('heading', { name: 'Refund guide' })).toBeVisible()
    // On from the link they went by, not from the head of the document.
    await expect(guide.getByRole('button', { name: 'the notes' })).toBeFocused()
    await guide.getByRole('button', { name: /Close the panel/ }).click()

    // What the task changed in one it had, marked as it opens.
    const readme = await open('README.md')
    await expect(readme.getByRole('radio', { name: 'Changes' })).toBeChecked()
    const gained = readme.getByRole('group', { name: 'Added', exact: true })
    await expect(gained.getByText('Refunds share the partner budget.')).toBeVisible()
    await expect(gained.getByRole('heading', { name: 'kestrel' })).toHaveCount(0)
    await expect(readme.getByRole('heading', { name: 'kestrel' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/document-changes.png' })
    await readme.getByRole('button', { name: /Close the panel/ }).click()

    // A task its lead started, by its name and how it stands on the board, which opens it.
    const lead = JSON.stringify({ title: 'Try the retry', description: 'Try it. [lead:wait]', lead: { model: 'large' } })
    await say(page, `[lead:call start_task ${lead}]`)
    // It counts down first, a second at a time, where it was started and among the parts of the task over it.
    const counting = page.getByRole('button', { name: /Try the retry.*Starts in \d+s/ }).last()
    await expect(counting).toBeVisible()
    const left = async () => Number(/Starts in (\d+)s/.exec((await counting.textContent()) ?? '')?.[1] ?? Number.NaN)
    const from = await left()
    await expect.poll(async () => from - (await left()), { intervals: [100] }).toBeGreaterThan(0)
    expect(from - (await left())).toBeLessThan(4)
    const started = page.getByRole('button', { name: /Working.*Try the retry/ }).last()
    await expect(started).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/started-task.png' })
    await started.click()
    await expect(page.getByRole('heading', { name: 'Try the retry', level: 1 })).toBeVisible()
  } finally {
    await app.close()
  }
})

/** A grey bitmap `width` by `height`, which takes three bytes a pixel, whatever is in it. */
const bitmap = (width: number, height: number) => {
  const row = Math.ceil((width * 3) / 4) * 4
  const bytes = Buffer.alloc(54 + row * height, 0x80)
  bytes.fill(0, 0, 54)
  bytes.write('BM')
  bytes.writeUInt32LE(bytes.length, 2)
  bytes.writeUInt32LE(54, 10)
  bytes.writeUInt32LE(40, 14)
  bytes.writeInt32LE(width, 18)
  bytes.writeInt32LE(height, 22)
  bytes.writeUInt16LE(1, 26)
  bytes.writeUInt16LE(24, 28)
  return bytes
}

test('draws a picture of 68 MB beside the thread, as any other', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await page.setSize(1440, 900)
    await startTask(page, 'Draw the wall')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    const { path } = store.prepare('SELECT path FROM folders LIMIT 1').get() as { path: string }
    store.close()
    writeFileSync(join(path, 'wall.bmp'), bitmap(5120, 4430))
    await say(page, 'Is `wall.bmp` the one you drew?')
    await page.getByRole('button', { name: 'Open wall.bmp' }).last().click()
    const panel = page.getByRole('complementary', { name: 'wall.bmp' })
    await expect(panel.getByRole('img', { name: 'wall.bmp' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/large-picture.png' })
  } finally {
    await app.close()
  }
})
