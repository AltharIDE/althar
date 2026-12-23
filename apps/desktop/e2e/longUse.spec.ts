import { randomUUID } from 'node:crypto'
import { appendFileSync, mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as sleep } from 'node:timers/promises'
import { stripVTControlCharacters } from 'node:util'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, say } from './driver/flows'

/*
 * A conversation in use for as long as it is given, in either app: messages sent and queued while long answers stream, read
 * back over, copied from, stopped, looked away from, with a history of 200 turns behind it. What went wrong, how often each
 * was done and what the window holds go to test-results/long-use-<app>.txt every five minutes; the CPU and memory of the
 * app's processes, by `python3 apps/native/conformance/budget/use.py <out> <app> <seconds>` beside it. It takes the minutes it
 * is given, so it runs only when asked: LONG_USE_MINUTES=10 bun run test:e2e e2e/longUse.spec.ts
 */

const MINUTES = Number(process.env.LONG_USE_MINUTES ?? 0)
const TURNS = 200
const hex = () => randomUUID().replaceAll('-', '')
const seed = (home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  const said = store.prepare('SELECT author_actor_id AS author, disposition, state FROM user_inputs LIMIT 1').get()!
  const { id, project_id } = store
    .prepare(`SELECT id, project_id FROM threads WHERE id = (SELECT thread_id FROM user_inputs LIMIT 1)`)
    .get()!
  const [thread, project] = [String(id), String(project_id)]
  let next = Number(store.prepare('SELECT coalesce(max(sequence), 0) AS n FROM thread_items WHERE thread_id = ?').get(thread)?.n)
  let asked = Number(store.prepare('SELECT coalesce(max(sequence), 0) AS n FROM user_inputs WHERE thread_id = ?').get(thread)?.n)
  const at = new Date().toISOString()
  for (let i = 1; i <= TURNS; i++) {
    const input = `input_${hex()}`
    store
      .prepare(
        'INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, disposition, body, author_actor_id, state, accepted_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
      )
      .run(
        input,
        project,
        thread,
        ++asked,
        `cmd_${hex()}`,
        String(said.disposition),
        `Question ${i}`,
        String(said.author),
        String(said.state),
        at,
      )
    const item = store.prepare(
      'INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, user_input_id, content, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
    )
    item.run(`item_${hex()}`, project, thread, ++next, 'user_message', input, JSON.stringify({ text: `Question ${i}` }), at)
    const text = [
      `History turn ${i}`,
      ...Array.from({ length: i % 4 }, (_, line) => `A kept line ${line + 1} of a long conversation.`),
    ].join('\n\n')
    item.run(`item_${hex()}`, project, thread, ++next, 'agent_message', null, JSON.stringify({ text }), at)
  }
  store.close()
}

test('a long conversation, used', async () => {
  test.skip(MINUTES === 0, 'Takes the minutes it is given: LONG_USE_MINUTES=10')
  // oxlint-disable-next-line althar/spec-time -- As long as the minutes it is given.
  test.setTimeout(MINUTES * 60_000 + 600_000)
  const out = `test-results/long-use-${appKind()}.txt`
  mkdirSync('test-results', { recursive: true })
  const note = (what: string, value: unknown) => appendFileSync(out, `${what}: ${JSON.stringify(value)}\n`)
  const home = mkdtempSync(join(tmpdir(), 'althar-talk-'))
  let app = await launch(home)
  await openFirstProject(app, repository(home))
  await say(app.window, 'Hello [answers-after:0s]')
  await expect(app.window.getByRole('region', { name: 'Conversation' }).getByText(/Looked into it/)).toBeVisible()
  await app.close()
  seed(home)
  app = await launch(home)
  let page = app.window
  const talk = page.getByRole('region', { name: 'Conversation' })
  const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
  const stop = page.getByRole('button', { name: /Interrupt/ })
  // Which of these turns show in the view, and where.
  const seen = async () => {
    const view = (await talk.boundingBox())!
    const at: Record<string, number> = {}
    for (const one of await talk.getByText(/^(Question|History turn) \d+$/).all()) {
      const place = await one.boundingBox().catch(() => null)
      if (place !== null && place.y > 60 && place.y < 700) at[(await one.textContent())!] = Math.round(place.y)
    }
    return { view: Math.round(view.height), at }
  }
  const middle = async () => {
    const field = (await box.boundingBox())!
    await page.mouse.move(field.x + 200, 300)
  }
  try {
    await page.setSize(1380, 860)
    await page.getByRole('navigation', { name: 'Projects' }).getByText('kestrel').click()
    await expect(talk.getByText(`History turn ${TURNS}`, { exact: true })).toBeVisible()
    await page.still()
    const queue = page.getByRole('region', { name: /queued/i })
    const latest = page.getByRole('button', { name: /Latest/ })
    let roll = 7
    const pick = (n: number) => (roll = (roll * 1103515245 + 12345) % 2147483648) % n
    const tally: Record<string, number> = {}
    const wrong: string[] = []
    const act = async (name: string, run: () => Promise<string | undefined>) => {
      tally[name] = (tally[name] ?? 0) + 1
      const at = Math.round((Date.now() - began) / 1000)
      try {
        const said = await run()
        if (said !== undefined) wrong.push(`${at}s ${name}: ${said}`)
      } catch (error) {
        wrong.push(`${at}s ${name}: ${stripVTControlCharacters(String(error)).slice(0, 260)}`)
        await page.screenshot({ path: `test-results/long-use-${appKind()}-${at}.png` }).catch(() => {})
        await page.keyboard.press('Escape').catch(() => {})
      }
    }
    let asked = 0
    const working = async () => (await stop.count()) > 0
    const began = Date.now()
    let noted = 0
    while (Date.now() - began < MINUTES * 60_000) {
      const what = pick(10)
      if (what <= 2) {
        await act('say', async () => {
          const words = `Message ${++asked} about refunds [streams:${10 + pick(40)}]`
          await say(page, words)
          await expect(talk.getByText(`Message ${asked} about refunds`, { exact: false }).or(queue).or(latest).first()).toBeVisible({
            timeout: budget.large,
          })
          return undefined
        })
        await sleep(3000 + pick(5000))
      } else if (what === 3) {
        await act('stop', async () => {
          if (!(await working())) return undefined
          await stop.first().click()
          await sleep(1500)
          return undefined
        })
      } else if (what === 4 || what === 5) {
        await act('scroll and read', async () => {
          await middle()
          for (const turned of [300, 700, 150, 900, 420, 600]) {
            await page.mouse.wheel(0, -(turned + pick(120)))
            await sleep(500)
          }
          const one = await seen()
          await sleep(4000)
          const two = await seen()
          const key = Object.keys(one.at)[0]
          if (key !== undefined && two.at[key] !== undefined && Math.abs(one.at[key]! - two.at[key]!) > 2)
            return `${key} moved ${one.at[key]} to ${two.at[key]} as it was read`
          return undefined
        })
      } else if (what === 6) {
        await act('latest', async () => {
          if ((await latest.count()) === 0) return undefined
          await latest.first().click()
          await sleep(1500)
          return (await latest.count()) > 0 ? 'Latest still shows' : undefined
        })
      } else if (what === 7) {
        await act('select and copy', async () => {
          const shown = await talk.getByText(/^Paragraph \d+ of this answer/).all()
          for (const one of shown.slice(-6)) {
            const place = await one.boundingBox().catch(() => null)
            if (place === null || place.y < 140 || place.y > 520) continue
            await page.mouse.move(place.x + 2, place.y + 8)
            await page.mouse.down()
            await page.mouse.move(place.x + 260, place.y + 8, { steps: 6 })
            await page.mouse.up()
            await page.keyboard.press('ControlOrMeta+c')
            await sleep(500)
            const said = await app.clipboardText()
            await page.mouse.click(place.x + 300, 118)
            return said.startsWith('Paragraph') ? undefined : `copied ${JSON.stringify(said.slice(0, 80))}`
          }
          return undefined
        })
      } else if (what === 8) {
        await act('look away', async () => {
          const face = page.getByRole('radiogroup', { name: 'View' })
          await face.getByRole('radio', { name: 'Artifacts' }).click()
          await sleep(2500)
          await face.getByRole('radio', { name: 'Tasks' }).click()
          await expect(talk).toBeVisible()
          return undefined
        })
      } else {
        await act('draft', async () => {
          await box.click()
          await box.pressSequentially('Thinking about what to ask')
          await expect(box).toHaveValue('Thinking about what to ask')
          await box.fill('')
          return undefined
        })
      }
      await sleep(1500 + pick(4000))
      const at = Math.floor((Date.now() - began) / 300_000)
      if (at > noted) {
        noted = at
        note(`${at * 5} min`, { tally, wrong: wrong.length, asked, memory: await page.memory().catch(() => null) })
      }
    }
    note('done', { tally, asked })
    for (const one of wrong) note('wrong', one)
  } finally {
    await app.close()
  }
})
