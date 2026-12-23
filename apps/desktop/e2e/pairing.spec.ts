import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, copyFileSync, existsSync, realpathSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

import { Schema } from 'effect'
import { ClientDeviceId, WorkspaceId } from '@althar/contracts'
import { ownPort } from '@althar/testing'
import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { type App, appKind, expect, launch } from './driver/driver'
import { terminalKeys } from './driver/edges'
import { ELECTRON, launchElectron } from './driver/electron'
import { openFirstProject } from './driver/flows'

const progress = (message: string) => process.stdout.write(`${message}\n`)
/** A blocked native keychain dialog must produce a failed test, rather than leave its worker hanging. */
const closeDesktop = async (app: App) => {
  const deadline = AbortSignal.timeout(budget.medium)
  let force = () => {}
  const late = new Promise<never>((_, reject) => {
    force = () => {
      ELECTRON.get(app)?.electronApp.process().kill('SIGKILL')
      reject(new Error('The desktop did not close within its shutdown budget.'))
    }
  })
  deadline.addEventListener('abort', force, { once: true })
  try {
    await Promise.race([app.close(), late])
  } finally {
    deadline.removeEventListener('abort', force)
  }
}

const repo = (root: string, name: string) => {
  const path = join(root, name)
  execFileSync('git', ['init', '-q', '-b', 'main', path])
  execFileSync(
    'git',
    ['-c', 'user.name=Fixture', '-c', 'user.email=balazs@otakomaiya.com', 'commit', '-q', '--allow-empty', '-m', 'Initial'],
    { cwd: path },
  )
  return path
}
// On a Mac the native keyring is the person's login keychain; with the test's temporary HOME macOS finds none and pops a
// "Keychain Not Found" dialog. So it runs only where the workflow made a disposable keychain and named it in
// ALTHAR_E2E_ISOLATED_KEYCHAIN (desktop.yml's native pairing job), never on CI=true alone.
const isolatedKeychain = process.env.ALTHAR_E2E_ISOLATED_KEYCHAIN
/**
 * Whether macOS's default keychain and its whole search list are that one disposable file, so the app can reach no other
 * (checked only where the variable is set; `security` here lists settings and opens no keychain).
 */
const keychainIsolated = (path: string): boolean => {
  try {
    const listed = (command: string): string[] =>
      execFileSync('security', [command, '-d', 'user'], { encoding: 'utf8' })
        .split('\n')
        .map((line) => line.trim().replace(/^"|"$/g, ''))
        .filter((line) => line !== '')
        .map((line) => realpathSync(line))
    const expected = realpathSync(path)
    const list = listed('list-keychains')
    return listed('default-keychain').every((line) => line === expected) && list.length === 1 && list[0] === expected
  } catch {
    return false
  }
}
test.skip(
  process.platform === 'darwin' && (isolatedKeychain === undefined || isolatedKeychain === '' || !keychainIsolated(isolatedKeychain)),
  "Needs macOS to use only a disposable keychain (ALTHAR_E2E_ISOLATED_KEYCHAIN, set up by the native pairing CI job): it never touches a person's login keychain",
)

const PAIRS = 'pairs a desktop with a separate HTTPS workspace, reconnects after restart and loses access immediately on revocation'

test(PAIRS, () => pairs((home, env, options) => launch(home, env, options)))

// The key the Electron app sealed, and the device it is to the workspace, are the native app's from its first launch.
test('keeps a workspace the Electron app paired, once the native app takes over from it', async () => {
  test.skip(appKind() === 'electron', 'the native app takes over from it')
  await pairs(launchElectron)
})

/** Pairs in the app `first` launches, then goes on in the one the specs drive, on the same profile. */
const pairs = async (first: typeof launchElectron) => {
  const root = mkdtempSync(join(tmpdir(), 'althar-pairing-e2e-'))
  chmodSync(root, 0o700)
  repo(root, 'remote-project')
  const certificate = join(root, 'certificate.pem')
  const key = join(root, 'key.pem')
  copyFileSync(resolve('../../packages/transport-node/tests/fixtures/tls/certificate.pem'), certificate)
  copyFileSync(resolve('../../packages/transport-node/tests/fixtures/tls/key.pem'), key)
  chmodSync(certificate, 0o600)
  chmodSync(key, 0o600)
  const entry = resolve('test-results/network-host/network-host.js')
  execFileSync(process.execPath, [resolve('node_modules/vite-plus/bin/vp'), 'build', '--config', 'e2e/networkHost.config.ts'], {
    stdio: 'pipe',
  })
  // Named before the host starts, as its pairing code carries it, and the same after a restart, as the paired desktop
  // knows the workspace by it: one the system never hands out by itself, so nothing else takes it meanwhile (`ownPort`).
  const port = await ownPort()
  const readySchema = Schema.Struct({
    workspaceId: WorkspaceId,
    hostDeviceId: ClientDeviceId,
    projectId: Schema.String,
    taskId: Schema.String,
  })
  const savedSchema = Schema.Struct({
    homes: Schema.Array(
      Schema.Struct({ id: Schema.String, https: Schema.optional(Schema.Struct({ deviceId: Schema.optional(Schema.String) })) }),
    ),
  })
  const start = async () => {
    let output = ''
    const child = spawn(process.execPath, [entry, 'serve', root, String(port)], { stdio: ['ignore', 'pipe', 'pipe'] })
    let diagnostics = ''
    child.stdout.on('data', (chunk: Buffer) => {
      output = (output + chunk.toString('utf8')).slice(-16_384)
    })
    child.stderr.on('data', (chunk: Buffer) => {
      diagnostics = (diagnostics + chunk.toString('utf8')).slice(-16_384)
    })
    const closed = new Promise<void>((resolve) => child.once('close', () => resolve()))
    try {
      await expect
        .poll(() => {
          if (child.exitCode !== null) throw new Error(diagnostics || 'Host fixture stopped')
          return output.includes('\n')
        })
        .toBe(true)
      return { child, closed, ready: Schema.decodeUnknownSync(readySchema)(JSON.parse(output.trim())) }
    } catch (error) {
      child.kill('SIGTERM')
      await closed
      throw error
    }
  }
  let host = await start()
  progress('Native pairing: standalone host ready')
  const clientRoot = mkdtempSync(join(tmpdir(), 'althar-pairing-client-'))
  const clientEnvironment = {
    ALTHAR_NATIVE_KEYRING: '1',
    // macOS resolves the logged-in user's keychain through its home. Keep that OS context on the isolated CI runner;
    // launch still supplies this test's own profile, worktrees and provider home.
    ...(process.platform === 'darwin' && isolatedKeychain !== undefined && process.env.HOME !== undefined
      ? { HOME: process.env.HOME }
      : {}),
  }
  let app = await first(clientRoot, clientEnvironment, {}).catch(async (error: unknown) => {
    host.child.kill('SIGTERM')
    await host.closed
    throw error
  })
  let page = app.window
  try {
    progress('Native pairing: desktop opened')
    await openFirstProject(app, repo(clientRoot, 'local-project'))
    progress('Native pairing: local project opened')
    // Electron can seal with less than the system's keyring, a test's mock or plain text; the native app has nothing else to
    // seal with, and pairs nothing without it.
    const electronApp = ELECTRON.get(app)?.electronApp
    if (electronApp !== undefined) {
      const storage = await electronApp.evaluate(({ app, safeStorage }) => ({
        available: safeStorage.isEncryptionAvailable(),
        backend: process.platform === 'linux' ? safeStorage.getSelectedStorageBackend() : 'OS keychain',
        mocked: app.commandLine.hasSwitch('use-mock-keychain'),
        passwordStore: app.commandLine.getSwitchValue('password-store'),
      }))
      // Pairing requires a real OS keyring in this native test.
      expect(storage.available).toBe(true)
      expect(storage.backend).not.toBe('basic_text')
      expect(storage.backend).not.toBe('unknown')
      expect(storage.mocked).toBe(false)
      expect(storage.passwordStore).not.toBe('basic')
    }
    progress('Native pairing: real OS keyring available')
    const invitation = Schema.decodeUnknownSync(Schema.Struct({ code: Schema.String }))(
      JSON.parse(execFileSync(process.execPath, [entry, 'pair', root], { encoding: 'utf8' })),
    )
    await page.getByRole('button', { name: 'Computers', exact: true }).click()
    await page.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
    // A first workspace opens on what a workspace is, then how to set one up; one set up already pairs, or is checked over SSH.
    await page.getByRole('dialog', { name: 'Your first workspace' }).getByRole('button', { name: 'Set one up' }).click()
    await page.getByRole('radio', { name: /^With a pairing code/ }).click()
    await page.getByRole('button', { name: 'Paste its code', exact: true }).click()
    await page.still()
    await page.screenshot({ path: 'test-results/pairing-flow-01-entry.png' })
    await page.getByLabel('Pairing code', { exact: true }).fill(invitation.code)
    await expect(page.getByText(`https://127.0.0.1:${port}`, { exact: true })).toBeVisible()
    await page.getByLabel('Name', { exact: true }).fill('My VPS')
    await page.still()
    await page.screenshot({ path: 'test-results/pairing-flow-02-confirm.png' })
    await page.emulate({ colorScheme: 'dark' })
    await page.still()
    await page.screenshot({ path: 'test-results/pairing-flow-02-confirm-dark.png' })
    await page.emulate({ colorScheme: 'light' })
    await page.still()
    let remote = await Promise.race([
      app.opening(() => page.getByRole('button', { name: 'Pair and open', exact: true }).click()),
      page
        .getByRole('dialog')
        .getByRole('alert')
        .waitFor()
        .then(async () => {
          throw new Error((await page.getByRole('dialog').getByRole('alert').textContent()) ?? '')
        }),
    ])
    await expect(remote.getByRole('button', { name: 'My VPS, connected. Computers', exact: true })).toBeVisible()
    progress('Native pairing: paired remote window connected')
    await remote
      .getByRole('complementary', { name: 'Projects' })
      .getByRole('button', { name: /^remote-project/ })
      .click()
    await expect(remote.getByRole('heading', { name: 'remote-project', exact: true })).toBeVisible()
    expect((await remote.connection()).role).toBe('socket')
    expect(await remote.picksFolder()).toBe(false)
    // Its terminal, over the paired connection: Ctrl+` opens a shell on the workspace, in the project's folder there, that runs
    // what is typed and sends back what it prints.
    const drawer = remote.getByRole('region', { name: 'Runs and terminals drawer' })
    const keys = terminalKeys(app, drawer)
    await expect(async () => {
      if ((await drawer.count()) === 0) await remote.keyboard.press('Control+Backquote')
      await expect(keys).toBeFocused({ timeout: budget.small })
    }).toPass()
    // zsh's, bash's and PowerShell's alike: the word once in what was typed, and again in what the command printed.
    await remote.keyboard.type('echo althar-paired > from-the-paired-window.txt; cat from-the-paired-window.txt')
    await remote.keyboard.press('Enter')
    await expect.poll(() => existsSync(join(root, 'remote-project', 'from-the-paired-window.txt'))).toBe(true)
    // What it printed came back to the window: everything in the terminal, chosen and copied with the system's keys.
    const mac = process.platform === 'darwin'
    await expect
      .poll(async () => {
        await remote.keyboard.press(mac ? 'Meta+a' : 'Control+Shift+a')
        await remote.keyboard.press(mac ? 'Meta+c' : 'Control+Shift+c')
        const copied = await app.clipboardText()
        return copied.split('althar-paired').length - 1
      })
      .toBeGreaterThanOrEqual(2)
    await remote.still()
    await remote.screenshot({ path: 'test-results/pairing-flow-03-terminal.png' })
    await remote.keyboard.press('Control+Backquote')
    await expect(drawer).toHaveCount(0)
    const local = Schema.decodeUnknownSync(Schema.Struct({ homeId: WorkspaceId }))(
      JSON.parse(readFileSync(join(clientRoot, 'profile/api/endpoint.json'), 'utf8')),
    )
    expect(local.homeId).not.toBe(host.ready.workspaceId)
    await remote.still()
    await remote.screenshot({ path: 'test-results/pairing-flow-03-remote.png' })
    host.child.kill('SIGTERM')
    await host.closed
    await expect(remote.getByRole('button', { name: 'My VPS, disconnected. Computers', exact: true })).toBeVisible()
    const before = host.ready
    host = await start()
    expect(host.ready).toEqual(before)
    await remote.getByRole('button', { name: 'Reconnect', exact: true }).click()
    await expect(remote.getByRole('button', { name: 'My VPS, connected. Computers', exact: true })).toBeVisible()
    progress('Native pairing: connected after host restart')
    await expect(remote.getByRole('heading', { name: 'remote-project', exact: true })).toBeVisible()
    // As it is kept in the profile, with the device this computer is to it.
    const kept = Schema.decodeUnknownSync(savedSchema)(JSON.parse(readFileSync(join(clientRoot, 'profile/homes.json'), 'utf8')))
    const saved = kept.homes[0]
    if (saved?.https === undefined) throw new Error('No saved paired workspace')
    await closeDesktop(app)
    progress('Native pairing: desktop closed for relaunch')
    app = await launch(clientRoot, clientEnvironment)
    page = app.window
    progress('Native pairing: desktop relaunched')
    // A workspace saved: this computer leads the bar.
    const thisComputer = page.getByRole('button', { name: /^This (Mac|PC|computer)\. Computers$/ })
    await expect(thisComputer).toBeVisible()
    await thisComputer.click()
    await page.getByRole('menuitem', { name: 'Manage workspaces…', exact: true }).click()
    const manage = page.getByRole('dialog', { name: 'Workspaces', exact: true })
    await expect(manage.getByText('My VPS', { exact: true })).toBeVisible()
    await manage.getByRole('button', { name: 'My VPS, more', exact: true }).click()
    await page.getByRole('menuitem', { name: 'Forget', exact: true }).click()
    await expect(manage.getByText('My VPS', { exact: true })).toHaveCount(0)
    await expect.poll(() => readFileSync(join(clientRoot, 'profile/connection-keys/devices.json'), 'utf8').includes(saved.id)).toBe(false)
    await manage.getByRole('button', { name: 'Undo', exact: true }).click()
    await expect(manage.getByText('My VPS', { exact: true })).toBeVisible()
    // Changing one's mind while Undo is saving must leave the final Forget in force, including its sealed key.
    await manage.getByRole('button', { name: 'My VPS, more', exact: true }).click()
    await page.getByRole('menuitem', { name: 'Forget', exact: true }).click()
    await expect.poll(() => readFileSync(join(clientRoot, 'profile/connection-keys/devices.json'), 'utf8').includes(saved.id)).toBe(false)
    await expect.poll(async () => (await page.savedWorkspaces()).length).toBe(0)
    await manage.getByRole('button', { name: 'Undo', exact: true }).click()
    await expect(manage.getByText('My VPS', { exact: true })).toBeVisible()
    remote = await app.opening(() => manage.getByRole('button', { name: /^remote-project/ }).click())
    await expect(remote.getByRole('heading', { name: 'remote-project', exact: true })).toBeVisible()
    expect((await remote.connection()).device).toBe(saved.https.deviceId)
    progress('Native pairing: restored workspace connected with its saved device')
    const deviceId = saved.https.deviceId
    if (deviceId === undefined) throw new Error('No saved paired device')
    execFileSync(process.execPath, [entry, 'revoke', root, deviceId])
    await expect(remote.getByRole('button', { name: 'My VPS, disconnected. Computers', exact: true })).toBeVisible()
    progress('Native pairing: revocation disconnected the client')
    expect(readFileSync(join(clientRoot, 'profile/homes.json'), 'utf8')).not.toContain(invitation.code)
  } finally {
    await page.screenshot({ path: 'test-results/pairing-flow-outcome.png' }).catch(() => undefined)
    await closeDesktop(app)
    host.child.kill('SIGTERM')
    await host.closed
    rmSync(root, { recursive: true, force: true })
    rmSync(clientRoot, { recursive: true, force: true })
  }
}
