import { randomUUID } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, shown, startTask, toConversation } from './driver/flows'
import { type LongThread, longThread } from './driver/longThread'

/*
 * Scrolling back through a long thread, with the runtime's own paging: 200
 * exchanges (400 turns) more in both the coordinator's thread and a task's, written to
 * the store while the app is closed. Scrolling towards the top brings each
 * earlier page in by itself, the turn on show stays where it was, and the
 * thread ends at its beginning with no divider above it, drawing only what
 * is near the view however much it has read. A sweep up through the whole
 * thread measures its frames, for the change's report.
 * The screenshots are this change's evidence (test-results/history-*.png).
 */

/** Exchanges between the person and an agent: two items each, so four pages of them. */
const TURNS = 200

/** How each turn starts, as `seed` writes them. */
const TURN = /^(Question|History turn) \d+$/

/** The items a thread reads at once, as the renderer asks for them (`PAGE` in @althar/contracts). */
const PAGE = 100

const hex = () => randomUUID().replaceAll('-', '')

/** Replies of a few lengths, so pages differ in height as real ones do. */
const reply = (i: number) =>
  [`History turn ${i}`, ...Array.from({ length: i % 4 }, (_, line) => `A kept line ${line + 1} of a long conversation.`)].join('\n\n')

const seed = (home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  try {
    // The person's own message to the coordinator, whose author and state the seeded ones take.
    const said = store.prepare('SELECT author_actor_id AS author, disposition, state FROM user_inputs LIMIT 1').get()!
    const threads = store.prepare(`SELECT id, project_id, kind FROM threads WHERE kind IN ('coordinator', 'task')`).all()
    const input = store.prepare(
      'INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, disposition, body, author_actor_id, state, accepted_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
    )
    const item = store.prepare(
      'INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, user_input_id, content, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
    )
    const at = new Date().toISOString()
    const items: Record<string, number> = {}
    for (const { id, project_id, kind } of threads) {
      const [thread, project] = [String(id), String(project_id)]
      let next = Number(store.prepare('SELECT coalesce(max(sequence), 0) AS n FROM thread_items WHERE thread_id = ?').get(thread)?.n)
      let asked = Number(store.prepare('SELECT coalesce(max(sequence), 0) AS n FROM user_inputs WHERE thread_id = ?').get(thread)?.n)
      for (let i = 1; i <= TURNS; i++) {
        const inputId = `input_${hex()}`
        const body = `Question ${i}`
        input.run(
          inputId,
          project,
          thread,
          ++asked,
          `cmd_${hex()}`,
          String(said.disposition),
          body,
          String(said.author),
          String(said.state),
          at,
        )
        item.run(`item_${hex()}`, project, thread, ++next, 'user_message', inputId, JSON.stringify({ text: body }), at)
        item.run(`item_${hex()}`, project, thread, ++next, 'agent_message', null, JSON.stringify({ text: reply(i) }), at)
      }
      items[String(kind)] = Number(store.prepare('SELECT count(*) AS n FROM thread_items WHERE thread_id = ?').get(thread)?.n)
    }
    // How many items each thread has, so how many pages it reads back to its beginning.
    return items
  } finally {
    store.close()
  }
}

/**
 * Scrolls back page by page to the start of a thread of `total` items, which opened on its latest page, saying how far
 * the turn on show moved as each earlier page came in, in px.
 */
const backToTheStart = async (page: Win, thread: LongThread, within: Loc, total: number) => {
  const moved: number[] = []
  // Its first message, drawn once the thread is read back to its beginning and scrolled there.
  const first = within.getByText('Question 1', { exact: true })
  for (let earlier = Math.ceil(total / PAGE) - 1; earlier > 0 && (await first.count()) === 0; earlier--) {
    const had = await thread.read()
    // Near the top first, as scrolling there would be, so what is in view at the top is drawn before reading back starts.
    await thread.near()
    const before = await thread.scrollTo(200)
    // A page came in, here or as the view neared the top; or none was left to.
    await expect.poll(async () => (await thread.read()) > had || (await first.count()) > 0).toBe(true)
    await expect(within.getByText('Loading…')).toHaveCount(0)
    await page.still()
    moved.push(Math.abs((await thread.topOf(before.id)) - before.top))
  }
  return moved
}

test('task and coordinator threads scroll back through 400 turns without the turn on show moving', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-history-'))
  let app = await launch(home)
  await openFirstProject(app, repository(home))
  await startTask(app.window, 'History scrolling')
  await expect(shown(app.window, 'Ready', { exact: true }).first()).toBeVisible()
  await app.close()
  const items = seed(home)
  expect(Object.keys(items).sort()).toEqual(['coordinator', 'task'])
  app = await launch(home)
  const page = app.window
  try {
    await page.getByRole('navigation', { name: 'Projects' }).getByText('kestrel').click()
    const { thread: said, within: coordinator } = longThread(app, TURN)
    await expect(coordinator.getByText(`History turn ${TURNS}`, { exact: true })).toBeVisible()
    await page.still()
    const coordinatorOpened = await said.drawn()
    const coordinatorMoved = await backToTheStart(page, said, coordinator, items.coordinator!)
    await expect(coordinator.getByText('History scrolling [coordinator:plan-no-review] [lead:finish]')).toBeAttached()
    await said.scrollTo(0)
    await page.still()
    await page.screenshot({ path: 'test-results/history-coordinator-start.png' })
    const coordinatorFrames = await said.sweep()

    await shown(page, /Open task/)
      .first()
      .click()
    await toConversation(page)
    const { thread: worked, within: task } = longThread(app, TURN)
    await expect(task.getByText(`History turn ${TURNS}`, { exact: true })).toBeVisible()
    await page.still()
    const taskOpened = await worked.drawn()
    const taskMoved = await backToTheStart(page, worked, task, items.task!)
    await worked.scrollTo(0)
    await page.still()
    await page.screenshot({ path: 'test-results/history-task-start.png' })
    const taskFrames = await worked.sweep()
    // From its latest turn, the navigator takes the person back to the first question, drawn for it.
    await worked.end()
    await expect(task.getByText(`History turn ${TURNS}`, { exact: true })).toBeVisible()
    await expect(task.getByText('Question 1', { exact: true })).toHaveCount(0)
    await page
      .getByRole('navigation', { name: 'Conversation navigation' })
      .filter({ visible: true })
      // After the task's brief, its own first stop.
      .getByRole('button', { name: /^Go to message \d+: Question 1$/ })
      .click()
    await expect(task.getByText('Question 1', { exact: true })).toBeInViewport()

    // Select All and copy, here at the thread's start: the turns far below it, not drawn, are drawn for the copy, so the
    // clipboard holds the whole thread, from its first question through its middle to its last turn.
    const middle = `History turn ${TURNS / 2}`
    await expect(task.getByText(middle, { exact: true })).toHaveCount(0)
    await expect(task.getByText(`History turn ${TURNS}`, { exact: true })).toHaveCount(0)
    await task.getByText('Question 1', { exact: true }).click()
    await worked.selectAll()
    await page.keyboard.press('ControlOrMeta+C')
    await expect.poll(() => app.clipboardText()).toContain(`History turn ${TURNS}`)
    const copied = await app.clipboardText()
    expect(copied).toMatch(/^Question 1$/m)
    expect(copied).toMatch(new RegExp(`^${middle}$`, 'm'))
    expect(copied).toMatch(new RegExp(`^History turn ${TURNS}$`, 'm'))
    expect(copied).toMatch(new RegExp(`^Question ${TURNS}$`, 'm'))

    // What the scroll-back measured, beside the run's results, for the report.
    await test.info().attach('history', {
      body: JSON.stringify({ coordinatorOpened, taskOpened, coordinatorMoved, taskMoved, coordinatorFrames, taskFrames }),
      contentType: 'application/json',
    })
    // Opening a thread reads only its latest page (100 items, here 50 exchanges), however long it is.
    expect(coordinatorOpened).toBeLessThanOrEqual(51)
    expect(taskOpened).toBeLessThanOrEqual(51)
    // Each thread came back through several pages, to its first turn, and nothing is left loading.
    expect(coordinatorMoved.length).toBeGreaterThanOrEqual(2)
    expect(taskMoved.length).toBeGreaterThanOrEqual(2)
    await expect(task.getByText('Question 1', { exact: true })).toBeAttached()
    await expect(page.getByText('Loading…')).toHaveCount(0)
    // All of it read, it draws only what is near the view: a few dozen of its 400 turns.
    expect(taskFrames.items).toBeLessThan(80)
    expect(coordinatorFrames.items).toBeLessThan(80)
    for (const moved of [...coordinatorMoved, ...taskMoved]) expect(moved).toBeLessThan(2)
  } finally {
    await app.close()
  }
})
