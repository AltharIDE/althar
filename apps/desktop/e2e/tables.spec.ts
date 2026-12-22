import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * The tables an agent points at, in a real window with the fake agent (`points at`): a card of a file's first rows and how
 * many more there are, and the panel beside the thread, its rows read on as the person scrolls and its source as written; a
 * file longer than a page of rows, counted to its end; and one that doesn't read as a table, which opens to its source.
 */

const ROWS = 450

test('shows a table on its card and in the panel, reads on as it is scrolled, and says what is no table', async () => {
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
    const made: Record<string, string> = {
      'partners.csv': 'partner,refunds\nGlobex,12\nInitech,7\n',
      'ledger.csv': ['day,amount', ...Array.from({ length: ROWS }, (_, at) => `Day ${at + 1},${at * 3}`), ''].join('\n'),
      'torn.csv': 'partner,note\nGlobex,"never closed\nInitech,fine\n',
    }
    for (const [name, words] of Object.entries(made)) writeFileSync(join(path, name), words)
    await say(page, `points at ${Object.keys(made).join('; ')}`)

    const card = (name: string) => page.getByRole('article', { name, exact: true })
    const panel = (name: string) => page.getByRole('complementary', { name })
    const open = async (name: string) => {
      await card(name).getByRole('button', { name: 'Read in the panel' }).focus()
      await page.keyboard.press('Enter')
      await expect(panel(name)).toBeVisible()
      return panel(name)
    }

    // A small one, whole on its card.
    await expect(card('partners.csv').getByRole('columnheader', { name: 'refunds' })).toBeVisible()
    await expect(card('partners.csv').getByText('Initech')).toBeVisible()
    // A long one's first rows, and how many more there are once they are counted.
    await expect(card('ledger.csv').getByText('Day 5', { exact: true })).toBeVisible()
    await expect(card('ledger.csv').getByText('Day 6', { exact: true })).toHaveCount(0)
    await expect(card('ledger.csv').getByText(`${ROWS - 5} more rows`)).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/tables-cards.png' })

    const partners = await open('partners.csv')
    await expect(partners.getByText('Globex')).toBeVisible()
    await expect(partners.getByText('2 rows')).toBeVisible()
    // As written, only once it is asked for.
    await partners.getByRole('radio', { name: 'Source' }).click()
    await expect(partners.getByText('Initech,7')).toBeVisible()
    await partners.getByRole('radio', { name: 'Table' }).click()
    await expect(partners.getByRole('columnheader', { name: 'partner' })).toBeVisible()
    await partners.getByRole('button', { name: /Close the panel/ }).click()
    await expect(partners).toHaveCount(0)

    // Read on, a page at a time, as its end nears.
    const ledger = await open('ledger.csv')
    await expect(ledger.getByText(`${ROWS} rows`)).toBeVisible()
    const last = ledger.getByText(`Day ${ROWS}`, { exact: true })
    await expect(last).toHaveCount(0)
    await ledger.getByText('Day 3', { exact: true }).hover()
    await expect
      .poll(async () => {
        await page.mouse.wheel(0, 4_000)
        await page.still()
        return last.count()
      })
      .toBe(1)
    await expect(last).toBeVisible()
    await page.screenshot({ path: 'test-results/tables-panel.png' })
    await ledger.getByRole('button', { name: /Close the panel/ }).click()

    // No table: its card says so, and it opens to its source.
    await expect(card('torn.csv').getByText(/table/)).toBeVisible()
    const torn = await open('torn.csv')
    await expect(torn.getByText('Initech,fine')).toBeVisible()
    await expect(torn.getByRole('radio', { name: 'Table' })).toHaveCount(0)
  } finally {
    await app.close()
  }
})
