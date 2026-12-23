import { execFileSync, spawnSync } from 'node:child_process'
import { cpSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { homedir } from 'node:os'
import { join, resolve } from 'node:path'

/*
 * Whether the switch that opens Althar at login (crates/shell/src/preferences/login.rs) is one with the system: turned on,
 * read back from the system, and turned off; on Windows also that it is the very switch the shipped Electron turns on under
 * Althar's name, so a person who moves keeps theirs and can turn it off. On a Mac the system asks for an app's bundle, so
 * the program is put in one. For a CI runner (`CI=true`): it changes what opens at login.
 */

if (process.env.CI !== 'true') throw new Error("This changes what opens at login: run it with CI=true on a computer of nobody's.")

const windows = process.platform === 'win32'
const mac = process.platform === 'darwin'
if (!mac && !windows) throw new Error('Linux has no such switch.')
const root = resolve(import.meta.dirname, '../..')
const ID = 'dev.althar.app'
let failed = 0
const check = (what: string, holds: boolean, otherwise = '') => {
  if (!holds) failed += 1
  process.stdout.write(`${holds ? 'ok  ' : 'FAIL'} ${what}${holds || otherwise === '' ? '' : `: ${otherwise}`}\n`)
}

execFileSync('cargo', ['build', '--release', '-p', 'althar-shell', '--example', 'login'], { stdio: 'inherit' })
const built = join(process.env.CARGO_TARGET_DIR ?? join(root, 'target'), 'release', 'examples', windows ? 'login.exe' : 'login')

/** The program, on a Mac as the one of an app in the person's Applications. */
const app = join(homedir(), 'Applications', 'Althar login check.app')
const program = (() => {
  if (!mac) return built
  const programs = join(app, 'Contents', 'MacOS')
  mkdirSync(programs, { recursive: true })
  const own = join(programs, 'althar')
  cpSync(built, own)
  const keys = {
    CFBundleIdentifier: ID,
    CFBundleExecutable: 'althar',
    CFBundleName: 'Althar',
    CFBundlePackageType: 'APPL',
    CFBundleShortVersionString: '1.0.0',
  }
  const plist = Object.entries(keys).map(([key, value]) => `<key>${key}</key><string>${value}</string>`)
  writeFileSync(
    join(app, 'Contents', 'Info.plist'),
    `<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict>${plist.join('')}</dict></plist>\n`,
  )
  execFileSync('codesign', ['--force', '--sign', '-', app], { stdio: 'inherit' })
  return own
})()

const native = (asked: 'on' | 'off' | 'says') => {
  const ran = spawnSync(program, [asked], { encoding: 'utf8', timeout: 60_000 })
  return ran.status === 0 ? ran.stdout.trim() : `failed (${ran.status}): ${ran.stderr.trim()}`
}

const RUN = String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
const APPROVED = String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run`
/** What Windows itself has of Althar under a key, by its own `reg`. */
const registry = (key: string) =>
  spawnSync('reg', ['query', key], { encoding: 'utf8' })
    .stdout.split('\n')
    .filter((line) => /althar/i.test(line))
    .map((line) => line.trim())

/** The shipped Electron, asked to turn it on or off as Althar's does (main/diagnostics/launch.ts). */
const electron = (on: boolean) => {
  const path: unknown = createRequire(join(root, '../desktop/package.json'))('electron')
  if (typeof path !== 'string') throw new Error('Electron has no program')
  const ran = spawnSync(path, [join(import.meta.dirname, 'loginElectron.cjs'), String(on)], { encoding: 'utf8', timeout: 90_000 })
  return ran.status === 0 ? '' : `(${ran.status}) ${ran.stderr.slice(-800)}`
}

try {
  check('is off to begin with', native('off') === 'off', native('says'))
  const on = native('on')
  check('turned on, the system says it is', on === 'on' && native('says') === 'on', on)
  if (windows) {
    const run = registry(RUN)
    check(
      'it is one value, that opens this program in the background',
      run.length === 1 && run[0]?.includes('login.exe" --hidden') === true,
      run.join('; '),
    )
    // As Task Manager's Startup turns one off: the person's switch turns it on again.
    execFileSync('reg', ['add', APPROVED, '/v', 'electron.app.Althar', '/t', 'REG_BINARY', '/d', '030000000000000000000000', '/f'])
    check('turned off by Windows, it says so', native('says') === 'off')
    check('and turned on again it is', native('on') === 'on')
  }
  const off = native('off')
  check('turned off, the system says it is', off === 'off' && native('says') === 'off', off)
  if (windows) {
    check('and nothing of it is left', [...registry(RUN), ...registry(APPROVED)].length === 0, registry(RUN).join('; '))
    const told = electron(true)
    const run = registry(RUN)
    check('Electron turns on the same one', told === '' && run.length === 1 && native('says') === 'on', `${told}${run.join('; ')}`)
    check('which this turns off', native('off') === 'off' && registry(RUN).length === 0, registry(RUN).join('; '))
  }
} finally {
  native('off')
  if (mac) rmSync(app, { recursive: true, force: true })
}
if (failed > 0) process.exit(1)
