import { execFileSync, spawn } from 'node:child_process'
import { appendFileSync, cpSync, existsSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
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
 *   bun scripts/package/launchTimes.ts <the folder of the packages> [times]
 *
 * Each on its own copy of the start-up profile (24 projects, 1,200 tasks), opened once first, not counted, so its cards and V8's
 * compiled code are kept; then by turns. Its own log says when it reached each step (crates/shell/src/diagnostics/launch.rs), and
 * the first is counted from before the process was made. It gates nothing: a runner's times move. It asks for the bundle to be
 * built from the packages' own commit, for the two to speak one wire, and for a Bun with `node:sqlite`.
 */

const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'
const packages = resolve(process.argv[2] ?? join(import.meta.dirname, '..', '..', 'out', 'dist'))
const times = Number(process.argv[3] ?? 10)
/** How long the launch not counted stays open: the TypeScript runtime writes its compiled code 5 s after it opens. */
const SETTLES = 12_000
const STEPS = ['runtime-start', 'runtime-ready', 'first-screen-drawn'] as const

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
const launch = async (folder: string, profile: string, stays: number) => {
  const main = join(profile, 'logs', 'main.log')
  const had = read(main).length
  const said = () => read(main).slice(had)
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
    const line = said()
      .split('\n')
      .find((one) => one.includes(`stage=${stage} `))
    return line === undefined ? Number.NaN : Date.parse(line.slice(0, line.indexOf(' '))) - began
  }
  const gone = () => child.exitCode !== null || child.signalCode !== null
  try {
    if (!(await until(() => !Number.isNaN(at('first-screen-drawn')) || gone(), 150)) || gone())
      throw new Error(`No first screen:\n${said()}\n${read(join(profile, 'logs', 'runtime.log')).slice(-4000)}`)
    await sleep(stays)
    return Object.fromEntries(STEPS.map((stage) => [stage, at(stage)])) as Record<(typeof STEPS)[number], number>
  } finally {
    if (!gone()) {
      if (windows) endSession(child.pid ?? 0)
      else child.kill('SIGTERM')
      if (!(await until(gone, 60))) child.kill('SIGKILL')
    }
  }
}

const apps = { Rust: join(home, mac ? 'Rust.app' : 'rust'), TypeScript: join(home, mac ? 'TypeScript.app' : 'typescript') } as const
const NAMES = Object.keys(apps) as ReadonlyArray<keyof typeof apps>
unpacked(apps.Rust)
if (!existsSync(join(resourcesOf(apps.Rust), 'runtime', RUNTIME_PROGRAM))) throw new Error('The packages carry no runtime in Rust')
if (mac) execFileSync('ditto', [apps.Rust, apps.TypeScript])
else cpSync(apps.Rust, apps.TypeScript, { recursive: true })
onNode(apps.TypeScript)

if (mac) {
  // The system's SQLite, which Bun opens on a Mac, can't make the store.
  const { Database } = await import('bun:sqlite')
  Database.setCustomSQLite(join(execFileSync('brew', ['--prefix', 'sqlite'], { encoding: 'utf8' }).trim(), 'lib', 'libsqlite3.dylib'))
}
const seeded = await startupProfile(join(home, 'seeded'))
// Closing it quits it, and work is nobody's here to be asked about.
writeFileSync(join(seeded, 'desktop.json'), JSON.stringify({ keepWorkingOnClose: false, openAtLogin: false }))
const profiles = Object.fromEntries(NAMES.map((name) => [name, join(home, `profile-${name}`)])) as Record<keyof typeof apps, string>
for (const name of NAMES) {
  cpSync(seeded, profiles[name], { recursive: true })
  const first = await launch(apps[name], profiles[name], SETTLES)
  process.stdout.write(`${name}, not counted: ${JSON.stringify(first)}\n`)
}
const all = Object.fromEntries(NAMES.map((name) => [name, [] as Array<Awaited<ReturnType<typeof launch>>>]))
for (let index = 0; index < times; index += 1)
  for (const name of index % 2 === 0 ? NAMES : NAMES.toReversed()) all[name]?.push(await launch(apps[name], profiles[name], 1_000))

const middle = (values: ReadonlyArray<number>) => {
  const sorted = values.toSorted((a, b) => a - b)
  return `${sorted[Math.floor((sorted.length - 1) / 2)]} (${sorted[0]}–${sorted.at(-1)})`
}
const table = [
  `Launches of the packaged app, ${process.platform} ${process.arch}, ms from its start: median (least–most) of ${times}`,
  '',
  '| Runtime | Runtime started | Runtime ready | First screen |',
  '|---|---:|---:|---:|',
  ...NAMES.map((name) => `| ${name} | ${STEPS.map((stage) => middle((all[name] ?? []).map((one) => one[stage]))).join(' | ')} |`),
  '',
].join('\n')
process.stdout.write(table)
if (process.env.GITHUB_STEP_SUMMARY !== undefined) appendFileSync(process.env.GITHUB_STEP_SUMMARY, table)
rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 1000 })
