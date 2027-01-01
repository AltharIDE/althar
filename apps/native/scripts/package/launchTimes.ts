import { execFileSync, spawn, spawnSync } from 'node:child_process'
import {
  appendFileSync,
  cpSync,
  existsSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

import { startupProfile } from '../../../desktop/e2e/startupProfile'
import { signApp, signer } from './mac.ts'
import { RUNTIME_PROGRAM } from './program.ts'
import { endSession } from './session.ts'
import { buildBundles, desktop } from './stage.ts'

/*
 * How long a packaged Althar takes from its start to its first screen, on the runtime in Rust and on the TypeScript's, on the
 * system it runs on. The very same app both times: a package that carries the Rust alone (`ALTHAR_PACKAGE_RUNTIME=rust`), as it
 * was made, and a copy of it with the bundle in the Rust's place, which it then runs on the Node it has.
 *
 *   bun scripts/package/launchTimes.ts <the folder of the packages> [times] [firsts]
 *
 * Each on its own copy of the start-up profile (24 projects, 1,200 tasks), opened once first, not counted, so its cards and V8's
 * compiled code are kept; then by turns. Its own log says when it reached each step (crates/shell/src/diagnostics/launch.rs), and
 * the first is counted from before the process was made. `ALTHAR_BUILDS` (`thin=<a program>,…`) times other builds of the Rust
 * too, each in a copy of the app, and what every runtime holds in memory at rest is then read as well.
 *
 * `firsts`, on a Mac, is how many fresh copies of each are opened for the first time, by turns in both orders: signed anew, as the
 * first launch of a new version is, and a plain copy of one that has run; and each program is started alone, to tell what the
 * system takes for one it hasn't seen.
 *
 * It gates nothing: a runner's times move. It asks for the bundle to be
 * built from the packages' own commit, for the two to speak one wire, and for a Bun with `node:sqlite`.
 */

const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'
const packages = resolve(process.argv[2] ?? join(import.meta.dirname, '..', '..', 'out', 'dist'))
const times = Number(process.argv[3] ?? 10)
const firsts = mac ? Number(process.argv[4] ?? 0) : 0
/** How long an app is left before what its runtime holds is read. */
const RESTS = 30_000
/** How long the launch not counted stays open: the TypeScript runtime writes its compiled code 5 s after it opens. */
const SETTLES = 12_000
const STEPS = ['runtime-start', 'runtime-entry', 'runtime-ready', 'first-screen-drawn'] as const
type Times = Record<(typeof STEPS)[number], number>

const home = realpathSync(mkdtempSync(join(tmpdir(), 'althar-launches-')))
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms))
const until = async (holds: () => boolean, seconds: number) => {
  const by = Date.now() + seconds * 1000
  while (!holds() && Date.now() < by) await sleep(100)
  return holds()
}
const read = (path: string) => (existsSync(path) ? readFileSync(path, 'utf8') : '')
const made = (end: string) => {
  const name = readdirSync(packages).find((one) => one.endsWith(end))
  if (name === undefined) throw new Error(`No ${end} in ${packages}`)
  return join(packages, name)
}

/** The app in `folder`, out of its package. */
const unpacked = (folder: string) => {
  if (windows) {
    execFileSync(made('-setup.exe'), ['/S'], { stdio: 'inherit' })
    cpSync(join(process.env.LOCALAPPDATA ?? '', 'Programs', 'althar'), folder, { recursive: true })
  } else if (mac) {
    const volume = join(home, 'volume')
    execFileSync('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', volume, made(`${process.arch}.dmg`)], { stdio: 'inherit' })
    execFileSync('ditto', [join(volume, 'Althar.app'), folder])
    execFileSync('hdiutil', ['detach', volume], { stdio: 'inherit' })
  } else {
    execFileSync('dpkg-deb', ['-x', made('.deb'), join(home, 'deb')])
    cpSync(join(home, 'deb', 'opt', 'Althar'), folder, { recursive: true })
  }
}
const programOf = (folder: string) => join(folder, ...(mac ? ['Contents', 'MacOS', 'Althar'] : [windows ? 'Althar.exe' : 'althar']))
const resourcesOf = (folder: string) => join(folder, ...(mac ? ['Contents', 'Resources'] : ['resources']))

/** Puts the bundle, and what it alone loads, where the Rust was. */
const onNode = (folder: string) => {
  const resources = resourcesOf(folder)
  rmSync(join(resources, 'runtime', RUNTIME_PROGRAM))
  buildBundles()
  for (const name of ['runtime', 'assets'])
    cpSync(join(desktop, 'dist', name), join(resources, name), { recursive: true, filter: (path) => !path.endsWith('.map') })
  const pty = join('node_modules', 'node-pty')
  cpSync(realpathSync(join(desktop, pty)), join(resources, pty), { recursive: true, dereference: true })
  if (mac) signApp(folder, signer(), process.arch)
}

/** Opens it until its first screen, and closes it: how long each step took, from before its process was made. */
const launch = async (folder: string, profile: string, stays: number, rested?: (runtime: number) => void): Promise<Times> => {
  const main = join(profile, 'logs', 'main.log')
  const own = join(profile, 'logs', 'runtime.log')
  const had = { main: read(main).length, own: read(own).length }
  const said = () => read(main).slice(had.main)
  const env: NodeJS.ProcessEnv = {
    ...process.env,
    PATH: windows ? String.raw`C:\Windows\System32;C:\Windows` : '/usr/bin:/bin:/usr/sbin:/sbin',
    ALTHAR_PROFILE: profile,
    ALTHAR_WORKTREES: join(profile, 'worktrees'),
    XDG_CACHE_HOME: join(profile, 'cache'),
    DO_NOT_TRACK: '1',
    // Nobody there: a launch looks for no update.
    ALTHAR_UPDATE_FEED: 'http://127.0.0.1:47999/',
  }
  for (const name of ['ALTHAR_NODE', 'ALTHAR_RUNTIME', 'NODE_OPTIONS']) delete env[name]
  const began = Date.now()
  const child = spawn(programOf(folder), [], { env, stdio: ['ignore', 'ignore', 'inherit'] })
  const at = (stage: string) => {
    // The runtime's first word is in its own log: what is between is the system starting the program.
    const line = (stage === 'runtime-entry' ? read(own).slice(had.own) : said()).split('\n').find((one) => one.includes(`stage=${stage} `))
    return line === undefined ? Number.NaN : Date.parse(line.slice(0, line.indexOf(' '))) - began
  }
  const gone = () => child.exitCode !== null || child.signalCode !== null
  try {
    if (!(await until(() => !Number.isNaN(at('first-screen-drawn')) || gone(), 150)) || gone())
      throw new Error(`No first screen:\n${said()}\n${read(join(profile, 'logs', 'runtime.log')).slice(-4000)}`)
    await sleep(stays)
    rested?.(Number(/message="Runtime started" pid=(\d+)/.exec(said())?.[1]))
    return Object.fromEntries(STEPS.map((stage) => [stage, at(stage)])) as Times
  } finally {
    if (!gone()) {
      if (windows) endSession(child.pid ?? 0)
      else child.kill('SIGTERM')
      if (!(await until(gone, 60))) child.kill('SIGKILL')
    }
  }
}

const at = (name: string) => join(home, `${name}${mac ? '.app' : ''}`)
const copied = (from: string, to: string) => {
  // A Mac's bundle with all it has on it.
  if (mac) execFileSync('ditto', [from, to])
  else cpSync(from, to, { recursive: true })
}
unpacked(at('Rust'))
const packaged = join(resourcesOf(at('Rust')), 'runtime', RUNTIME_PROGRAM)
if (!existsSync(packaged)) throw new Error('The packages carry no runtime in Rust')
const others = (process.env.ALTHAR_BUILDS ?? '').split(',').filter((one) => one !== '')
const NAMES = ['Rust']
for (const other of others) {
  const name = `Rust-${other.slice(0, other.indexOf('='))}`
  copied(at('Rust'), at(name))
  cpSync(resolve(other.slice(other.indexOf('=') + 1)), join(resourcesOf(at(name)), 'runtime', RUNTIME_PROGRAM))
  if (mac) signApp(at(name), signer(), process.arch)
  NAMES.push(name)
}
copied(at('Rust'), at('TypeScript'))
onNode(at('TypeScript'))
NAMES.push('TypeScript')
for (const name of NAMES.slice(0, -1))
  process.stdout.write(
    `${name}'s program: ${(statSync(join(resourcesOf(at(name)), 'runtime', RUNTIME_PROGRAM)).size / 1e6).toFixed(1)} MB\n`,
  )

if (mac) {
  // The system's SQLite, which Bun opens on a Mac, can't make the store.
  const { Database } = await import('bun:sqlite')
  Database.setCustomSQLite(join(execFileSync('brew', ['--prefix', 'sqlite'], { encoding: 'utf8' }).trim(), 'lib', 'libsqlite3.dylib'))
}
const seeded = await startupProfile(join(home, 'seeded'))
// Closing it quits it, and work is nobody's here to be asked about.
writeFileSync(join(seeded, 'desktop.json'), JSON.stringify({ keepWorkingOnClose: false, openAtLogin: false }))
const profileOf = (name: string) => join(home, `profile-${name}`)

/**
 * On a Mac, what the runtime does as it starts for the first time on this computer: where its threads stand, sampled, and the
 * programs it starts, each by when it was first and last seen. In `ALTHAR_LOOKED`, a folder.
 */
const looked = async (into: string, ready: () => boolean) => {
  const began = Date.now()
  const seen = new Map<string, readonly [number, number]>()
  let sampling = false
  while (!ready() && Date.now() - began < 20_000) {
    const all = spawnSync('ps', ['-axo', 'pid=,ppid=,command='], { encoding: 'utf8' }).stdout.split('\n')
    const rows = all.flatMap((line) => {
      const [, pid, parent, command] = /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line) ?? []
      return pid === undefined ? [] : [{ pid, parent, command: command ?? '' }]
    })
    const runtime = rows.find(({ command }) => command.startsWith(home) && /runtime\/(?:althar-runtime|runtime\.js)/.test(command))
    if (runtime !== undefined) {
      if (!sampling) spawn('sample', [runtime.pid, '6', '5', '-mayDie', '-file', join(into, 'sample.txt')], { stdio: 'ignore' })
      sampling = true
      for (const { pid, parent, command } of rows)
        if (parent === runtime.pid) {
          const key = `${pid} ${command.slice(0, 160)}`
          seen.set(key, [seen.get(key)?.[0] ?? Date.now() - began, Date.now() - began])
        }
    }
    await sleep(25)
  }
  await sleep(8_000)
  writeFileSync(join(into, 'started.txt'), [...seen].map(([key, [from, to]]) => `${from}–${to} ms  ${key}`).join('\n'))
}
// Whichever is opened first pays for what the computer does once: `ALTHAR_FIRST` says which.
const asked = process.env.ALTHAR_FIRST ?? ''
for (const name of NAMES.toSorted((a, b) => Number(b === asked) - Number(a === asked))) {
  cpSync(seeded, profileOf(name), { recursive: true })
  const into = process.env.ALTHAR_LOOKED ?? ''
  const own = join(profileOf(name), 'logs', 'runtime.log')
  const looks = mac && into !== '' && name === asked ? looked(into, () => read(own).includes('Runtime ready')) : undefined
  const first = await launch(at(name), profileOf(name), SETTLES)
  await looks
  if (looks !== undefined) cpSync(own, join(into, 'runtime.log'))
  process.stdout.write(`${name}, not counted: ${JSON.stringify(first)}\n`)
}

const say = (lines: ReadonlyArray<string>) => {
  const text = `${lines.join('\n')}\n\n`
  process.stdout.write(text)
  if (process.env.GITHUB_STEP_SUMMARY !== undefined) appendFileSync(process.env.GITHUB_STEP_SUMMARY, text)
}
const middle = (values: ReadonlyArray<number>) => {
  const sorted = values.toSorted((a, b) => a - b)
  return `${sorted[Math.floor((sorted.length - 1) / 2)]} (${sorted[0]}–${sorted.at(-1)})`
}
/** The names in turn, each round the other way about. */
const turns = (round: number) => (round % 2 === 0 ? NAMES : NAMES.toReversed())
const byName = <T>() => new Map(NAMES.map((name) => [name, [] as Array<T>]))
const table = (what: string, all: ReadonlyMap<string, ReadonlyArray<Times>>) =>
  say([
    `${what}, ${process.platform} ${process.arch}, ms from its start: median (least–most)`,
    '',
    '| Runtime | Runtime started | Its first word | Runtime ready | First screen |',
    '|---|---:|---:|---:|---:|',
    ...[...all].map(([name, runs]) => `| ${name} | ${STEPS.map((stage) => middle(runs.map((one) => one[stage]))).join(' | ')} |`),
  ])

const all = byName<Times>()
for (let round = 0; round < times; round += 1)
  for (const name of turns(round)) all.get(name)?.push(await launch(at(name), profileOf(name), 1_000))
table(`Launches of the packaged app, ${times} of each`, all)

if (others.length > 0 && !windows) {
  const held = byName<number>()
  /** What the runtime holds in MB, as each system counts what is a process's own. */
  const holds = (pid: number) => {
    if (!mac) return Number(/^Pss:\s+(\d+) kB/m.exec(readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8'))?.[1]) / 1024
    const said = execFileSync('top', ['-l', '1', '-pid', String(pid), '-stats', 'mem'], { encoding: 'utf8' })
    const [, size = '', unit] = /^(\d+)([KMG])[+-]?\s*$/m.exec(said) ?? []
    return Number(size) * (unit === 'G' ? 1024 : unit === 'K' ? 1 / 1024 : 1)
  }
  for (let round = 0; round < 5; round += 1)
    for (const name of turns(round)) await launch(at(name), profileOf(name), RESTS, (pid) => held.get(name)?.push(Math.round(holds(pid))))
  say([
    `MB the runtime holds ${RESTS / 1000} s after its first screen`,
    '',
    ...[...held].map(([name, sizes]) => `- ${name}: ${middle(sizes)}`),
  ])
}

if (firsts > 0) {
  /** Signs a program as nobody has, so the system hasn't seen it: a new version's, where all else is the same. */
  const anew = (program: string, id: string) =>
    execFileSync(
      'codesign',
      [
        '--force',
        '--sign',
        '-',
        '--identifier',
        id,
        '--options',
        'runtime',
        '--timestamp=none',
        '--preserve-metadata=entitlements',
        program,
      ],
      { stdio: 'pipe' },
    )
  const runs = (folder: string, name: string) =>
    join(resourcesOf(folder), ...(name === 'TypeScript' ? ['node', 'bin', 'node'] : ['runtime', RUNTIME_PROGRAM]))

  // Each program alone: the Rust's says nobody started it, and Node its version.
  const alone = new Map<string, Array<readonly [number, number, number]>>()
  const programs = [['/usr/bin/true', '/usr/bin/true'] as const, ...NAMES.map((name) => [name, runs(at(name), name)] as const)]
  for (let round = 0; round < firsts; round += 1)
    for (const [name, program] of round % 2 === 0 ? programs : programs.toReversed()) {
      const took = (path: string) => {
        const began = performance.now()
        spawnSync(path, ['--version'], { stdio: 'ignore' })
        return Math.round(performance.now() - began)
      }
      const fresh = join(home, `alone-${alone.size}-${round}-${NAMES.indexOf(name)}`)
      cpSync(program, fresh)
      anew(fresh, `fresh.${NAMES.indexOf(name) + 1}.${round}`)
      const [first, second] = [took(fresh), took(fresh)]
      execFileSync('ditto', [fresh, `${fresh}-copy`])
      const copy = took(`${fresh}-copy`)
      alone.set(name, [...(alone.get(name) ?? []), [first, second, copy]])
      rmSync(fresh)
      rmSync(`${fresh}-copy`)
    }
  say([
    `A program started alone, signed anew, ms: median (least–most) of ${firsts}`,
    '',
    '| Program | The first time | Again | A copy of it |',
    '|---|---:|---:|---:|',
    ...[...alone].map(
      ([name, took]) => `| ${name} | ${([0, 1, 2] as const).map((index) => middle(took.map((one) => one[index]))).join(' | ')} |`,
    ),
  ])

  const [news, copies] = [byName<Times>(), byName<Times>()]
  for (let round = 0; round < firsts; round += 1)
    for (const name of turns(round)) {
      const fresh = at(`fresh-${name}-${round}`)
      copied(at(name), fresh)
      anew(runs(fresh, name), `fresh.app.${NAMES.indexOf(name)}.${round}`)
      execFileSync(
        'codesign',
        [
          '--force',
          '--sign',
          '-',
          '--options',
          'runtime',
          '--timestamp=none',
          '--preserve-metadata=identifier,entitlements,requirements',
          fresh,
        ],
        { stdio: 'pipe' },
      )
      // V8's compiled code is the version's before.
      rmSync(join(profileOf(name), 'window', 'compile-cache'), { recursive: true, force: true })
      const first = await launch(fresh, profileOf(name), 1_000)
      process.stdout.write(`${name}, round ${round}, signed anew: ${JSON.stringify(first)}\n`)
      news.get(name)?.push(first)
      const copy = at(`copy-${name}-${round}`)
      copied(fresh, copy)
      copies.get(name)?.push(await launch(copy, profileOf(name), 1_000))
      rmSync(fresh, { recursive: true })
      rmSync(copy, { recursive: true })
    }
  table(`The first launch of a copy signed anew, ${firsts} of each`, news)
  table('The first launch of a plain copy of that', copies)
}
rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 1000 })
