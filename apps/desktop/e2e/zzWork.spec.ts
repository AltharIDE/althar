import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer as createHttp } from 'node:http'
import { createServer } from 'node:net'
import { tmpdir, userInfo } from 'node:os'
import { join, resolve } from 'node:path'

import { pdf } from '@althar/documents/testing'
import { artifactPath } from '@althar/runtime/artifacts'
import { test } from '@playwright/test'
import { expect, type Win } from './driver/driver'
import { launchWithFiles } from './driver/files'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'
import { repository } from '../tests/repository'

/*
 * A task's work seen from a window paired with a workspace over SSH, as on a
 * Linux workspace: the pictures its lead shows, which the workspace keeps, drawn
 * through the workspace's own connection; and the code host refusing the workspace's
 * sign-in a push, said where the host is connected, on the new project's
 * card, and on the pull request's card, in plain words with the way out,
 * never git's own line. The host here takes git's sign-in but not a push, as
 * GitHub answers a token kept to reading: 403 to git's first question.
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

/** A host that answers every request 403, as GitHub answers git's first question of a push for a token that may only read. */
const refusingHost = async () => {
  const server = createHttp((_request, response) => {
    response.statusCode = 403
    response.end('Write access to repository not granted.')
  })
  const port = await new Promise<number>((done) =>
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      done(typeof address === 'object' && address !== null ? address.port : 0)
    }),
  )
  return { url: `http://127.0.0.1:${port}/kestrel/api.git`, close: () => new Promise((done) => server.close(done)) }
}

/** One pixel, as a PNG. */
const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='

const shoot = async (window: Win, name: string) => {
  await window.mouse.move(1400, 880)
  await window.still()
  await window.screenshot({ path: `test-results/${name}.png` })
}

/** Althar on a project, `kestrel`, with a workspace over SSH, runner-1, open on it too: its window is in the place of this computer's. */
const onTheWorkspace = async () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-desktop-home-work-'))
  chmodSync(root, 0o700)
  const fixture = resolve('test-results/home-host.mjs')
  execFileSync('bun', ['build', 'e2e/workspaceHost.ts', '--target=node', `--outfile=${fixture}`], { stdio: 'pipe' })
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
  const host = await refusingHost()
  const repo = repository(root)
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  // A picture of the repository's, and a form, for a lead there to publish.
  writeFileSync(join(repo, 'receipt.png'), Buffer.from(PICTURE, 'base64'))
  writeFileSync(join(repo, 'form.pdf'), pdf([{ lines: ['The form'] }]))
  execFileSync('git', ['add', 'receipt.png', 'form.pdf'], { cwd: repo })
  execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', 'commit', '-q', '-m', 'A receipt'], { cwd: repo })
  const { app, files } = await launchWithFiles(root, { ALTHAR_FAKE_REMOTE: host.url }).catch(async (error: unknown) => {
    daemon.kill('SIGTERM')
    await ended
    await host.close()
    throw error
  })
  const close = async () => {
    await files.close()
    await app.close()
    daemon.kill('SIGTERM')
    await ended
    await host.close()
  }
  try {
    await expect
      .poll(() => {
        if (daemon.exitCode !== null) throw new Error(log)
        return log
      })
      .toContain('Server listening')
    await openFirstProject(app, repo)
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
    const launcher = join(root, 'launcher')
    writeFileSync(launcher, `#!/bin/sh\nexec ${quote(process.execPath)} ${quote(fixture)} "$@"\n`, { mode: 0o700 })

    // The workspace, over SSH, in a window of its own.
    await app.window.getByRole('button', { name: 'Computers', exact: true }).click()
    await app.window.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
    await app.window.getByRole('dialog', { name: 'Your first workspace' }).getByRole('button', { name: 'Set one up' }).click()
    await app.window.getByRole('radio', { name: /^With a pairing code/ }).click()
    await app.window.getByRole('button', { name: 'Paste its code', exact: true }).click()
    await app.window.getByRole('radio', { name: 'SSH', exact: true }).click()
    await app.window.getByLabel('SSH host', { exact: true }).fill('fixture')
    await app.window.getByRole('button', { name: 'Connection options' }).click()
    await app.window.getByLabel('Workspace’s profile on the host', { exact: true }).fill(profile)
    await app.window.getByLabel('althar-host on the host', { exact: true }).fill(launcher)
    await app.window.getByLabel('SSH config file', { exact: true }).fill(sshConfig)
    await app.window.getByRole('button', { name: 'Check host', exact: true }).click()
    await expect(app.window.getByLabel(endpoint.homeId, { exact: true })).toBeVisible()
    await app.window.getByLabel('Name', { exact: true }).fill('runner-1')
    const remote = await app.opening(() => app.window.getByRole('button', { name: 'Connect', exact: true }).click())
    await remote.setSize(1440, 900)
    await expect(remote.getByRole('button', { name: 'runner-1, over SSH. Computers', exact: true })).toBeVisible()
    await remote
      .getByRole('complementary', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await expect(remote.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    return { app, files, remote, profile, endpoint, close }
  } catch (error) {
    await close()
    throw error
  }
}

test.skip('a workspace’s window shows its lead’s pictures, and says why its host refused a push and what to do', async () => {
  test.skip(
    process.platform === 'win32' || !existsSync('/usr/sbin/sshd') || !existsSync('/usr/bin/ssh-keygen'),
    'Needs an OpenSSH daemon to stand in for the workspace.',
  )
  const { remote, profile, endpoint, close } = await onTheWorkspace()
  try {
    // The workspace connects its code host: the check says at once that the token can't push to the project's repository.
    const card = remote.getByRole('region', { name: 'Before the first pull request' })
    await card.getByRole('button', { name: 'Connect', exact: true }).first().click()
    await card
      .getByRole('group', { name: 'Ways to connect GitHub' })
      .getByRole('button', { name: /Make a token/ })
      .click()
    await card.getByRole('button', { name: 'Paste it myself' }).click()
    await card.getByLabel('Paste it').fill('github_pat_e2e')
    await card.getByRole('button', { name: 'Check' }).click()
    await expect(card.getByRole('heading', { name: 'This token can’t push' })).toBeVisible()
    await expect(card.getByText('It can read kestrel/api but not push there.')).toBeVisible()
    await card.screenshot({ path: 'test-results/home-work-connect-cant-push.png' })
    await card.getByRole('button', { name: 'Connect as it is' }).click()
    // And the project's card says so, as the project stands, with Connect again in place.
    await expect(card.getByText('Can’t push to kestrel/api')).toBeVisible()
    await card.screenshot({ path: 'test-results/home-work-project-cant-push.png' })

    // A task on the home whose lead shows a screenshot, and ends in a pull request the host won't take.
    await say(remote, 'Add a retry to checkout. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit] [lead:evidence]')
    await remote.getByRole('button', { name: 'Start now' }).click()
    await expect(remote.getByText(/Couldn't open the pull request/).first()).toBeVisible()
    await remote
      .getByRole('button', { name: /Add a retry to checkout/ })
      .first()
      .click()
    await toConversation(remote)
    const stuck = remote.getByRole('region', { name: 'Thread' }).getByText(/^Couldn't open the pull request\./)
    await expect(stuck).toBeVisible()
    await expect(stuck).toContainText('GitHub refused a push to kestrel/api with you’s token.')
    await expect(remote.getByText(/git push|unable to access/)).toHaveCount(0)
    await expect(remote.getByRole('button', { name: 'Open code hosts' })).toBeVisible()

    // The lead's screenshot, kept on the workspace, drawn through its connection.
    const shot = remote
      .getByRole('button', { name: /View The retry button after a failed checkout full size/ })
      .last()
      .getByRole('img')
    await shot.scrollIntoViewIfNeeded()
    await expect.poll(async () => (await shot.picture())?.width).toBe(480)
    await expect(remote.getByText('Couldn’t show this image')).toHaveCount(0)
    // Drawn from the window's own store of the workspace's pictures, fetched there through the workspace's connection: not this
    // computer's artifact store, which a window on a workspace never reads.
    const digest = /^althar-picture:\/\/shot\/([0-9a-f]{64})/.exec((await shot.picture())?.address ?? '')?.[1] ?? ''
    expect(existsSync(artifactPath(join(profile, 'home-pictures', endpoint.homeId), digest))).toBe(true)
    await shoot(remote, 'workspace-work-thread')
    await remote
      .getByRole('button', { name: /View The retry button after a failed checkout full size/ })
      .last()
      .click()
    const lightbox = remote.getByRole('dialog')
    await expect.poll(async () => (await lightbox.getByRole('img').picture())?.width).toBe(480)
    await shoot(remote, 'workspace-work-lightbox')
    await remote.keyboard.press('Escape')
    await stuck.scrollIntoViewIfNeeded()
    await shoot(remote, 'workspace-work-stuck')
  } finally {
    await close()
  }
})

// The workspace here is this computer under another name, with the same store: this holds that the picture shows, not that
// it came through the workspace's connection.
test.skip('a workspace’s window shows a picture its lead publishes', async () => {
  test.skip(
    process.platform === 'win32' || !existsSync('/usr/sbin/sshd') || !existsSync('/usr/bin/ssh-keygen'),
    'Needs an OpenSSH daemon to stand in for the workspace.',
  )
  const { remote, close } = await onTheWorkspace()
  try {
    await startTask(remote, 'Keep the receipt')
    await remote
      .getByRole('button', { name: /Keep the receipt/ })
      .first()
      .click()
    await toConversation(remote)
    await say(remote, 'Publish the receipt. [lead:canvas-file receipt.png]')
    const panel = remote.getByRole('complementary', { name: 'receipt' })
    await expect(panel).toBeVisible()
    await expect(panel.getByRole('img', { name: 'receipt' })).toBeVisible()
    await expect(panel.getByText('Althar couldn’t read this canvas.')).toHaveCount(0)
    await shoot(remote, 'workspace-work-picture')
  } finally {
    await close()
  }
})

test.skip('a workspace’s window shows a form its lead publishes, in the viewer that reads it', async () => {
  test.skip(
    process.platform === 'win32' || !existsSync('/usr/sbin/sshd') || !existsSync('/usr/bin/ssh-keygen'),
    'Needs an OpenSSH daemon to stand in for the workspace.',
  )
  const { files, remote, close } = await onTheWorkspace()
  try {
    await startTask(remote, 'Keep the form')
    await remote
      .getByRole('button', { name: /Keep the form/ })
      .first()
      .click()
    await toConversation(remote)
    await say(remote, 'Publish the form. [lead:canvas-file form.pdf]')
    const panel = remote.getByRole('complementary', { name: 'form' })
    const published = await files.shownIn(panel, 'form.pdf')
    await expect.poll(() => published.locator('canvas').count()).toBeGreaterThan(0)
    await expect.poll(() => published.getByText('The form').count()).toBeGreaterThan(0)
    await expect(panel.getByText('Althar couldn’t read this canvas.')).toHaveCount(0)
    await shoot(remote, 'workspace-work-form')
  } finally {
    await close()
  }
})

for (let again = 0; again < 12; again++) test(`${again} ` + 'a workspace’s notification says whose it is, and clicked, opens its task in that workspace’s window', async () => {
  test.skip(
    process.platform === 'win32' || !existsSync('/usr/sbin/sshd') || !existsSync('/usr/bin/ssh-keygen'),
    'Needs an OpenSSH daemon to stand in for the workspace.',
  )
  const { app, remote, close } = await onTheWorkspace()
  try {
    const title = 'Add a retry to checkout'
    await app.attention.catch()
    await say(remote, `${title}. [coordinator:plan-no-review] [coordinator:plan] [lead:finish]`)
    await expect(remote.getByRole('button', { name: 'Start now' })).toBeVisible()
    await remote.getByRole('button', { name: 'Start now' }).click()
    // This computer's window takes the workspace's place, and the person goes to another app.
    await remote.openWorkspaces('local')
    await expect.poll(async () => (await app.showing()).includes(await remote.name())).toBe(false)
    await app.attention.away(true)

    const said = `runner-1: ${title}`
    await expect.poll(async () => (await app.attention.notifications()).map((one) => one.title)).toContain(said)
    await app.attention.click(said)
    await expect.poll(async () => (await app.showing()).includes(await remote.name())).toBe(true)
    await expect(remote.getByRole('heading', { name: title, level: 1 })).toBeVisible()
  } finally {
    await close()
  }
})
