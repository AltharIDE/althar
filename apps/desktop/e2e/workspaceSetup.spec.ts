import { execFileSync } from 'node:child_process'
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

import { API_VERSION } from '@althar/contracts'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type App, type Loc, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * Connect a workspace, a first one, set up over SSH, in the real window with main's own setup: a fake OpenSSH plays the
 * server (ALTHAR_SSH_TOOLS), seen for the first time, downloading althar-host and starting it, from a release signed
 * here with a key the app is given (ALTHAR_HOST_RELEASE_KEY). What it "installs" is workspaces.spec.ts's fixture host,
 * which serves the app's own profile with the production stdio bridge: so the identity the setup reports, the check
 * that reads it, Connect and the workspace's window are all the app's real ones, over that ssh, with no SSH daemon.
 * The pictures are this change's evidence (test-results/home-setup-*.png), light and dark.
 */

const MB = 1_048_576
const quote = (value: string) => `'${value.replaceAll("'", "'\\''")}'`
const fakeSsh = `#!/bin/sh
state="$HOME/fake-server"
program="$HOME/.local/share/althar-host-program"
mkdir -p "$state"
case "$(basename "$0")" in
  ssh-keyscan) echo "vps.example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl"; exit 0 ;;
  ssh-add) exit 1 ;;
  sftp) cat > /dev/null; exit 0 ;;
esac
# Its known hosts are the app's to read, by the system's own path where this sh has another.
if [ "$1" = -G ]; then printf 'hostname vps.example.com\\nport 22\\nuserknownhostsfile %s\\n' "$(cygpath -m "$state/known_hosts" 2> /dev/null || echo "$state/known_hosts")"; exit 0; fi
for last; do :; done
# The workspace's own commands, as the app runs them to check and connect: on "the server", here.
case "$last" in
  *althar-host-program/launcher*) exec env -u XDG_DATA_HOME sh -c "$last" ;;
esac
cat > /dev/null
ev() { printf '{"protocol":1,"step":"%s","state":"%s"%s}\\n' "$1" "$2" "\${3:-}"; }
looked() {
  ev reach started; ev reach done; ev look started
  ev look done ',"os":"linux","arch":"x64","systemdUserManager":true,"freeKiB":22020096,"git":true,"login":"deploy","root":false,"linger":false,"action":{"code":"LingerOff","command":"loginctl enable-linger -- deploy"}'
}
field() { grep -o "\\"$1\\":\\"[^\\"]*\\"" | head -n 1 | cut -d '"' -f 4; }
case "$last" in
  *"'probe'"*)
    if [ ! -f "$state/known_hosts" ]; then
      echo 'No ED25519 host key is known for vps.example.com and you have requested strict checking.' >&2
      echo 'Host key verification failed.' >&2
      exit 255
    fi
    looked ;;
  *"'status'"*)
    if [ ! -f "$state/started" ]; then ev setup failed ',"code":"SetupNotFound"'; exit 1; fi
    info=$("$program/launcher" status --json 2>> "$state/said") || { echo "status ended $?" >> "$state/said"; exit 1; }
    workspace=$(printf '%s' "$info" | field homeId)
    device=$(printf '%s' "$info" | field hostDeviceId)
    early="{\\"protocol\\":1,\\"step\\":\\"setup\\",\\"state\\":\\"started\\"},{\\"protocol\\":1,\\"step\\":\\"setup\\",\\"state\\":\\"done\\",\\"homeId\\":\\"$workspace\\"},{\\"protocol\\":1,\\"step\\":\\"start\\",\\"state\\":\\"started\\"}"
    if [ -f "$state/hold-start" ]; then
      printf '{"protocol":1,"state":"running","events":[%s],"rawOutput":""}\\n' "$early"
    else
      printf '{"protocol":1,"state":"done","events":[%s,{"protocol":1,"step":"start","state":"done"},{"protocol":1,"step":"identity","state":"done","homeId":"%s","hostDeviceId":"%s","version":"0.14.2","apiVersion":${API_VERSION}}],"rawOutput":""}\\n' "$early" "$workspace" "$device"
    fi ;;
  *"'install'"*)
    looked
    ev get started ',"bytes":0,"totalBytes":${40 * MB}'
    if [ -f "$state/no-download" ]; then ev get failed ',"code":"CannotDownload"'; exit 1; fi
    bytes=0
    while [ "$bytes" -lt ${40 * MB} ]; do
      if [ -f "$state/hold-get" ] && [ "$bytes" -ge ${17 * MB} ]; then sleep 0.2; continue; fi
      bytes=$((bytes + ${MB}))
      ev get progress ",\\"bytes\\":$bytes,\\"totalBytes\\":${40 * MB}"
      sleep 0.05
    done
    ev get done ',"bytes":${40 * MB},"totalBytes":${40 * MB}'
    mkdir -p "$program"
    cp "$state/launcher" "$program/launcher"
    touch "$state/started"
    ev setup started ',"detached":true' ;;
esac
`

/** A release of althar-host, signed with a key of the spec's own: its public half for the app, its manifest as a data address. */
const release = () => {
  const { privateKey, publicKey } = generateKeyPairSync('ed25519')
  const payload = Buffer.from(
    JSON.stringify({
      format: 1,
      version: '0.14.2',
      sequence: 1,
      publishedAt: new Date(Date.now() - 86_400_000).toISOString(),
      expiresAt: new Date(Date.now() + 30 * 86_400_000).toISOString(),
      platform: 'linux',
      arch: 'x64',
      updaterProtocol: 1,
      apiVersion: API_VERSION,
      storage: 'c'.repeat(64),
      archive: { url: 'https://example.test/althar-host-0.14.2-linux-x64.tar.gz', sha256: 'a'.repeat(64), bytes: 40 * MB },
      unpackedBytes: 120 * MB,
      files: 3000,
    }),
  )
  const keyId = createHash('sha256')
    .update(publicKey.export({ type: 'spki', format: 'der' }))
    .digest('hex')
  const envelope = JSON.stringify({
    format: 1,
    keyId,
    payload: payload.toString('base64url'),
    signature: sign(null, payload, privateKey).toString('base64url'),
  })
  return {
    key: publicKey.export({ type: 'spki', format: 'pem' }).toString(),
    manifest: `data:application/json;base64,${Buffer.from(envelope).toString('base64')}`,
  }
}

const shoot = async (page: Win, name: string, schemes: ReadonlyArray<'light' | 'dark'> = ['light', 'dark']) => {
  for (const scheme of schemes) {
    await page.emulate({ colorScheme: scheme })
    await page.still()
    await page.getByRole('dialog').screenshot({ path: `test-results/home-setup-${name}-${scheme}.png` })
  }
  await page.emulate({ colorScheme: 'light' })
}

/** The programs of OpenSSH the app runs, each the script by its own name. */
const OPENSSH = ['ssh', 'ssh-keyscan', 'ssh-add', 'sftp']

/**
 * Windows starts no script by its name: there each program is this one, which gives Git's own sh the script beside it, by its
 * name, and the rest of its command line as it came, its streams its own. HOME is the spec's, for the script to keep to.
 */
const STARTER = String.raw`using System;
using System.Diagnostics;
using System.IO;

static class Starter {
  static int Main() {
    string me = Process.GetCurrentProcess().MainModule.FileName;
    string line = Environment.CommandLine;
    int end = line.StartsWith("\"") ? line.IndexOf('"', 1) + 1 : line.IndexOf(' ');
    string rest = end <= 0 || end >= line.Length ? "" : line.Substring(end);
    string script = Path.ChangeExtension(me, null).Replace('\\', '/');
    string sh = Path.Combine(Environment.GetEnvironmentVariable("ProgramFiles") ?? "C:\\Program Files", "Git\\bin\\sh.exe");
    // Reading none as files (below), it takes a quote inside an argument doubled, never by the backslash it came with.
    var start = new ProcessStartInfo(sh, "\"" + script + "\"" + rest.Replace("\\\"", "\"\"")) { UseShellExecute = false };
    start.EnvironmentVariables["HOME"] = Path.GetDirectoryName(Path.GetDirectoryName(me)).Replace('\\', '/');
    // Its sh would read an argument's * as files, and rewrite what looks like a path for the programs it runs.
    start.EnvironmentVariables["MSYS"] = "noglob";
    start.EnvironmentVariables["MSYS_NO_PATHCONV"] = "1";
    using (var ran = Process.Start(start)) {
      ran.WaitForExit();
      return ran.ExitCode;
    }
  }
}
`
const starter = resolve('test-results/openssh-starter.exe')

const fixture = resolve('test-results/home-host.mjs')
test.beforeAll(() => {
  if (process.platform === 'win32') {
    const source = resolve('test-results/openssh-starter.cs')
    writeFileSync(source, STARTER)
    rmSync(starter, { force: true })
    const make = `Add-Type -Path '${source}' -OutputAssembly '${starter}' -OutputType ConsoleApplication`
    execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', make], { stdio: 'pipe' })
  }
  execFileSync('bun', ['build', 'e2e/workspaceHost.ts', '--target=node', `--outfile=${fixture}`], { stdio: 'pipe' })
})

/** The app, with the fake OpenSSH and the signed release, its window big enough for the dialog, and the fake server's folder. */
const start = async (env: Readonly<Record<string, string>> = {}) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const tools = join(home, 'openssh')
  mkdirSync(tools)
  for (const name of OPENSSH) writeFileSync(join(tools, name), fakeSsh, { mode: 0o755 })
  if (process.platform === 'win32') for (const name of OPENSSH) copyFileSync(starter, join(tools, `${name}.exe`))
  const signed = release()
  writeFileSync(join(home, 'release.pub'), signed.key)
  const app = await launch(home, {
    ALTHAR_SSH_TOOLS: tools,
    ALTHAR_HOST_RELEASE_KEY: join(home, 'release.pub'),
    ALTHAR_HOST_RELEASE_MANIFEST: signed.manifest,
    ...env,
  })
  const page = app.window
  await openFirstProject(app, repository(projects))
  // Room for the whole dialog as its steps come, as a window of the person's has.
  await page.setSize(1280, 960)
  const state = join(home, 'fake-server')
  mkdirSync(state, { recursive: true })
  // What setup installs there: the fixture host, serving this app's own profile as the workspace.
  const profile = join(home, 'profile')
  writeFileSync(
    join(state, 'launcher'),
    `#!/bin/sh\nexec ${quote(process.execPath)} ${quote(fixture)} "$@" --profile ${quote(profile)}\n`,
    {
      mode: 0o700,
    },
  )
  await expect.poll(() => existsSync(join(profile, 'api/endpoint.json'))).toBe(true)
  const endpoint: { homeId: string } = JSON.parse(readFileSync(join(profile, 'api/endpoint.json'), 'utf8'))
  return { home, app, page, state, workspaceId: endpoint.homeId }
}

/** A step of the setup, as it stands. */
const step = (dialog: Loc, name: string, state: 'done' | 'failed') => dialog.marked('data-state', state).filter({ hasText: name })

const openSetup = async (page: Win) => {
  await page.getByRole('button', { name: 'Computers', exact: true }).click()
  await page.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
}

const closing = async (app: App, home: string) => {
  await app.close()
  // What the fake server's workspace said where it wouldn't say how it stands, for who looks into a failure.
  const said = join(home, 'fake-server', 'said')
  if (existsSync(said)) writeFileSync(`test-results/home-setup-server-${Date.now()}.log`, readFileSync(said, 'utf8').slice(-20_000))
  rmSync(home, { recursive: true, force: true })
}

test('sets a first workspace up over SSH, as steps, from what a workspace is to its own window, light and dark', async () => {
  const { home, app, page, state, workspaceId } = await start()
  try {
    writeFileSync(join(state, 'hold-get'), '')
    writeFileSync(join(state, 'hold-start'), '')
    await openSetup(page)
    // A first workspace: what a workspace is.
    await expect(page.getByRole('dialog', { name: 'Your first workspace' })).toBeVisible()
    await shoot(page, '1-intro')
    await page.getByRole('button', { name: 'Set one up', exact: true }).click()
    await expect(page.getByRole('dialog', { name: 'Set up a workspace' })).toBeVisible()
    await shoot(page, '2-ways')
    await page.getByRole('radio', { name: /^With a pairing code/ }).click()
    await expect(page.getByText('althar-host pair', { exact: true })).toBeVisible()
    await shoot(page, '3-pairing', ['light'])
    await page.getByRole('radio', { name: /^Over SSH/ }).click()
    await page.getByRole('button', { name: 'Continue', exact: true }).click()

    // Over SSH: Althar sets it up, step by step.
    const dialog = page.getByRole('dialog', { name: 'Connect a workspace' })
    await dialog.getByLabel('SSH host', { exact: true }).fill('deploy@vps.example.com')
    await shoot(page, '4-host', ['light'])
    await dialog.getByRole('button', { name: 'Set it up', exact: true }).click()
    // The server's key, seen the first time, is the person's to trust.
    await expect(dialog.getByText(/^SHA256:/).first()).toBeVisible()
    await expect(dialog.getByRole('button', { name: 'Trust and continue', exact: true })).toBeVisible()
    await shoot(page, '5-trust')
    await dialog.getByRole('button', { name: 'Trust and continue', exact: true }).click()
    await expect(dialog.getByText(/^Downloading · 17 of 40 MB$/)).toBeVisible()
    await shoot(page, '6-getting')

    // Closed, it goes on, on the window's workspaces chip, which brings it back.
    await page.keyboard.press('Escape')
    const chip = page.getByRole('button', { name: /^Setting up vps\.example\.com: Getting althar-host · 4\d%\. Show it$/ })
    await expect(chip).toBeVisible()
    await page.still()
    await chip.screenshot({ path: 'test-results/home-setup-7-chip.png' })
    // Pressed while it says so, then the download goes on.
    await chip.click()
    rmSync(join(state, 'hold-get'))
    await expect(step(dialog, 'Make it a workspace', 'done')).toBeVisible()

    // Set up: the workspace it made is read by the app's own check, over the same ssh, and is the one the setup reported.
    rmSync(join(state, 'hold-start'))
    await expect(dialog.getByText(/althar-host 0\.14\.2 is running on vps\.example\.com/)).toBeVisible()
    await expect(dialog.getByLabel(workspaceId, { exact: true })).toBeVisible()
    await expect(dialog.getByLabel('Name', { exact: true })).toHaveValue('vps')
    await dialog.getByLabel('Name', { exact: true }).fill('My VPS')
    await shoot(page, '8-done')
    expect(existsSync(join(home, 'profile', 'home-setup.json'))).toBe(true)

    // Connect saves it and opens its window, over the connection the app makes to it; the setup is done with.
    const remote = await app.opening(() => dialog.getByRole('button', { name: 'Connect', exact: true }).click())
    await expect(remote.getByRole('button', { name: 'My VPS, over SSH. Computers', exact: true })).toBeVisible()
    expect((await remote.connection()).state).toBe('connected')
    await expect.poll(() => existsSync(join(home, 'profile', 'home-setup.json'))).toBe(false)
    for (const scheme of ['light', 'dark'] as const) {
      await remote.emulate({ colorScheme: scheme })
      await remote.still()
      await remote.screenshot({ path: `test-results/home-setup-9-home-${scheme}.png` })
    }
  } finally {
    await closing(app, home)
  }
})

test('on the home’s window, a new project finds a repository only on GitHub, and clones several there at once', async () => {
  // GitHub's kestrel/api and kestrel/web, its token said to reach only some of the account's: the workspace's own connection.
  const remotes = mkdtempSync(join(tmpdir(), 'althar-e2e-remotes-'))
  const source = repository(remotes, 'kestrel')
  const api = join(remotes, 'api.git')
  const web = join(remotes, 'web.git')
  execFileSync('git', ['clone', '--quiet', '--bare', source, api])
  execFileSync('git', ['clone', '--quiet', '--bare', source, web])
  const { home, app, page } = await start({ ALTHAR_FAKE_REMOTE_API: api, ALTHAR_FAKE_REMOTE_WEB: web, ALTHAR_FAKE_LIMITED: '1' })
  try {
    await openSetup(page)
    await page.getByRole('button', { name: 'Set one up', exact: true }).click()
    await page.getByRole('radio', { name: /^Over SSH/ }).click()
    await page.getByRole('button', { name: 'Continue', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: 'Connect a workspace' })
    await dialog.getByLabel('SSH host', { exact: true }).fill('deploy@vps.example.com')
    await dialog.getByRole('button', { name: 'Set it up', exact: true }).click()
    await dialog.getByRole('button', { name: 'Trust and continue', exact: true }).click()
    await dialog.getByLabel('Name', { exact: true }).fill('My VPS')
    const remote = await app.opening(() => dialog.getByRole('button', { name: 'Connect', exact: true }).click())
    await expect(remote.getByRole('button', { name: 'My VPS, over SSH. Computers', exact: true })).toBeVisible()

    // A new project there: GitHub connected on the workspace, from the clone list, with a token.
    await remote.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: 'New project' }).click()
    await remote.getByRole('textbox', { name: 'Name' }).fill('Kestrel')
    await remote.getByRole('button', { name: 'Connect GitHub' }).click()
    await remote
      .getByRole('group', { name: 'Ways to connect GitHub' })
      .getByRole('button', { name: /Make a token/ })
      .click()
    await remote.getByRole('button', { name: 'Paste it myself' }).click()
    await remote.getByLabel('Paste it').fill('github_pat_e2e')
    await remote.getByRole('button', { name: 'Check' }).click()
    await remote.getByRole('button', { name: 'Done' }).click()
    // kestrel/web is on GitHub alone, on no computer: found by searching for it.
    const find = remote.getByRole('searchbox', { name: 'Find a repository, or paste its URL' })
    await find.fill('web')
    await remote.getByRole('button', { name: 'Clone kestrel/web' }).click()
    await find.fill('')
    await remote.getByRole('button', { name: 'Clone kestrel/api' }).click()
    await expect(remote.getByRole('button', { name: 'Chosen kestrel/web' })).toBeVisible()
    await expect(remote.getByText('Create clones kestrel/web and kestrel/api.')).toBeVisible()
    await expect(remote.getByText('Only the repositories your GitHub token was given are listed.')).toBeVisible()
    await remote.still()
    await remote.screenshot({ path: 'test-results/home-clone-several.png' })
    await remote.getByRole('button', { name: /^Create Kestrel/ }).click()
    await expect(remote.getByRole('heading', { name: 'Kestrel', level: 1 })).toBeVisible()
    await remote.still()
    await remote.screenshot({ path: 'test-results/home-clone-several-made.png' })
  } finally {
    await closing(app, home)
    rmSync(remotes, { recursive: true, force: true })
  }
})

test('stops on a trouble with what to do, stops when asked, and picks up again, light and dark', async () => {
  const { home, app, page, state, workspaceId } = await start()
  try {
    // Trusted already, and the server can't download althar-host at first.
    writeFileSync(join(state, 'known_hosts'), '')
    writeFileSync(join(state, 'no-download'), '')
    writeFileSync(join(state, 'hold-get'), '')
    await openSetup(page)
    await page.getByRole('button', { name: 'Set one up', exact: true }).click()
    await page.getByRole('button', { name: 'Continue', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: 'Connect a workspace' })
    await dialog.getByLabel('SSH host', { exact: true }).fill('deploy@vps.example.com')
    await dialog.getByRole('button', { name: 'Set it up', exact: true }).click()

    // A trouble says what happened and what to do, with its ways out.
    await expect(dialog.getByText('vps.example.com can’t download althar-host.', { exact: true })).toBeVisible()
    await expect(dialog.getByRole('button', { name: 'Send it from here', exact: true })).toBeVisible()
    await expect(step(dialog, 'Get althar-host', 'failed')).toBeVisible()
    await shoot(page, '10-trouble')
    rmSync(join(state, 'no-download'))
    await dialog.getByRole('button', { name: 'Try again', exact: true }).click()
    await expect(dialog.getByText(/^Downloading · 17 of 40 MB$/)).toBeVisible()

    // Stopped when asked: what it did stays, and it picks up from there.
    await dialog.getByRole('button', { name: 'Stop', exact: true }).click()
    await expect(dialog.getByText('Setting up vps.example.com stopped partway', { exact: false })).toBeVisible()
    await expect(dialog.getByRole('button', { name: 'Resume', exact: true })).toBeVisible()
    await shoot(page, '11-stopped')
    rmSync(join(state, 'hold-get'))
    await dialog.getByRole('button', { name: 'Resume', exact: true }).click()
    await expect(dialog.getByText(/althar-host 0\.14\.2 is running on vps\.example\.com/)).toBeVisible()
    await expect(dialog.getByLabel(workspaceId, { exact: true })).toBeVisible()
    await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
    await expect.poll(() => existsSync(join(home, 'profile', 'home-setup.json'))).toBe(false)
  } finally {
    await closing(app, home)
  }
})
