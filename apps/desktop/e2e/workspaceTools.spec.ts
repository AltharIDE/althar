import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir, userInfo } from 'node:os'
import { join, resolve } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { seedClaude } from './agentHome'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { answering } from './driver/question'

/*
 * A workspace on another computer has its own account's MCP servers, none of this
 * one's. Its window names those this computer's agents have that the workspace's
 * don't, at the head of its MCP servers, and adds them there in one press,
 * into the workspace's agents' own settings. The workspace here is a standalone one on
 * a profile and an agents' workspace of its own, as on another computer, reached
 * over SSH as a Linux workspace is.
 */

const quote = (value: string) => `'${value.replaceAll("'", "'\\''")}'`
const portNumber = () =>
  new Promise<number>((done, fail) => {
    const server = createServer()
    server.once('error', fail)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      if (address === null || typeof address === 'string') {
        server.close()
        fail(new Error('No fixture port'))
        return
      }
      server.close((error) => (error == null ? done(address.port) : fail(error)))
    })
  })

test('a workspace’s MCP servers name this computer’s it hasn’t, and add them there in one press', async () => {
  test.skip(
    process.platform === 'win32' || !existsSync('/usr/sbin/sshd') || !existsSync('/usr/bin/ssh-keygen'),
    'Needs an OpenSSH daemon to stand in for the workspace’s computer.',
  )
  const root = mkdtempSync(join(tmpdir(), 'althar-desktop-home-tools-'))
  chmodSync(root, 0o700)
  // This computer's servers, as its agents keep them.
  seedClaude(root, {
    github: { type: 'stdio', command: 'npx', args: ['-y', '@github/github-mcp-server'], env: { GITHUB_TOKEN: '${GITHUB_TOKEN}' } },
    linear: { type: 'http', url: 'https://mcp.linear.app/mcp' },
  })
  // The workspace: a profile, a project and an agents' workspace of its own, which has linear already.
  const there = join(root, 'there')
  mkdirSync(there)
  repository(there, 'remote-project')
  mkdirSync(join(there, 'agent-home'))
  writeFileSync(
    join(there, 'agent-home', '.claude.json'),
    JSON.stringify({ mcpServers: { linear: { type: 'http', url: 'https://mcp.linear.app/mcp' } } }),
  )
  const bridge = resolve('test-results/home-host.mjs')
  execFileSync('bun', ['build', 'e2e/workspaceHost.ts', '--target=node', `--outfile=${bridge}`], { stdio: 'pipe' })
  execFileSync(process.execPath, [resolve('node_modules/vite-plus/bin/vp'), 'build', '--config', 'e2e/separateWorkspace.config.ts'], {
    stdio: 'pipe',
  })
  const home = spawn(process.execPath, [resolve('test-results/separate-workspace/separate-workspace.js'), there], {
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  let said = ''
  let workspaceLog = ''
  home.stdout.on('data', (chunk: Buffer) => {
    said = (said + chunk.toString('utf8')).slice(-16_384)
  })
  home.stderr.on('data', (chunk: Buffer) => {
    workspaceLog = (workspaceLog + chunk.toString('utf8')).slice(-16_384)
  })
  const workspaceEnded = new Promise<void>((done) => home.once('close', () => done()))
  for (const key of ['host', 'client'])
    execFileSync('/usr/bin/ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-f', join(root, key)], { stdio: 'pipe' })
  const port = await portNumber()
  const config = join(root, 'sshd.conf')
  // Fixture keys only, on loopback, for this user alone.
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
  const ended = new Promise<void>((done) => {
    daemon.once('close', () => done())
    daemon.once('error', () => done())
  })
  const stopFixtures = async () => {
    daemon.kill('SIGTERM')
    home.kill('SIGTERM')
    await Promise.all([ended, workspaceEnded])
  }
  const app = await launch(root).catch(async (error: unknown) => {
    await stopFixtures()
    throw error
  })
  const { window: page } = app
  try {
    await expect
      .poll(() => {
        if (home.exitCode !== null) throw new Error(workspaceLog || 'The workspace stopped')
        return said.includes('\n')
      })
      .toBe(true)
    const ready: { workspaceId: string; profile: string } = JSON.parse(said.trim())
    await expect
      .poll(() => {
        if (daemon.exitCode !== null) throw new Error(log)
        return log
      })
      .toContain('Server listening')
    await openFirstProject(app, repository(root))
    const known = join(root, 'known_hosts')
    writeFileSync(known, `[127.0.0.1]:${port} ${readFileSync(join(root, 'host.pub'), 'utf8')}`, { mode: 0o600 })
    const sshConfig = join(root, 'ssh.conf')
    writeFileSync(
      sshConfig,
      `Host fixture\n HostName 127.0.0.1\n Port ${port}\n User ${userInfo().username}\n IdentityFile ${join(root, 'client')}\n IdentitiesOnly yes\n UserKnownHostsFile ${known}\n GlobalKnownHostsFile /dev/null\n`,
      { mode: 0o600 },
    )
    const launcher = join(root, 'launcher')
    writeFileSync(launcher, `#!/bin/sh\nexec ${quote(process.execPath)} ${quote(bridge)} "$@"\n`, { mode: 0o700 })

    // This computer's Settings stay open on the theme in its window, which the workspace's takes the place of.
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Appearance' }).click()
    const here = page.getByRole('radiogroup', { name: 'Light or dark' })
    await expect(here.getByRole('radio', { name: 'Dark' })).toHaveAttribute('aria-checked', 'false')

    // The workspace, over SSH, in its window.
    // The bar's, before the settings' own section of the name.
    await page.getByRole('button', { name: 'Computers', exact: true }).first().click()
    await page.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
    await page.getByRole('dialog', { name: 'Your first workspace' }).getByRole('button', { name: 'Set one up' }).click()
    await page.getByRole('radio', { name: /^With a pairing code/ }).click()
    await page.getByRole('button', { name: 'Paste its code', exact: true }).click()
    await page.getByRole('radio', { name: 'SSH', exact: true }).click()
    await page.getByLabel('SSH host', { exact: true }).fill('fixture')
    await page.getByRole('button', { name: 'Connection options' }).click()
    await page.getByLabel('Workspace’s profile on the host', { exact: true }).fill(ready.profile)
    await page.getByLabel('althar-host on the host', { exact: true }).fill(launcher)
    await page.getByLabel('SSH config file', { exact: true }).fill(sshConfig)
    await page.getByRole('button', { name: 'Check host', exact: true }).click()
    await expect(page.getByLabel(ready.workspaceId, { exact: true })).toBeVisible()
    await page.getByLabel('Name', { exact: true }).fill('runner-1')
    const remote = await app.opening(() => page.getByRole('button', { name: 'Connect', exact: true }).click())
    await remote.setSize(1280, 840)
    await expect(remote.getByRole('button', { name: 'runner-1, over SSH. Computers', exact: true })).toBeVisible()

    // Its project read, as the window's keys wait for one before they open Settings.
    await expect(remote.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^remote-project/ })).toBeVisible()
    // Its MCP servers: linear, its own; github, this computer's alone, named at their head with a way to add it.
    await remote.keyboard.press('ControlOrMeta+Shift+Comma')
    await remote
      .getByRole('navigation', { name: 'Settings' })
      .getByRole('button', { name: /^MCP servers/ })
      .click()
    const main = remote.getByRole('main')
    await expect(main.getByRole('button', { name: /^linear/ })).toBeVisible()
    const line = main.getByRole('note')
    // This computer as its system says it: this Mac, or this computer where the run is on Linux.
    await expect(line).toHaveAccessibleName(/^An MCP server on this (Mac|computer) isn’t on runner-1$/)
    await expect(line.getByRole('listitem')).toHaveText(['github'])
    // The variable it reads where it runs is named, for the workspace to have too; what its settings write out never shows.
    await expect(line).toContainText('github reads GITHUB_TOKEN: set it on runner-1 too.')
    await remote.still()
    await main.screenshot({ path: 'test-results/home-tools-offered.png' })
    // The person is asked in a dialog of the system's; they say Add.
    const asked = await answering(app, 'Add')
    await line.getByRole('button', { name: 'Add to runner-1' }).click()
    expect(await asked()).toContain('Add github to runner-1?')

    // Added there, into the workspace's agents' own settings, as this computer's keep it: the line goes, and its tile is there.
    await expect(main.getByRole('button', { name: /^github/ })).toBeVisible()
    await expect(main.getByRole('note')).toHaveCount(0)
    const opencode = JSON.parse(readFileSync(join(there, 'agent-home', '.config', 'opencode', 'opencode.json'), 'utf8')) as {
      mcp: Record<string, { command: ReadonlyArray<string>; environment?: Record<string, string> }>
    }
    expect(opencode.mcp['github']?.command).toEqual(['npx', '-y', '@github/github-mcp-server'])
    // Nothing of this computer's own settings changed.
    expect(existsSync(join(root, 'profile', 'agent-home', '.config', 'opencode', 'opencode.json'))).toBe(false)
    await remote.still()
    await main.screenshot({ path: 'test-results/home-tools-added.png' })

    // The app's own preferences are every window's: changed in the workspace's Settings, this computer's, open too, say it.
    await remote.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Appearance' }).click()
    const elsewhere = main.getByRole('radiogroup', { name: 'Light or dark' })
    for (const scheme of ['Dark', 'Light']) {
      await elsewhere.getByRole('radio', { name: scheme }).click()
      await expect(elsewhere.getByRole('radio', { name: scheme })).toHaveAttribute('aria-checked', 'true')
      await expect(here.getByRole('radio', { name: scheme })).toHaveAttribute('aria-checked', 'true')
    }
  } finally {
    await app.close()
    await stopFixtures()
  }
})
