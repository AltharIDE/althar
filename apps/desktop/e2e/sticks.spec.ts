import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { author, repository } from '../tests/repository'
import { expect, launch, type Loc } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * What stays in sight as what it is in scrolls: the numbers of a file's lines as they go sideways, a table's head in its
 * panel, and beside a task's outputs what it changed.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, ...author } }).trim()

const write = (root: string, path: string, text: string) => {
  mkdirSync(dirname(join(root, path)), { recursive: true })
  writeFileSync(join(root, path), text)
}

/** Lines far wider than any panel. */
const wide = (from: number, lines: number, word: string) =>
  Array.from({ length: lines }, (_, at) => `// ${word}${from + at}: ${'refund '.repeat(60)}\n`).join('')

const place = async (one: Loc) => {
  const box = await one.boundingBox()
  if (box === null) throw new Error('It isn’t drawn.')
  return { x: Math.round(box.x), y: Math.round(box.y) }
}

test('a file’s numbers and a table’s head stay as what is beside or under them scrolls', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  write(repo, 'src/wide.ts', wide(1, 40, 'limit'))
  git(repo, 'add', '.')
  git(repo, 'commit', '-q', '-m', 'Limits')
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await startTask(page, 'Write up the refunds')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    const { path } = store.prepare('SELECT path FROM folders LIMIT 1').get() as { path: string }
    store.close()
    write(path, 'ledger.csv', ['day,amount', ...Array.from({ length: 200 }, (_, at) => `Day ${at + 1},${at * 3}`), ''].join('\n'))

    await say(page, 'Is it `src/wide.ts:3`?')
    await page.getByRole('button', { name: 'Open src/wide.ts:3' }).last().click()
    const code = page.getByRole('complementary', { name: 'wide.ts' })
    const [number, words] = [code.getByText('5', { exact: true }), code.getByText(/limit5:/)]
    await expect(words).toBeVisible()
    await page.still()
    const [numberWas, wordsWere] = [await place(number), await place(words)]
    await page.mouse.move(numberWas.x + 200, numberWas.y + 5)
    await page.mouse.wheel(60, 0)
    await expect.poll(async () => (await place(words)).x).toBeLessThan(wordsWere.x)
    await page.still()
    expect(await place(number)).toEqual(numberWas)
    await page.screenshot({ path: 'test-results/sticks-code.png' })
    await page.keyboard.press('Escape')

    await say(page, 'points at ledger.csv')
    await page.getByRole('article', { name: 'ledger.csv', exact: true }).getByRole('button', { name: 'Read in the panel' }).focus()
    await page.keyboard.press('Enter')
    const table = page.getByRole('complementary', { name: 'ledger.csv' })
    const head = table.getByRole('columnheader', { name: 'day' })
    const row = table.getByText('Day 9', { exact: true })
    await expect(row).toBeVisible()
    await page.still()
    const [headWas, rowWas] = [await place(head), await place(row)]
    await row.hover()
    await page.mouse.wheel(0, 100)
    await expect.poll(async () => (await place(row)).y).toBeLessThan(rowWas.y)
    await page.still()
    expect(await place(head)).toEqual(headWas)
    await page.screenshot({ path: 'test-results/sticks-table.png' })
  } finally {
    await app.close()
  }
})

test('a comment under a wide line stays as the diff goes sideways', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  write(repo, 'src/wide.ts', wide(1, 6, 'limit'))
  git(repo, 'add', '.')
  git(repo, 'commit', '-q', '-m', 'Limits')
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 700)
    await openFirstProject(app, repo)
    await startTask(page, 'Widen the limits', '[lead:finish]')
    const worktree = git(repo, 'worktree', 'list', '--porcelain')
      .split('\n\n')
      .find((one) => /branch refs\/heads\/althar\/widen/.test(one))
      ?.split('\n')[0]
      ?.slice('worktree '.length)
    if (worktree === undefined) throw new Error('No worktree for the task')
    write(worktree, 'src/wide.ts', wide(1, 6, 'limit') + wide(1, 60, 'wider'))
    git(worktree, 'add', '.')
    git(worktree, 'commit', '-q', '-m', 'Widen')
    await page
      .getByRole('button', { name: /Open task/ })
      .last()
      .click()
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    await page.getByRole('button', { name: 'Open the diff of src/wide.ts' }).click()
    const diff = page.getByRole('group', { name: 'src/wide.ts' })
    await expect(diff).toBeVisible()
    await diff
      .getByRole('button', { name: /^Comment on line / })
      .nth(4)
      .click()
    const note = page.getByRole('textbox', { name: /^Comment on/ })
    await expect(note).toBeVisible()
    const words = diff.getByText(/wider1:/).first()
    await page.still()
    const [noteWas, wordsWere] = [await place(note), await place(words)]
    await page.mouse.move(wordsWere.x + 200, wordsWere.y + 5)
    await page.mouse.wheel(200, 0)
    await expect.poll(async () => (await place(words)).x).toBeLessThan(wordsWere.x - 100)
    await page.still()
    // By the pane's edge, which its margin gives way to: no further than the 20px that is.
    expect(noteWas.x - (await place(note)).x).toBeLessThan(21)
    await page.screenshot({ path: 'test-results/sticks-note.png' })
  } finally {
    await app.close()
  }
})

test('what a task changed stays beside its outputs as they scroll', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 600)
    await openFirstProject(app, repository(home))
    await startTask(page, 'Widen the limits', '[lead:finish] [lead:evidence] [lead:edit]')
    await page
      .getByRole('button', { name: /Open task/ })
      .last()
      .click()
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    const changed = page.getByRole('button', { name: 'Open the diff of change.txt' })
    const said = page.getByText(/Checkout retries once/).first()
    await expect(changed).toBeVisible()
    await page.still()
    const [changedWas, saidWas] = [await place(changed), await place(said)]
    await page.mouse.move(saidWas.x + 20, saidWas.y + 5)
    await page.mouse.wheel(0, 60)
    await expect.poll(async () => (await place(said)).y).toBeLessThan(saidWas.y)
    await page.still()
    await page.screenshot({ path: 'test-results/sticks-outputs.png' })
    // Up by what the page has over them, 8px, and no further.
    expect(changedWas.y - (await place(changed)).y).toBeLessThan(12)
  } finally {
    await app.close()
  }
})
