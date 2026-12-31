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
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { macBuild } from '../../../desktop/scripts/archs.ts'
import { agentProgramsIn } from '../../../desktop/scripts/binaries.ts'
import { OPENS, signApp, signer } from './mac.ts'
import { RUNTIME_PROGRAM } from './program.ts'
import { productName, version } from './stage.ts'
import { endSession } from './session.ts'

/*
 * The packaged native app, tried as a person gets it, on the system it was packaged for (`bun run package`, then `bun run smoke`):
 *
 * - installed: Windows' installer run silently, and what it leaves checked (the person's own folder, Start menu, Apps list and
 *   althar:// links); a Mac's app out of its zip, its signature checked; Linux's AppImage as it is;
 * - its own Node runs, and loads the speech engine, the computer's driver and a terminal's shell from its packages; no agent's own
 *   program ships; its speech process answers over the pipes the app asks it by, and each agent's adapter its first message;
 * - Althar opens on a profile of its own, with no Node on its PATH, until its first screen is drawn from its runtime,
 *   and `althar` on the command line reaches it there;
 * - on a Mac, it downloads the engine its pages are drawn by, and the helper in its bundle draws one;
 * - a newer version on a feed on this computer is found, downloaded, checked and in place once Althar quits;
 * - uninstalled, on Windows, it leaves nothing it put there.
 *
 * Where the package carries the runtime in Rust (runtimes.ts), that starts here; and where it carries it alone, Althar opens on it.
 *
 * It needs a display (`xvfb-run` on Linux). It says nothing of signing in, a task, or what dictation writes down. `--no-update` leaves out the update, and
 * `--arch=x64` tries a Mac's Intel build on Apple silicon, under Rosetta.
 */

const dist = join(import.meta.dirname, '..', '..', 'out', 'dist')
/** `althar` on the command line, built by `bun run build` in apps/cli. */
const commandLine = join(import.meta.dirname, '..', '..', '..', 'cli', 'dist', 'althar.js')
const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'
const updating = !process.argv.includes('--no-update')
/** A Mac's build for the other processor runs too, Intel's under Rosetta. */
const arch = process.argv.find((arg) => arg.startsWith('--arch='))?.slice('--arch='.length) ?? process.arch
/** A feed with nobody there: a launch left open long enough would else bring down the last release, and install it as it quits. */
const NOWHERE = 'http://127.0.0.1:47999/'
/** A version newer than any. */
const NEWER = '99.0.0'

let failed = 0
const ok = (line: string) => process.stdout.write(`PASS: ${line}\n`)
const bad = (line: string) => {
  failed += 1
  process.stdout.write(`FAIL: ${line}\n`)
}
const check = (what: string, holds: boolean, otherwise = '') =>
  holds ? ok(what) : bad(`${what}${otherwise === '' ? '' : `: ${otherwise}`}`)
const tries = (what: string, run: () => string) => {
  try {
    ok(`${what}: ${run()}`)
  } catch (error) {
    bad(`${what}: ${String(error)}`)
  }
}
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms))
const until = async (holds: () => boolean, seconds: number) => {
  for (let tried = 0; tried < seconds * 4; tried += 1) {
    if (holds()) return true
    await sleep(250)
  }
  return holds()
}
const read = (path: string) => (existsSync(path) ? readFileSync(path, 'utf8') : '')
const made = (end: string) => {
  const name = readdirSync(dist).find((one) => one.endsWith(end))
  if (name === undefined) throw new Error(`No ${end} in ${dist}: run bun run package first.`)
  return join(dist, name)
}
const registry = (...args: ReadonlyArray<string>) => spawnSync('reg', ['query', ...args], { encoding: 'utf8' })

// The real path: a Mac's temporary folder is behind a link, and its app must know itself by the one it runs from.
// As a person's may be, with a space and letters that aren't Latin.
const home = realpathSync(mkdtempSync(join(tmpdir(), 'Éva 山田 ')))

/** The installed app: its program, its resources, and how it is taken away. */
interface Installed {
  readonly program: string
  readonly resources: string
  readonly remove: () => Promise<void>
}

const windowsFolder = join(process.env.LOCALAPPDATA ?? '', 'Programs', 'althar')
const LINKS = String.raw`HKCU\Software\Classes\althar`

const installWindows = async (): Promise<Installed> => {
  execFileSync(made('-setup.exe'), ['/S'], { stdio: 'inherit' })
  const program = join(windowsFolder, 'Althar.exe')
  const uninstaller = join(windowsFolder, 'Uninstall Althar.exe')
  const menu = join(process.env.APPDATA ?? '', 'Microsoft', 'Windows', 'Start Menu', 'Programs', 'Althar.lnk')
  check(`installed in ${windowsFolder}, with its uninstaller`, await until(() => existsSync(program) && existsSync(uninstaller), 120))
  check('a Start menu entry', await until(() => existsSync(menu), 20))
  const listed = registry(String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall`, '/s', '/f', 'Althar', '/d')
  check("in the person's own Apps list", listed.stdout.includes('DisplayName'))
  const opens = registry(String.raw`${LINKS}\shell\open\command`, '/ve')
  check('althar:// links open Althar', opens.stdout.toLowerCase().includes('althar.exe" "%1"'), opens.stdout)
  return {
    program,
    resources: join(windowsFolder, 'resources'),
    remove: async () => {
      execFileSync(uninstaller, ['/S'], { stdio: 'inherit' })
      check('uninstalled', await until(() => !existsSync(program), 120))
      check('its Start menu entry gone', await until(() => !existsSync(menu), 60))
      check('its links forgotten', await until(() => registry(LINKS).status !== 0, 60))
    },
  }
}

const installMac = async (): Promise<Installed> => {
  const applications = join(home, 'Applications')
  mkdirSync(applications)
  execFileSync('ditto', ['-x', '-k', join(dist, macBuild(productName, version, arch).zip), applications])
  const app = join(applications, 'Althar.app')
  tries('its signature holds, every program in it', () => {
    execFileSync('codesign', ['--verify', '--deep', '--strict', app], { stdio: 'pipe' })
    return 'yes'
  })
  const scheme = execFileSync('plutil', ['-extract', 'CFBundleURLTypes.0.CFBundleURLSchemes.0', 'raw', join(app, 'Contents', 'Info.plist')])
  check('althar:// links open Althar', scheme.toString().trim() === 'althar')
  // By an app that only says it was opened: Althar itself would open on the profile of whoever runs this.
  const other = join(home, 'Opened.app')
  const opened = join(home, 'opened')
  mkdirSync(join(other, 'Contents', 'MacOS'), { recursive: true })
  writeFileSync(join(other, 'Contents', 'MacOS', 'Opened'), `#!/bin/sh\ntouch '${opened}'\n`, { mode: 0o755 })
  writeFileSync(
    join(other, 'Contents', 'Info.plist'),
    '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Opened</string>' +
      '<key>CFBundleIdentifier</key><string>dev.althar.smoke.opened</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>',
  )
  const { status, stderr, error } = spawnSync(join(app, OPENS), ['launch', other], { encoding: 'utf8' })
  check(
    'an Electron Althar that updated itself into it opens it, as its updater does',
    status === 0 && (await until(() => existsSync(opened), 30)),
    `${error?.message ?? ''}${stderr ?? ''}`,
  )
  return { program: join(app, 'Contents', 'MacOS', 'Althar'), resources: join(app, 'Contents', 'Resources'), remove: async () => {} }
}

const installLinux = (): Installed => {
  const program = join(home, 'Althar.AppImage')
  cpSync(made('.AppImage'), program)
  chmodSync(program, 0o755)
  const entry = spawnSync('dpkg-deb', ['--fsys-tarfile', made('.deb')], { maxBuffer: 1 << 30 })
  // Only a system with no debs has nothing to read one with.
  if (entry.error === undefined) {
    const desktop = spawnSync('tar', ['-xO', './usr/share/applications/althar.desktop'], { input: entry.stdout, encoding: 'utf8' }).stdout
    check('the deb opens althar:// links', entry.status === 0 && desktop.includes('x-scheme-handler/althar'), `${entry.stderr}${desktop}`)
  }
  return { program, resources: join(dist, 'linux-unpacked', 'resources'), remove: async () => {} }
}

/** Starts Althar on a profile of its own, as from the desktop: no Node on its PATH, and none of this shell's choices. */
const start = (program: string, profile: string, feed?: string, args: ReadonlyArray<string> = []) => {
  mkdirSync(profile, { recursive: true })
  // Closing the window quits it, as a person may choose: with no tray to keep it in, or one.
  writeFileSync(join(profile, 'desktop.json'), JSON.stringify({ keepWorkingOnClose: false, openAtLogin: false }))
  const env: NodeJS.ProcessEnv = {
    ...process.env,
    PATH: windows ? String.raw`C:\Windows\System32;C:\Windows` : '/usr/bin:/bin:/usr/sbin:/sbin',
    ALTHAR_PROFILE: profile,
    ALTHAR_WORKTREES: join(profile, 'worktrees'),
    XDG_CACHE_HOME: join(home, 'cache'),
    DO_NOT_TRACK: '1',
    // A runner has no FUSE: the AppImage unpacks itself to run.
    APPIMAGE_EXTRACT_AND_RUN: '1',
    ALTHAR_UPDATE_FEED: feed ?? NOWHERE,
  }
  for (const name of ['ALTHAR_NODE', 'ALTHAR_RUNTIME', 'NODE_OPTIONS']) delete env[name]
  // Only what goes wrong is said here: an AppImage that unpacks itself names every file it writes.
  const child = spawn(program, args, { env, stdio: ['ignore', 'ignore', 'inherit'] })
  return { child, main: join(profile, 'logs', 'main.log'), runtime: join(profile, 'logs', 'runtime.log') }
}

type Started = ReturnType<typeof start>

/** Quits it as the system asks an app to: the window that hears it on Windows, a signal elsewhere. Whether it said it quit. */
const quit = async ({ child, main }: Started) => {
  // The AppImage's own process runs the app as its child: the signal is the app's, by the pid its log names.
  const pid = /message="Althar started".* pid=(\d+)/.exec(read(main))?.[1]
  // Closing its window would leave it in the tray: Windows, an installer or a task manager asks this one, which nobody
  // sees (crates/app/src/signals.rs).
  if (windows) {
    if (!endSession(Number(pid ?? child.pid))) return false
  } else process.kill(Number(pid ?? child.pid), 'SIGTERM')
  return until(() => read(main).includes('message="Althar quit"') && (child.exitCode !== null || child.signalCode !== null), 60)
}

const logs = ({ main, runtime }: Started) =>
  process.stdout.write(`--- main.log\n${read(main).slice(-4000)}\n--- runtime.log\n${read(runtime).slice(-4000)}\n`)

const digest = (path: string) => createHash('sha512').update(readFileSync(path)).digest('base64')

/** A newer Althar for the feed: the same one said to be newer, which on a Mac its own bundle must say too. */
const newer = () => {
  if (mac) {
    const folder = join(home, 'newer')
    mkdirSync(folder)
    const app = join(folder, 'Althar.app')
    execFileSync('ditto', [join(home, 'Applications', 'Althar.app'), app])
    execFileSync('plutil', ['-replace', 'CFBundleShortVersionString', '-string', NEWER, join(app, 'Contents', 'Info.plist')])
    // By whoever signed the one it replaces, as the updater asks.
    signApp(app, signer(), arch)
    const zip = join(home, `Althar-${NEWER}-${arch}-mac.zip`)
    execFileSync('ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', app, zip])
    return { file: zip, feed: 'althar-mac.yml' }
  }
  return windows ? { file: made('-setup.exe'), feed: 'althar.yml' } : { file: made('.AppImage'), feed: 'althar-linux.yml' }
}

/** Serves the newer version as a release's feed does, on this computer. */
const serve = async () => {
  const { file, feed } = newer()
  const name = `Althar-${NEWER}-${arch}${basename(file).slice(basename(file).lastIndexOf(windows ? '-setup' : mac ? '-mac' : '.'))}`
  const said = `version: ${NEWER}\nfiles:\n  - url: ${name}\n    sha512: ${digest(file)}\n    size: ${statSync(file).size}\n`
  const server = createServer((asked, answer) => {
    if (asked.url?.endsWith('.yml') === true) return void answer.writeHead(asked.url.endsWith(feed) ? 200 : 404).end(said)
    // The installer's map, electron-builder's own: the same for the version before, as it is the same installer.
    if (asked.url?.endsWith('.blockmap') === true && existsSync(`${file}.blockmap`))
      return void answer.writeHead(200).end(readFileSync(`${file}.blockmap`))
    if (asked.url?.endsWith(name) !== true) return void answer.writeHead(404).end()
    const { size } = statSync(file)
    // A range where one is asked for, as GitHub's releases give: what the updater tells an update's difference by.
    const [, from, to] = /^bytes=(\d+)-(\d+)$/.exec(asked.headers.range ?? '') ?? []
    if (from === undefined || to === undefined) {
      answer.writeHead(200, { 'content-length': size })
      return void createReadStream(file).pipe(answer)
    }
    answer.writeHead(206, { 'content-range': `bytes ${from}-${to}/${size}`, 'content-length': Number(to) - Number(from) + 1 })
    createReadStream(file, { start: Number(from), end: Number(to) }).pipe(answer)
  })
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
  const address = server.address()
  if (address === null || typeof address === 'string') throw new Error('The feed has no port.')
  return { url: `http://127.0.0.1:${address.port}/feed/`, name, close: () => server.close() }
}

const installed = windows ? await installWindows() : mac ? await installMac() : installLinux()
const { resources } = installed
const node = join(resources, 'node', 'bin', windows ? 'node.exe' : 'node')
const modules = join(resources, 'node_modules')
const runs = (...args: ReadonlyArray<string>) => execFileSync(node, args, { encoding: 'utf8', cwd: resources, timeout: 120_000 }).trim()
tries('Node', () => runs('--version'))
tries('the speech engine loads', () =>
  runs('-e', "if (typeof require(process.argv[1]).OfflineRecognizer !== 'function') process.exit(1)", join(modules, 'sherpa-onnx-node')),
)
tries("the computer's driver loads", () =>
  runs(
    '--input-type=module',
    '-e',
    'import { pathToFileURL } from "node:url"; if (typeof (await import(pathToFileURL(process.argv[1]))).CuaDriver.create !== "function") process.exit(1)',
    join(modules, '@trycua', 'cua-driver', 'dist', 'index.js'),
  ),
)
/** Which runtimes it carries: the one in Rust runs only where it is alone. */
const inRust = join(resources, 'runtime', RUNTIME_PROGRAM)
const carries = { bundle: existsSync(join(resources, 'runtime', 'runtime.js')), rust: existsSync(inRust) }
process.stdout.write(
  `It carries ${carries.bundle ? "the TypeScript runtime's bundle" : 'no bundle'}${carries.rust ? ', and the runtime in Rust' : ''}\n`,
)
if (carries.rust) {
  // Started by nobody it knows, it says so and stops: its libraries are all here, and it is for this processor.
  const { status, stderr, error } = spawnSync(inRust, [], { encoding: 'utf8', timeout: 60_000 })
  check(
    'the runtime in Rust starts, and runs for Althar alone',
    status === 1 && stderr.trim() !== '',
    `${status} ${error?.message} ${stderr}`,
  )
}
// The bundle's terminals: the runtime in Rust has its own.
if (carries.bundle)
  tries("a terminal's shell starts", () =>
    runs(
      '-e',
      `const pty = require(process.argv[1]).spawn(${windows ? `'cmd.exe', ['/c', 'echo here']` : `'/bin/sh', ['-c', 'echo here']`}, {});` +
        "let said = ''; pty.onData((data) => (said += data)); pty.onExit(({ exitCode }) => { process.stdout.write(said.includes('here') ? 'here' : ''); process.exit(said.includes('here') ? exitCode : 1) })",
      join(modules, 'node-pty'),
    ),
  )
/** What a packaged process answers over its pipes, as the app speaks to it (crates/shell: dictation/speech.rs, computer/worker.rs). */
const says = async (script: string, question: Record<string, unknown>) => {
  const env = { ...process.env, ALTHAR_SPEECH: join(home, 'speech') }
  const child = spawn(node, [join(resources, script)], { cwd: resources, env, stdio: ['pipe', 'pipe', 'inherit'] })
  let said = ''
  child.stdout.setEncoding('utf8').on('data', (data: string) => (said += data))
  child.stdin.write(`${JSON.stringify({ id: '1', ...question })}\n`)
  await until(() => (said.includes('"id":"1"') && said.endsWith('\n')) || child.exitCode !== null, 60)
  // It goes with its input, as the app's end of it closes.
  child.stdin.end()
  const gone = await until(() => child.exitCode === 0, 30)
  if (!gone) child.kill()
  return { said: said.trim(), gone }
}
// Nothing it knows, which it says without the model, 670 MB no smoke brings down.
const answered = await says(join('speech', 'speech.js'), { type: 'hello' })
check(
  'the speech process answers over its pipes',
  answered.said === `{"type":"answer","id":"1","error":"The speech process doesn't know hello."}`,
)
check('and goes as they close', answered.gone)
// What is open on this computer; or, on a Mac that hasn't let Althar see other apps, that the driver couldn't say.
const inventory = await says(join('computer', 'worker.js'), { call: { op: 'inventory' } })
const said = inventory.said.split('\n').find((line) => line.startsWith('{"id":"1",'))
check('the computer process answers over its pipes', said !== undefined, inventory.said.slice(0, 200))
process.stdout.write(`      ${said?.includes('"kind":"inventory"') === true ? 'with what is open' : said}\n`)
check('and goes as they close', inventory.gone)
/**
 * What an agent's adapter answers to its first message, started as the runtime starts it: on the package's own Node, in the
 * person's folder. The agent's own program isn't here: Claude Code's adapter answers without it, and Codex's that it
 * couldn't start it: on Windows, where a shell starts it, that it stopped.
 */
const greeted = async (adapter: string) => {
  const project = join(home, 'Мои проекты')
  const [claude, codex] = [join(home, 'claude'), join(home, 'codex')]
  for (const folder of [project, claude, codex]) mkdirSync(folder, { recursive: true })
  const child = spawn(node, [join(modules, '@agentclientprotocol', adapter, 'dist', 'index.js')], {
    cwd: project,
    env: { ...process.env, CLAUDE_CONFIG_DIR: claude, CODEX_HOME: codex, CODEX_PATH: join(home, 'no-codex') },
    stdio: ['pipe', 'pipe', 'pipe'],
  })
  let [said, wrong] = ['', '']
  child.stdout.setEncoding('utf8').on('data', (data: string) => (said += data))
  child.stderr.setEncoding('utf8').on('data', (data: string) => (wrong += data))
  const hello = { protocolVersion: 1, clientCapabilities: {} }
  child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: hello })}\n`)
  const answer = () =>
    said
      .split('\n')
      .slice(0, -1)
      .find((line) => line.includes('"id":1'))
  await until(() => answer() !== undefined || child.exitCode !== null, 60)
  child.kill()
  return { answer: answer() ?? '', wrong }
}
const claudeCode = await greeted('claude-agent-acp')
check(
  "Claude Code's adapter answers",
  claudeCode.answer.includes('"protocolVersion":1'),
  (claudeCode.answer || claudeCode.wrong).slice(0, 400),
)
const codexSaid = await greeted('codex-acp')
check(
  "Codex's adapter answers, with no Codex to start",
  codexSaid.answer.includes('"error"') && codexSaid.wrong.includes('APP-SERVER'),
  `${codexSaid.answer} ${codexSaid.wrong}`.slice(0, 400),
)
check("no agent's own program ships", agentProgramsIn(resources).length === 0)

const drawn = (started: Started) => until(() => read(started.main).includes('stage=first-screen-drawn'), 150)
const first = start(installed.program, join(home, 'profile'))
const opened = await drawn(first)
check('Althar opens, its first screen drawn from its runtime', opened)
{
  // As the Electron app and Windows' installer try it before they put it in place, with another Althar open.
  // On Linux it unpacks itself, saying so for each file, in a folder of its own: another start of the same one shares the open
  // Althar's, and takes it away as it ends.
  const apart = mkdtempSync(join(home, 'trial-'))
  // An AppImage passes it on after `--no-sandbox` on a computer such as a runner (crates/app/src/trial.rs).
  const untouched = join(apart, 'profile')
  const { status, signal, stderr, error } = spawnSync(installed.program, ['--althar-trial'], {
    env: { ...process.env, APPIMAGE_EXTRACT_AND_RUN: '1', TMPDIR: apart, ALTHAR_PROFILE: untouched },
    encoding: 'utf8',
    stdio: ['ignore', 'ignore', 'pipe'],
    timeout: 150_000,
    maxBuffer: 1 << 30,
  })
  check('tried, it says it opens here', status === 0, `${status ?? signal} ${error?.message ?? ''} ${stderr.trim().split('\n').at(-1)}`)
  check('and is no Althar of anybody’s: it starts no profile', !existsSync(untouched))
}
if (mac && arch === process.arch) {
  // The engine is downloaded by the app itself, into a profile that never had one, and the page drawn by the helper of this very
  // bundle, under the signatures a person's copy has: 140 MB, as it is theirs the first time.
  const { status, signal, stdout, stderr, error } = spawnSync(installed.program, ['--althar-trial-page', join(home, 'page')], {
    encoding: 'utf8',
    timeout: 600_000,
  })
  check(
    'its own helper draws a page, on the engine it downloaded',
    status === 0,
    `${status ?? signal} ${error?.message ?? ''}\n${stdout}${stderr}`,
  )
}
if (!windows && !mac) {
  // Unpacked, every start of it shares its files: one that only comes to the open Althar leaves them there.
  const [unpacked] = readdirSync(tmpdir()).filter((name) => name.startsWith('appimage_extracted_'))
  const again = start(installed.program, join(home, 'profile'))
  const ended = await until(() => again.child.exitCode !== null || again.child.signalCode !== null, 60)
  const left = unpacked !== undefined && existsSync(join(tmpdir(), unpacked, 'resources'))
  check('started again, it comes to the one that is open, which keeps its files', ended && left, `ended ${ended}, unpacked in ${unpacked}`)
}
check(`it is a packaged ${version}`, read(first.main).includes(`version=${version} `) && read(first.main).includes('packaged=true'))
/** What `althar` on the command line says of the workspace open in the app, over the runtime's private socket. */
const inspected = spawnSync(node, [commandLine, 'inspect', '--profile', join(home, 'profile')], {
  encoding: 'utf8',
  timeout: 60_000,
})
const reached = inspected.status === 0 && /home_[0-9a-f]{32}/.test(inspected.stdout)
if (carries.bundle)
  check('`althar` on the command line reaches it', reached, `${inspected.stdout}${inspected.stderr}${inspected.error?.message ?? ''}`)
// Owed before the switch: the runtime in Rust doesn't listen on the profile's private socket. Once it does, this says so.
else
  check('OWED: `althar` on the command line doesn’t reach the runtime in Rust yet', !reached, 'it does now: ask it as the bundle is asked')
check('it quits when asked, its runtime stopped', await quit(first))
if (failed > 0) logs(first)

if (windows && opened) {
  // As Windows opens it at login: Althar works, and nobody sees a window until they ask for one.
  const profile = join(home, 'profile-login')
  const atLogin = start(installed.program, profile, undefined, ['--hidden'])
  check('opened at login, its runtime works', await until(() => read(atLogin.runtime).includes('Runtime ready'), 120))
  await sleep(10_000)
  check('and it shows no window', !read(atLogin.main).includes('stage=first-screen-drawn'))
  const asked = start(installed.program, profile)
  check('opened by the person, its window comes', await drawn(atLogin))
  check('in the Althar that was running', await until(() => asked.child.exitCode === 0, 30))
  check('and it quits', await quit(atLogin))
  if (failed > 0) logs(atLogin)
}

if (updating && opened) {
  const feed = await serve()
  // What the update replaces, told from what replaces it: by when the file took its place, and on a Mac by its version.
  const before = statSync(installed.program).ctimeMs
  const second = start(installed.program, join(home, 'profile-update'), feed.url)
  await drawn(second)
  const cache = windows
    ? join(process.env.LOCALAPPDATA ?? '', 'althar-updater')
    : mac
      ? join(process.env.HOME ?? '', 'Library', 'Caches', 'althar-updater')
      : join(home, 'cache', 'althar-updater')
  const pending = join(cache, 'pending', 'update-info.json')
  check('the newer version is found and downloaded', await until(() => read(pending).includes(feed.name), 120))
  // Told from the AppImage that runs, or the installer Windows keeps; a Mac's first has no zip to be told from.
  const came = () =>
    read(second.main)
      .split('\n')
      .find((line) => line.includes('message="Update downloaded"')) ?? ''
  await until(() => came() !== '', 30)
  check('only what of it is new was fetched', came() !== '' && came().includes('whole_because') === mac, came())
  // On a Mac the app in the zip is unpacked and its signature checked before it is ready, which takes a slow disk a while.
  check('and is ready to go in', await until(() => read(second.main).includes('message="Update ready"'), 180))
  check('Althar quits with it', await quit(second))
  const replaced = () => {
    if (!mac) return existsSync(installed.program) && statSync(installed.program).ctimeMs !== before
    const plist = join(home, 'Applications', 'Althar.app', 'Contents', 'Info.plist')
    return spawnSync('plutil', ['-extract', 'CFBundleShortVersionString', 'raw', plist], { encoding: 'utf8' }).stdout.trim() === NEWER
  }
  // Windows' installer goes on after Althar has gone, so it is waited for; and for the rest of what it installs, below.
  check('the newer version is in its place', await until(replaced, 120))
  if (windows) await until(() => spawnSync('tasklist', { encoding: 'utf8' }).stdout.toLowerCase().includes('-setup') === false, 120)
  check('nothing went wrong putting it there', !read(second.main).includes('Update not installed'))
  if (failed > 0) logs(second)
  feed.close()
  const third = start(installed.program, join(home, 'profile-after'))
  check('the version it installed opens, the native app', (await drawn(third)) && read(third.main).includes('native=true'))
  check('and quits', await quit(third))
}

await installed.remove()
if (failed === 0) rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 1000 })
process.stdout.write(failed === 0 ? 'All of it holds.\n' : `${failed} failed; what it left is in ${home}\n`)
process.exit(failed === 0 ? 0 : 1)
