/*
 * The profiles the scenarios run on, seeded as the desktop's end-to-end specs seed theirs, through their own fixtures
 * (apps/desktop/e2e): the app launched on a home of its own with the fake agents (`launch`), a project made from a new
 * repository on the welcome (`openFirstProject`), tasks asked of its coordinator and started (`startTask`), or the
 * startup spec's populated store (`startupProfile`); then, with the app closed, what a spec writes to the store itself,
 * as earlierTurns.spec.ts writes its history. Each profile ends with the app having run on it and closed, as a person's
 * has.
 *
 * Seeding takes a minute or more, so a profile is kept as it was left, in out/budget/seeds/<scenario>.tar, and put back
 * in the same place before each run (its worktrees and the store name it by its path): both apps, and every run of
 * either, start from the same profile. `--reseed`, or a change of `SEED_VERSION`, seeds it again.
 */

import { randomUUID } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { launch, openFirstProject, planTask, say as tells, shown, startTask, worktreeOf } from '../../../desktop/e2e/support'
import { startupProfile } from '../../../desktop/e2e/startupProfile'
import { author, repository } from '../../../desktop/tests/repository'
import { conversation, markdown } from './conversation'
import { HISTORY_TASK, README_TASK, type Scenario, SPIKE_TASK, TALKED_TASKS, TEN_TASKS } from './scenarios'

/** Raised when how a profile is seeded changes, so a kept one is seeded again. */
export const GRAPHED = 'Weigh the whole change'
export const SEED_VERSION = 3

/** Windows' own, which knows a drive in a path; Git's, first on a runner's PATH, takes `D:` for another computer. */
const TAR = process.platform === 'win32' ? join(process.env['SystemRoot'] ?? 'C:\\Windows', 'System32', 'tar.exe') : 'tar'

/** What a seeded profile holds, for a driver to find its way, and the result to say what it ran on. */
export interface Facts {
  readonly version: number
  readonly scenario: string
  /** The home the app runs in, its profile at `profile/`. */
  readonly home: string
  readonly seededAt: string
  readonly seedMs: number
  readonly projects: ReadonlyArray<{ readonly id: string; readonly name: string }>
  readonly tasks: ReadonlyArray<{
    readonly title: string
    readonly projectId: string
    readonly threadId: string
    /** How many items its thread has. */
    readonly items: number
    /** The first item written to its thread, where one was: its beginning is read once this is drawn. */
    readonly first?: string
  }>
}

/** Where a scenario's app runs: the same place every time, so the profile kept for it fits. */
export const homeOf = (scenario: string) => join(tmpdir(), 'althar-budget', scenario)

const say = (what: string) => process.stderr.write(`${what}\n`)

const hex = () => randomUUID().replaceAll('-', '')

/** Waits until `ready` says so, asking every quarter of a second, failing after `within` ms (the specs' large budget) with `what`. */
const until = async (what: string, ready: () => boolean, within = 180_000) => {
  for (const end = Date.now() + within; !ready();) {
    if (Date.now() > end) throw new Error(`Gave up waiting: ${what}`)
    await Bun.sleep(250)
  }
}

/**
 * Reads the store at `home`, read-only, and closes it. A Mac's own SQLite opens none read-only that the app closed, whose
 * shared memory went with it, and it is there to be made: that one is opened as the app opens it, and only read.
 */
const reading = <T>(home: string, read: (store: DatabaseSync) => T): T => {
  const path = join(home, 'profile', 'althar.sqlite')
  const store = new DatabaseSync(path, { readOnly: process.platform !== 'darwin' || existsSync(`${path}-shm`) })
  try {
    return read(store)
  } finally {
    store.close()
  }
}

/** Whether the run of the task titled `title` has finished, as a task does once its lead finishes (`[lead:finish]`). */
const finished = (home: string, title: string) =>
  reading(
    home,
    (store) =>
      store
        .prepare(`SELECT runs.id FROM runs JOIN tasks ON tasks.id = runs.task_id WHERE tasks.title = ? AND runs.state = 'succeeded'`)
        .get(title) !== undefined,
  )

/**
 * A project made from a new repository on the welcome, and these tasks asked of its coordinator and started, each
 * finished before the next is asked for; `change` then does its lead's work, in what the first left.
 */
const withTasks = async (home: string, titles: ReadonlyArray<string>, repo = repository(home), change?: () => void) => {
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repo)
    for (const title of titles) {
      say(`  starting ${title}`)
      await startTask(page, title)
      await until(`${title} to finish`, () => finished(home, title))
    }
    await shown(page, 'Ready', { exact: true }).first().waitFor()
    change?.()
  } finally {
    await electronApp.close()
  }
}

const commit = (cwd: string, message: string) => {
  for (const args of [
    ['add', '.'],
    ['commit', '-q', '-m', message],
  ])
    execFileSync('git', args, { cwd, env: { ...process.env, ...author } })
}

/** Turns written to a thread after what it has, as earlierTurns.spec.ts writes its history: what was said, in order. */
interface Turn {
  readonly kind: 'user_message' | 'agent_message' | 'tool_call'
  readonly content: Readonly<Record<string, unknown>>
}

/** Writes `turns` to the end of the thread `threadId`, with the app closed: a person's messages as theirs, accepted. */
const write = (home: string, threadId: string, turns: ReadonlyArray<Turn>) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  try {
    // The person's own first message, whose author and state the seeded ones take.
    const said = store.prepare('SELECT author_actor_id AS author, disposition, state FROM user_inputs LIMIT 1').get()
    const thread = store.prepare('SELECT project_id FROM threads WHERE id = ?').get(threadId)
    if (said === undefined || thread === undefined) throw new Error(`No thread ${threadId}, or nothing said yet to write after`)
    const project = String(thread.project_id)
    const input = store.prepare(
      'INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, disposition, body, author_actor_id, state, accepted_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
    )
    const item = store.prepare(
      'INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, user_input_id, tool_call_id, content, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
    )
    const at = new Date().toISOString()
    const last = (table: string) =>
      Number(store.prepare(`SELECT coalesce(max(sequence), 0) AS n FROM ${table} WHERE thread_id = ?`).get(threadId)?.n)
    let next = last('thread_items')
    let asked = last('user_inputs')
    store.exec('BEGIN')
    for (const turn of turns) {
      let inputId: string | null = null
      if (turn.kind === 'user_message') {
        inputId = `input_${hex()}`
        const body = String(turn.content.text)
        input.run(
          inputId,
          project,
          threadId,
          ++asked,
          `cmd_${hex()}`,
          String(said.disposition),
          body,
          String(said.author),
          String(said.state),
          at,
        )
      }
      const call = turn.kind === 'tool_call' ? `call_${hex()}` : null
      item.run(`item_${hex()}`, project, threadId, ++next, turn.kind, inputId, call, JSON.stringify(turn.content), at)
    }
    store.exec('COMMIT')
  } finally {
    store.close()
  }
}

/** The task threads in the store, by their tasks' titles. */
const taskThreads = (home: string) =>
  reading(home, (store) =>
    store
      .prepare(
        `SELECT tasks.title AS title, threads.id AS thread, threads.project_id AS project,
          (SELECT count(*) FROM thread_items WHERE thread_items.thread_id = threads.id) AS items
        FROM threads JOIN tasks ON tasks.id = threads.task_id WHERE threads.kind = 'task' ORDER BY tasks.created_at`,
      )
      .all()
      .map((row) => ({ title: String(row.title), threadId: String(row.thread), projectId: String(row.project), items: Number(row.items) })),
  )

const threadOf = (home: string, title: string) => {
  const found = taskThreads(home).find((one) => one.title === title)
  if (found === undefined) throw new Error(`No task titled ${title} in ${home}`)
  return found.threadId
}

/** The kinds of the spike's tool rows, as ACP names them. */
const toolKind = (text: string) => (text.startsWith('Read') ? 'read' : text.startsWith('Edit') ? 'edit' : 'execute')

/** The spike's conversation, or another as long from `from`, as turns to write. */
const spoken = (from?: number): ReadonlyArray<Turn> =>
  conversation(from).map((one, i): Turn => {
    if (one.kind === 'user') return { kind: 'user_message', content: { text: one.text } }
    if (one.kind === 'tool') return { kind: 'tool_call', content: { title: one.text, kind: toolKind(one.text), status: 'completed' } }
    return { kind: 'agent_message', content: { text: one.kind === 'code' ? `\`\`\`ts\n${one.text}\n\`\`\`` : markdown(one.text, i) } }
  })

/** Writes a row like one the app wrote, but for what `change` says of it. */
const copied = (store: DatabaseSync, table: string, like: Readonly<Record<string, unknown>>, change: Readonly<Record<string, unknown>>) => {
  const row = { ...like, ...change }
  const names = Object.keys(row)
  store
    .prepare(`INSERT INTO ${table} (${names.join(', ')}) VALUES (${names.map(() => '?').join(', ')})`)
    .run(...(Object.values(row) as Array<string | number | null>))
}

/** earlierTurns.spec.ts's exchanges: 200 of them, 400 turns, its replies of a few lengths, so pages differ in height. */
const HISTORY = 200
const reply = (i: number) =>
  [`History turn ${i}`, ...Array.from({ length: i % 4 }, (_, line) => `A kept line ${line + 1} of a long conversation.`)].join('\n\n')

/** How each kind of profile is seeded; what each returns is the first item it wrote to a task's thread, by its title. */
const SEEDS: Record<Scenario['seed'], (home: string) => Promise<Readonly<Record<string, string>>>> = {
  // The spike's (gpui-spike/seed/zzSpikeSeed.spec.ts): one task, then its 279 items after the task's own.
  thread: async (home) => {
    await withTasks(home, [SPIKE_TASK])
    write(home, threadOf(home, SPIKE_TASK), spoken())
    return { [SPIKE_TASK]: String(spoken()[0]?.content.text) }
  },
  // earlierTurns.spec.ts's: 200 exchanges more in every coordinator's thread and the task's.
  history: async (home) => {
    await withTasks(home, [HISTORY_TASK])
    const turns = Array.from({ length: HISTORY }, (_, at): ReadonlyArray<Turn> => [
      { kind: 'user_message', content: { text: `Question ${at + 1}` } },
      { kind: 'agent_message', content: { text: reply(at + 1) } },
    ]).flat()
    const threads = reading(home, (store) => store.prepare(`SELECT id FROM threads WHERE kind IN ('coordinator', 'task')`).all())
    for (const thread of threads) write(home, String(thread.id), turns)
    return { [HISTORY_TASK]: 'Question 1' }
  },
  // The history's, and 200 tasks more on the board, half of them settled.
  busy: async (home) => {
    const first = await SEEDS.history(home)
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
    try {
      const like = store.prepare('SELECT project_id, created_by_actor_id FROM tasks LIMIT 1').get()
      if (like === undefined) throw new Error('No task to write others beside')
      const [project, actor] = [String(like.project_id), String(like.created_by_actor_id)]
      const task = store.prepare(
        'INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at, settled_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
      )
      const thread = store.prepare("INSERT INTO threads (id, project_id, kind, task_id, created_at) VALUES (?, ?, 'task', ?, ?)")
      const at = new Date().toISOString()
      store.exec('BEGIN')
      for (let n = 1; n <= 200; n++) {
        const id = `task_${hex()}`
        const open = n % 2 === 0
        const title = `Give the checkout a clearer answer when a payment is refused, part ${n}`
        task.run(id, project, title, `board-${n}`, open ? 'open' : 'done', actor, at, open ? null : at)
        thread.run(`thr_${hex()}`, project, id, at)
      }
      store.exec('COMMIT')
    } finally {
      store.close()
    }
    return first
  },
  // startup.spec.ts's populated profile, then the app run on it once.
  startup: async (home) => {
    await startupProfile(home)
    const { electronApp, page } = await launch(home)
    try {
      await page.getByRole('complementary', { name: 'Projects' }).waitFor()
    } finally {
      await electronApp.close()
    }
    return {}
  },
  // markdown.spec.ts's: this repository's README and the pictures it names, and a task that added a line to it.
  pictures: async (home) => {
    const repo = repository(home)
    const top = resolve(import.meta.dir, '../../../..')
    const readme = readFileSync(join(top, 'README.md'), 'utf8')
    for (const [, path] of readme.matchAll(/(?:src|srcset)="([^"]+)"/g)) {
      if (path === undefined || /^[a-z]+:/i.test(path) || !existsSync(join(top, path))) continue
      mkdirSync(dirname(join(repo, path)), { recursive: true })
      copyFileSync(join(top, path), join(repo, path))
    }
    writeFileSync(join(repo, 'README.md'), readme)
    commit(repo, 'README')
    await withTasks(home, [README_TASK], repo, () => {
      const worktree = worktreeOf(home, 'say-it-is-early', 'kestrel')
      if (worktree === '') throw new Error(`No worktree for ${README_TASK}`)
      writeFileSync(join(worktree, 'README.md'), readme.replace('## Get started', '## Get started\n\nIt is early: try it on real work.'))
      commit(worktree, README_TASK)
    })
    return {}
  },
  // Tasks finished and talked with, the first's change one of 40 files, and one plan held, all through the app; then plans like
  // it, and the other projects' tasks and the chats, as rows of the store.
  full: async (home) => {
    const repo = repository(home)
    const lines = (from: number, by: string) => Array.from({ length: 160 }, (_, n) => `export const ${by}${n} = ${from * 1000 + n}`)
    mkdirSync(join(repo, 'src'))
    for (let n = 1; n <= 40; n++) writeFileSync(join(repo, 'src', `part${n}.ts`), `${lines(n, 'price').join('\n')}\n`)
    commit(repo, 'Parts')
    await withTasks(home, TALKED_TASKS, repo, () => {
      const worktree = worktreeOf(home, 'keep-the-checkout-honest', 'kestrel')
      if (worktree === '') throw new Error(`No worktree for ${TALKED_TASKS[0]}`)
      for (let n = 1; n <= 40; n++) {
        const now = lines(n, 'price').map((line, at) => (at % 8 < 2 ? `${line} + ${n}` : line))
        writeFileSync(join(worktree, 'src', `part${n}.ts`), `${now.join('\n')}\n`)
      }
      commit(worktree, 'Prices')
    })
    const plan = 'Plan the next change, part 1'
    const { electronApp, page } = await launch(home)
    try {
      await page
        .getByRole('navigation', { name: 'Projects' })
        .getByRole('button', { name: /^kestrel/ })
        .click()
      await planTask(page, plan, '[lead:wait]')
      await page.getByRole('button', { name: 'Hold', exact: true }).last().click()
      await shown(page, 'Held', { exact: true }).first().waitFor()
      await tells(page, `${GRAPHED} [coordinator:plan] [lead:finish] [lead:edit] [review:findings]`)
      await page.getByRole('button', { name: 'Start now' }).last().click()
      for (let tries = 0; tries < 90 && !finished(home, GRAPHED); tries++) await Bun.sleep(1000)
      say(`the graphed task finished: ${finished(home, GRAPHED)}`)
    } finally {
      await electronApp.close()
    }
    TALKED_TASKS.forEach((title, i) => write(home, threadOf(home, title), spoken(i === 0 ? undefined : 192 + i)))
    const coordinator = reading(home, (store) =>
      store
        .prepare("SELECT t.id FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.kind = 'coordinator' AND p.name = 'kestrel'")
        .get(),
    )
    write(home, String(coordinator?.id), spoken(400))
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
    try {
      const one = (sql: string, ...of: ReadonlyArray<string>) => {
        const row = store.prepare(sql).get(...of)
        if (row === undefined) throw new Error(`Nothing for ${sql}`)
        return row
      }
      const held = one('SELECT * FROM tasks WHERE title = ?', plan)
      const its = (table: string) => one(`SELECT * FROM ${table} WHERE task_id = ?`, String(held.id))
      const [thread, needs, proposed] = [its('threads'), its('task_repository_requirements'), its('task_plans')]
      const computer = one("SELECT id FROM projects WHERE kind = 'computer'")
      const project = one("SELECT * FROM projects WHERE name = 'kestrel'")
      const lead = one('SELECT * FROM threads WHERE id = ?', String(coordinator?.id))
      const settled = one('SELECT * FROM tasks WHERE title = ?', TALKED_TASKS[2] ?? '')
      const at = new Date().toISOString()
      const about = ['checkout', 'refund', 'invoice', 'basket', 'delivery', 'receipt', 'coupon', 'address', 'payment', 'search']
      store.exec('PRAGMA foreign_keys = ON; BEGIN')
      for (let n = 2; n <= 60; n++) {
        const id = `task_${hex()}`
        copied(store, 'tasks', held, { id, title: `Plan the next change, part ${n}`, slug: `next-${n}` })
        copied(store, 'threads', thread, { id: `thr_${hex()}`, task_id: id })
        copied(store, 'task_repository_requirements', needs, { id: `req_${hex()}`, task_id: id })
        copied(store, 'task_plans', proposed, { id: `plan_${hex()}`, task_id: id })
      }
      const quiet = (projectId: string, title: string, slug: string, chat: boolean) => {
        const id = `task_${hex()}`
        const state = chat ? { state: 'open', settled_at: null, shelf: 'scratch' } : { state: 'done', settled_at: at }
        copied(store, 'tasks', settled, { id, project_id: projectId, title, slug, ...state })
        copied(store, 'threads', thread, { id: `thr_${hex()}`, project_id: projectId, task_id: id })
      }
      for (let p = 1; p <= 24; p++) {
        const projectId = `proj_${hex()}`
        copied(store, 'projects', project, { id: projectId, name: `Shop ${p}`, slug: `shop-${p}` })
        copied(store, 'threads', lead, { id: `thr_${hex()}`, project_id: projectId })
        for (let n = 0; n < 60; n++) quiet(projectId, `Mend the ${about[n % 10]} of shop ${p}, part ${n + 1}`, `mend-${n}`, false)
      }
      for (let n = 0; n < 500; n++) quiet(String(computer.id), `Why does the ${about[n % 10]} say ${n}?`, `why-${n}`, true)
      store.exec('COMMIT')
    } finally {
      store.close()
    }
    return Object.fromEntries(TALKED_TASKS.map((title, i) => [title, String(spoken(i === 0 ? undefined : 192 + i)[0]?.content.text)]))
  },
  // Ten tasks, each finished.
  tasks: async (home) => {
    await withTasks(home, TEN_TASKS)
    return {}
  },
}

const restore = (archive: string, home: string) => {
  rmSync(home, { recursive: true, force: true })
  mkdirSync(home, { recursive: true })
  execFileSync(TAR, ['-xf', archive, '-C', home])
  // The launch makes its links to the tools again: an archive's links out of its folder come back as files here.
  rmSync(join(home, '.e2e-path'), { recursive: true, force: true })
}

/**
 * The scenario's profile, in its home: the one kept for it put back, or, where there is none, it was seeded another
 * way, or `reseed` says, seeded now and kept under `out`.
 */
export const seeded = async (scenario: Scenario, out: string, reseed: boolean): Promise<Facts> => {
  const seeds = join(out, 'seeds')
  const archive = join(seeds, `${scenario.name}.tar`)
  const factsAt = join(seeds, `${scenario.name}.json`)
  const home = homeOf(scenario.name)
  const kept = existsSync(factsAt) ? (JSON.parse(readFileSync(factsAt, 'utf8')) as Facts) : undefined
  if (!reseed && kept?.version === SEED_VERSION && kept.home === home && existsSync(archive)) {
    restore(archive, home)
    return kept
  }
  say(`Seeding ${scenario.name} in ${home}…`)
  rmSync(home, { recursive: true, force: true })
  mkdirSync(home, { recursive: true })
  const started = performance.now()
  const first = await SEEDS[scenario.seed](home)
  const facts: Facts = {
    version: SEED_VERSION,
    scenario: scenario.name,
    home,
    seededAt: new Date().toISOString(),
    seedMs: Math.round(performance.now() - started),
    projects: reading(home, (store) =>
      store
        .prepare("SELECT id, name FROM projects WHERE kind = 'repository' ORDER BY created_at, name")
        .all()
        .map((row) => ({ id: String(row.id), name: String(row.name) })),
    ),
    tasks: taskThreads(home).map((one) => (first[one.title] === undefined ? one : { ...one, first: first[one.title] })),
  }
  mkdirSync(seeds, { recursive: true })
  // Not the links to git, Node and Bun the launch makes in its home (`appPath`): it makes them again each time.
  execFileSync(TAR, ['-cf', archive, '--exclude=./.e2e-path', '-C', home, '.'])
  writeFileSync(factsAt, `${JSON.stringify(facts, null, 2)}\n`)
  say(`Seeded ${scenario.name} in ${Math.round(facts.seedMs / 1000)} s.`)
  return facts
}
