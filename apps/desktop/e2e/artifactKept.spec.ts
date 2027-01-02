import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, shown, startTask, toConversation } from './driver/flows'

/*
 * What a person keeps of a whole version of an artifact (ADR-104), from its own page's head: each kind downloaded as the
 * formats it offers, to where the system's dialog said, and asked to be saved to the project's repository.
 */

test('a whole version of each kind of artifact downloads as what its menu says, and one asked to be saved says how it went', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const into = mkdtempSync(join(tmpdir(), 'althar-kept-'))
  const app = await launch(home)
  const { window: page } = app
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(projects))
    await startTask(page, 'Redesign sign-in')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Draw the sign-in directions. [lead:canvas]')
    await expect(shown(page, /^canvas_publish: Published sign-in-page v1/)).toBeVisible()
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    await page.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name: 'Artifacts' }).click()
    await app.saveInto(into)

    const open = async (name: string) => {
      await page
        .getByRole('list', { name: 'The project’s artifacts' })
        .getByRole('button', { name: new RegExp(`^${name}`) })
        .click()
      await expect(page.getByRole('button', { name: 'Back to Artifacts' })).toBeVisible()
    }
    const back = () => page.getByRole('button', { name: 'Back to Artifacts' }).click()
    /** Downloads the version shown as a format of its menu, and gives the file it made. */
    const download = async (format: RegExp) => {
      const had = readdirSync(into)
      await page.getByRole('button', { name: 'Download', exact: true }).click()
      await page.getByRole('menu', { name: 'Download' }).getByRole('menuitem', { name: format }).click()
      const made = () => readdirSync(into).filter((one) => !had.includes(one))
      await expect.poll(made).toHaveLength(1)
      await expect(page.getByRole('button', { name: 'Download', exact: true })).toBeVisible()
      const [name] = made()
      return { name: name!, bytes: readFileSync(join(into, name!)) }
    }

    await open('Sign-in, three directions')
    const document = await download(/Markdown/)
    expect(document.name).toMatch(/\.md$/)
    expect(document.bytes.toString()).toContain('Three directions for the sign-in page.')
    await back()

    await open('Checkout funnel')
    expect((await download(/SVG/)).bytes.toString()).toContain('Checkout, this week')
    expect((await download(/PNG/)).bytes.subarray(1, 4).toString()).toBe('PNG')
    await back()

    await open('Sign-in page')
    expect((await download(/PNG/)).bytes.subarray(1, 4).toString()).toBe('PNG')
    expect((await download(/PDF/)).bytes.subarray(0, 4).toString()).toBe('%PDF')
    // A page with what it is made of, as a folder of its own in the one chosen.
    const had = readdirSync(into)
    await app.chooseFolder(into)
    await page.getByRole('button', { name: 'Download', exact: true }).click()
    await page
      .getByRole('menu', { name: 'Download' })
      .getByRole('menuitem', { name: /Its files/ })
      .click()
    const made = () => readdirSync(into).filter((one) => !had.includes(one))
    await expect.poll(made).toHaveLength(1)
    await expect.poll(() => readdirSync(join(into, made()[0]!)).length).toBeGreaterThan(1)
    expect(readdirSync(join(into, made()[0]!))).toContain('index.html')

    await page.getByRole('button', { name: 'Save to repo' }).click()
    const save = page.getByRole('dialog', { name: 'Save to repo' })
    await expect(save.getByText('Althar’s pick: a new design folder in kestrel')).toBeVisible()
    await save.getByRole('button', { name: 'Save to kestrel' }).click()
    // The project keeps its artifacts by a pull request of their own, and has no code host to open one on: it says so.
    await expect(page.getByRole('button', { name: 'Saving failed' })).toBeVisible()
  } finally {
    await app.close()
    rmSync(into, { recursive: true, force: true })
  }
})
