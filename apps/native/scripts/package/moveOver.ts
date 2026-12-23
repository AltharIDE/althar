import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import {
  chmodSync,
  cpSync,
  createReadStream,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:http'
import { createRequire } from 'node:module'
import { homedir, tmpdir } from 'node:os'
import { join } from 'node:path'

import { defaultProfile } from '../../../../packages/runtime/src/kit/files/locations.ts'
import { macBuild } from '../../../desktop/scripts/archs.ts'
import { desktop, productName, version } from './stage.ts'

/*
 * A person's move from the Electron app to the native one, as it reaches them (`bun run package`, then this): the last Electron release
 * installed and used where a person's is, then updated into the native package, and what is there afterwards.
 *
 * - Windows and Linux: Electron's own updater finds, downloads and installs the native package from a feed on this computer. On a Mac
 *   Squirrel takes only an app of the same Developer ID, which a check's package hasn't, so there the app is put in place by hand.
 * - The native app then opens on the profile and window folder the Electron one left: its drafts and settings are read.
 * - Nothing is there twice: one app, one entry in Windows' Apps, one switch at login, one program for althar:// links, one deb.
 *
 * It works on the person's own folders, so only on a computer of nobody's (`CI=true`). `gh` brings the release.
 */

if (process.env.CI !== 'true') throw new Error("This uses the person's own folders: run it with CI=true on a computer of nobody's.")

const dist = join(import.meta.dirname, '..', '..', 'out', 'dist')
const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'
/** A feed with nobody there: the real one's last release would else be installed over the native app as it quits. */
const NOWHERE = 'http://127.0.0.1:9/'
/** A version newer than any. */
const NEWER = '99.0.0'
const DRAFT = 'Written before the move'

let failed = 0
const check = (what: string, holds: boolean, otherwise = '') => {
  if (!holds) failed += 1
  process.stdout.write(`${holds ? 'PASS' : 'FAIL'}: ${what}${holds || otherwise === '' ? '' : `: ${otherwise}`}\n`)
}
const until = async (holds: () => boolean | Promise<boolean>, seconds: number) => {
  for (let tried = 0; tried < seconds * 2; tried += 1) {
    if (await holds()) return true
    await new Promise((later) => setTimeout(later, 500))
  }
  return holds()
}
const read = (path: string) => (existsSync(path) ? readFileSync(path, 'utf8') : '')
const native = (end: string) => {
  const name = readdirSync(dist).find((one) => one.endsWith(end))
  if (name === undefined) throw new Error(`No ${end} in ${dist}: run bun run package first.`)
  return join(dist, name)
}

const work = realpathSync(mkdtempSync(join(tmpdir(), 'althar-move-')))
const home = homedir()
const appData = windows
  ? (process.env.APPDATA ?? '')
  : mac
    ? join(home, 'Library', 'Application Support')
    : (process.env.XDG_CONFIG_HOME ?? join(home, '.config'))
const profile = defaultProfile(process.env, process.platform, home)
/** Where both apps keep what their window does (main/places/windowFolder.ts). */
const windowFolder = join(appData, '@althar', 'desktop')
if (existsSync(profile) || existsSync(windowFolder)) throw new Error('Althar was used here before.')

const { GITHUB_REPOSITORY: repository = 'altharide/althar' } = process.env
/** GitHub's own answer, or a file it holds. */
const gh = (path: string, ...args: ReadonlyArray<string>) =>
  execFileSync('gh', ['api', `repos/${repository}/${path}`, ...args], { maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'inherit'] })
interface Release {
  readonly tag_name: string
  readonly assets: ReadonlyArray<{ readonly id: number; readonly name: string }>
}
const release = (JSON.parse(gh('releases?per_page=30').toString()) as ReadonlyArray<Release>).find((one) => /^v\d/.test(one.tag_name))
if (release === undefined) throw new Error('No release of the app.')
const before = release.tag_name.slice(1)
/** A file of that release's. */
const released = (name: string) => {
  const asset = release.assets.find((one) => one.name === name)
  if (asset === undefined) throw new Error(`${release.tag_name} has no ${name}`)
  const file = join(work, name)
  writeFileSync(file, gh(`releases/assets/${asset.id}`, '-H', 'Accept: application/octet-stream'))
  return file
}

const windowsFolder = join(process.env.LOCALAPPDATA ?? '', 'Programs', 'althar')
const applications = join(home, 'Applications')
const macApp = join(applications, `${productName}.app`)
const program = windows
  ? join(windowsFolder, `${productName}.exe`)
  : mac
    ? join(macApp, 'Contents', 'MacOS', productName)
    : join(work, `${productName}.AppImage`)
/** Electron's own code, which the native app has none of. */
const electrons = windows ? join(windowsFolder, 'resources', 'app') : join(macApp, 'Contents', 'Resources', 'app')

const install = async () => {
  if (windows) {
    execFileSync(released(`${productName}-${before}-x64-setup.exe`), ['/S'], { stdio: 'inherit' })
    return until(() => existsSync(program) && existsSync(join(windowsFolder, `Uninstall ${productName}.exe`)), 120)
  }
  if (mac) {
    mkdirSync(applications, { recursive: true })
    execFileSync('ditto', ['-x', '-k', released(macBuild(productName, before, process.arch).zip), applications])
    return existsSync(program)
  }
  renameSync(released(`${productName}-${before}.AppImage`), program)
  chmodSync(program, 0o755)
  return true
}

const start = (env: NodeJS.ProcessEnv, ...args: ReadonlyArray<string>) => {
  const given: NodeJS.ProcessEnv = { ...process.env, DO_NOT_TRACK: '1', APPIMAGE_EXTRACT_AND_RUN: '1', ALTHAR_UPDATE_FEED: NOWHERE, ...env }
  for (const name of ['ALTHAR_PROFILE', 'ALTHAR_NODE', 'ALTHAR_RUNTIME', 'NODE_OPTIONS']) delete given[name]
  // An AppImage that unpacks itself names every file it has.
  return spawn(program, args, { env: given, stdio: ['ignore', 'ignore', process.platform === 'linux' ? 'ignore' : 'inherit'] })
}
type Started = ReturnType<typeof start>
const ended = ({ exitCode, signalCode }: Started) => exitCode !== null || signalCode !== null

/** Serves the native package as a release's feed does, on this computer. */
const serve = async () => {
  const file = native(windows ? '-setup.exe' : '.AppImage')
  const feed = windows ? 'latest.yml' : 'latest-linux.yml'
  const name = `${productName}-${NEWER}${windows ? '-x64-setup.exe' : '.AppImage'}`
  const sha512 = createHash('sha512').update(readFileSync(file)).digest('base64')
  const { size } = statSync(file)
  const said = `version: ${NEWER}\nfiles:\n  - url: ${name}\n    sha512: ${sha512}\n    size: ${size}\npath: ${name}\nsha512: ${sha512}\nreleaseDate: '2026-12-23T00:00:00.000Z'\n`
  const server = createServer((asked, answer) => {
    const path = new URL(asked.url ?? '/', 'http://localhost').pathname
    if (path.endsWith(feed)) return void answer.end(said)
    if (!path.endsWith(name)) return void answer.writeHead(404).end()
    answer.writeHead(200, { 'content-length': size })
    createReadStream(file).pipe(answer)
  })
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
  const address = server.address()
  if (address === null || typeof address === 'string') throw new Error('The feed has no port.')
  return { url: `http://127.0.0.1:${address.port}/feed/`, close: () => server.close() }
}

/** Whether an updater keeps the newer version downloaded, wherever it keeps them. */
const downloaded = () => {
  const caches = windows ? (process.env.LOCALAPPDATA ?? '') : (process.env.XDG_CACHE_HOME ?? join(home, '.cache'))
  if (!existsSync(caches)) return false
  return readdirSync(caches).some((name) => read(join(caches, name, 'pending', 'update-info.json')).includes(NEWER))
}

/** What of Playwright this uses, by its own names: it is apps/desktop's, and none of this package's. */
interface Button {
  readonly waitFor: (options: { readonly timeout: number }) => Promise<void>
  readonly click: () => Promise<void>
}
interface Page {
  readonly url: () => string
  readonly getByRole: (role: 'button' | 'list', options: { readonly name: string | RegExp; readonly exact?: boolean }) => Button
  readonly evaluate: (script: string) => Promise<unknown>
  readonly screenshot: (options: { readonly path: string }) => Promise<unknown>
}
interface Browser {
  readonly contexts: () => ReadonlyArray<{ readonly pages: () => ReadonlyArray<Page> }>
  readonly close: () => Promise<void>
}
const { chromium } = createRequire(join(desktop, 'package.json'))('@playwright/test') as {
  readonly chromium: { readonly connectOverCDP: (address: string) => Promise<Browser> }
}

/** Quits an app on Windows by its Ctrl+Q, as a person does: closing its window would leave it in the tray. */
const quitByKey = async (app: Started) => {
  const script = `$keys = New-Object -ComObject WScript.Shell; if ($keys.AppActivate(${app.pid})) { Start-Sleep -Milliseconds 500; $keys.SendKeys('^q') }`
  for (let tried = 0; tried < 5 && !ended(app); tried += 1) {
    spawnSync('powershell', ['-NoProfile', '-Command', script], { stdio: 'inherit' })
    await until(() => ended(app), 10)
  }
}

/** Opens the Electron release, with its window to use. */
const openElectron = async (feed?: string) => {
  const port = 9300 + Math.floor(Math.random() * 500)
  // A runner lets no program but a system's own have Chromium's sandbox (Ubuntu's AppArmor).
  const sandbox = process.platform === 'linux' ? ['--no-sandbox'] : []
  const env = feed === undefined ? {} : { ALTHAR_UPDATE_FEED: feed }
  const app = start(env, `--remote-debugging-port=${port}`, ...sandbox)
  const answers = () =>
    fetch(`http://127.0.0.1:${port}/json/version`).then(
      ({ ok }) => ok,
      () => false,
    )
  if (!(await until(answers, 120))) throw new Error('Electron has no window to use.')
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`)
  const pages = () => browser.contexts().flatMap((context) => context.pages())
  const window = () => pages().find((one) => one.url().split(/[?#]/)[0]?.endsWith('/renderer/index.html') === true)
  await until(() => window() !== undefined, 60)
  const page = window()
  if (page === undefined)
    throw new Error(
      `No window of Althar's: ${pages()
        .map((one) => one.url())
        .join(', ')}`,
    )
  const quits = async () => {
    if (mac) app.kill('SIGTERM')
    else if (windows) await quitByKey(app)
    else await page.getByRole('button', { name: 'Close the window' }).click()
    const gone = await until(() => ended(app), 60)
    await browser.close().catch(() => undefined)
    return gone
  }
  return { page, quits }
}

/** The Electron release as a person has it: used, its draft on the disk, and quit with the native package waiting. */
const throughElectron = async (feed: string | undefined) => {
  const { page, quits } = await openElectron(feed)
  const skip = page.getByRole('button', { name: 'Skip', exact: true })
  await skip.waitFor({ timeout: 120_000 })
  await skip.click()
  await page.screenshot({ path: join(work, 'electron.png') })
  // Under a thread of its own, which no composer on show writes over: as each is typed is the end-to-end spec's
  // (e2e/movesFromElectron.spec.ts).
  const drafts = JSON.stringify(JSON.stringify({ 'coordinator:moved': DRAFT }))
  await page.evaluate(`localStorage.setItem('althar.drafts', ${drafts})`)
  const kept = join(windowFolder, 'Local Storage', 'leveldb')
  // Chromium holds its own files on Windows: read as they can be.
  const written = () =>
    existsSync(kept) &&
    readdirSync(kept).some((name) => {
      try {
        return readFileSync(join(kept, name)).includes(DRAFT)
      } catch {
        return false
      }
    })
  check(`${before} opens where a person's does, and keeps a draft`, await until(written, 60), windowFolder)
  if (feed !== undefined) check('its updater finds the native app and brings it down', await until(downloaded, 180))
  check('it quits', await quits())
}

/**
 * A person who goes back: the release installed again over the native app, on what that one left. Where the native app's store is
 * newer than the release knows, the release refuses it and opens no window; then the way back is the copy Althar keeps from before
 * it moved the store, put in its place.
 */
const backToElectron = async () => {
  if (mac) rmSync(macApp, { recursive: true })
  check(`${before} installs over the native app`, await install())
  if (windows) await until(() => existsSync(electrons), 60)
  const store = join(profile, 'althar.sqlite')
  const backups = join(profile, 'backups')
  const copies = existsSync(backups) ? readdirSync(backups).filter((name) => name.endsWith('.sqlite')) : []
  const [copy] = copies.toSorted()
  if (copy !== undefined) {
    process.stdout.write(`      the store has moved on since ${before}; its copy from before: ${copies.join(', ')}\n`)
    rmSync(`${store}-wal`, { force: true })
    rmSync(`${store}-shm`, { force: true })
    cpSync(join(backups, copy), store)
  }
  const { page, quits } = await openElectron()
  const agents = page.getByRole('list', { name: /^Agents on / })
  const shown = await agents.waitFor({ timeout: 120_000 }).then(
    () => true,
    () => false,
  )
  await page.screenshot({ path: join(work, 'back.png') })
  check(`${before} opens again${copy === undefined ? '' : ', on the copy'}`, shown)
  const drafts = String(await page.evaluate(`localStorage.getItem('althar.drafts')`))
  check('its window has the draft as it was left', drafts.includes(DRAFT), drafts)
  check('it quits again', await quits())
}

const registry = (...args: ReadonlyArray<string>) => spawnSync('reg', ['query', ...args], { encoding: 'utf8' }).stdout
const lines = (text: string, of: RegExp) =>
  text
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => of.test(line))

/** What the person has of Althar on Windows besides its folder: each once, and of the app that is there. */
const onceOnWindows = (when: string) => {
  const apps = lines(registry(String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall`, '/s', '/v', 'DisplayName'), /Althar/)
  check(`${when}: once in Apps`, apps.length === 1, apps.join('; '))
  const login = lines(registry(String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), /althar/i)
  check(
    `${when}: opens at login once, by the program that is there`,
    login.length === 1 && login[0]?.toLowerCase().includes(program.toLowerCase()) === true,
    login.join('; '),
  )
  const links = registry(String.raw`HKCU\Software\Classes\althar\shell\open\command`, '/ve')
  check(`${when}: althar:// links open it`, links.toLowerCase().includes(program.toLowerCase()), links)
  const menu = join(appData, 'Microsoft', 'Windows', 'Start Menu', 'Programs')
  const entries = readdirSync(menu, { recursive: true, encoding: 'utf8' }).filter((name) => /althar.*\.lnk$/i.test(name))
  check(`${when}: once in the Start menu`, entries.length === 1, entries.join('; '))
}

/** How much a folder holds, in MB. */
const holds = (folder: string): number => {
  if (!existsSync(folder)) return 0
  const files = readdirSync(folder, { recursive: true, withFileTypes: true }).filter((one) => one.isFile())
  return Math.round(files.reduce((sum, one) => sum + statSync(join(one.parentPath, one.name)).size, 0) / 1e6)
}

check(`the last Electron release, ${before}, installs`, await install())
mkdirSync(profile, { recursive: true })
// Closing its window quits it, as a person may choose; opened at login; and dark, to be found again.
writeFileSync(join(profile, 'desktop.json'), JSON.stringify({ keepWorkingOnClose: false, openAtLogin: true, appearance: 'dark' }))
// And as the release's switch in Settings puts it in Windows, by the name moves/login.ts has it write itself.
if (windows) {
  const run = String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
  execFileSync('reg', ['add', run, '/v', 'electron.app.Althar', '/d', `"${program}" --hidden`, '/f'], { stdio: 'inherit' })
}
const was = statSync(program).ctimeMs
const feed = mac ? undefined : await serve()
await throughElectron(feed?.url)
if (windows) onceOnWindows(before)

if (mac) {
  // As dragging the new one onto the old does: the old goes whole.
  rmSync(macApp, { recursive: true })
  execFileSync('ditto', ['-x', '-k', join(dist, macBuild(productName, version, process.arch).zip), applications])
} else check('the native app is in its place', await until(() => existsSync(program) && statSync(program).ctimeMs !== was, 120))
if (windows) await until(() => !spawnSync('tasklist', { encoding: 'utf8' }).stdout.toLowerCase().includes('-setup'), 120)
if (process.platform !== 'linux') {
  check("none of Electron's code is left in the app", !existsSync(electrons), electrons)
  const code = mac ? join(macApp, 'Contents', 'Frameworks') : windowsFolder
  const left = existsSync(code) ? readdirSync(code).filter((name) => /electron|\.pak$|libEGL|vk_swiftshader/i.test(name)) : []
  check('nor of its libraries', left.length === 0, left.join(', '))
}
feed?.close()

const state = join(windowFolder, 'window-state.json')
const mainLogs = () => {
  const found = [profile, windowFolder, join(home, 'Library', 'Logs')]
    .filter((folder) => existsSync(folder))
    .flatMap((folder) =>
      readdirSync(folder, { recursive: true, encoding: 'utf8' })
        .filter((name) => /(^|[\\/])main\.log$/.test(name))
        .map((name) => join(folder, name)),
    )
  return [...new Set(found)]
}
const everything = () => mainLogs().map(read).join('\n')
// Only what the native app says: the Electron one wrote in the same log.
const said = everything().length
const log = () => everything().slice(said)
const app = start({})
// The first launch reads what Electron's window kept and writes it down as its own.
check(
  'the native app opens on what it left, the draft among it',
  await until(() => read(state).includes(DRAFT), 150),
  read(state).slice(0, 500),
)
check(
  'its settings are as they were',
  read(join(profile, 'desktop.json')).includes('"appearance": "dark"'),
  read(join(profile, 'desktop.json')),
)
check(
  'its first screen is drawn from the store the release made',
  (await until(() => log().includes('stage=first-screen-drawn'), 150)) && log().includes('native=true'),
)
if (windows) onceOnWindows('after')
process.stdout.write(
  `      left of Electron's in the window folder: ${readdirSync(windowFolder, { withFileTypes: true })
    .filter((one) => one.isDirectory())
    .map(({ name }) => `${name} ${holds(join(windowFolder, name))} MB`)
    .join(', ')}\n`,
)
const pid = /message="Althar started".* pid=(\d+)/.exec(log())?.[1]
if (windows) spawnSync('taskkill', ['/PID', String(app.pid), '/T', '/F'])
else if (!ended(app)) process.kill(Number(pid ?? app.pid), 'SIGTERM')
await until(() => ended(app), 60)
if (failed > 0) process.stdout.write(`--- main.log\n${log().slice(-6000)}\n`)

await backToElectron()

if (process.platform === 'linux') {
  // The deb over the deb, as a package manager brings one: what either needs of the system is let be.
  const put = (deb: string) => execFileSync('sudo', ['dpkg', '--force-depends', '-i', deb], { stdio: 'inherit' })
  const files = () => execFileSync('dpkg', ['-L', 'althar'], { encoding: 'utf8' }).split('\n')
  put(released(`althar_${before}_amd64.deb`))
  const had = files().filter((path) => path.startsWith('/opt/') && existsSync(path) && statSync(path).isFile())
  check(
    `the deb of ${before} installs`,
    had.some((path) => path.startsWith('/opt/Althar/resources/app/')),
  )
  put(native('.deb'))
  const has = new Set(files())
  const left = had.filter((path) => !has.has(path) && existsSync(path))
  check("the native deb takes its place, none of Electron's files left", left.length === 0, left.slice(0, 10).join(', '))
  check('and none of its code', !has.has('/opt/Althar/resources/app'))
  const entries = readdirSync('/usr/share/applications').filter((name) => /althar/i.test(name))
  check('once in the menu', entries.length === 1, entries.join(', '))
  execFileSync('sudo', ['dpkg', '-r', 'althar'], { stdio: 'inherit' })
}

process.stdout.write(failed === 0 ? 'All of it holds.\n' : `${failed} failed; what it left is in ${work}\n`)
process.exit(failed === 0 ? 0 : 1)
