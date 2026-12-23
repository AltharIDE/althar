import { execFileSync, spawnSync } from 'node:child_process'
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

/*
 * Whether a person who moves between the Electron app and the native one keeps their sign-ins: what the shipped Electron's
 * safeStorage seals under Althar's name opens in the native app's sealing, and the other way round, each with the key the
 * other made first (crates/shell/src/system/sealing.rs). Against the system's own keyring, so run it on a computer of
 * nobody's: a CI runner, where native.yml runs it on a Mac and Windows, or on Linux under
 *
 *   dbus-run-session -- sh -c 'printf pw | gnome-keyring-daemon --unlock --components=secrets && node scripts/moves/sealing.ts'
 *
 * It takes away the key Althar keeps in that keyring, so it refuses to run where it isn't told that is fine (`CI=true`).
 * On a Mac it makes a keychain of its own for the run and gives back the one that was the default.
 */

if (process.env.CI !== 'true')
  throw new Error("This replaces Althar's key in the system's keyring: run it with CI=true on a computer of nobody's.")

const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'
const root = resolve(import.meta.dirname, '../..')
const home = mkdtempSync(join(tmpdir(), 'althar-sealing-'))
const SERVICE = 'Althar Safe Storage'
const ID = 'dev.althar.app'
const TOKEN = 'ghp_a token, žluťoučký 🔑'

const run = (command: string, args: ReadonlyArray<string>) => execFileSync(command, [...args], { encoding: 'utf8', timeout: 120_000 })
let failed = 0
const check = (what: string, holds: boolean, otherwise = '') => {
  if (!holds) failed += 1
  process.stdout.write(`${holds ? 'ok  ' : 'FAIL'} ${what}${holds || otherwise === '' ? '' : `: ${otherwise}`}\n`)
}

/* ---- the two programs ---- */

const desktop = join(root, '../desktop')
const electronIn = (): string => {
  const path: unknown = createRequire(join(desktop, 'package.json'))('electron')
  if (typeof path !== 'string') throw new Error('Electron has no program')
  return path
}

/** Signs a program or an app as the same one to a Mac's keychain, as the two Althars are by their id and their maker. */
const signAs = (path: string) =>
  run('codesign', ['--force', '--sign', '-', '--identifier', ID, '--requirements', `=designated => identifier "${ID}"`, path])
const cdhash = (path: string) => {
  const said = spawnSync('codesign', ['-dvvv', path], { encoding: 'utf8' }).stderr
  return /^CDHash=([0-9a-f]+)$/m.exec(said)?.[1] ?? ''
}

run('cargo', ['build', '--release', '-p', 'althar-shell', '--example', 'seal'])
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'target')
let native = join(target, 'release', 'examples', windows ? 'seal.exe' : 'seal')
let electron = electronIn()
let apps: ReadonlyArray<string> = []
if (mac) {
  const app = join(home, 'Althar.app')
  cpSync(resolve(electron, '../../..'), app, { recursive: true, verbatimSymlinks: true })
  electron = join(app, 'Contents', 'MacOS', 'Electron')
  const own = join(home, 'seal')
  cpSync(native, own)
  native = own
  signAs(app)
  signAs(native)
  apps = [app, native]
}

type Ask = { readonly seal: string } | { readonly open: string }
type Answer = { readonly sealed?: string; readonly opened?: string; readonly failed?: string }

const byElectron = (folder: string, ...asks: ReadonlyArray<Ask>): ReadonlyArray<Answer> => {
  const switches = process.platform === 'linux' ? ['--no-sandbox'] : []
  const ran = spawnSync(electron, [...switches, join(import.meta.dirname, 'electron.cjs'), folder, JSON.stringify(asks)], {
    encoding: 'utf8',
    timeout: 90_000,
  })
  const said = /^ANSWERS (.+)$/m.exec(ran.stdout)?.[1]
  if (said === undefined)
    return asks.map(() => ({ failed: `Electron said nothing (${ran.status}, ${ran.signal}): ${ran.stderr.slice(-800)}` }))
  return JSON.parse(said) as ReadonlyArray<Answer>
}

const byNative = (folder: string, ask: Ask): Answer => {
  const [kind, value] = 'seal' in ask ? ['seal', ask.seal] : ['open', ask.open]
  const ran = spawnSync(native, [kind, value, folder], { encoding: 'utf8', timeout: 90_000 })
  if (ran.status !== 0) return { failed: `(${ran.status}, ${ran.signal}) ${ran.stderr}` }
  const said = ran.stdout.trimEnd()
  return kind === 'seal' ? { sealed: said } : { opened: said }
}

/* ---- the keyring ---- */

const keychain = join(home, 'sealing.keychain-db')
const PASSWORD = 'for this run'
let restore = () => {}
if (mac) {
  const list = (args: ReadonlyArray<string>) =>
    run('security', args)
      .split('\n')
      .map((line) => line.trim().replaceAll('"', ''))
      .filter((line) => line !== '')
  const before = { default: list(['default-keychain', '-d', 'user'])[0], all: list(['list-keychains', '-d', 'user']) }
  restore = () => {
    if (before.default !== undefined) run('security', ['default-keychain', '-d', 'user', '-s', before.default])
    run('security', ['list-keychains', '-d', 'user', '-s', ...before.all])
    run('security', ['delete-keychain', keychain])
  }
  run('security', ['create-keychain', '-p', PASSWORD, keychain])
  run('security', ['set-keychain-settings', keychain])
  run('security', ['unlock-keychain', '-p', PASSWORD, keychain])
  run('security', ['list-keychains', '-d', 'user', '-s', keychain])
  run('security', ['default-keychain', '-d', 'user', '-s', keychain])
}

/** Forgets the key, as on a computer Althar was never on; and a folder of Electron's data with nothing in it. */
const afresh = (name: string) => {
  const folder = join(home, name)
  mkdirSync(folder)
  if (mac) spawnSync('security', ['delete-generic-password', '-s', SERVICE, keychain])
  if (process.platform === 'linux') spawnSync('secret-tool', ['clear', 'application', 'Althar'])
  return folder
}

/** Whose item a Mac's keychain has, as each app names it. */
const account = () => {
  const said = spawnSync('security', ['find-generic-password', '-s', SERVICE, keychain], { encoding: 'utf8' }).stdout
  return /"acct"<blob>="([^"]*)"/.exec(said)?.[1]
}

/**
 * Lets both programs at the item one of them made. macOS lets an app at another's item where it is the same app to it: by
 * its identifier, which they share here as Althar's do, and by its maker's team, which a program signed by nobody has not:
 * so the two are named by what they are.
 */
const share = () => {
  if (!mac) return
  const both = apps.map((path) => `cdhash:${cdhash(path)}`).join(',')
  run('security', ['set-generic-password-partition-list', '-S', both, '-s', SERVICE, '-k', PASSWORD, keychain])
}

/* ---- both ways ---- */

try {
  const accounts: Array<string | undefined> = []
  {
    const folder = afresh('electron-first')
    const [made] = byElectron(folder, { seal: TOKEN })
    check('Electron seals with a key it makes', made?.sealed !== undefined, made?.failed)
    if (mac) accounts.push(account())
    if (windows) check('and keeps the key in Local State', readFileSync(join(folder, 'Local State'), 'utf8').includes('encrypted_key'))
    share()
    const opened = byNative(folder, { open: made?.sealed ?? '' })
    check('the native app opens it', opened.opened === TOKEN, opened.failed ?? opened.opened)
    const own = byNative(folder, { seal: TOKEN })
    const [back, still] = byElectron(folder, { open: own.sealed ?? '' }, { open: made?.sealed ?? '' })
    check('Electron opens what the native app sealed with that key', back?.opened === TOKEN, own.failed ?? back?.failed)
    check('and still opens its own', still?.opened === TOKEN, still?.failed)
  }
  {
    const folder = afresh('native-first')
    const made = byNative(folder, { seal: TOKEN })
    check('the native app seals with a key it makes', made.sealed !== undefined, made.failed)
    if (mac) accounts.push(account())
    share()
    const [opened, own] = byElectron(folder, { open: made.sealed ?? '' }, { seal: TOKEN })
    check('Electron opens it', opened?.opened === TOKEN, opened?.failed)
    const back = byNative(folder, { open: own?.sealed ?? '' })
    check('the native app opens what Electron sealed with that key', back.opened === TOKEN, own?.failed ?? back.failed)
  }
  if (mac) check('both name the item alike', accounts[0] !== undefined && accounts[0] === accounts[1], accounts.join(' and '))
  const folder = afresh('another')
  const lost = byNative(folder, { seal: 'x' })
  const other = afresh('and-another')
  const refused = byNative(other, { open: lost.sealed ?? '' })
  check(
    'a seal whose key is gone is refused, to be signed in again',
    refused.failed?.includes('unreadable=true') === true,
    refused.failed ?? refused.opened,
  )
} finally {
  restore()
  rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 })
}
if (failed > 0) process.exit(1)
