import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

import { author, repository } from '../tests/repository'
import { connectGitHub, launch, openFirstProject, say, showPanes, startTask, still } from './support'

/*
 * The line up next, in a real window with the fake agent and the fake
 * GitHub: with one agent at a time, held by a task whose lead is working,
 * three reviews of someone else's pull requests, each started from its plan, and a task planned without a review, wait in Up next, not Running. The
 * person drags the task to the front, to the back, and to the front
 * again let go outside the lane, starts a drag they cancel with Escape, and
 * moves the review last in line to the front from its own view; when the running task stops, the line starts
 * in the person's order. Shots: test-results/line-*.png.
 */

const PULLS = ['Retry checkout once', 'Cache the partner list', 'Log refunds by partner']

test('lists reviews and a task waiting for an agent in Up next, and starts them in the order the person puts them', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const repo = repository(projects)
  const git = (...args: Array<string>) =>
    execFileSync('git', args, { cwd: repo, env: { ...process.env, ...author } })
      .toString()
      .trim()
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', remote])
  git('remote', 'add', 'origin', 'https://github.test/kestrel/api.git')
  git('push', '-q', remote, 'main')
  // Someone else's pull requests, each a commit of its own, on the remote as its head.
  const pulls = PULLS.map((title, index) => {
    git('checkout', '-q', '--detach', 'main')
    writeFileSync(join(repo, `change-${index + 1}.ts`), `export const change = ${index + 1}\n`)
    git('add', '.')
    git('commit', '-q', '-m', title)
    const headSha = git('rev-parse', 'HEAD')
    git('push', '-q', remote, `${headSha}:refs/pull/${index + 1}/head`)
    git('checkout', '-q', 'main')
    return { title, author: 'ninemate', headSha }
  })
  const { electronApp, page } = await launch(home, { ALTHAR_FAKE_REMOTE: remote, ALTHAR_FAKE_PULLS: JSON.stringify(pulls) })
  try {
    await electronApp.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.setSize(1440, 900))
    await openFirstProject(electronApp, page, repo)
    await connectGitHub(page)
    // One agent at a time.
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await page.getByRole('button', { name: /^Althar settings/ }).click()
    const settings = page.getByRole('dialog', { name: 'Quick settings' })
    const slider = settings.getByRole('slider', { name: 'Agents at once' })
    await slider.focus()
    await page.keyboard.press('Home')
    await expect(slider).toHaveAttribute('aria-valuenow', '1')
    await page.keyboard.press('Escape')
    await tabs.getByRole('button', { name: /^kestrel/ }).click()

    const conversation = page.getByRole('region', { name: 'Conversation' })
    const cardOf = (title: string) =>
      conversation.locator('[data-rhythm="card"]').filter({ has: page.getByText(title, { exact: true }), visible: true })
    const waiting = /^Waiting · 1 agent busy$/
    const JUMP = 'Try the double jump'
    const reviews = PULLS.map((title, index) => `Review #${index + 1}: ${title}`)

    // A live lead holds the place; wait on each card's own status so a previous review can't satisfy this one's assertion.
    await startTask(page, 'Check checkout', '[lead:wait]')
    await expect(page.getByRole('article', { name: 'Check checkout', exact: true })).toContainText('Running')
    for (const [index, title] of reviews.entries()) {
      await say(page, `Review https://github.test/kestrel/api/pull/${index + 1} [coordinator:review]`)
      // A review starts from a plan of its lead alone: started at once, not after its countdown.
      const card = cardOf(title)
      await card.getByRole('button', { name: 'Start now', exact: true }).click()
      await expect(card.getByText(waiting)).toBeVisible()
    }
    // Planned work waits for a task place; an aside from start_task would start outside this line.
    await startTask(page, JUMP, '[lead:wait]')
    await expect(cardOf(JUMP).getByText(waiting)).toBeVisible()

    await showPanes(page, { conversation: false, board: true })
    const work = page.getByRole('region', { name: 'The project’s work' })
    const next = work.getByRole('region', { name: 'Up next' })
    const running = work.getByRole('region', { name: 'Running' })
    // The stopped holder stays on the board; these assertions follow only the tasks in the queue.
    const rows = next.getByRole('listitem').filter({ hasNotText: 'Check checkout' })
    // Each waits up next, in the order it started, none of them in Running.
    await expect(rows).toHaveCount(4)
    for (const [index, title] of PULLS.entries()) await expect(rows.nth(index)).toContainText(title)
    await expect(rows.nth(3)).toContainText(JUMP)
    await expect(rows.nth(0)).toContainText('Next in line')
    await expect(rows.nth(3)).toContainText('4th in line')
    await expect(running.getByRole('article')).toHaveCount(1)
    await expect(next.getByText('Drag to change the order')).toHaveCount(0)
    await page.mouse.move(1400, 880)
    await still(page)
    await work.screenshot({ path: 'test-results/line-board.png', scale: 'css', animations: 'disabled' })

    // No shot of the line mid-drag: a shot has the window report the pointer as the system has it, which no button holds, and
    // the line takes it for a release it missed or a lost capture, ending the drag Playwright's mouse still holds.
    // The line as it shows, top to bottom: mid-drag the document keeps its order, and the rows move by transforms.
    const inOrder = async (titles: ReadonlyArray<string>) =>
      expect
        .poll(async () => {
          const shown = await rows.evaluateAll((items) =>
            items.map((item) => ({ text: item.textContent ?? '', y: item.getBoundingClientRect().y })),
          )
          return shown.toSorted((a, b) => a.y - b.y).map(({ text }) => titles.find((title) => text.includes(title)) ?? text)
        })
        .toEqual(titles)

    // The person drags the task by its grip to the front: the rows make room, and once let go it says it is next.
    await rows.nth(3).hover()
    const grip = next.getByRole('button', { name: /^Move Try the double jump.* in the line$/ })
    const from = await grip.boundingBox()
    const top = await rows.nth(0).boundingBox()
    if (from === null || top === null) throw new Error('The line isn’t laid out')
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2)
    await page.mouse.down()
    for (let step = 1; step <= 10; step++)
      await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2 - ((from.y - top.y + 10) * step) / 10)
    await inOrder([JUMP, ...PULLS])
    await page.mouse.up()
    await expect(rows.nth(0)).toContainText(JUMP)
    await expect(rows.nth(0)).toContainText('Next in line')
    await expect(next.getByRole('button', { name: 'Back to oldest first' })).toBeVisible()
    await expect(rows.nth(1)).toContainText(PULLS[0] ?? '')
    await expect(rows.nth(1)).toContainText('2nd in line')
    await page.mouse.move(1400, 880)
    await still(page)
    await next.screenshot({ path: 'test-results/line-dropped.png', scale: 'css', animations: 'disabled' })

    // Presses a row's grip, to drag it from there.
    const grab = async (title: string) => {
      await expect(next.locator('ol[class*="sorting"]')).toHaveCount(0)
      await still(page)
      await rows.filter({ hasText: title }).hover()
      const handle = next.getByRole('button', { name: new RegExp(`^Move ${title}.* in the line$`) })
      await handle.hover()
      const box = await handle.boundingBox()
      if (box === null) throw new Error(`${title} has no grip`)
      await page.mouse.down()
      return { x: box.x + box.width / 2, y: box.y + box.height / 2 }
    }
    const glide = async (from: { x: number; y: number }, to: { x: number; y: number }) => {
      for (let step = 1; step <= 10; step++)
        await page.mouse.move(from.x + ((to.x - from.x) * step) / 10, from.y + ((to.y - from.y) * step) / 10)
    }
    // Down across the whole line: it goes to the back. The line shows an order put until the runtime's list says it, then the
    // runtime's (NextLine's tests show it does); that the runtime keeps the order put shows at the end, as the line starts in it.
    const bottom = await rows.nth(3).boundingBox()
    if (bottom === null) throw new Error('The line isn’t laid out')
    const down = await grab(JUMP)
    await glide(down, { x: down.x, y: bottom.y + bottom.height - 4 })
    await inOrder([...reviews, JUMP])
    await page.mouse.up()
    await expect(rows.nth(3)).toContainText(JUMP)
    await expect(rows.nth(3)).toContainText('4th in line')
    // The persisted default order removes the divider and shifts the rows before the next drag can measure them.
    await expect(next.getByRole('button', { name: 'Back to oldest first' })).toHaveCount(0)

    // Up again, let go outside the lane, above it at the window's edge: it goes where the row showed it, the front.
    const up = await grab(JUMP)
    const above = await rows.nth(0).boundingBox()
    if (above === null) throw new Error('The line has no first row')
    // Start the vertical drag inside the lane so it takes the pointer before leaving the lane.
    await glide(up, { x: up.x, y: above.y + 8 })
    await inOrder([JUMP, ...reviews])
    await page.mouse.move(4, above.y - 30)
    await inOrder([JUMP, ...reviews])
    await page.mouse.up()
    await expect(rows.nth(0)).toContainText(JUMP)
    await expect(next.getByRole('button', { name: 'Back to oldest first' })).toBeVisible()
    await inOrder([JUMP, ...reviews])

    // Escape mid-drag puts the row back; the release after it, and hovering the grips later, move nothing.
    const cancelled = await grab(reviews[2] ?? '')
    const first = await rows.nth(0).boundingBox()
    if (first === null) throw new Error('The line isn’t laid out')
    await glide(cancelled, { x: cancelled.x, y: first.y + 4 })
    await inOrder([reviews[2] ?? '', JUMP, reviews[0] ?? '', reviews[1] ?? ''])
    await page.keyboard.press('Escape')
    await expect(next.locator('ol[class*="sorting"]')).toHaveCount(0)
    await inOrder([JUMP, ...reviews])
    await page.mouse.up()
    await glide({ x: cancelled.x, y: first.y + 4 }, { x: cancelled.x, y: cancelled.y })
    await glide({ x: cancelled.x, y: cancelled.y }, { x: cancelled.x, y: first.y + 4 })
    await inOrder([JUMP, ...reviews])
    await expect(page.getByRole('region', { name: 'Up next' })).toBeVisible()

    // The last review, 4th in line, goes to the front from its own view.
    await rows
      .nth(3)
      .getByRole('button', { name: `Review #3: ${PULLS[2] ?? ''}`, exact: true })
      .click()
    await page.getByRole('button', { name: /^Waiting for a place/ }).click()
    const behind = page.getByRole('dialog', { name: 'Behind this task' })
    const front = behind.getByRole('button', { name: 'Move to the front of the line' })
    await expect(front).toBeVisible()
    await still(page)
    await behind.screenshot({ path: 'test-results/line-task.png', scale: 'css', animations: 'disabled' })
    await front.click()
    await expect(front).toHaveCount(0)
    // First in the line before the place frees, or what was first starts in it.
    await expect(page.getByRole('button', { name: 'Waiting for a place, First in Up next' })).toBeVisible()

    // The place frees: the line starts in the person's order, the review they put first, which reads in a turn and so is
    // theirs in Needs you once it has, then the task, which keeps the place; the two older reviews wait on, oldest first.
    await page.keyboard.press('Escape')
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    await showPanes(page, { conversation: false, board: true })
    await running.getByRole('button', { name: 'Check checkout', exact: true }).click()
    await page.getByRole('button', { name: 'More for this task' }).click()
    await page.getByRole('menuitem', { name: /Stop the task/ }).click()
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    await showPanes(page, { conversation: false, board: true })
    const needs = work.getByRole('region', { name: /^Needs you/ })
    await expect(needs.getByRole('button', { name: `Review #3: ${PULLS[2] ?? ''}`, exact: true })).toBeVisible()
    await expect(running.getByRole('button', { name: /^Try the double jump/ })).toBeVisible()
    await expect(next.getByText('Check checkout', { exact: true })).toBeVisible()
    await expect(rows).toHaveCount(2)
    await expect(rows.nth(0)).toContainText(PULLS[0] ?? '')
    await expect(rows.nth(0)).toContainText('Next in line')
    await expect(rows.nth(1)).toContainText(PULLS[1] ?? '')
    await page.mouse.move(1400, 880)
    await still(page)
    await work.screenshot({ path: 'test-results/line-started.png', scale: 'css', animations: 'disabled' })
  } finally {
    await electronApp.close()
  }
})
