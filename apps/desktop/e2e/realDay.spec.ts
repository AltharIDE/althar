import { execFileSync } from 'node:child_process'
import { appendFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as sleep } from 'node:timers/promises'
import { stripVTControlCharacters } from 'node:util'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { author } from '../tests/repository'
import { appKind, expect, launch, type App, type Loc, type Win } from './driver/driver'
import {
  backToWork,
  layoutItem,
  openFirstProject,
  openLayout,
  projectSettings,
  say,
  showPanes,
  shown,
  startTask,
  toConversation,
} from './driver/flows'
import { aWeekLater } from './driver/weekOld'

/*
 * A working day on a real repository, in either app: opened from its folder, an idea asked on Home, tasks planned and started,
 * one of 50 files and 5,000 lines read and commented on, a merge that conflicts, words looked for across it all, its big
 * files, its diagrams, 30 tasks on the board and an automation. Nothing here holds it to a figure: each step says how
 * long it took, what the window's processes and the runtime's spent and hold, and what went wrong, and the day goes on, in
 * test-results/real-day-<app>.jsonl with a picture of each step. It takes minutes, so it runs only when asked:
 *
 *   REAL_DAY=/path/to/a/repository bun run test:e2e e2e/realDay.spec.ts (ALTHAR_E2E_APP=native for the other)
 *
 * The repository is cloned, so nothing is done to it. REAL_DAY_BUILD names another build of the app, and REAL_DAY_PARTS the
 * parts of the day to go through, of `idea,files,diagram,finder,review,conflict,board,automation,week,again`, all of them where it says none.
 * REAL_DAY_WEB is a `profile/web` kept from another run of the native app, its web engine unpacked already.
 * REAL_DAY_TASKS is how many tasks the board part starts, 30 where it says none.
 * REAL_DAY_HANDS is a file it says each press in, timed, to be read beside what the display showed.
 * What it times is pressed, typed and scrolled by the display's own pointer and keys (`xdotool`), so both apps hear the same,
 * and neither is charged for how its driver presses.
 */

const REPOSITORY = process.env.REAL_DAY
const PARTS = process.env.REAL_DAY_PARTS?.split(',')
const on = (part: string) => PARTS === undefined || PARTS.includes(part)
const OUT = 'test-results'
const TASKS = Number(process.env.REAL_DAY_TASKS ?? 30)
/** Where each press and key is written with when it was made, for what watches the display (Xvfb's `-fbdir`) to time by. */
const HANDS = process.env.REAL_DAY_HANDS
const FILES = 50
const LINES = 100
const BIG = 'Move every surface to the new tokens'

const SENTENCE = 'Could the settings say what each of these does, in a line under it?'

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', args, { cwd, encoding: 'utf8', maxBuffer: 1 << 28, env: { ...process.env, ...author } }).trim()

const write = (root: string, path: string, text: string | Uint8Array) => {
  mkdirSync(dirname(join(root, path)), { recursive: true })
  writeFileSync(join(root, path), text)
}

/** What the day opens beside the repository's own: a source of 10,000 lines, a file with no words in it, a big drawing and a notebook. */
const withBigFiles = (repo: string) => {
  write(
    repo,
    'day/generated.ts',
    Array.from({ length: 10_000 }, (_, i) => `export const value${i} = { at: ${i}, name: 'value ${i}' }`).join('\n'),
  )
  write(
    repo,
    'day/data.bin',
    Uint8Array.from({ length: 3_000_000 }, (_, i) => (i * 7919) % 256),
  )
  const rows = Array.from(
    { length: 4000 },
    (_, i) => `<circle cx="${(i * 37) % 1200}" cy="${(i * 91) % 800}" r="6" fill="#${((i * 4051) % 4096).toString(16).padStart(3, '0')}"/>`,
  )
  write(repo, 'day/drawing.svg', `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800">${rows.join('')}</svg>`)
  const cells = Array.from({ length: 120 }, (_, i) =>
    i % 2 === 0
      ? { cell_type: 'markdown', metadata: {}, source: [`## Step ${i}\n`, 'What the *refunds* say, by day.'] }
      : {
          cell_type: 'code',
          metadata: {},
          execution_count: i,
          source: [`frame.groupby('day').sum()  # ${i}`],
          outputs: [{ output_type: 'stream', name: 'stdout', text: Array.from({ length: 20 }, (_line, at) => `row ${at}  ${at * i}\n`) }],
        },
  )
  write(repo, 'day/notebook.ipynb', JSON.stringify({ cells, metadata: {}, nbformat: 4, nbformat_minor: 5 }))
  git(repo, 'add', 'day')
  git(repo, 'commit', '-qm', 'What the day opens')
}

/** Everything `pid` started, itself among them, less what `without` started. */
const tree = (pid: number, without?: number) => {
  const children = new Map<number, number[]>()
  for (const name of readdirSync('/proc')) {
    if (!/^\d+$/.test(name)) continue
    try {
      const stat = readFileSync(`/proc/${name}/stat`, 'utf8')
      const parent = Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[1])
      children.set(parent, [...(children.get(parent) ?? []), Number(name)])
    } catch {
      // Gone meanwhile.
    }
  }
  const all: number[] = []
  const add = (one: number) => {
    if (one === without) return
    all.push(one)
    for (const child of children.get(one) ?? []) add(child)
  }
  add(pid)
  return all
}

/** What these processes spent of the processor so far, in ms, and hold, in MB (PSS). */
const spent = (pids: ReadonlyArray<number>) => {
  let cpu = 0
  let kb = 0
  for (const pid of pids)
    try {
      const stat = readFileSync(`/proc/${pid}/stat`, 'utf8')
      const fields = stat.slice(stat.lastIndexOf(')') + 2).split(' ')
      cpu += (Number(fields[11]) + Number(fields[12])) * 10
      kb += Number(/^Pss:\s+(\d+)/m.exec(readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8'))?.[1] ?? 0)
    } catch {
      // Gone meanwhile.
    }
  return { cpu, mb: Math.round(kb / 1024) }
}

/** The app's first process: the parent, up its line, whose own parent is this test's. */
const rootOf = (runtime: number) => {
  for (let at = runtime; ;) {
    const stat = readFileSync(`/proc/${at}/stat`, 'utf8')
    const parent = Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[1])
    if (parent === process.pid || parent <= 1) return at
    at = parent
  }
}

/** The app's window on the display, and where it stands. */
const windowOf = (pid: number) => {
  const ask = (...args: ReadonlyArray<string>) => execFileSync('xdotool', args, { encoding: 'utf8' })
  return ask('search', '--onlyvisible', '--pid', String(pid))
    .trim()
    .split('\n')
    .map((one) => {
      const said = ask('getwindowgeometry', '--shell', one)
      const of = (name: string) => Number(new RegExp(`^${name}=(-?\\d+)$`, 'm').exec(said)?.[1])
      return { id: one, x: of('X'), y: of('Y'), size: of('WIDTH') * of('HEIGHT') }
    })
    .toSorted((a, b) => b.size - a.size)[0]!
}

const worktree = (home: string, title: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    return String(
      store
        .prepare(
          'SELECT w.path AS path FROM folders w JOIN tasks k ON k.id = w.task_id WHERE k.title = ? AND w.kind IS NULL AND w.made_by IS NULL',
        )
        .get(title)?.path,
    )
  } finally {
    store.close()
  }
}

test('a working day on a real repository', async () => {
  test.skip(REPOSITORY === undefined, 'Set REAL_DAY to a repository')
  // oxlint-disable-next-line althar/spec-time -- A day's work, which it is run by hand for.
  test.setTimeout(3_600_000)
  mkdirSync(OUT, { recursive: true })
  const log = join(OUT, `real-day-${appKind()}.jsonl`)
  writeFileSync(log, '')
  const home = mkdtempSync(join(tmpdir(), 'althar-day-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const repo = join(projects, 'harbour')
  git(projects, 'clone', '-q', '--no-hardlinks', `file://${resolve(REPOSITORY ?? '')}`, repo)
  git(repo, 'checkout', '-q', '-B', 'main')
  git(repo, 'remote', 'remove', 'origin')
  withBigFiles(repo)

  // What a person has after their first day: fetched and unpacked once.
  if (process.env.REAL_DAY_WEB !== undefined) cpSync(process.env.REAL_DAY_WEB, join(home, 'profile', 'web'), { recursive: true })

  const options = process.env.REAL_DAY_BUILD === undefined ? {} : { build: process.env.REAL_DAY_BUILD }
  let app: App = await launch(home, {}, options)
  let page: Win = app.window
  let count = 0
  let doing = 'open'
  /** Does one thing a person does, until `seen` shows, and says how long it took and what it cost. */
  const step = async (name: string, act: () => Promise<unknown>, seen?: () => Loc) => {
    const runtime = await app.runtimePid()
    const root = runtime === undefined ? undefined : rootOf(runtime)
    const before = root === undefined ? undefined : { window: spent(tree(root, runtime)), runtime: spent(tree(runtime!)) }
    const began = performance.now()
    let wrong: string | undefined
    try {
      doing = name
      await act()
      // Asked of its window, an app draws more than it would for the person: left alone first, where its display is what is timed.
      if (HANDS !== undefined) await sleep(1500)
      await seen?.().waitFor({ timeout: budget.large })
    } catch (error) {
      wrong = stripVTControlCharacters(String(error)).slice(0, 500)
    }
    const ms = Math.round(performance.now() - began)
    await page.still().catch(() => undefined)
    const still = Math.round(performance.now() - began)
    const after = root === undefined ? undefined : { window: spent(tree(root, runtime)), runtime: spent(tree(runtime!)) }
    count += 1
    await page
      .screenshot({
        path: join(OUT, `real-day-${appKind()}`, `${String(count).padStart(2, '0')}-${name.replaceAll(/[^a-z0-9]+/gi, '-')}.png`),
      })
      .catch(() => undefined)
    const cost =
      before === undefined || after === undefined
        ? {}
        : {
            windowCpu: after.window.cpu - before.window.cpu,
            runtimeCpu: after.runtime.cpu - before.runtime.cpu,
            windowMB: after.window.mb,
            runtimeMB: after.runtime.mb,
          }
    const line = JSON.stringify({ name, at: Date.now() - still, ms, still, ...cost, ...(wrong === undefined ? {} : { wrong }) })
    appendFileSync(log, `${line}\n`)
    process.stdout.write(`${line}\n`)
  }
  const writing = () => page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ }).filter({ visible: true })
  const face = (name: RegExp) => press(page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name }))
  const view = (name: RegExp) => press(page.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name }))
  const beside = (name: string) => page.getByRole('complementary', { name })
  /** The display's own pointer and keys. */
  const hand = (...does: ReadonlyArray<string>) => {
    execFileSync('xdotool', does)
    if (HANDS !== undefined) appendFileSync(HANDS, `${JSON.stringify({ name: doing, t: Date.now() })}\n`)
  }
  const onDisplay = async (x: number, y: number) => {
    const { x: left, y: top } = windowOf(rootOf((await app.runtimePid())!))
    return [String(Math.round(left + x)), String(Math.round(top + y))]
  }
  /** Presses the middle of a part, once it shows. */
  const press = async (part: Loc) => {
    await part.scrollIntoViewIfNeeded()
    const box = (await part.boundingBox())!
    hand('mousemove', ...(await onDisplay(box.x + box.width / 2, box.y + box.height / 2)), 'click', '1')
  }
  const key = (chord: string, times = 1) => hand('key', '--delay', '30', ...Array.from({ length: times }, () => chord))
  const type = (words: string) => hand('type', '--delay', '30', words)
  /** Turns the wheel over a part `times` times, a frame or so apart: down where `by` is more than 0. */
  const turn = async (part: Loc, times: number, by: number) => {
    const box = (await part.boundingBox())!
    const at = await onDisplay(box.x + box.width / 2, Math.max(300, Math.min(box.y + box.height / 2, 600)))
    hand('mousemove', ...at, 'click', '--repeat', String(times), '--delay', '16', by > 0 ? '5' : '4')
  }
  /** Has these words written, and sends them by the key alone: what is timed is what follows the key. */
  const written = async (words: string) => {
    await writing().click()
    await writing().fill(words)
    await page.still()
  }
  const back = () =>
    page
      .getByRole('button', { name: /^Back to harbour/ })
      .first()
      .click()
  const project = () => page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^harbour/ })

  try {
    await page.setSize(1440, 900)
    // A display with no window manager gives its keys to no window by itself.
    hand('windowfocus', '--sync', windowOf(rootOf((await app.runtimePid())!)).id)
    await step(
      'open the repository',
      () => openFirstProject(app, repo),
      () => page.getByRole('heading', { name: 'harbour', level: 1 }),
    )
    await backToWork(page)
    // The first turn's answer holds all of the coordinator's brief, as the fake agent says back what it was given: gone from view after.
    await step(
      'a first word',
      () => say(page, 'Good morning'),
      () => page.getByRole('article').filter({ hasText: 'echo:' }).first(),
    )
    for (const more of ['What did we do last week?', 'And what is left of it?', 'Which of those is the most urgent, and why?']) {
      await say(page, more)
      await expect(page.getByRole('article').filter({ hasText: `echo: ${more}` })).toBeVisible()
    }
    await step('nothing for ten seconds', () => sleep(10_000))

    // An idea, on Home, then back.
    if (on('idea')) {
      await step(
        'to Home',
        () => press(page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ })),
        () => page.getByRole('textbox', { name: /^Ask anything/ }),
      )
      await step(
        'ask an idea',
        async () => {
          const ask = page.getByRole('textbox', { name: /^Ask anything/ })
          await press(ask)
          type('What if a task could be handed to a colleague?')
          key('Return')
        },
        () => page.getByRole('main').getByRole('article').filter({ hasText: 'echo:' }).first(),
      )
      await step(
        'to the project',
        () => press(project()),
        () => page.getByRole('heading', { name: 'harbour', level: 1 }),
      )
      await backToWork(page)
    }

    // Its big files, by their names in what is said.
    if (on('files')) {
      const files = [
        'README.md',
        'bun.lock',
        'day/generated.ts',
        'day/data.bin',
        'day/drawing.svg',
        'day/notebook.ipynb',
        'packages/contracts/api.schema.json',
      ]
      await written(files.map((one) => `\`${one}\``).join(', '))
      await step(
        'names its files',
        () => Promise.resolve(key('Return')),
        () => page.getByRole('button', { name: `Open ${files.at(-1)}` }).last(),
      )
      for (const file of files) {
        const name = file.split('/').at(-1)!
        await step(
          `open ${name}`,
          () => press(page.getByRole('button', { name: `Open ${file}` }).last()),
          () => beside(name),
        )
        await step(`scroll ${name}`, () => turn(beside(name), 60, 1))
      }
      await step('close the file', () => Promise.resolve(key('Escape')))
      await step('type a sentence', async () => {
        await press(writing())
        type(SENTENCE)
      })
      await writing().fill('')
    }

    // Diagrams.
    if (on('diagram')) {
      const flow = Array.from({ length: 40 }, (_, i) => `  n${i}[Step ${i}] --> n${(i * 7 + 3) % 40}`).join('\n')
      await step('a diagram of 40 steps', () => say(page, `Draw it:\n\n\`\`\`mermaid\nflowchart TD\n${flow}\n\`\`\``))
      await step('it settles', () => sleep(4000))
    }

    // Looking for something across it.
    if (on('finder')) {
      const finder = page.getByRole('dialog', { name: 'Search' })
      await step(
        'open the finder',
        () => Promise.resolve(key('ctrl+k')),
        () => finder,
      )
      await step(
        'a file by its name',
        () => Promise.resolve(type('realTimings')),
        () => finder.getByRole('option', { name: /realTimings/ }).first(),
      )
      await step(
        'words said',
        () => {
          key('ctrl+a')
          type('colleague')
          return Promise.resolve()
        },
        () => finder.getByRole('option', { name: /colleague/ }).first(),
      )
      await page.keyboard.press('Escape')
      await page.keyboard.press('Escape')
    }

    // A task, its lead's change of 50 files and 5,000 lines.
    if (on('review')) {
      await step(
        'plan and start a task',
        () => startTask(page, BIG, '[lead:finish] [lead:edit] [lead:resolve-fails]'),
        () => shown(page, 'Ready', { exact: true }).first(),
      )
      const folder = worktree(home, BIG)
      if (existsSync(folder)) {
        const sources = git(folder, 'ls-files', 'packages/ui/src/**/*.tsx').split('\n').slice(0, FILES)
        for (const path of sources) {
          const text = readFileSync(join(folder, path), 'utf8')
          const added = Array.from({ length: LINES }, (_, i) => `export const token${i} = 'var(--n-${i % 9})' // ${path}`).join('\n')
          writeFileSync(join(folder, path), `${text}\n${added}\n`)
        }
        const long = readFileSync(join(folder, 'day/generated.ts'), 'utf8').split('\n')
        write(
          folder,
          'day/generated.ts',
          long.map((line, i) => (i % 3 === 0 && i < 9000 ? line.replace('value', 'moved') : line)).join('\n'),
        )
        git(folder, 'add', '-A')
        git(folder, 'commit', '-qm', BIG)
        await sleep(3000)
        await step(
          'open the task',
          () => press(page.getByRole('button', { name: /Open task/ }).last()),
          () => page.getByRole('radiogroup', { name: 'Face' }),
        )
        const review = page.getByRole('button', { name: /^Review the diff/ })
        await step(
          'its outputs',
          () => face(/Outputs/),
          () => review,
        )
        await step(
          'review the diff',
          () => press(review),
          () => page.getByRole('button', { name: /^Comment on line / }).first(),
        )
        const changes = page.getByRole('dialog', { name: 'Changes' })
        const file = (path: string) => changes.getByRole('region', { name: path })
        const to = (path: string) =>
          changes
            .getByRole('navigation')
            .getByRole('button')
            .filter({ hasText: path.split('/').at(-1)! })
            .first()
        for (const path of sources.slice(1, 4))
          await step(
            `the change of ${path.split('/').at(-1)}`,
            () => press(to(path)),
            () =>
              file(path)
                .getByRole('button', { name: /^Comment on line / })
                .first(),
          )
        await step('the next ten by the key', async () => {
          key('j', 10)
          await Promise.resolve()
        })
        await step(
          'the change of 3,000 lines',
          () => press(to('day/generated.ts')),
          () =>
            file('day/generated.ts')
              .getByRole('button', { name: /^Comment on line / })
              .first(),
        )
        await step('scroll it', () => turn(file('day/generated.ts'), 200, 1))
        await step('scroll back', () => turn(file('day/generated.ts'), 200, -1))
        const line = page
          .getByRole('button', { name: /^Comment on line / })
          .filter({ visible: true })
          .nth(3)
        await step(
          'a line’s comment',
          () => press(line),
          () => page.getByRole('textbox', { name: /^Comment on/ }),
        )
        await step('a key held in it', async () => {
          hand('keydown', 'w')
          await sleep(2000)
          hand('keyup', 'w')
        })
        await step('the pointer moved fast over it', async () => {
          const [x = '', y = ''] = await onDisplay(900, 200)
          const around = Array.from({ length: 200 }, (_, i) => ['mousemove', x, String(Number(y) + (i % 40) * 12), 'sleep', '0.005'])
          hand(...around.flat())
        })
        await step('write it', async () => {
          type('Say why here, in one line.')
          key('Return')
          await expect(page.getByRole('textbox', { name: /^Comment on/ })).toHaveCount(0)
        })
        await step('close the changes', () => press(changes.getByRole('button', { name: /^Close/ })))
        await expect(changes).toHaveCount(0)
        await step(
          'back to the conversation',
          () => toConversation(page),
          () => page.getByRole('textbox', { name: /^Tell / }),
        )
        await step(
          'to the project again',
          () => back(),
          () => page.getByRole('heading', { name: 'harbour', level: 1 }),
        )

        // Main moves on in the file the task changed.
        writeFileSync(join(repo, 'change.txt'), 'main’s own change\n')
        git(repo, 'add', '-A')
        git(repo, 'commit', '-qm', 'Main moves on')
        await projectSettings(page, 'Tasks')
        await step('look for conflicts', () => press(page.getByRole('button', { name: 'Look for conflicts now' })))
        await backToWork(page)
        await showPanes(page, { conversation: true, board: true })
        await step(
          'the conflict on its card',
          () => Promise.resolve(),
          () => shown(page, 'Merge conflict').first(),
        )
      }
    }

    // 30 tasks at work.
    if (on('board')) {
      await showPanes(page, { conversation: true, board: false })
      await step(`${TASKS} tasks`, async () => {
        for (let i = 1; i < TASKS; i++)
          // One it couldn't press Start on is a plan on the board all the same, and the day goes on.
          await startTask(page, `Tidy part ${i} of the settings`, i % 3 === 0 ? '[lead:wait]' : '[lead:finish]').catch(() => undefined)
      })
      await openLayout(page)
      await step(
        'the board',
        () => press(layoutItem(page, 'Board')),
        () => page.getByRole('region', { name: 'The project’s work' }),
      )
      await showPanes(page, { conversation: false, board: true })
      await step('scroll the board', () => turn(page.getByRole('region', { name: 'The project’s work' }), 60, 1))
      await step('ten seconds with work running', () => sleep(10_000))
      await step(
        'open a task on it',
        () => press(page.getByRole('article').filter({ hasText: 'Tidy part 1 of' }).first()),
        () => page.getByRole('radiogroup', { name: 'Face' }),
      )
      await step(
        'back to the board',
        () => back(),
        () => page.getByRole('region', { name: 'The project’s work' }),
      )
    }

    // An automation.
    if (on('automation')) {
      await step(
        'to Automations',
        () => view(/^Automations/),
        () => page.getByRole('heading', { name: 'Automations', level: 2 }),
      )
      await step(
        'a new one',
        () => press(page.getByRole('button', { name: 'New automation' }).first()),
        () => page.getByPlaceholder('Name it'),
      )
    }

    // The person asks its lead to merge what conflicts.
    if (on('conflict')) {
      await step(
        'the task that conflicts',
        () => press(page.getByRole('article').filter({ hasText: BIG }).getByRole('button', { name: BIG, exact: true }).first()),
        () => page.getByRole('radiogroup', { name: 'Face' }),
      )
      const resolve = page.getByRole('button', { name: 'Resolve now' })
      await step(
        'ask its lead to merge',
        () => press(resolve),
        () => page.getByText(/^Couldn.t settle the conflict/).first(),
      )
      await back()
    }

    // A week on: hundreds of messages, 150 tasks finished, 200,000 changes recorded.
    if (on('week')) {
      await app.close()
      aWeekLater(home)
      // Pressed as soon as it is there, while the runtime still starts; and, opened again, once that is over.
      for (const [name, rests] of [
        ['a week on, the project at once', 0],
        ['a week on, the project', 8000],
      ] as const) {
        if (rests > 0) await app.close()
        app = await launch(home, {}, options)
        page = app.window
        await project().waitFor()
        await page.setSize(1440, 900)
        hand('windowfocus', '--sync', windowOf(rootOf((await app.runtimePid())!)).id)
        await sleep(rests)
        await step(
          name,
          () => press(project()),
          () => page.getByRole('heading', { name: 'harbour', level: 1 }),
        )
      }
      await backToWork(page)
      const talk = page.getByRole('region', { name: 'Conversation' })
      await step('up its long conversation', () => turn(talk, 200, -1))
      await step('further up', () => turn(talk, 200, -1))
      await step('down again', () => turn(talk, 400, 1))
      await press(writing())
      await step('a sentence under it', () => Promise.resolve(type(SENTENCE)))
      await writing().fill('')
      await written('What is left of last week?')
      await step(
        'ask under it',
        () => Promise.resolve(key('Return')),
        () => page.getByText(/^(Planned move-every|echo: What is left)/).last(),
      )
      await showPanes(page, { conversation: false, board: true })
      await step('scroll its board', () => turn(page.getByRole('region', { name: 'The project’s work' }), 60, 1))
      await step(
        'words said days ago',
        () => {
          key('ctrl+k')
          type('History turn 150')
          return Promise.resolve()
        },
        () =>
          page
            .getByRole('dialog', { name: 'Search' })
            .getByRole('option', { name: /History turn 150/ })
            .first(),
      )
      await page.keyboard.press('Escape')
      await page.keyboard.press('Escape')
    }

    // Quit, and opened again on all of it.
    if (on('again')) {
      await app.close()
      const began = performance.now()
      app = await launch(home, {}, options)
      page = app.window
      await page
        .getByRole('navigation', { name: 'Projects' })
        .getByRole('button', { name: /^harbour/ })
        .waitFor()
      appendFileSync(log, `${JSON.stringify({ name: 'opened again', ms: Math.round(performance.now() - began) })}\n`)
      await page.setSize(1440, 900)
      await step(
        'the project, opened again',
        () => press(project()),
        () => page.getByRole('heading', { name: 'harbour', level: 1 }),
      )
      await expect(page.getByRole('heading', { name: 'harbour', level: 1 })).toBeVisible()
    }
  } finally {
    await app.close()
  }
})

/*
 * The same repository opened the next morning, with the tasks a day left: REAL_DAY_HOME is the folder such a day kept (its
 * `althar-day-…`, which it leaves), opened as it stands, as often as asked, so two builds open the very same.
 */
test('a day opened again', async () => {
  const home = process.env.REAL_DAY_HOME
  test.skip(home === undefined, 'Set REAL_DAY_HOME to the folder of a day gone by')
  // oxlint-disable-next-line althar/spec-time -- As above: a project of a hundred tasks opened by hand.
  test.setTimeout(600_000)
  const began = performance.now()
  const since = () => Math.round(performance.now() - began)
  const app = await launch(home ?? '', {}, process.env.REAL_DAY_BUILD === undefined ? {} : { build: process.env.REAL_DAY_BUILD })
  try {
    const page = app.window
    // oxlint-disable-next-line althar/spec-time -- How long is what it measures: minutes, where each card asks git.
    const long = { timeout: 300_000 }
    const project = page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^harbour/ })
    await project.waitFor(long)
    const window = since()
    await page.setSize(1440, 900)
    await project.click()
    await page.getByRole('heading', { name: 'harbour', level: 1 }).waitFor(long)
    const opened = since()
    // The day leaves the board on show, so it is what the project opens on.
    await page.getByRole('article').first().waitFor(long)
    process.stdout.write(`${JSON.stringify({ app: appKind(), window, project: opened, board: since() })}\n`)
  } finally {
    await app.close()
  }
})
