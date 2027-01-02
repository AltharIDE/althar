import { readlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

import { describe, expect, it } from '@effect/vitest'

import { sha256, SYSTEMD, updateServers, VERSION, type Which } from './updateServers'

/*
 * A workspace on a server whose releases are applied to it, of either program: one made by each, then moved to the other's
 * release and back by the updater each release carries, with releases that fail on the way; and one set up as a window does
 * over SSH. What each says, ends with and leaves is the other's.
 * The moves are made on this computer's own systemd where ALTHAR_COMPARE_SYSTEMD=1 (updateServers.ts).
 */
describe.skipIf(process.platform !== 'linux')('a workspace’s updates, in either program', () => {
  const { publish, release, server, sized, signed, known, feed, kept } = updateServers()

  const moves = async (which: Which) => {
    const other = which === 'rust' ? 'typescript' : 'rust'
    const on = server(which)
    const first = release(which, join(on.root, 'first'), VERSION)
    on.own(first)
    const said: Array<unknown> = []
    const sums: Array<string> = []
    const managed = ['--installation', on.app]
    const ask = async (...args: ReadonlyArray<string>) => {
      // More is asked of the updater in a minute than systemd starts a unit in one.
      if (SYSTEMD) on.systemctl('reset-failed')
      said.push([
        args.map((arg) => arg.replace(on.root, '<root>').replace(`feed-${which}`, 'feed').replace(on.service, 'althar-host')),
        await on.run(first, args),
      ])
      // Its answer comes before the updater looks for another release, says what it found and is over. A service started before it
      // is leaves a release got ready for its next start.
      if (args.includes('--wait')) await (SYSTEMD ? settled() : on.over('update-worker'))
    }
    // Systemd has the updater look again by itself, as its timer is turned on and after each request, which the stand-in leaves
    // out. What it found is read once it rests: nothing of it runs, and nothing starts it again for a second.
    const settled = async () => {
      if (!SYSTEMD) return
      const state = (unit: string) => on.systemctl('show', '--value', '--property=SubState', `${on.service}-update.${unit}`).trim()
      for (let rested = 0; rested < 5; await sleep(200))
        rested = state('service') === 'dead' && state('path') === 'waiting' ? rested + 1 : 0
    }
    const status = async () => {
      await settled()
      await ask('update-status', ...managed, '--json')
    }
    const serving = () => ask('status', '--profile', join(on.root, 'profile'), '--json')
    // Each asks its own feed, as what the other publishes isn't its.
    const name = `feed-${which}`
    await ask('update-status', ...managed)
    await ask('update', ...managed)
    await ask('release-info', '--json')
    await ask('verify-release', '--json')
    await ask('configure-updates', ...managed, ...on.at, ...on.named, '--release-key', kept('key.pem'))
    await ask('init', ...on.at)
    await ask('configure-updates', ...managed, ...on.at)
    await ask('configure-updates', '--installation', join(on.root, 'profile/app'), ...on.at, ...on.named, '--release-key', kept('key.pem'))
    await ask('configure-updates', ...managed, ...on.at, ...on.named, '--release-key', kept('authority.pem'))
    await ask(
      'configure-updates',
      ...managed,
      ...on.at,
      ...on.named,
      '--release-key',
      kept('key.pem'),
      '--update-feed',
      `${feed()}/${name}.json`,
      '--json',
    )
    await settled()
    sums.push(readlinkSync(join(on.app, 'current')).slice('releases/'.length))
    said.push(
      on
        .unitFiles()
        .toSorted()
        .map((unit) => [unit.replace(on.service, 'althar-host'), on.read(join(on.units, unit))]),
      on.read(join(on.app, 'launcher')),
      on.files(),
    )
    await status()
    await ask('update-worker', ...managed)
    await ask('serve', ...on.at, ...managed, '--json', '--service-name', 'not at all')
    // None published, then one that is got ready and not applied.
    await ask('update', ...managed, '--wait', '--json')
    await ask('install-service', ...on.at, ...on.named, ...managed, '--start')
    await serving()
    sums.push(publish(name, other, 1))
    await ask('update', ...managed, '--wait', '--json')
    await status()
    await serving()
    // To the other program's release, then back, by the updater of the one it is on.
    await ask('update', '--apply', ...managed, '--wait', '--json')
    await status()
    await serving()
    sums.push(publish(name, which, 2))
    await ask('update', '--apply', ...managed, '--wait')
    await serving()
    // One that can't migrate the workspace, and one that doesn't start: back to the one it was on, its data as it was.
    for (const [patches, refuses] of [
      [3, 'prepare-update'],
      [4, 'serve'],
    ] as const) {
      sums.push(publish(name, other, patches, refuses))
      await ask('update', '--apply', ...managed, '--wait', '--json')
      await status()
      await serving()
    }
    // Taken up by itself as the service next starts, where its operator has it so.
    await ask('configure-updates', ...managed, ...on.at, ...on.named, '--automatic-updates', '--json')
    sums.push(publish(name, other, 5))
    await ask('update', ...managed, '--wait', '--json')
    for (const verb of ['stop', 'start']) on.systemctl(verb, `${on.service}.service`)
    await serving()
    await status()
    said.push((known(on.files(), sums) as ReadonlyArray<string>).toSorted(), on.asked())
    on.stop()
    return known(said, sums)
  }

  it(
    'moves from one program’s release to the other’s and back, and goes back from one that fails',
    async () => {
      expect(await moves('rust')).toEqual(await moves('typescript'))
    },
    15 * 60_000,
  )

  const setsUp = async (which: Which) => {
    const on = server()
    const first = release(which, join(on.root, 'first'), VERSION)
    const manifest = join(on.root, 'manifest.json')
    const envelope = signed(VERSION, 7, sized(first), { url: `${feed()}/none`, sha256: 'b'.repeat(64), bytes: 1 })
    writeFileSync(manifest, envelope, { mode: 0o600 })
    on.own()
    const said: Array<unknown> = []
    const managed = ['--installation', on.app, ...on.at]
    const ask = async (...args: ReadonlyArray<string>) =>
      said.push([args.map((arg) => arg.replace(on.root, '<root>').replace(`feed-${which}`, 'feed')), await on.run(first, args)])
    const given = ['--manifest', manifest, '--release-key', kept('key.pem')]
    await ask('setup-status', ...managed, '--json')
    await ask('setup', '--resume', ...managed, '--json')
    await ask('setup', ...managed, '--manifest', manifest, '--release-key', kept('authority.pem'), '--json')
    await ask('setup', ...managed, '--manifest', join(on.root, 'none.json'), '--release-key', kept('key.pem'), '--json')
    await ask('setup', '--run-setup', ...managed, ...given, '--json')
    await ask('setup', ...managed, ...given, '--json')
    for (let waited = 0; waited < 400; waited++) {
      const { out } = await on.run(first, ['setup-status', ...managed, '--json'])
      const { state } = (out as ReadonlyArray<{ readonly state: string }>)[0] ?? { state: 'unsaid' }
      if (!['queued', 'running'].includes(state)) break
      await new Promise((resolve) => setTimeout(resolve, 250))
    }
    await ask('setup-status', ...managed, '--json')
    await ask('setup', '--resume', ...managed, '--json')
    await ask('status', '--profile', join(on.root, 'profile'), '--json')
    await ask('update-status', '--installation', on.app)
    said.push(
      on.files(),
      on
        .asked()
        .replaceAll(/--setenv=PATH=\S+/g, '--setenv=PATH')
        // The Node a release carries is this computer's here, which knows itself by its own path.
        .replaceAll(process.execPath, '<root>/first/node/bin/node')
        // As often as it was asked whether it is over.
        .replaceAll(/systemctl --user is-active --quiet .*\n/g, ''),
    )
    on.stop()
    return known(said, [sha256(Buffer.from(envelope))])
  }

  it('is set up over SSH, a step at a time', async () => {
    expect(await setsUp('rust')).toEqual(await setsUp('typescript'))
  })
})
