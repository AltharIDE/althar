import { spawn, spawnSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statfsSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, relative } from 'node:path'

import { electronBuilder, nsisOf } from './nsis.ts'
import { productName } from './stage.ts'

/*
 * Windows' installer cut short (inPlace.nsh): one version is put over another, and the installer ended at moments all through it, on
 * a disk with no room, and with a file of the old one held open. Whatever happens, one of the two is there, whole: every file of
 * one, and none of the other's. `bun run cut-short`, on a runner alone, as it installs Althar and fills the disk.
 *
 * What it installs is no Althar, only files as many and as large as take the installer a while, packaged as Althar is.
 */

const windows = process.platform === 'win32'
const place = join(process.env.LOCALAPPDATA ?? '', 'Programs', 'althar')
if (windows && process.env.CI !== 'true')
  throw new Error('It installs over the Althar of whoever runs it, and fills their disk: only a runner does.')
if (existsSync(place)) throw new Error(`Althar is installed here already, in ${place}.`)

const work = mkdtempSync(join(tmpdir(), 'althar-cut-short-'))
const FILES = 300
const SIZE = 500_000

interface Version {
  readonly name: string
  readonly setup: string
  /** Each file by its path in the folder, and its digest. */
  readonly files: ReadonlyMap<string, string>
}

const digest = (file: string) => createHash('sha256').update(readFileSync(file)).digest('hex')

const filesIn = (folder: string): ReadonlyMap<string, string> =>
  new Map(
    readdirSync(folder, { recursive: true, withFileTypes: true })
      .filter((one) => one.isFile())
      .map((one) => join(one.parentPath, one.name))
      .map((path) => [relative(folder, path), digest(path)] as const),
  )

const build = await electronBuilder()
const versionOf = async (name: string): Promise<Version> => {
  const app = join(work, name, 'app')
  const project = join(work, name, 'project')
  mkdirSync(join(app, 'resources'), { recursive: true })
  mkdirSync(project, { recursive: true })
  // On Windows one that can show a window, for the update that finds Althar open.
  const shell = join(process.env.SystemRoot ?? '', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe')
  copyFileSync(windows ? shell : process.execPath, join(app, `${productName}.exe`))
  for (let at = 0; at < FILES; at += 1) {
    // Most are in both, and some in one alone.
    const file = at % 10 === 0 ? `${name}-${at}.bin` : `${at}.bin`
    writeFileSync(join(app, 'resources', file), randomBytes(SIZE))
  }
  writeFileSync(
    join(project, 'package.json'),
    JSON.stringify({ name: 'althar', productName, version: name, description: 'None', main: 'none.js' }),
  )
  await build({
    projectDir: project,
    prepackaged: app,
    publish: 'never',
    win: [],
    x64: true,
    config: {
      appId: 'dev.althar.app',
      productName,
      directories: { output: join(work, name, 'dist') },
      electronVersion: '44.10.0',
      npmRebuild: false,
      nodeGypRebuild: false,
      publish: [{ provider: 'generic', url: 'http://127.0.0.1:47999/' }],
      win: { target: [{ target: 'nsis', arch: ['x64'] }], signAndEditExecutable: false },
      nsis: nsisOf(productName),
    },
  })
  return { name, setup: join(work, name, 'dist', `${productName}-${name}-x64-setup.exe`), files: filesIn(app) }
}
const first = await versionOf('1.0.0')
const second = await versionOf('2.0.0')
if (!windows) {
  process.stdout.write('Both installers were made. Only Windows runs them.\n')
  process.exit(0)
}

let failed = 0
const check = (what: string, holds: boolean, otherwise = '') => {
  if (!holds) failed += 1
  process.stdout.write(`${holds ? 'PASS' : 'FAIL'}: ${what}${holds || otherwise === '' ? '' : `: ${otherwise}`}\n`)
}

/** Which version is in a folder, whole, or what is wrong with what is there. */
const thereIn = (folder: string): Version | string => {
  if (!existsSync(folder)) return 'nothing is there'
  const found = new Map([...filesIn(folder)].filter(([path]) => path !== `Uninstall ${productName}.exe`))
  const wrong = [first, second].map((version) => ({
    version,
    missing: [...version.files].filter(([path, sum]) => found.get(path) !== sum).length,
    more: [...found.keys()].filter((path) => !version.files.has(path)).length,
  }))
  const whole = wrong.find(({ missing, more }) => missing === 0 && more === 0)
  return whole?.version ?? wrong.map(({ version, missing, more }) => `${version.name}: ${missing} missing, ${more} more`).join('; ')
}
const nameOf = (there: Version | string) => (typeof there === 'string' ? there : `${there.name}, whole`)

/** Runs an installer as an update does; `cut` ends it early. Gives how it ended, and how long it took. */
const install = async (version: Version, cut?: () => Promise<void>) => {
  const from = Date.now()
  const child = spawn(version.setup, ['/S', '--updated'], { stdio: 'ignore' })
  const ended = new Promise<number | null>((done) => child.on('exit', done))
  if (cut !== undefined) {
    await Promise.race([cut(), ended])
    spawnSync('taskkill', ['/F', '/T', '/PID', String(child.pid)], { stdio: 'ignore' })
  }
  return { code: await ended, took: Date.now() - from }
}
/** What an installer that put nothing in place said of why. */
const why = () => {
  const log = join(process.env.LOCALAPPDATA ?? '', 'althar-updater', 'not-installed.log')
  const said = existsSync(log) ? readFileSync(log, 'utf8').trim() : 'it said nothing'
  rmSync(log, { force: true })
  return said
}
const sleep = (ms: number) => new Promise<void>((done) => setTimeout(done, ms))

const clean = await install(first)
check('installed where nothing was', clean.code === 0 && thereIn(place) === first, `${nameOf(thereIn(place))}; ${why()}`)
if (failed > 0) process.exit(1)
/** Waits for the last thing written before the new one goes to its place. */
const ready = async () => {
  while (!existsSync(join(`${place}.new`, `Uninstall ${productName}.exe`))) await new Promise((next) => setImmediate(next))
}
const begun = Date.now()
const written = ready().then(() => Date.now() - begun)
const whole = await install(second)
check('and the next put over it', whole.code === 0 && thereIn(place) === second, nameOf(thereIn(place)))
check('with nothing left beside it', !existsSync(`${place}.old`) && !existsSync(`${place}.new`))
if (failed > 0) process.exit(1)
/** From the last file until it has ended: Althar looked for where it runs, and the one put in the other's place. */
const last = whole.took - (await written)
process.stdout.write(`It takes ${whole.took} ms, ${last} of them after the last file.\n`)

const seen = new Map<string, number>()
const cutAt = async (what: string, cut: () => Promise<void>) => {
  const before = thereIn(place)
  const { code } = await install(before === first ? second : first, cut)
  let after = thereIn(place)
  // Done before it could be cut, it says nothing of one cut short.
  let how = after === before ? 'the old one' : code === 0 ? 'the new one, in before the cut' : 'the new one'
  if (typeof after === 'string' && !existsSync(place)) {
    // Between the two renames: the one moment nothing is in its place, which the next run mends.
    how = 'neither, and the old one beside'
    after = thereIn(`${place}.old`)
  }
  seen.set(how, (seen.get(how) ?? 0) + 1)
  if (typeof after === 'string') check(`${what}, one of the two is there, whole`, false, `${after} (it ended with ${code})`)
}
const ROUNDS = 40
for (let round = 0; round < ROUNDS; round += 1)
  await cutAt(`ended ${Math.round((100 * round) / ROUNDS)}% through`, () => sleep((whole.took * round) / ROUNDS))
for (let round = 0; round < ROUNDS; round += 1)
  await cutAt(`ended ${Math.round((100 * round) / ROUNDS)}% from the last file to the end`, () =>
    ready().then(() => sleep((last * round) / ROUNDS)),
  )
// It took as long as it did once: slower since, every moment was before the one took the other's place, so it is cut later still.
let moments = 2 * ROUNDS
for (let round = ROUNDS; !seen.has('the new one') && round < 4 * ROUNDS; round += 1, moments += 1)
  await cutAt(`ended ${Math.round((100 * round) / ROUNDS)}% from the last file to the end`, () =>
    ready().then(() => sleep((last * round) / ROUNDS)),
  )
check(`ended at ${moments} moments, it left one of the two, whole`, failed === 0, JSON.stringify([...seen]))
check('before the one took the other’s place, and after', seen.has('the old one') && seen.has('the new one'), JSON.stringify([...seen]))
process.stdout.write(`${[...seen].map(([how, times]) => `${how} ${times} times`).join(', ')}.\n`)

const settled = async (version: Version, after: string) =>
  check(
    `${after}, the next goes in`,
    (await install(version)).code === 0 && thereIn(place) === version,
    `${nameOf(thereIn(place))}; ${why()}`,
  )
await settled(first, 'cut short')

/** Installs the second with room for `share` of its files, and says how it ended. */
const crowded = async (share: number) => {
  const { bavail, bsize } = statfsSync(process.env.LOCALAPPDATA ?? '')
  const filler = join(process.env.LOCALAPPDATA ?? '', 'althar-filler')
  const bytes = Math.floor(bavail * bsize - share * FILES * SIZE)
  const filled = spawnSync('fsutil', ['file', 'createnew', filler, String(bytes)], { encoding: 'utf8' })
  try {
    check(`a disk with room for ${share} of it`, filled.status === 0, `${filled.stdout}${filled.stderr}`)
    // The package goes to the temporary folder, on the same disk.
    return (await install(second)).code
  } finally {
    rmSync(filler, { force: true })
  }
}

// Room for part of the package, for the package and part of what is in it, and for all but the last of that.
for (const share of [0.4, 1.4, 1.9]) {
  let code = await crowded(share)
  // The disk is the whole computer's: where something else let go of room meanwhile, the next went in, whole. Filled again.
  for (let tries = 1; tries < 5 && code === 0 && thereIn(place) === second; tries += 1) {
    process.stdout.write('Room was made for it meanwhile: it went in, whole.\n')
    await settled(first, 'put back')
    code = await crowded(share)
  }
  check(
    'is refused, and the old one stays whole',
    code !== 0 && thereIn(place) === first,
    `${nameOf(thereIn(place))} (it ended with ${code})`,
  )
}
await settled(second, 'with room again')

const file = join(place, 'resources', '1.bin').replaceAll("'", "''")
const holds = spawn(
  'powershell',
  ['-NoProfile', '-Command', `$f = [IO.File]::Open('${file}', 'Open', 'Read', 'Read'); 'held'; Start-Sleep 300`],
  {
    stdio: ['ignore', 'pipe', 'inherit'],
  },
)
await new Promise((held) => holds.stdout.once('data', held))
const { code } = await install(first)
check(
  'a file of the old one held open, it stays whole',
  code !== 0 && thereIn(place) === second,
  `${nameOf(thereIn(place))} (it ended with ${code})`,
)
holds.kill()
await sleep(1000)
await settled(first, 'let go of')

const form = `Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.Add_Shown({ [Console]::WriteLine('shown') }); [void]$f.ShowDialog()`
const open = spawn(join(place, `${productName}.exe`), ['-NoProfile', '-Command', form], { stdio: ['ignore', 'pipe', 'inherit'] })
await new Promise((shown) => open.stdout.once('data', shown))
const quiet = await install(second)
check(
  'open on the screen, it is let be, and the update waits',
  quiet.code === 0 && open.exitCode === null && open.signalCode === null && thereIn(place) === first && !existsSync(`${place}.new`),
  `${nameOf(thereIn(place))} (it ended with ${quiet.code}, and the open one with ${open.exitCode})`,
)
open.kill()
await sleep(1000)
await settled(second, 'quit')

spawnSync(join(place, `Uninstall ${productName}.exe`), ['/S'], { stdio: 'inherit' })
for (let tried = 0; tried < 240 && existsSync(place); tried += 1) await sleep(250)
check('and it uninstalls', !existsSync(place))
rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 1000 })
process.exit(failed === 0 ? 0 : 1)
