import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir, userInfo } from 'node:os'
import { join, resolve } from 'node:path'

import { budget } from '@althar/testing/budget'
import { expect, test } from '@playwright/test'
import { launch, openFirstProject, say, shownWindows, startTask, still, windowIdOf } from './support'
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
  const { electronApp, page } = await launch(root).catch(async (error: unknown) => {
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
    await openFirstProject(electronApp, page, repository(root))
    await startTask(page, 'Work over SSH', '[lead:wait]')
    await expect(
      page.getByRole('region', { name: 'Running', exact: true }).getByRole('button', { name: 'Work over SSH', exact: true }),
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
    await page.evaluate(() => localStorage.setItem('home-isolation', 'local-only'))
    await still(page)
    await page.screenshot({ path: 'test-results/homes-flow-01-local.png', scale: 'css' })
    // The first connection is reachable from the app itself, even where its native menu bar is hidden.
    await page.getByRole('button', { name: 'Computers', exact: true }).click()
    await page.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
    // A first workspace opens on what a workspace is, then how to set one up; one set up already pairs, or is checked over SSH.
    await page.getByRole('dialog', { name: 'Your first workspace' }).getByRole('button', { name: 'Set one up' }).click()
    await page.getByRole('radio', { name: /^With a pairing code/ }).click()
    await page.getByRole('button', { name: 'Paste its code', exact: true }).click()
    const connect = page.getByRole('dialog', { name: 'Connect a workspace' })
    await expect(connect).toBeVisible()
    await page.getByRole('radio', { name: 'SSH', exact: true }).click()
    await page.getByLabel('SSH host', { exact: true }).fill('fixture')
    await page.getByRole('button', { name: 'Connection options' }).click()
    await page.getByLabel('Workspace’s profile on the host', { exact: true }).fill(profile)
    await page.getByLabel('althar-host on the host', { exact: true }).fill(launcher)
    await page.getByLabel('SSH config file', { exact: true }).fill(sshConfig)
    await still(page)
    await page.screenshot({ path: 'test-results/homes-flow-02-connect.png', scale: 'css' })
    await page.getByRole('button', { name: 'Check host', exact: true }).click()
    await expect(page.getByLabel(endpoint.homeId, { exact: true })).toBeVisible()
    await page.getByLabel('Name', { exact: true }).fill('My VPS')
    await still(page)
    await page.screenshot({ path: 'test-results/homes-flow-03-confirm.png', scale: 'css' })
    for (const scheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme: scheme })
      await still(page)
      await connect.screenshot({ path: `test-results/homes-check-${scheme}.png`, scale: 'css' })
    }
    const opened = electronApp.waitForEvent('window', { predicate: (candidate) => candidate !== page })
    await page.getByRole('button', { name: 'Connect', exact: true }).click()
    const remote = await opened
    await expect(remote.getByRole('button', { name: 'My VPS, over SSH. Computers', exact: true })).toBeVisible()
    // The workspace took this window's place: one window shows, where this computer's was, and this computer's is parked behind it.
    await expect.poll(() => shownWindows(electronApp)).toEqual([await windowIdOf(electronApp, remote)])
    await remote
      .getByRole('complementary', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    await still(remote)
    await remote.screenshot({ path: 'test-results/homes-flow-05-remote.png', scale: 'css' })
    expect(await remote.evaluate(() => localStorage.getItem('home-isolation'))).toBeNull()
    expect(
      await remote.evaluate(async () => {
        try {
          await window.althar.pickFolder()
          return 'allowed'
        } catch {
          return 'refused'
        }
      }),
    ).toBe('refused')
    expect(await remote.evaluate(async () => (await window.althar.workspaces!.state()).identity?.role)).toBe('socket')
    await expect(
      remote.getByRole('region', { name: 'Running', exact: true }).getByRole('button', { name: 'Work over SSH', exact: true }),
    ).toBeVisible()
    await say(remote, 'Status check over SSH')
    await expect(remote.getByText('Status check over SSH', { exact: true })).toBeVisible()
    await remote.evaluate(() => localStorage.setItem('home-isolation', 'remote-only'))
    await electronApp.evaluate(({ app }) => {
      const connection = app.getAppMetrics().find((metric) => metric.name === 'Althar workspace connection')
      if (connection === undefined) throw new Error('No dedicated workspace connection process')
      process.kill(connection.pid, 'SIGTERM')
    })
    await expect(remote.getByRole('button', { name: 'My VPS, disconnected. Computers', exact: true })).toBeVisible()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    await remote.getByRole('button', { name: 'Reconnect', exact: true }).click()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    await remote.reload()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    expect(await remote.evaluate(() => localStorage.getItem('home-isolation'))).toBe('remote-only')
    expect(await page.evaluate(() => localStorage.getItem('home-isolation'))).toBe('local-only')
    // Manage workspaces, from the chip: each workspace by its projects, this computer's and the VPS's, live while their windows connect.
    await remote.getByRole('button', { name: 'My VPS, over SSH. Computers', exact: true }).click()
    await remote.getByRole('menuitem', { name: 'Manage workspaces…' }).click()
    const manage = remote.getByRole('dialog', { name: 'Workspaces' })
    await expect(manage.getByRole('button', { name: /^kestrel/ })).toHaveCount(2)
    await expect(manage.getByText('This window', { exact: true })).toBeVisible()
    await still(remote)
    await manage.screenshot({ path: 'test-results/homes-manage.png', scale: 'css' })
    await manage.getByRole('button', { name: 'My VPS, more' }).click()
    await remote.getByRole('menuitem', { name: 'Rename' }).click()
    await manage.getByLabel('Name', { exact: true }).fill('Fixture VPS')
    await manage.getByLabel('Name', { exact: true }).press('Enter')
    await manage.getByRole('button', { name: 'Done', exact: true }).click()
    await expect(remote.getByRole('button', { name: 'Fixture VPS, over SSH. Computers', exact: true })).toBeVisible()
    // Something half said in the workspace's window, which waits there while the window is parked.
    const draft = 'Keep this while I look at this computer'
    await remote.getByRole('textbox', { name: /^Tell .* something/ }).fill(draft)
    // Back to this computer from the workspace's menu: its window takes the place back, as it was, its task still running.
    await remote.getByRole('button', { name: 'Fixture VPS, over SSH. Computers', exact: true }).click()
    await remote.getByRole('menuitem', { name: /^This (Mac|PC|computer)/ }).click()
    await expect.poll(() => shownWindows(electronApp)).toEqual([await windowIdOf(electronApp, page)])
    await expect(
      page.getByRole('region', { name: 'Running', exact: true }).getByRole('button', { name: 'Work over SSH', exact: true }),
    ).toBeVisible()
    await expect(page.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    expect(await page.evaluate(() => window.althar.workspaces!.list())).toHaveLength(1)
    // The workspace's window parked behind it is still on its home, connected.
    expect(await remote.evaluate(async () => (await window.althar.workspaces!.state()).connection)).toBe('connected')
    // A task there comes to ask the person while its window is parked: this computer's Home says so, read live from
    // the parked window, and going there brings the window back as it was, on its project, the draft in its composer.
    await startTask(page, 'Ask over SSH', '[lead:ask]')
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    const waiting = page
      .getByRole('navigation', { name: 'In your other workspaces' })
      .getByRole('button', { name: /^Fixture VPS, (1 thing needs|\d+ things need) you there$/ })
    await expect(waiting).toBeVisible()
    await still(page)
    await page.screenshot({ path: 'test-results/homes-flow-06-elsewhere.png', scale: 'css' })
    await waiting.click()
    await expect.poll(() => shownWindows(electronApp)).toEqual([await windowIdOf(electronApp, remote)])
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    await expect(remote.getByRole('textbox', { name: /^Tell .* something/ })).toHaveValue(draft)
    await expect(remote.getByRole('region', { name: 'Needs you', exact: true }).getByText('Ask over SSH').first()).toBeVisible()
    // Its chip names its own home again, no longer going to this computer: at once where the window hid or lost focus,
    // which a quiet run's never do, so here once going has waited its longest.
    await expect(remote.getByRole('button', { name: 'Fixture VPS, over SSH. Computers', exact: true })).toBeVisible({
      timeout: budget.medium,
    })
    await still(remote)
    await remote.screenshot({ path: 'test-results/homes-flow-07-back-to-home.png', scale: 'css' })
  } finally {
    await electronApp.close()
    daemon.kill('SIGTERM')
    await ended
  }
})
