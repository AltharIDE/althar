import { type ChildProcess, execFileSync, spawn } from 'node:child_process'
import { chmodSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { delimiter, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as sleep } from 'node:timers/promises'
import { pathToFileURL } from 'node:url'

import { afterAll, assert, beforeAll, describe, it } from '@effect/vitest'
import { Effect, type Scope } from 'effect'

import { appNamed, copied, INSTALLED, onNode, packageIn, programOf, resourcesOf, unpacked } from '../../native/scripts/package/carried'
import { signApp, signer } from '../../native/scripts/package/mac'
import { RUNTIME_PROGRAM } from '../../native/scripts/package/program'
import { NEWER, served } from '../../native/scripts/package/served'
import { endSession } from '../../native/scripts/package/session'
import { buildBundles } from '../../native/scripts/package/stage'
import { type Client, clientOver, type Started, started } from './compare'
import { folder } from './folders'

/*
 * The switch rehearsed (docs/plans/native/runtime.md, R6) with the programs as they are packaged, on whichever system this runs:
 * a profile a person used on the TypeScript runtime opened by the one in Rust, and by the TypeScript again after; and one of each
 * on one profile at once; then the app itself, updated while a turn is under way. What either does is held to the other by the scenarios of packages/runtime-conformance, in builds
 * with hooks; these have none, so here it is that nothing is lost and all of it goes on.
 *
 * Packaged runtimes know only this computer's agents, so the fake one stands on the PATH as Qwen Code, which speaks its protocol by
 * itself. It is run where a folder of packages that carry the Rust alone is named (`ALTHAR_PACKAGE_RUNTIME=rust`), for this system,
 * and the TypeScript's is the same app with the bundle in the Rust's place, built from these sources:
 *
 *   ALTHAR_REHEARSED=<…/apps/native/out/dist> \
 *     bunx vp test run --config ../../apps/runtime/compare/vite.config.ts rehearsal     # in packages/runtime
 *
 * The app needs a display (`xvfb-run` on Linux), and on Windows is installed where a person's is.
 */

const PACKAGES = process.env.ALTHAR_REHEARSED ?? ''
const windows = process.platform === 'win32'
const root = join(import.meta.dirname, '../../..')
const FAKE_AGENT = join(root, 'packages/runtime-conformance/dist/fakeAgent.js')
const AGENT = 'qwen-code'
/** Its modes, as it calls them. */
const MODES = 'default,plan,yolo'

type Kind = 'Rust' | 'TypeScript'

/**
 * The fake agent as Qwen Code's own program, which reads its turns from beside the folder it is in. A program and no script, as on
 * Windows an agent is started from nothing else: made by Bun there.
 */
const standIn = (into: string) => {
  const source = join(into, 'qwen.mjs')
  const program = join(into, windows ? 'qwen.exe' : 'qwen')
  writeFileSync(
    source,
    `import { dirname, join } from 'node:path'
if (process.argv.includes('--version')) { console.log('0.99.0'); process.exit(0) }
process.env.ALTHAR_FAKE_AGENT_SCRIPT = join(dirname(${windows ? 'process.execPath' : 'process.argv[2]'}), '..', 'turns.json')
process.env.ALTHAR_FAKE_MODES = '${MODES}'
await import(${JSON.stringify(windows ? FAKE_AGENT : pathToFileURL(FAKE_AGENT).href)})
`,
  )
  if (windows) execFileSync('bun', ['build', '--compile', source, '--outfile', program], { stdio: 'inherit' })
  else writeFileSync(program, `#!/bin/sh\nexec '${process.execPath}' '${source}' "$0" "$@"\n`, { mode: 0o755 })
  return program
}

/** The packaged app on each, unpacked once for all of these. */
const apps = (() => {
  let at: Readonly<Record<Kind | 'agent', string>> | undefined
  return () => {
    if (at !== undefined) return at
    const into = realpathSync(folder('apps'))
    const made = { Rust: join(into, appNamed('Rust')), TypeScript: join(into, appNamed('TypeScript')) }
    unpacked(PACKAGES, made.Rust, join(into, 'scratch'))
    copied(made.Rust, made.TypeScript)
    buildBundles()
    onNode(made.TypeScript)
    execFileSync(process.execPath, [join(root, 'node_modules/vite-plus/bin/vp'), 'build', '--config', 'vite.agent.config.ts'], {
      cwd: join(root, 'packages/runtime-conformance'),
      stdio: 'inherit',
    })
    return (at = { ...made, agent: standIn(into) })
  }
})()

/** The runtime's program in each, and the Node beside it. */
const runtimeOf = (kind: Kind): { readonly node: string; readonly run: readonly [string, ...ReadonlyArray<string>] } => {
  const resources = resourcesOf(apps()[kind])
  const node = join(resources, 'node', 'bin', windows ? 'node.exe' : 'node')
  const program = join(resources, 'runtime', RUNTIME_PROGRAM)
  return {
    node,
    run: kind === 'Rust' ? [program] : [node, '--use-system-ca', '--max-semi-space-size=4', join(resources, 'runtime', 'runtime.js')],
  }
}

/** A person's home, with their repository, and the agent on their PATH. */
const personsHome = () => {
  const at = realpathSync(folder('rehearsed'))
  const inside = (name: string) => join(at, name)
  for (const name of ['home', 'bin', 'worktrees', 'logs', 'books/ledger']) mkdirSync(inside(name), { recursive: true })
  const turns = inside('turns.json')
  copyFileSync(apps().agent, join(inside('bin'), windows ? 'qwen.exe' : 'qwen'))
  const gitconfig = join(inside('home'), '.gitconfig')
  writeFileSync(gitconfig, '[user]\n\tname = Test\n\temail = test@althar.test\n[init]\n\tdefaultBranch = main\n')
  const env = {
    ...(windows
      ? Object.fromEntries(Object.entries(process.env).filter((one): one is [string, string] => one[1] !== undefined))
      : { LANG: 'C.UTF-8', SHELL: '/bin/sh' }),
    PATH: [inside('bin'), process.env.PATH ?? ''].join(delimiter),
    HOME: inside('home'),
    USERPROFILE: inside('home'),
    GIT_CONFIG_GLOBAL: gitconfig,
    ALTHAR_AGENT_HOME: inside('home'),
    ALTHAR_LOGS: inside('logs'),
    ALTHAR_ACCOUNTS: '0',
    ALTHAR_DEVELOPMENT: '0',
  }
  const git = (...args: ReadonlyArray<string>) =>
    execFileSync('git', args, { cwd: inside('books/ledger'), env: { ...process.env, ...env } })
  writeFileSync(join(inside('books/ledger'), 'one.ts'), 'export {}\n')
  git('init', '-q')
  git('add', '.')
  git('commit', '-q', '-m', 'Start')
  return {
    books: inside('books'),
    profile: inside('profile'),
    worktrees: inside('worktrees'),
    env,
    /** What the agent does in its next turns, by role. */
    plays: (script: Readonly<Record<string, ReadonlyArray<ReadonlyArray<unknown>>>>) => {
      // What an agent before left of its own (fileScript.ts).
      rmSync(`${turns}.left`, { force: true })
      writeFileSync(turns, JSON.stringify(script))
    },
  }
}
type Home = ReturnType<typeof personsHome>

interface Opened {
  readonly runtime: Started
  readonly client: Client
}

/** The runtimes that haven't ended: one a part left behind as it failed would hold the whole run open. */
const going = new Set<number>()
afterAll(() => going.forEach((pid) => process.kill(pid, 'SIGKILL')))

const launched = (home: Home, kind: Kind) => {
  const { node, run } = runtimeOf(kind)
  const runtime = started(
    home.profile,
    home.worktrees,
    { ...home.env, ALTHAR_NODE: node, ALTHAR_PACKAGES: join(resourcesOf(apps()[kind]), 'runtime') },
    run,
  )
  going.add(runtime.pid)
  void runtime.exited.then(() => going.delete(runtime.pid))
  return runtime
}

/** One of them on the profile, as the app has it, until `does` is over; then it is quit, whatever is under way. */
const on = <A>(home: Home, kind: Kind, does: (opened: Opened) => Effect.Effect<A, unknown, Scope.Scope>) =>
  Effect.scoped(
    Effect.gen(function* () {
      const runtime = launched(home, kind)
      const done = yield* Effect.exit(
        Effect.gen(function* () {
          yield* Effect.promise(() => runtime.message('runtime-ready'))
          runtime.post({ type: 'online', online: true })
          runtime.post({ type: 'first-screen' })
          return yield* does({ runtime, client: yield* clientOver(runtime.open()) })
        }),
      )
      runtime.post({ type: 'shutdown' })
      const code = yield* Effect.promise(() => runtime.exited)
      if (done._tag === 'Failure') process.stderr.write(`${kind}:\n${runtime.log().slice(-6000)}\n`)
      const given = yield* done
      assert.strictEqual(code, 0, runtime.log())
      assert.deepStrictEqual(
        runtime
          .log()
          .split('\n')
          .filter((line) => /level=(?:ERROR|FATAL)|panicked/.test(line)),
        [],
      )
      return given
    }),
  )

/** Asks until it holds. */
const until = <A>(what: string, ask: Effect.Effect<A, unknown>, holds: (answer: A) => boolean) =>
  Effect.gen(function* () {
    for (let tried = 0; tried < 600; tried += 1) {
      const answer = yield* ask
      if (holds(answer)) return answer
      yield* Effect.promise(() => sleep(100))
      if (tried === 599) process.stderr.write(`${what}: ${JSON.stringify(answer).slice(0, 4000)}\n`)
    }
    return yield* Effect.fail(new Error(`It never came to: ${what}`))
  })

let commands = 0
const commandId = () => `cmd_${(commands += 1).toString(16).padStart(32, '0')}`

/** Everything an answer says, as one text. */
const text = (answer: unknown) => JSON.stringify(answer)
/** Waits until a thread, or a project's coordinator, says this. */
const says = (client: Client, threadId: string, said: string) =>
  until(`“${said}” in ${threadId}`, client.GetThread({ threadId, limit: 200 }), (answer) => text(answer).includes(said))
const coordinatorSays = (client: Client, projectId: string, said: string) =>
  until(`“${said}” of the coordinator`, client.GetCoordinator({ projectId, limit: 200 }), (answer) => text(answer).includes(said))

/** A project with one repository, its person's agent, and what the person had of it. */
interface Had {
  readonly projectId: string
  readonly coordinator: string
  readonly rounding: { readonly id: string; readonly threadId: string }
  readonly receipts: { readonly id: string; readonly threadId: string }
  readonly automationId: string
}

const step = { key: 'implement', agentId: AGENT, model: null, skipped: false } as const
/** A turn that goes on until something stops it. */
const atWork = (said: string) => [{ say: said }, { steered: 'takes' }]
const asks = (client: Client, threadId: string, body: string) =>
  client.Send({ commandId: commandId(), threadId, body, disposition: 'after_current' })

/** The rows a switch may take nothing from: each table's keys, and the words of what was said. */
const rowsOf = (home: Home) => {
  const store = new DatabaseSync(join(home.profile, 'althar.sqlite'), { readOnly: true })
  try {
    const all = (sql: string) =>
      store
        .prepare(sql)
        .all()
        .map((row) => Object.values(row).join(' › '))
    return {
      projects: all('SELECT id, name FROM projects ORDER BY id'),
      tasks: all('SELECT id, title FROM tasks ORDER BY id'),
      threads: all('SELECT id, kind FROM threads ORDER BY id'),
      said: all(`SELECT id, kind FROM thread_items ORDER BY id`),
      inputs: all('SELECT id, body FROM user_inputs ORDER BY id'),
      runs: all('SELECT id FROM runs ORDER BY id'),
      automations: all('SELECT id FROM automations ORDER BY id'),
      accounts: all('SELECT id, name, home FROM agent_accounts ORDER BY id'),
      changes: all('SELECT id FROM record_events ORDER BY id'),
    }
  } finally {
    store.close()
  }
}
type Rows = ReturnType<typeof rowsOf>

/** All there was is there still, and the store is whole. */
const lostNothing = (home: Home, before: Rows) => {
  const now = rowsOf(home)
  for (const [table, rows] of Object.entries(before)) {
    const there = new Set(now[table as keyof Rows])
    assert.deepStrictEqual(
      rows.filter((row) => !there.has(row)),
      [],
      `what is gone of ${table}`,
    )
  }
  const store = new DatabaseSync(join(home.profile, 'althar.sqlite'), { readOnly: true })
  try {
    assert.deepStrictEqual(store.prepare('PRAGMA integrity_check').all().map(Object.values), [['ok']])
    assert.deepStrictEqual(store.prepare('PRAGMA foreign_key_check').all(), [])
  } finally {
    store.close()
  }
  return now
}

const foldersOf = (folderOf: string): ReadonlyArray<string> =>
  readdirSync(folderOf, { recursive: true, encoding: 'utf8' }).filter((name) => name.endsWith('two.ts'))

/** Waits for what a file or a folder comes to, which no runtime here is asked for. */
const comes = async (what: string, holds: () => boolean, seconds = 120) => {
  for (const by = Date.now() + seconds * 1000; Date.now() < by; await sleep(200)) if (holds()) return
  assert.fail(`It never came to: ${what}`)
}

/** Whether a thread of the store says this, read beside whoever has it. */
const isSaid = (home: Home, threadId: string, said: string) => {
  const store = new DatabaseSync(join(home.profile, 'althar.sqlite'), { readOnly: true })
  try {
    store.exec('PRAGMA busy_timeout = 2000')
    return store.prepare('SELECT 1 FROM thread_items WHERE thread_id = ? AND instr(content, ?) > 0').get(threadId, said) !== undefined
  } finally {
    store.close()
  }
}

/** The app where a person has it, on the runtime it is to be updated from, and the update its feed gives. */
const installed = (kind: Kind, at: string) => {
  if (windows) {
    // The installer's own place, as the update goes there.
    rmSync(INSTALLED, { recursive: true, force: true })
    copied(apps()[kind], INSTALLED)
    return { program: programOf(INSTALLED), resources: () => resourcesOf(INSTALLED), file: packageIn(PACKAGES, '-setup.exe'), env: {} }
  }
  if (process.platform === 'darwin') {
    const app = join(at, 'Althar.app')
    copied(apps()[kind], app)
    const newer = join(at, 'newer', 'Althar.app')
    mkdirSync(join(at, 'newer'))
    copied(apps().Rust, newer)
    for (const said of ['CFBundleShortVersionString', 'CFBundleVersion'])
      execFileSync('plutil', ['-replace', said, '-string', NEWER, join(newer, 'Contents', 'Info.plist')])
    signApp(newer, signer(), process.arch)
    const file = join(at, `Althar-${NEWER}-${process.arch}-mac.zip`)
    execFileSync('ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', newer, file])
    return { program: programOf(app), resources: () => resourcesOf(app), file, env: {} }
  }
  // An AppImage says where it is, and the update takes its place: what runs until then is the same app, unpacked.
  const image = join(at, 'Althar.AppImage')
  writeFileSync(image, 'the version before')
  const file = packageIn(PACKAGES, '.AppImage')
  return {
    program: programOf(apps()[kind]),
    after: image,
    resources: () => (readFileSync(image).length > 1_000 ? resourcesOf(apps().Rust) : resourcesOf(apps()[kind])),
    file,
    env: { APPIMAGE: image },
  }
}

/**
 * Opens the app on the profile, where its agent is carried on; brings its update down; quits it as the person does with work
 * under way, which installs it; and opens what is there then, the agent carried on again.
 */
const updated = async (home: Home, from: Kind, threadId: string) => {
  const at = realpathSync(folder('installed'))
  const place = installed(from, at)
  const feed = await served(place.file, process.arch)
  writeFileSync(join(home.profile, 'desktop.json'), JSON.stringify({ keepWorkingOnClose: false, openAtLogin: false }))
  const log = (name: 'main' | 'runtime') => {
    const file = join(home.profile, 'logs', `${name}.log`)
    return existsSync(file) ? readFileSync(file, 'utf8') : ''
  }
  const open = (program: string, more: Readonly<Record<string, string>>) => {
    const env: NodeJS.ProcessEnv = {
      ...process.env,
      ...home.env,
      // The person's own, where a keychain and a display are found by it.
      HOME: process.env.HOME,
      USERPROFILE: process.env.USERPROFILE,
      ALTHAR_PROFILE: home.profile,
      ALTHAR_WORKTREES: home.worktrees,
      ALTHAR_UPDATE_FEED: feed.url,
      XDG_CACHE_HOME: join(at, 'cache'),
      DO_NOT_TRACK: '1',
      APPIMAGE_EXTRACT_AND_RUN: '1',
      ...more,
    }
    for (const name of ['ALTHAR_NODE', 'ALTHAR_RUNTIME', 'ALTHAR_LOGS', 'ALTHAR_DEVELOPMENT', 'NODE_OPTIONS']) delete env[name]
    const since = log('main').length
    const child = spawn(program, [], { env, stdio: ['ignore', 'ignore', 'inherit'] })
    opened.push({ child, from: since })
    return { child, from: since }
  }
  const opened: Array<{ readonly child: ChildProcess; readonly from: number }> = []
  const ended = (child: ChildProcess) => child.exitCode !== null || child.signalCode !== null
  const pidOf = (since: number) => Number(/message="Althar started".* pid=(\d+)/.exec(log('main').slice(since))?.[1])
  /** Quits it while a turn is under way: asked, and the person's yes, which a second Quit is (`quit/mod.rs`). */
  const quit = async ({ child, from: since }: ReturnType<typeof open>) => {
    const pid = pidOf(since)
    if (windows) assert.isTrue(endSession(pid))
    else {
      process.kill(pid, 'SIGTERM')
      await sleep(3_000)
      if (!ended(child)) process.kill(pid, 'SIGINT')
    }
    await comes('the app quit', () => log('main').slice(since).includes('message="Althar quit"') && ended(child), 90)
  }
  try {
    home.plays({ lead: [atWork('At it, in the app.')] })
    const first = open(place.program, place.env)
    await comes('the turn carried on in the app', () => isSaid(home, threadId, 'At it, in the app.'))
    await comes('the update brought down', () => log('main').slice(first.from).includes('message="Update ready"'), 180)
    await quit(first)
    await comes('the one on the Rust in its place', () => existsSync(join(place.resources(), 'runtime', RUNTIME_PROGRAM)))
    await comes('the bundle gone', () => !existsSync(join(place.resources(), 'runtime', 'runtime.js')))
    assert.notInclude(log('main').slice(first.from), 'Update not installed')
    if (windows) await comes('the installer over', () => !execFileSync('tasklist', { encoding: 'utf8' }).toLowerCase().includes('-setup'))

    home.plays({ lead: [atWork('At it again, after the update.')] })
    if (place.after !== undefined) chmodSync(place.after, 0o755)
    const ran = log('runtime').length
    const second = open(place.after ?? place.program, {})
    await comes('the turn carried on after the update', () => isSaid(home, threadId, 'At it again, after the update.'))
    // The Rust's own first word: the TypeScript's says which of its services began.
    assert.notInclude(log('runtime').slice(ran), 'stage=services')
    await quit(second)
  } catch (failed) {
    process.stderr.write(`main.log:\n${log('main').slice(-5000)}\nruntime.log:\n${log('runtime').slice(-5000)}\n`)
    // One that never came to what was waited for is open still: an AppImage's own process by the log, as it runs the app as its child.
    for (const { child, from: since } of opened)
      for (const pid of ended(child) ? [] : [pidOf(since), child.pid ?? 0])
        try {
          if (pid > 1) process.kill(pid, 'SIGKILL')
        } catch {
          // Gone meanwhile.
        }
    throw failed
  } finally {
    feed.close()
  }
}

describe.skipIf(PACKAGES === '')('the switch', () => {
  beforeAll(() => void apps(), 15 * 60_000)

  it.live(
    'a profile used on the TypeScript runtime is all there on the Rust and goes on, and on the TypeScript again after',
    () =>
      Effect.gen(function* () {
        const home = personsHome()
        home.plays({
          coordinator: [[{ say: 'Amounts are in cents.' }]],
          lead: [[{ commit: 'two.ts', message: 'Round the tax' }, ...atWork('Rounding, on the TypeScript.')]],
        })

        // A person's things, made on the TypeScript's: a project, its coordinator asked, an account, an automation that is on, a
        // task at work in its worktree, and one held whole as the computer is offline. Quit with the turn under way.
        const had = yield* on(home, 'TypeScript', ({ runtime, client }) =>
          Effect.gen(function* () {
            const { grant } = yield* client.GrantWorkspaceFolder({ path: home.books })
            const project = yield* client.OpenProject({ commandId: commandId(), grant })
            const coordinator = project.coordinatorThreadId ?? assert.fail('no coordinator')
            yield* client.StartSession({ commandId: commandId(), threadId: coordinator, agentId: AGENT })
            yield* asks(client, coordinator, 'What are amounts in?')
            yield* coordinatorSays(client, project.id, 'Amounts are in cents.')
            yield* client.AddAccount({ commandId: commandId(), agentId: 'codex', name: 'Work' })
            const { automationId } = yield* client.MakeAutomation({
              commandId: commandId(),
              projectId: project.id,
              on: true,
              definition: {
                name: 'Release notes',
                prompt: 'Write release notes from what merged this week.',
                // Not for days yet.
                schedule: { every: 'week', days: [(((new Date().getDay() + 3) % 7) + 1) as 1], at: '17:00' },
                zone: 'Europe/London',
                lead: { agentId: AGENT, model: null },
                work: { kind: 'task', review: null, end: null },
                allowEverything: true,
                minutes: 45,
                late: 'skip',
              },
            })
            const start = (title: string) =>
              client.StartTask({ commandId: commandId(), projectId: project.id, title, steps: [step], repositories: ['ledger'] })
            const rounding = yield* start('Round the amounts')
            yield* says(client, rounding.threadId, 'Rounding, on the TypeScript.')
            runtime.post({ type: 'online', online: false })
            const receipts = yield* start('Sort the receipts')
            return { projectId: project.id, coordinator, rounding, receipts, automationId } satisfies Had
          }),
        )
        // Its sign-in is a file in the account's own home, which no runtime may touch.
        const [account = ''] = readdirSync(join(home.profile, 'accounts'))
        const signIn = join(home.profile, 'accounts', account, 'auth.json')
        writeFileSync(signIn, '{"kept":"made-up-for-a-test"}')

        /** What each launch after finds of it, and goes on with. */
        const goesOn = (
          kind: Kind,
          turns: ReadonlyArray<ReadonlyArray<unknown>>,
          looks: (opened: Opened) => Effect.Effect<void, unknown>,
        ) =>
          Effect.gen(function* () {
            const before = rowsOf(home)
            home.plays({ coordinator: [[{ say: `Cents still, on the ${kind}.` }]], lead: turns })
            yield* on(home, kind, (opened) =>
              Effect.gen(function* () {
                const { client } = opened
                const { projects } = yield* client.ListProjects()
                assert.include(
                  projects.map(({ id }) => id),
                  had.projectId,
                )
                const board = text(yield* client.GetBoard({ projectId: had.projectId }))
                for (const title of ['Round the amounts', 'Sort the receipts']) assert.include(board, title)
                assert.include(text(yield* client.GetCoordinator({ projectId: had.projectId, limit: 200 })), 'Amounts are in cents.')
                assert.include(
                  text(yield* client.GetThread({ threadId: had.rounding.threadId, limit: 200 })),
                  'Rounding, on the TypeScript.',
                )
                const { automations } = yield* client.GetAutomations({ projectId: had.projectId })
                assert.include(text(automations), 'Release notes')
                assert.include(text(yield* client.Status({})), '"Work"')
                yield* asks(client, had.coordinator, `And on the ${kind}?`)
                yield* coordinatorSays(client, had.projectId, `Cents still, on the ${kind}.`)
                yield* looks(opened)
              }),
            )
            lostNothing(home, before)
            assert.strictEqual(readFileSync(signIn, 'utf8'), '{"kept":"made-up-for-a-test"}')
          })

        // On the Rust: the turn that was cut is carried on, the held task starts, and the automation runs when told to. It is quit
        // with that task's turn under way, for the TypeScript to carry on.
        yield* goesOn('Rust', [atWork('At it, on the Rust.'), atWork('At it, on the Rust.'), atWork('At it, on the Rust.')], ({ client }) =>
          Effect.gen(function* () {
            yield* says(client, had.rounding.threadId, 'At it, on the Rust.')
            // A small computer has one lead at work at a time: the person stops this one, and the other has its place.
            yield* client.StopSession({ commandId: commandId(), threadId: had.rounding.threadId })
            yield* says(client, had.receipts.threadId, 'At it, on the Rust.')
            yield* client.RunAutomationNow({ commandId: commandId(), automationId: had.automationId })
            yield* until('a run of the automation', client.GetAutomation({ automationId: had.automationId }), (answer) =>
              text(answer).includes('"title":"Release notes, '),
            )
          }),
        )
        assert.isNotEmpty(foldersOf(home.worktrees), 'the lead’s commit in its worktree')

        yield* goesOn(
          'TypeScript',
          Array.from({ length: 3 }, () => atWork('Back at it.')),
          ({ client }) => says(client, had.receipts.threadId, 'Back at it.').pipe(Effect.asVoid),
        )
      }),
    10 * 60_000,
  )

  for (const [holder, other] of [
    ['TypeScript', 'Rust'],
    ['Rust', 'TypeScript'],
  ] as const)
    it.live(
      `the ${other}, opened on a profile the ${holder} has, is refused in words, and opens it once that one is gone`,
      () =>
        Effect.gen(function* () {
          const home = personsHome()
          yield* on(home, holder, ({ client }) =>
            Effect.gen(function* () {
              const second = launched(home, other)
              const { reason } = yield* Effect.promise(() => second.message('profile-in-use'))
              assert.strictEqual(reason, 'Another copy of Althar is using this profile.')
              assert.isFalse(second.said.some(({ type }) => type === 'runtime-ready'))
              second.post({ type: 'shutdown' })
              assert.strictEqual(yield* Effect.promise(() => second.exited), 0, second.log())
              // The one that has it goes on.
              const { grant } = yield* client.GrantWorkspaceFolder({ path: home.books })
              yield* client.OpenProject({ commandId: commandId(), grant })
            }),
          )
          const before = rowsOf(home)
          yield* on(home, other, ({ client }) =>
            Effect.map(client.ListProjects(), ({ projects }) => assert.include(text(projects), 'books')),
          )
          lostNothing(home, before)
        }),
      5 * 60_000,
    )

  for (const from of ['TypeScript', 'Rust'] as const)
    it.live(
      `the app on the ${from}, updated into the one on the Rust with a turn under way, which goes on`,
      () =>
        Effect.gen(function* () {
          const home = personsHome()
          home.plays({ lead: [[{ commit: 'two.ts', message: 'Round the tax' }, ...atWork('Rounding, before.')]] })
          const rounding = yield* on(home, 'TypeScript', ({ client }) =>
            Effect.gen(function* () {
              const { grant } = yield* client.GrantWorkspaceFolder({ path: home.books })
              const project = yield* client.OpenProject({ commandId: commandId(), grant })
              const task = yield* client.StartTask({
                commandId: commandId(),
                projectId: project.id,
                title: 'Round the amounts',
                steps: [step],
                repositories: ['ledger'],
              })
              yield* says(client, task.threadId, 'Rounding, before.')
              return task
            }),
          )
          const before = rowsOf(home)
          yield* Effect.promise(() => updated(home, from, rounding.threadId))
          lostNothing(home, before)
        }),
      10 * 60_000,
    )
})
