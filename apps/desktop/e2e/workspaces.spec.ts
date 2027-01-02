import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir, userInfo } from 'node:os'
import { join, resolve } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask } from './driver/flows'
import { appPath } from './support'
import { repository } from '../tests/repository'

const quote = (value: string) => `'${value.replaceAll("'", "'\\''")}'`
const portNumber = () =>
  new Promise<number>((resolve, reject) => {
    const server = createServer()
    server.once('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      if (address === null || typeof address === 'string') {
        server.close()
        reject(new Error('No fixture port'))
        return
      }
      server.close((error) => (error == null ? resolve(address.port) : reject(error)))
    })
  })

test('checks an SSH workspace, isolates its window and local services, and reconnects without reopening its store', async () => {
  test.skip(process.platform !== 'linux', 'The isolated OpenSSH daemon runs on Linux; native lifecycle and UI tests cover each platform.')
  const root = mkdtempSync(join(tmpdir(), 'althar-desktop-ssh-'))
  chmodSync(root, 0o700)
  const fixture = resolve('test-results/home-host.mjs')
  execFileSync('bun', ['build', 'e2e/workspaceHost.ts', '--target=node', `--outfile=${fixture}`], { stdio: 'pipe' })
  for (const key of ['host', 'client'])
    execFileSync('/usr/bin/ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-f', join(root, key)], { stdio: 'pipe' })
  const port = await portNumber()
  const config = join(root, 'sshd.conf')
  // Fixture keys only; anonymized container root ownership requires this isolated daemon's StrictModes exception.
  writeFileSync(
    config,
    `Port ${port}\nListenAddress 127.0.0.1\nHostKey ${join(root, 'host')}\nPidFile ${join(root, 'sshd.pid')}\nAuthorizedKeysFile ${join(root, 'client.pub')}\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nStrictModes no\nAllowUsers ${userInfo().username}\nLogLevel VERBOSE\n`,
    { mode: 0o600 },
  )
  const daemon = spawn('/usr/sbin/sshd', ['-D', '-e', '-f', config], {
    stdio: ['ignore', 'ignore', 'pipe'],
    env: { PATH: '/usr/bin:/bin' },
  })
  let log = ''
  daemon.stderr.on('data', (chunk: Buffer) => {
    log = (log + chunk.toString('utf8')).slice(-16_384)
  })
  const ended = new Promise<void>((resolve) => {
    daemon.once('close', () => resolve())
    daemon.once('error', () => resolve())
  })
  // An editor of the person's, on this computer.
  const bin = join(root, 'bin')
  mkdirSync(bin)
  writeFileSync(join(bin, 'cursor'), '#!/bin/sh\n', { mode: 0o755 })
  const app = await launch(root, { PATH: `${bin}:${appPath(root)}` }).catch(async (error: unknown) => {
    daemon.kill('SIGTERM')
    await ended
    throw error
  })
  try {
    await expect
      .poll(() => {
        if (daemon.exitCode !== null) throw new Error(log)
        return log
      })
      .toContain('Server listening')
    await openFirstProject(app, repository(root))
    await startTask(app.window, 'Work over SSH', '[lead:wait]')
    await expect(
      app.window.getByRole('region', { name: 'Running', exact: true }).getByRole('button', { name: 'Work over SSH', exact: true }),
    ).toBeVisible()
    const profile = join(root, 'profile')
    await expect.poll(() => existsSync(join(profile, 'api/endpoint.json'))).toBe(true)
    const endpoint: { homeId: string } = JSON.parse(readFileSync(join(profile, 'api/endpoint.json'), 'utf8'))
    const known = join(root, 'known_hosts')
    writeFileSync(known, `[127.0.0.1]:${port} ${readFileSync(join(root, 'host.pub'), 'utf8')}`, { mode: 0o600 })
    const sshConfig = join(root, 'ssh.conf')
    writeFileSync(
      sshConfig,
      `Host fixture\n HostName 127.0.0.1\n Port ${port}\n User ${userInfo().username}\n IdentityFile ${join(root, 'client')}\n IdentitiesOnly yes\n UserKnownHostsFile ${known}\n GlobalKnownHostsFile /dev/null\n`,
      { mode: 0o600 },
    )
    const launcher = join(root, "launcher '$literal")
    writeFileSync(launcher, `#!/bin/sh\nexec ${quote(process.execPath)} ${quote(fixture)} "$@"\n`, { mode: 0o700 })
    await app.window.keep('home-isolation', 'local-only')
    await app.window.still()
    await app.window.screenshot({ path: 'test-results/homes-flow-01-local.png' })
    // The first connection is reachable from the app itself, even where its native menu bar is hidden.
    await app.window.getByRole('button', { name: 'Computers', exact: true }).click()
    await app.window.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
    // A first workspace opens on what a workspace is, then how to set one up; one set up already pairs, or is checked over SSH.
    await app.window.getByRole('dialog', { name: 'Your first workspace' }).getByRole('button', { name: 'Set one up' }).click()
    await app.window.getByRole('radio', { name: /^With a pairing code/ }).click()
    await app.window.getByRole('button', { name: 'Paste its code', exact: true }).click()
    const connect = app.window.getByRole('dialog', { name: 'Connect a workspace' })
    await expect(connect).toBeVisible()
    await app.window.getByRole('radio', { name: 'SSH', exact: true }).click()
    await app.window.getByLabel('SSH host', { exact: true }).fill('fixture')
    await app.window.getByRole('button', { name: 'Connection options' }).click()
    await app.window.getByLabel('Workspace’s profile on the host', { exact: true }).fill(profile)
    await app.window.getByLabel('althar-host on the host', { exact: true }).fill(launcher)
    await app.window.getByLabel('SSH config file', { exact: true }).fill(sshConfig)
    await app.window.still()
    await app.window.screenshot({ path: 'test-results/homes-flow-02-connect.png' })
    await app.window.getByRole('button', { name: 'Check host', exact: true }).click()
    await expect(app.window.getByLabel(endpoint.homeId, { exact: true })).toBeVisible()
    await app.window.getByLabel('Name', { exact: true }).fill('My VPS')
    await app.window.still()
    await app.window.screenshot({ path: 'test-results/homes-flow-03-confirm.png' })
    for (const scheme of ['light', 'dark'] as const) {
      await app.window.emulate({ colorScheme: scheme })
      await app.window.still()
      await connect.screenshot({ path: `test-results/homes-check-${scheme}.png` })
    }
    const remote = await app.opening(() => app.window.getByRole('button', { name: 'Connect', exact: true }).click())
    await expect(remote.getByRole('button', { name: 'My VPS, over SSH. Computers', exact: true })).toBeVisible()
    // The workspace took this window's place: one window shows, where this computer's was, and this computer's is parked behind it.
    await expect.poll(() => app.showing()).toEqual([await remote.name()])
    await remote
      .getByRole('complementary', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    await remote.still()
    await remote.screenshot({ path: 'test-results/homes-flow-05-remote.png' })
    expect(await remote.kept('home-isolation')).toBeNull()
    // This computer's folders aren't the workspace's to have, though the picker would answer.
    await app.chooseFolder(root)
    expect(await remote.picksFolder()).toBe(false)
    expect((await remote.connection()).role).toBe('socket')
    await expect(
      remote.getByRole('region', { name: 'Running', exact: true }).getByRole('button', { name: 'Work over SSH', exact: true }),
    ).toBeVisible()
    await say(remote, 'Status check over SSH')
    await expect(remote.getByText('Status check over SSH', { exact: true })).toBeVisible()
    // A file there opens in this computer's editor, over the same SSH.
    await app.catchOutside()
    await say(remote, 'The title is in `README.md:1`.')
    await remote.getByRole('button', { name: 'Open README.md:1' }).last().click()
    const file = remote.getByRole('complementary', { name: 'README.md' })
    await file.getByRole('button', { name: 'Open in Cursor' }).click()
    const outside: Array<string> = []
    await expect
      .poll(async () => {
        outside.push(...(await app.outside()))
        return outside.join('\n')
      })
      .toMatch(/^cursor:\/\/vscode-remote\/ssh-remote\+.*README\.md:1/m)
    await remote.keyboard.press('Escape')
    await expect(file).toHaveCount(0)
    await remote.keep('home-isolation', 'remote-only')
    await app.dropConnection()
    await expect(remote.getByRole('button', { name: 'My VPS, disconnected. Computers', exact: true })).toBeVisible()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    await remote.getByRole('button', { name: 'Reconnect', exact: true }).click()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    await remote.reload()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    expect(await remote.kept('home-isolation')).toBe('remote-only')
    expect(await app.window.kept('home-isolation')).toBe('local-only')
    // Manage workspaces, from the chip: each workspace by its projects, this computer's and the VPS's, live while their windows connect.
    await remote.getByRole('button', { name: 'My VPS, over SSH. Computers', exact: true }).click()
    await remote.getByRole('menuitem', { name: 'Manage workspaces…' }).click()
    const manage = remote.getByRole('dialog', { name: 'Workspaces' })
    await expect(manage.getByRole('button', { name: /^kestrel/ })).toHaveCount(2)
    await expect(manage.getByText('This window', { exact: true })).toBeVisible()
    await remote.still()
    await manage.screenshot({ path: 'test-results/homes-manage.png' })
    await manage.getByRole('button', { name: 'My VPS, more' }).click()
    await remote.getByRole('menuitem', { name: 'Rename' }).click()
    // The name takes the keys chosen whole, so typing replaces it.
    await expect(manage.getByLabel('Name', { exact: true })).toBeFocused()
    await remote.keyboard.type('Fixture VPS')
    await expect(manage.getByLabel('Name', { exact: true })).toHaveValue('Fixture VPS')
    await remote.keyboard.press('Enter')
    await expect(manage.getByRole('textbox')).toHaveCount(0)
    await manage.getByRole('button', { name: 'Done', exact: true }).click()
    await expect(remote.getByRole('button', { name: 'Fixture VPS, over SSH. Computers', exact: true })).toBeVisible()
    // Something half said in the workspace's window, which waits there while the window is parked.
    const draft = 'Keep this while I look at this computer'
    await remote.getByRole('textbox', { name: /^Tell .* something/ }).fill(draft)
    // Back to this computer from the workspace's menu: its window takes the place back, as it was, its task still running.
    await remote.getByRole('button', { name: 'Fixture VPS, over SSH. Computers', exact: true }).click()
    await remote.getByRole('menuitem', { name: /^This (Mac|PC|computer)/ }).click()
    await expect.poll(() => app.showing()).toEqual([await app.window.name()])
    await expect(
      app.window.getByRole('region', { name: 'Running', exact: true }).getByRole('button', { name: 'Work over SSH', exact: true }),
    ).toBeVisible()
    await expect(app.window.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    expect(await app.window.savedWorkspaces()).toHaveLength(1)
    // The workspace's window parked behind it is still on its home, connected.
    expect((await remote.connection()).state).toBe('connected')
    // A task there comes to ask the person while its window is parked: this computer's Home says so, read live from
    // the parked window, and going there brings the window back as it was, on its project, the draft in its composer.
    await startTask(app.window, 'Ask over SSH', '[lead:ask]')
    await app.window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    const waiting = app.window
      .getByRole('navigation', { name: 'In your other workspaces' })
      .getByRole('button', { name: /^Fixture VPS, (1 thing needs|\d+ things need) you there$/ })
    await expect(waiting).toBeVisible()
    await app.window.still()
    await app.window.screenshot({ path: 'test-results/homes-flow-06-elsewhere.png' })
    await waiting.click()
    await expect.poll(() => app.showing()).toEqual([await remote.name()])
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    await expect(remote.getByRole('textbox', { name: /^Tell .* something/ })).toHaveValue(draft)
    await expect(remote.getByRole('region', { name: 'Needs you', exact: true }).getByText('Ask over SSH').first()).toBeVisible()
    // Its chip names its own home again, no longer going to this computer: at once where the window hid or lost focus,
    // which a quiet run's never do, so here once going has waited its longest.
    await expect(remote.getByRole('button', { name: 'Fixture VPS, over SSH. Computers', exact: true })).toBeVisible({
      timeout: budget.medium,
    })
    await remote.still()
    await remote.screenshot({ path: 'test-results/homes-flow-07-back-to-home.png' })
    // This window sets goals there, where the workspace takes them from a socket: said as another connection's, not the person's.
    await remote.getByRole('region', { name: 'Running', exact: true }).getByRole('button', { name: 'Work over SSH', exact: true }).click()
    await expect(remote.getByRole('heading', { name: 'Work over SSH', level: 1 })).toBeVisible()
    const composer = remote.getByRole('textbox', { name: /^(Tell .* something|Add to the queue|Send now)/ })
    await composer.fill('/goal Keep the checks green')
    await composer.press('Enter')
    const goal = remote.getByRole('region', { name: 'Goal' })
    await expect(goal.getByRole('status')).toHaveText('Active')
    await expect(remote.getByText(/Keep the checks green/).first()).toBeVisible()
    await remote.still()
    await remote.screenshot({ path: 'test-results/homes-flow-08-goal.png' })
    // Its connection drops while its window is parked on that task: back there, the bar says so, and nothing over the composer
    // does, as the person did nothing.
    await remote.getByRole('button', { name: 'Fixture VPS, over SSH. Computers', exact: true }).click()
    await remote.getByRole('menuitem', { name: /^This (Mac|PC|computer)/ }).click()
    await expect.poll(() => app.showing()).toEqual([await app.window.name()])
    await app.dropConnection()
    await expect.poll(async () => (await remote.connection()).state).toBe('disconnected')
    await app.window.getByRole('button', { name: 'This computer. Computers', exact: true }).click()
    const dropped = app.window.getByRole('menuitem', { name: /^Fixture VPS/ })
    await expect(dropped).toContainText('Disconnected')
    await dropped.click()
    await expect(remote.getByRole('button', { name: 'Fixture VPS, disconnected. Computers', exact: true })).toBeVisible({
      timeout: budget.medium,
    })
    await expect(remote.getByRole('heading', { name: 'Work over SSH', level: 1 })).toBeVisible()
    await expect(remote.getByText(/didn't answer/)).toHaveCount(0)
  } finally {
    await app.close()
    daemon.kill('SIGTERM')
    await ended
  }
})
