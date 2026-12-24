import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { htmlCopied } from './driver/clipboard'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * What is copied of a conversation, as another program takes it: its words plain, and as HTML beside them, so a table
 * pasted in a mail is a table. Read from the system's own clipboard, by a program of the system's.
 */

/** A page's elements by name, as far as they say what the words are: how each app has them look is its own. */
const elements = (html: string) =>
  [...html.matchAll(/<(\/?)([a-z][a-z0-9]*)[^>]*>/g)]
    .filter(([, , name]) => ['table', 'thead', 'tbody', 'tr', 'th', 'td'].includes(name!))
    .map(([, end, name]) => `${end}${name}`)
    .join(' ')

const ROW = (cell: string) => `tr ${cell} /${cell} ${cell} /${cell} /tr`

test('a table copied from what an agent said is a table where it is pasted', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await startTask(page, 'Check the refunds page')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await expect(page.getByText(/Checkout retries once when the payment call fails/).first()).toBeVisible()
    await say(page, 'hands-back')
    const table = page.getByRole('table').filter({ hasText: 'Endpoint' }).first()
    // Its turn over: what it says after the table scrolls the thread on, and the table from under the pointer.
    await expect(table).toBeAttached()
    await expect(page.getByRole('button', { name: 'Interrupt the lead', exact: true })).toHaveCount(0)
    // What it says above the table, so the whole of the table shows under it.
    await page.getByText('Here is what I found.').first().scrollIntoViewIfNeeded()
    await expect(table).toBeVisible()
    await page.still()

    // From its first word to past its last, as a person drags over it.
    const [from, to] = await Promise.all([
      table.getByRole('columnheader', { name: 'Endpoint' }).boundingBox(),
      table.getByRole('cell', { name: 'shared' }).boundingBox(),
    ])
    if (from === null || to === null) throw new Error('The table has no cells')
    await page.mouse.move(from.x + 1, from.y + from.height / 2)
    await page.mouse.down()
    await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2)
    await page.mouse.move(to.x + to.width - 1, to.y + to.height / 2)
    await page.mouse.up()
    await page.keyboard.press('ControlOrMeta+c')
    await expect.poll(() => app.clipboardText()).toContain('charges')
    await expect.poll(htmlCopied).toContain('<table')
    const html = htmlCopied()
    expect(elements(html)).toBe(`table thead ${ROW('th')} /thead tbody ${ROW('td')} ${ROW('td')} /tbody /table`)
    for (const word of ['Endpoint', 'Budget', 'charges', '600', 'refunds', 'shared']) expect(html).toContain(word)
  } finally {
    await app.close()
  }
})
