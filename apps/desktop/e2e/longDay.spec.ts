import { appendFileSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { stripVTControlCharacters } from 'node:util'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { sample } from '../../native/conformance/budget/memory'
import { repository } from '../tests/repository'
import { appKind, expect } from './driver/driver'
import { ELECTRON } from './driver/electron'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'
import { PROCESS } from './driver/native'
import { launchWithPage } from './driver/page'

/*
 * What a day at Althar leaves in memory, in either app, played fast: three projects and twenty tasks made as it goes, some
 * twenty-five turns an hour across them, each hour's screens opened and left (every task read back over, its changes, the
 * finder, settings, the projects' other views), web pages opened beside a conversation and closed, and a second window. Each
 * hour ends on Home with all of it closed and at rest, where what the app holds is sampled as the budget samples it
 * (apps/native/conformance/budget/memory.ts): what is kept of a screen that is gone shows as hours that grow. What each held
 * goes to test-results/long-day-<app>.jsonl. Two to three minutes an hour, so it runs only when asked:
 *
 *   LONG_DAY_HOURS=8 bun run test:e2e e2e/longDay.spec.ts
 *
 * LONG_DAY_ONLY names the parts of an hour to play, by commas (tasks, turns, screens, finder, pages, window), to find which of
 * them keeps something. A page takes the native app's engine (ALTHAR_NATIVE_WEB).
 */

const HOURS = Number(process.env.LONG_DAY_HOURS ?? 0)
const TASKS = 20
const PARTS = ['tasks', 'turns', 'screens', 'finder', 'pages', 'window'] as const
const only = process.env.LONG_DAY_ONLY?.split(',')
const plays = (part: (typeof PARTS)[number]) => only === undefined || only.includes(part)

/** A page of a person's work: words, a table and a picture of its own colours. */
const pageOf = (hour: number) => `<!doctype html><meta charset="utf-8"><title>Refunds, hour ${hour}</title>
<style>body{margin:0;font:15px/1.5 sans-serif}main{padding:24px}td{padding:6px 12px;border:1px solid #ddd}</style>
<main><h1>Refunds, hour ${hour}</h1><canvas id="c" width="900" height="500"></canvas><table>${Array.from(
  { length: 200 },
  (_, row) => `<tr><td>re_${row}<td>order ${88_000 + row}<td>€${row}.00</tr>`,
).join('')}</table></main><script>
const c = document.getElementById('c').getContext('2d')
for (let i = 0; i < 90; i++) { c.fillStyle = 'hsl(' + i * 4 + ' 60% 60%)'; c.fillRect(i * 10, 0, 10, 500) }
</script>`

test('a day at Althar, hour by hour', async () => {
  test.skip(HOURS === 0, 'Takes minutes for each hour: LONG_DAY_HOURS=8')
  // oxlint-disable-next-line althar/spec-time -- As long as the hours it is given.
  test.setTimeout(HOURS * 600_000 + 600_000)
  mkdirSync('test-results', { recursive: true })
  const out = `test-results/long-day-${appKind()}.jsonl`
  writeFileSync(out, '')
  const home = mkdtempSync(join(tmpdir(), 'althar-long-day-'))
  const profile = join(home, 'profile')
  mkdirSync(profile, { mode: 0o700 })
  // A workspace elsewhere that nothing answers for: its window is one of Althar's all the same.
  const elsewhere = {
    id: `remote_${'b2'.repeat(16)}`,
    name: 'hetzner-01',
    homeId: `home_${'a1'.repeat(16)}`,
    ssh: { target: 'me@hetzner-01.invalid' },
  }
  writeFileSync(join(profile, 'homes.json'), JSON.stringify({ version: 1, homes: [elsewhere] }), { mode: 0o600 })
  const server = createServer((request, response) => {
    response.setHeader('content-type', 'text/html')
    response.end(pageOf(Number(/\d+$/.exec(request.url ?? '')?.[0] ?? 0)))
  })
  await new Promise<void>((resolve) => void server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address() as AddressInfo
  const { app } = await launchWithPage(home)
  const page = app.window
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  const stop = page.getByRole('button', { name: /^Interrupt/ })
  const root = () => PROCESS.get(app)?.() ?? ELECTRON.get(app)!.electronApp.process().pid!
  const wrong: string[] = []
  const began = Date.now()

  /** Samples what the app holds, by its processes, and writes it down. */
  const holds = (hour: number, when: string) => {
    const pid = root()
    const runtime = (one: { command: string }) =>
      appKind() === 'native'
        ? /runtime\.js(\s|$)|(^|[\\/])althar-runtime(\.exe)?"?(\s|$)/.test(one.command)
        : /utility-sub-type=node\.mojom\.NodeService/.test(one.command)
    const taken = sample(pid, runtime, new Map(), 0)
    const roles: Record<string, number> = {}
    for (const one of taken.processes) roles[one.role] = Math.round((roles[one.role] ?? 0) + one.mb)
    const round = (value: number | undefined) => (value === undefined ? undefined : Math.round(value * 10) / 10)
    const line = {
      hour,
      when,
      minutes: round((Date.now() - began) / 60_000),
      held: round(taken.alone?.held ?? taken.total),
      anon: round(taken.alone?.anon),
      file: round(taken.alone?.file),
      shmem: round(taken.alone?.shmem),
      runtime: round(taken.runtime),
      roles,
      wrong: wrong.length,
    }
    appendFileSync(out, `${JSON.stringify(line)}\n`)
    console.warn(JSON.stringify(line))
  }
  /** Does a part of the hour, and whatever goes wrong in it is said at the end, the day going on. */
  const act = async (name: string, run: () => Promise<void>) => {
    try {
      await run()
    } catch (error) {
      wrong.push(`${Math.round((Date.now() - began) / 1000)}s ${name}: ${stripVTControlCharacters(String(error)).slice(0, 300)}`)
      await page.screenshot({ path: `test-results/long-day-${appKind()}-${wrong.length}.png` }).catch(() => {})
      await page.keyboard.press('Escape').catch(() => {})
    }
  }
  const toProject = async (name: string) => {
    await tabs
      .getByRole('button', { name: new RegExp(`^${name}`) })
      .first()
      .click()
    // Its tab goes where the person was in it: from a task, back.
    const [heading, back] = [page.getByRole('heading', { name, level: 1 }), page.getByRole('button', { name: `Back to ${name}` })]
    await expect(heading.or(back).filter({ visible: true }).first()).toBeVisible()
    if ((await back.filter({ visible: true }).count()) > 0) await back.click()
    await expect(heading).toBeVisible()
  }
  const toHome = async () => {
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await expect(page.getByRole('textbox', { name: 'Ask anything' })).toBeVisible()
  }
  const answered = () => expect(stop).toHaveCount(0, { timeout: budget.large })

  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    const projects = ['kestrel']
    for (const name of ['Northwind', 'Harbour']) {
      const folder = repository(home, name.toLowerCase())
      await tabs.getByRole('button', { name: 'New project' }).click()
      await page.getByRole('textbox', { name: 'Name' }).fill(name)
      await page
        .getByRole('radiogroup', { name: 'Where its code comes from' })
        .getByRole('radio', { name: /^A folder/ })
        .click()
      await app.chooseFolder(folder)
      await page.getByRole('button', { name: /^(Add a|Choose a) folder/ }).click()
      await page.getByRole('button', { name: new RegExp(`^Create ${name}`) }).click()
      await expect(page.getByRole('heading', { name, level: 1 })).toBeVisible()
      projects.push(name)
    }
    const tasks: Array<{ readonly project: string; readonly title: string }> = []
    await toHome()
    await sleep(40_000)
    holds(0, 'the day begins')

    for (let hour = 1; hour <= HOURS; hour++) {
      if (plays('tasks'))
        for (const wanted = Math.ceil((TASKS * hour) / Math.min(HOURS, 8)); tasks.length < Math.min(TASKS, wanted);)
          await act('start a task', async () => {
            const project = projects[tasks.length % projects.length]!
            const title = `Refund case ${tasks.length + 1}`
            tasks.push({ project, title })
            await toProject(project)
            await startTask(page, title, '[lead:commit] [lead:finish]')
            await expect(page.getByRole('article').filter({ hasText: title }).getByText('Ready', { exact: true }).first()).toBeVisible({
              timeout: budget.large,
            })
          })
      if (plays('turns'))
        for (const project of projects)
          await act('talk to a coordinator', async () => {
            await toProject(project)
            for (let turn = 1; turn <= 5; turn++) {
              await say(page, `Hour ${hour}, ${project}, question ${turn} [streams:${2 + (turn % 4)}]`)
              await answered()
            }
          })
      if (plays('screens')) {
        for (const [index, { project, title }] of tasks.entries())
          await act('open a task and leave it', async () => {
            await toProject(project)
            const work = page.getByRole('region', { name: 'The project’s work' })
            await work.getByRole('button', { name: title, exact: true }).first().click()
            await toConversation(page)
            // Half of them are talked to, and some have their changes read.
            if (index % 2 === hour % 2) {
              await say(page, `Hour ${hour}, and this one? [streams:3]`)
              await answered()
            }
            await page.mouse.move(700, 400)
            for (const turned of [-600, -900, 900, 600]) await page.mouse.wheel(0, turned)
            if (index % 4 === hour % 4) {
              await page.keyboard.press('ControlOrMeta+d')
              const changes = page.getByRole('dialog', { name: 'Changes' })
              await expect(changes).toBeVisible()
              await page.still()
              await page.keyboard.press('Escape')
              await expect(changes).toHaveCount(0)
            }
          })
        await act('the project’s other views', async () => {
          await toProject('kestrel')
          const views = page.getByRole('radiogroup', { name: 'View' })
          for (const view of ['Artifacts', 'Automations', 'Settings', 'Tasks']) {
            await views.getByRole('radio', { name: new RegExp(`^${view}`) }).click()
            await page.still()
          }
        })
        await act('settings', async () => {
          await page.getByRole('button', { name: /^Althar settings/ }).click()
          await page.getByRole('button', { name: /^All settings/ }).click()
          const sections = page.getByRole('navigation', { name: 'Settings' }).getByRole('button')
          for (let at = 0; at < (await sections.count()); at++) {
            await sections.nth(at).click()
            await page.still()
          }
          await tabs.getByRole('button', { name: 'Close Settings' }).click()
        })
      }
      if (plays('finder'))
        for (const words of ['refund', 'case 1', 'question 3', 'settings', 'harbour'])
          await act('find', async () => {
            await page.keyboard.press('ControlOrMeta+k')
            const finder = page.getByRole('dialog', { name: 'Search' })
            await finder.getByRole('combobox').fill(words)
            await finder.getByRole('option').first().waitFor()
            await page.keyboard.press('Escape')
            await page.keyboard.press('Escape')
            await expect(finder).toHaveCount(0)
          })
      if (plays('pages'))
        await act('read web pages', async () => {
          await toProject('kestrel')
          const address = `http://localhost:${port}/hour-${hour}`
          await say(page, `Compare ${address}-a with ${address}-b`)
          await answered()
          const panel = page.getByRole('complementary', { name: 'Page' })
          for (const one of ['a', 'b']) {
            await page
              .getByRole('link', { name: `${address}-${one}` })
              .last()
              .click()
            await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(new RegExp(`hour-${hour}-${one}$`))
            await sleep(3000)
          }
          await sleep(10_000)
          holds(hour, 'a page open')
          await panel.getByRole('button', { name: 'Close' }).click()
          await expect(panel).toHaveCount(0)
          await sleep(5000)
          holds(hour, 'the page closed, 5 s')
        })
      if (plays('window'))
        await act('a second window', async () => {
          const beside = await app.opening(() => page.openApart(elsewhere.id))
          await expect(beside.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
          await sleep(5000)
          holds(hour, 'two windows')
          await beside.close()
        })
      await act('home', toHome)
      // Past what outlives its screen for a while: the web helper, half a minute, and what is freed given back.
      await sleep(45_000)
      holds(hour, 'at rest')
    }
  } finally {
    for (const one of wrong) appendFileSync(out, `${JSON.stringify({ wrong: one })}\n`)
    await app.close()
    server.close()
  }
})
