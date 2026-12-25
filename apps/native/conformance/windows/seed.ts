/*
 * The home both apps are opened on (windows.ts), seeded as a person would fill it, through the desktop's own specs' steps
 * (apps/desktop/e2e/driver/flows.ts) with their fake agents and their fake GitHub: a project with a task that was
 * reviewed, fixed and has its draft pull request, one that kept an artifact, one that changed several files, and an
 * automation, paused. A second home has what waits on the person: a question, a step that failed, a project with nothing in
 * it yet. A third is at work: a task whose lead works on, a pull request whose check failed, a long conversation with the
 * coordinator, and a worker that has dropped.
 *
 * What it says of when is moved three days back once the app is closed, so "3 days ago" is the same however long after
 * one app the other is opened. It is kept in out/windows/seed.tar (waiting.tar, busy.tar) and put back in the same place before each launch, as
 * its worktrees and its store name it by its path; --reseed makes it again.
 */

import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { testAgentWorker } from '../../../../packages/worker-protocol/integration/workerAgentClient'
import { expect } from '../../../desktop/e2e/driver/driver'
import { launchElectron } from '../../../desktop/e2e/driver/electron'
import { enrollWorker, takesWorkers } from '../../../desktop/e2e/driver/enrolledWorker'
import { connectGitHub, openFirstProject, say, showPanes, startTask, toConversation } from '../../../desktop/e2e/driver/flows'
import { type Exchange, seedHistory } from '../../../desktop/e2e/driver/longHistory'
import { author, repository } from '../../../desktop/tests/repository'
import { PLAIN, says, WORDS } from './words'

/** Raised when what is seeded changes, so a kept home is seeded again. */
const SEED_VERSION = 5

export const PROJECT = says('project')
/** Reviewed, a finding fixed, reviewed again, its draft pull request open. */
export const REVIEWED = says('reviewed')
/** Its lead kept an artifact. */
export const DRAWN = says('drawn')
/** Its lead's change is several files. */
export const CHANGED = says('changed')
/** An automation, paused: one that is on would be due once what is said of when is moved back. */
export const AUTOMATED = says('automated')

/** The homes seeded: the project worked in, what waits on the person, and what is at work. */
export const SEEDED = ['seeded', 'waiting', 'busy'] as const
type Seeded = (typeof SEEDED)[number]
/** Its lead asks the person, who hasn't answered. */
export const ASKED = says('asked')
/** Its lead's agent went twice, so its step waits on the person. */
export const BROKEN = says('broken')
/** A project nothing was asked of. */
export const UNUSED = says('unused')
/** Its lead works on, for as long as the app is open. */
export const WORKING = says('working')
/** Its pull request's required check failed. */
export const FAILING = says('failing')

const HOME = join(tmpdir(), 'althar-windows', 'home')
const WAITING = join(tmpdir(), 'althar-windows', 'waiting')
const BUSY = join(tmpdir(), 'althar-windows', 'busy')
/** The home put back last, whose threads `threadOf` finds. */
let last = HOME
/** An empty home, for the welcome. */
const EMPTY = join(tmpdir(), 'althar-windows', 'empty')
const REMOTE = join(HOME, 'api.git')

/**
 * What each app is started with, besides what every spec's app has: a computer always as busy, and the idea Home draws. Its
 * load is between two of the meter's bars, never on the edge of one, which either app may round either way.
 */
const ALWAYS = { ALTHAR_FAKE_LOAD: '0.35', ALTHAR_FAKE_DRAW: '0.5' }
/** The fake GitHub's repository, of the home worked in. */
const ENV = { ...ALWAYS, ALTHAR_FAKE_REMOTE: REMOTE }
/** The same, where the check a pull request needs fails. */
const BUSY_ENV = {
  ...ALWAYS,
  ALTHAR_FAKE_REMOTE: join(BUSY, 'api.git'),
  ALTHAR_FAKE_CHECKS: JSON.stringify([
    { name: 'lint', state: 'passed' },
    { name: 'test', state: 'failed' },
  ]),
  ALTHAR_FAKE_RULES: JSON.stringify({ requiredChecks: ['test'], needs: [] }),
}

/** What the app on each home is started with. */
export const envOf = (on: Seeded | 'empty') => (on === 'busy' ? BUSY_ENV : ENV)

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, ...author } })

/** Files of a small shop, so a change of them has something to be a change of. */
const FILES: Readonly<Record<string, string>> = {
  'README.md':
    '# kestrel\n\nThe shop’s API: checkout, refunds and the partners who sell through it.\n\n- `src/checkout.ts` takes a payment\n- `src/refunds.ts` gives one back\n',
  'package.json': `${JSON.stringify({ name: PLAIN.project, scripts: { dev: 'node server.js', test: 'node --test' } }, null, 2)}\n`,
  'src/checkout.ts':
    'export const checkout = async (cart: Cart) => {\n  const total = cart.items.reduce((sum, item) => sum + item.price, 0)\n  return pay(total)\n}\n',
  'src/refunds.ts': 'export const refund = async (order: Order) => {\n  if (order.refunded) return\n  await pay(-order.total)\n}\n',
}

const write = (under: string, files: Readonly<Record<string, string>>) => {
  for (const [path, words] of Object.entries(files)) {
    mkdirSync(dirname(join(under, path)), { recursive: true })
    writeFileSync(join(under, path), words)
  }
}

/** The shop's repository in `home`, and the fake GitHub's of it, `remote`. */
const shop = (home: string, remote: string) => {
  const repo = repository(home, PLAIN.project)
  write(repo, FILES)
  git(repo, 'add', '.')
  git(repo, 'commit', '-q', '-m', 'Checkout and refunds')
  git(home, 'init', '-q', '--bare', '-b', 'main', remote)
  // Windows' git takes a path past 260 letters only where told to, and the hard words' are.
  for (const one of [repo, remote]) git(one, 'config', 'core.longpaths', 'true')
  git(repo, 'remote', 'add', 'origin', 'https://github.test/kestrel/api.git')
  git(repo, 'push', '-q', remote, 'main')
  return repo
}

/** GNU's tar comes first in Git's shell on Windows, and takes `D:` for another computer unless told not to. Windows' own stops partway through these homes, without a word. */
const tar = (...args: ReadonlyArray<string>) =>
  execFileSync('tar', process.env.MSYSTEM === undefined ? args : ['--force-local', ...args.map((arg) => arg.replaceAll('\\', '/'))])

/** What the window shows as its seeding fails, kept beside what is written: a runner's is gone with it. */
const failed = async (window: { screenshot(options: { path: string }): Promise<unknown> }) => {
  const out = resolve(import.meta.dir, '../out/windows')
  mkdirSync(out, { recursive: true })
  await window.screenshot({ path: join(out, 'seeding-failed.png') }).catch(() => undefined)
}

const seed = async () => {
  const repo = shop(HOME, REMOTE)
  const app = await launchElectron(HOME, ENV, {})
  const { window } = app
  try {
    await window.setSize(1280, 840)
    await openFirstProject(app, repo)
    await connectGitHub(window)

    await say(window, `${PLAIN.reviewed}. [coordinator:plan] [lead:finish] [lead:edit] [review:findings]`)
    await window.getByRole('button', { name: 'Start now' }).click()
    await expect(window.getByText('PR #1')).toBeVisible({ timeout: 120_000 })

    await startTask(window, PLAIN.drawn, '[lead:artifact] [lead:finish]')
    await window
      .getByRole('article', { name: PLAIN.drawn })
      .getByRole('button', { name: /Open task/ })
      .click()
    await toConversation(window)
    await expect(window.getByRole('figure').filter({ hasText: 'Store screens' }).getByText(/^v1/)).toBeVisible({ timeout: 120_000 })
    await window.getByRole('button', { name: `Back to ${PLAIN.project}` }).click()

    await startTask(window, PLAIN.changed, '[lead:finish] [lead:edit]')
    await expect(window.getByText('PR #2')).toBeVisible({ timeout: 120_000 })
    const worktree = /worktree (.*)\nHEAD .*\nbranch refs\/heads\/althar\/rate-limit/.exec(
      git(repo, 'worktree', 'list', '--porcelain'),
    )?.[1]
    if (worktree === undefined) throw new Error(`No worktree of ${PLAIN.changed}`)
    write(worktree, {
      'src/refunds.ts':
        "import { limit } from './limits'\n\nexport const refund = async (order: Order) => {\n  if (order.refunded) return\n  await limit(order.partner)\n  await pay(-order.total)\n}\n",
      [`src/${WORDS?.file ?? 'limits.ts'}`]:
        'const window = 60_000\n\n/** Ten refunds a minute, for each partner. */\nexport const limit = (partner: string) => take(partner, 10, window)\n',
      'test/limits.test.ts':
        "import { limit } from '../src/limits'\n\ntest('ten a minute', () => expect(limit('kite')).resolves.toBe(true))\n",
    })
    // Two commits: what a card says of one is a pixel wider than a narrow one, and the web rounds it either way.
    git(worktree, 'add', 'src')
    git(worktree, 'commit', '-q', '-m', 'Limit refunds per partner')
    git(worktree, 'add', '.')
    git(worktree, 'commit', '-q', '-m', 'Test the limit')

    const views = window.getByRole('radiogroup', { name: 'View' })
    await views.getByRole('radio', { name: /^Automations/ }).click()
    await window.getByRole('button', { name: 'New automation' }).click()
    await window.getByPlaceholder('Name it').fill(PLAIN.automated)
    await window.getByPlaceholder('What should each run do?').fill('Write release notes from what merged since the last ones.')
    await window.getByRole('button', { name: 'Turn on' }).click()
    await window.getByRole('switch', { name: 'On' }).click()
    await expect(window.getByRole('switch', { name: 'On' })).not.toBeChecked()
    await views.getByRole('radio', { name: 'Tasks' }).click()

    await showPanes(window, { conversation: true, board: true })
  } catch (error) {
    await failed(window)
    throw error
  } finally {
    await app.close()
  }
  // Its board works out a card's commits again as it is read, and Home reads the card as it was kept: opened once more on
  // the board, both say what was committed since.
  const again = await launchElectron(HOME, ENV, {})
  try {
    await again.window
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: new RegExp(`^${PLAIN.project}`) })
      .first()
      .click()
    await expect(again.window.getByRole('button', { name: 'Push 2 commits to #2' }).first()).toBeVisible({ timeout: 120_000 })
  } finally {
    await again.close()
  }
}

const seedWaiting = async () => {
  const [repo, unused] = [PLAIN.project, PLAIN.unused].map((name) => {
    const made = repository(WAITING, name)
    write(made, FILES)
    git(made, 'add', '.')
    git(made, 'commit', '-q', '-m', 'Checkout and refunds')
    return made
  }) as [string, string]
  const app = await launchElectron(WAITING, ENV, {})
  const { window } = app
  try {
    await window.setSize(1280, 840)
    await openFirstProject(app, repo)
    await startTask(window, PLAIN.asked, '[lead:ask] [lead:finish]')
    await startTask(window, PLAIN.broken, '[lead:gone-twice] [lead:finish]')
    await showPanes(window, { conversation: true, board: true })
    const needs = window.getByRole('region', { name: 'The project’s work' }).getByRole('region', { name: 'Needs you' })
    for (const title of [PLAIN.asked, PLAIN.broken]) await expect(needs.getByText(title)).toBeVisible({ timeout: 120_000 })

    await window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: 'New project' }).click()
    await window.getByRole('textbox', { name: 'Name' }).fill(PLAIN.unused)
    // Its colour is one at random until one is picked.
    await window.getByRole('radio', { name: 'Moss' }).click()
    await window
      .getByRole('radiogroup', { name: 'Where its code comes from' })
      .getByRole('radio', { name: /^A folder/ })
      .click()
    await app.chooseFolder(unused)
    await window.getByRole('button', { name: 'Choose a folder…' }).click()
    await expect(window.getByRole('region', { name: 'Its folders' }).getByText(PLAIN.unused, { exact: true })).toBeVisible()
    await window.getByRole('button', { name: new RegExp(`^Create ${PLAIN.unused}`) }).click()
    await expect(window.getByRole('heading', { name: PLAIN.unused, level: 1 })).toBeVisible()
  } catch (error) {
    await failed(window)
    throw error
  } finally {
    await app.close()
  }
}

/** A long talk with the coordinator, its answers of several kinds and heights. */
const TALK: ReadonlyArray<readonly [string, string]> = [
  [
    'What did we decide about partial refunds?',
    'They go back to the card they came from, never to store credit. The partner’s share is taken from its next payout.',
  ],
  [
    'Which files would a second currency touch?',
    'Three, and a test for each:\n\n- `src/checkout.ts`, which adds prices up as if they were all in euros\n- `src/refunds.ts`, which gives back `order.total`\n- the partners’ report, which has **no currency at all**',
  ],
  [
    'Show me how checkout adds up today.',
    'It reduces the items to a sum:\n\n```ts\nconst total = cart.items.reduce((sum, item) => sum + item.price, 0)\nreturn pay(total)\n```\n\nPrices are floats, so three items at 0.1 come to 0.30000000000000004.',
  ],
  ['Is that worth fixing now?', 'Yes. Two partners have asked why a payout was a cent short.'],
  [
    'How do the banks round?',
    '| Bank | Rounds | At |\n| --- | --- | --- |\n| Kite | half to even | each line |\n| Harbour | half up | the total |\n\nWe follow Kite, as it takes most of the payments.',
  ],
  [
    'What would you do first, and what can wait until after the release? I would rather not hold it up for the reports.',
    '1. Count in cents, from the cart to the bank\n2. Round each line half to even\n3. Leave the reports as they are until after the release\n\n> Nothing a customer sees changes, but for the cent.',
  ],
]
const talk: Exchange = (i) => {
  const [asked, answered] = TALK[(i - 1) % TALK.length]!
  return { asked, answered }
}

const seedBusy = async () => {
  const certificate = await takesWorkers(BUSY)
  const repo = shop(BUSY, BUSY_ENV.ALTHAR_FAKE_REMOTE)
  const app = await launchElectron(BUSY, BUSY_ENV, {})
  const { window } = app
  try {
    await window.setSize(1280, 840)
    await openFirstProject(app, repo)
    await connectGitHub(window)
    await startTask(window, PLAIN.failing, '[lead:finish] [lead:edit]')
    await expect(window.getByText('PR #1')).toBeVisible({ timeout: 120_000 })
    await startTask(window, PLAIN.working, '[lead:wait]')
    await showPanes(window, { conversation: true, board: true })
    await expect(window.getByRole('region', { name: 'The project’s work' }).getByText(PLAIN.working)).toBeVisible({ timeout: 120_000 })

    // It connects, and drops: offline since then, not one that never came.
    const { hello, port } = await enrollWorker(BUSY, certificate)
    const worker = testAgentWorker(port, certificate, 'enrolled', 60_000)
    expect((await worker.hello(hello))?.case).toBe('hello')
    worker.close()
    await window.go('#/settings/computers')
    await expect(
      window
        .getByRole('main')
        .getByText(/Offline/)
        .first(),
    ).toBeVisible({ timeout: 60_000 })
  } catch (error) {
    await failed(window)
    throw error
  } finally {
    await app.close()
  }
  seedHistory(BUSY, 48, talk)
}

/** All the words the store of `home` keeps, as `change` has each: the value, and the table and column it is of. */
const rewrite = (home: string, change: (words: string, table: string, column: string) => string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  store.function('changed', { deterministic: true }, (words, table, column) =>
    typeof words === 'string' ? change(words, String(table), String(column)) : words,
  )
  const quoted = (name: unknown) => `"${String(name).replaceAll('"', '""')}"`
  try {
    store.exec('PRAGMA foreign_keys = OFF')
    // A store guards some of its rows against any change: they are put back as they were.
    const triggers = store.prepare("SELECT name, sql FROM sqlite_schema WHERE type = 'trigger'").all()
    store.exec('BEGIN')
    for (const { name } of triggers) store.exec(`DROP TRIGGER ${quoted(name)}`)
    const tables = store
      .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND sql NOT LIKE 'CREATE VIRTUAL%'")
      .all()
    for (const { name } of tables) {
      for (const column of store.prepare(`PRAGMA table_info(${quoted(name)})`).all()) {
        if (!/TEXT/i.test(String(column.type))) continue
        const at = quoted(column.name)
        const changed = `changed(${at}, '${String(name)}', '${String(column.name)}')`
        store.exec(`UPDATE OR IGNORE ${quoted(name)} SET ${at} = ${changed} WHERE ${at} IS NOT ${changed}`)
      }
    }
    // What it searches by is of the words it kept.
    const searched = store.prepare("SELECT name FROM sqlite_schema WHERE sql LIKE 'CREATE VIRTUAL%fts5%'").all()
    for (const { name } of searched) store.exec(`INSERT INTO ${quoted(name)}(${quoted(name)}) VALUES ('rebuild')`)
    for (const { sql } of triggers) store.exec(String(sql))
    store.exec('COMMIT')
  } finally {
    store.close()
  }
}

/** Every moment said, `by` ms earlier: they are ISO 8601 in UTC, alone or in JSON. */
const moveBack = (home: string, by: number) =>
  rewrite(home, (words) => words.replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z/g, (at) => new Date(Date.parse(at) - by).toISOString()))

/** The plain words a home was seeded in, as the set asked for has them (`words.ts`), and the branch of the task that changed files. */
const harden = (home: string) => {
  const hard = WORDS
  if (hard === undefined) return
  const branch = [`althar/rate-limit-refunds-per-partner`, `althar/${hard.branch}`] as const
  if (home === HOME) {
    git(join(home, PLAIN.project), 'branch', '-m', ...branch)
    git(REMOTE, 'branch', '-m', ...branch)
  }
  const inJson = (words: string) => JSON.stringify(words).slice(1, -1)
  // The longest first, so none is found in another. A project's name is a folder's too, which stays: only where it is kept as a name.
  const phrases = (Object.keys(PLAIN) as Array<keyof typeof PLAIN>)
    .filter((phrase) => phrase !== 'project' && phrase !== 'unused')
    .toSorted((a, b) => PLAIN[b].length - PLAIN[a].length)
    .map((phrase) => [PLAIN[phrase], hard.says[phrase]] as const)
  rewrite(home, (words, table, column) => {
    if (table === 'projects' && column === 'name')
      return words === PLAIN.project ? hard.says.project : words === PLAIN.unused ? hard.says.unused : words
    if (table.startsWith('vocab_')) return words
    const json = /^\s*[[{]/.test(words)
    return [...phrases, branch].reduce(
      (now, [plain, said]) => (json ? now.replaceAll(inJson(plain), () => inJson(said)) : now.replaceAll(plain, () => said)),
      words,
    )
  })
}

const DAYS = 24 * 60 * 60 * 1000

/** How each seeded home is made, where, and the name it is kept by. */
const HOMES: Readonly<Record<Seeded, { readonly home: string; readonly kept: string; readonly seed: () => Promise<void> }>> = {
  seeded: { home: HOME, kept: 'seed', seed },
  waiting: { home: WAITING, kept: 'waiting', seed: seedWaiting },
  busy: { home: BUSY, kept: 'busy', seed: seedBusy },
}

/** A seeded home, as it was left, in its place. */
export const seeded = async (which: Seeded, out: string, reseed: boolean): Promise<string> => {
  const { home, kept: name, seed } = HOMES[which]
  const archive = join(out, `${name}.tar`)
  const said = join(out, `${name}.json`)
  const kept =
    existsSync(said) && existsSync(archive) ? (JSON.parse(readFileSync(said, 'utf8')) as { version: number; home: string }) : undefined
  rmSync(home, { recursive: true, force: true })
  mkdirSync(home, { recursive: true })
  if (reseed || kept?.version !== SEED_VERSION || kept.home !== home) {
    process.stderr.write(`Seeding ${home}…\n`)
    await seed()
    harden(home)
    moveBack(home, 3 * DAYS)
    mkdirSync(out, { recursive: true })
    // Not the links to git, Node and Bun each launch makes in its home.
    tar('-cf', archive, '--exclude=./.e2e-path', '-C', home, '.')
    writeFileSync(said, `${JSON.stringify({ version: SEED_VERSION, home })}\n`)
    rmSync(home, { recursive: true, force: true })
    mkdirSync(home, { recursive: true })
  }
  tar('-xf', archive, '-C', home)
  last = home
  return home
}

/** A home no one has used. */
export const empty = () => {
  rmSync(EMPTY, { recursive: true, force: true })
  mkdirSync(EMPTY, { recursive: true })
  return EMPTY
}

/** The thread of the task titled `title`, in the seeded home put back last. */
export const threadOf = (title: string): string => {
  const store = new DatabaseSync(join(last, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    const found = store
      .prepare(
        "SELECT threads.id AS id FROM threads JOIN tasks ON tasks.id = threads.task_id WHERE threads.kind = 'task' AND tasks.title = ?",
      )
      .get(title)
    if (found === undefined) throw new Error(`No task titled ${title}`)
    return String(found.id)
  } finally {
    store.close()
  }
}
