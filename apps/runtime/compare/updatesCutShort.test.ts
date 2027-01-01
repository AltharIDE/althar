import {
  chmodSync,
  existsSync,
  linkSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  renameSync,
  rmSync,
  utimesSync,
  writeFileSync,
} from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { describe, expect, it } from '@effect/vitest'

import { after, updateServers, VERSION, type Which } from './updateServers'

/*
 * What an update leaves where it is cut short, or where what it goes by was damaged, and what the next start makes of it, of
 * either program: an updater killed at each step it may be at, on its own or with everything else, as where the power goes; a
 * database reserved by another, or by no one it can tell; a journal, a record or a release that isn't what it was; and what an
 * installation lets go of once many releases were on it.
 */
describe.skipIf(process.platform !== 'linux')('an update cut short or damaged, in either program', () => {
  const { publish, release, server, signed, sized, known, feed, kept } = updateServers()

  /** A workspace on a server of its own, served by its managed release, with a newer one published to it. */
  const served = async (which: Which, name: string) => {
    const on = server()
    const first = release(which, join(on.root, 'first'), VERSION)
    on.own(first)
    const said: Array<unknown> = []
    const managed = ['--installation', on.app]
    const ask = async (...args: ReadonlyArray<string>) => {
      said.push([args.map((arg) => arg.replaceAll(on.root, '<root>')), await on.run(first, args)])
      // Its answer comes before the updater looks for another release, and is over.
      if (args.includes('--wait')) await on.over('update-worker')
    }
    const from = `cut-${name}-${which}`
    await on.run(first, ['init', ...on.at])
    const given = ['--release-key', kept('key.pem'), '--update-feed', `${feed()}/${from}.json`]
    await on.run(first, ['configure-updates', ...managed, ...on.at, ...given])
    await on.run(first, ['install-service', ...on.at, ...managed, '--start'])
    const bootstrap = readlinkSync(join(on.app, 'current')).slice('releases/'.length)
    const sums = [bootstrap, publish(from, which, 1)]
    const database = join(on.root, 'profile/althar.sqlite')
    const notes = () => {
      const db = new DatabaseSync(database, { readOnly: true })
      try {
        return db.prepare("SELECT name FROM sqlite_master WHERE name LIKE 'note_%' ORDER BY name").all()
      } finally {
        db.close()
      }
    }
    return {
      ...on,
      sums,
      said,
      /** Publishes another, so many on, with this said of it: its version. */
      publishes: (patches: number, more: { readonly storage?: string } = {}) => {
        sums.push(publish(from, which, patches, undefined, more))
        return after(patches)
      },
      ask,
      managed,
      /** Whether one of its commands fails, stalls or says something else from here on. */
      made: (command: string, how: 'fails' | 'stalls' | 'says', text = '') => writeFileSync(join(on.root, `${command}.${how}`), text),
      again: (command: string) => {
        for (const how of ['fails', 'stalls', 'stalled', 'says']) rmSync(join(on.root, `${command}.${how}`), { force: true })
      },
      stalled: async (command: string) => {
        await expect.poll(() => existsSync(join(on.root, `${command}.stalled`)), { timeout: 60_000, interval: 100 }).toBe(true)
      },
      /** The updater starts, as its timer or a request starts it, and is over. */
      updater: async () => {
        on.systemctl('start', '--no-block', 'althar-host-update.service')
        await on.over('update-worker')
      },
      /** A table written into the workspace's database beside its host. */
      note: (named: string) => {
        const db = new DatabaseSync(database)
        db.exec(`CREATE TABLE note_${named} (x)`)
        db.close()
        on.own(join(on.root, 'profile'))
      },
      /** What is said of it, and what it has. */
      looks: async (at: string) => {
        said.push(at)
        await ask('update-status', ...managed, '--json')
        await ask('status', '--profile', join(on.root, 'profile'), '--json')
        const receipts = readdirSync(join(on.app, 'receipts')).map((receipt) => on.read(join(on.app, 'receipts', receipt)))
        said.push({
          links: ['current', 'active'].map((link) => readlinkSync(join(on.app, link))),
          receipts: receipts.toSorted(),
          marker: existsSync(`${database}.maintenance`) ? on.read(`${database}.maintenance`) : null,
          notes: notes(),
          files: (known(on.files(), sums) as ReadonlyArray<string>).toSorted(),
        })
      },
      whole: async () => {
        await on.lose()
        const all = known(said, sums)
        rmSync(on.root, { recursive: true, force: true })
        return all
      },
    }
  }

  const same = (name: string, play: (on: Awaited<ReturnType<typeof served>>) => Promise<void>) =>
    it(
      name,
      async () => {
        const plays = async (which: Which) => {
          const on = await served(which, name.replaceAll(/[^a-z]+/g, '-').slice(0, 40))
          try {
            await play(on)
          } finally {
            await on.lose()
          }
          return on.whole()
        }
        const [typescript, rust] = await Promise.all([plays('typescript'), plays('rust')])
        expect(rust).toEqual(typescript)
      },
      10 * 60_000,
    )

  same('an updater dies as the release moves the data: the next puts back what was there, and it serves', async (on) => {
    on.made('prepare-update', 'stalls')
    await on.ask('update', '--apply', ...on.managed, '--json')
    await on.stalled('prepare-update')
    on.note('moved')
    await on.looks('stalled')
    // Nothing starts beside it.
    on.said.push(on.systemctl('start', 'althar-host.service'))
    await on.lose('updater')
    on.again('prepare-update')
    await on.looks('dead')
    await on.updater()
    await on.looks('mended')
    // Asked for again, it is applied.
    await on.ask('update', '--apply', ...on.managed, '--wait', '--json')
    await on.looks('applied')
  })

  same('the power goes as the release moves the data: the service puts it back as it starts, and the request is over', async (on) => {
    on.made('prepare-update', 'stalls')
    await on.ask('update', '--apply', ...on.managed, '--json')
    await on.stalled('prepare-update')
    on.note('moved')
    await on.lose()
    on.again('prepare-update')
    on.said.push(on.systemctl('start', 'althar-host.service'))
    await on.looks('started')
    await on.updater()
    await on.looks('updated')
  })

  same('the power goes as the release starts: back to the one before, with what was written since', async (on) => {
    on.made('serve', 'stalls')
    await on.ask('update', '--apply', ...on.managed, '--json')
    await on.stalled('serve')
    on.note('since')
    await on.lose()
    on.again('serve')
    on.said.push(on.systemctl('start', 'althar-host.service'))
    await on.looks('started')
    await on.updater()
    await on.looks('updated')
  })

  same('an updater dies once its release serves: what it was asked is done, as the next says', async (on) => {
    on.made('status', 'stalls')
    await on.ask('update', '--apply', ...on.managed, '--json')
    await on.stalled('status')
    await expect.poll(() => existsSync(join(on.root, 'profile/althar.sqlite.maintenance')), { timeout: 60_000 }).toBe(false)
    await on.lose('updater')
    on.again('status')
    await on.updater()
    await on.looks('updated')
  })

  same('a database reserved by another, or by no one it can tell, is left alone, and the update with it', async (on) => {
    const marker = join(on.root, 'profile/althar.sqlite.maintenance')
    const marked = (text: string) => {
      writeFileSync(marker, text, { mode: 0o600 })
      on.own(join(on.root, 'profile'))
    }
    for (const text of [
      JSON.stringify({ format: 1, token: 'a'.repeat(32), owner: '/another/app' }),
      'not JSON',
      JSON.stringify({ format: 2, token: 'a'.repeat(32), owner: on.app }),
    ]) {
      marked(text)
      await on.ask('update', '--apply', ...on.managed, '--wait', '--json')
      await on.looks('asked')
      on.systemctl('stop', 'althar-host.service')
      on.said.push(on.systemctl('start', 'althar-host.service'))
      await on.looks('started again')
      await on.lose()
    }
    // Its own, left by an update that was done.
    marked(JSON.stringify({ format: 1, token: 'a'.repeat(32), owner: on.app }))
    on.said.push(on.systemctl('start', 'althar-host.service'))
    await on.looks('its own')
  })

  same('a reservation gone as the power went: nothing is put back or started until a release mends it', async (on) => {
    on.made('prepare-update', 'stalls')
    await on.ask('update', '--apply', ...on.managed, '--json')
    await on.stalled('prepare-update')
    on.note('moved')
    await on.lose()
    on.again('prepare-update')
    rmSync(join(on.root, 'profile/althar.sqlite.maintenance'))
    on.said.push(on.systemctl('start', 'althar-host.service'))
    await on.looks('refused')
    on.said.push(on.systemctl('start', 'althar-host.service'))
    await on.updater()
    await on.looks('still refused')
    await on.ask('update', '--apply', ...on.managed, '--wait', '--json')
    await on.ask('update', '--apply', ...on.managed, '--wait', '--allow-incompatible', '--json')
    await on.looks('mended')
  })

  same('a release that moves the data to what the one before can’t read: taken only as asked, and never gone back from', async (on) => {
    const info = JSON.parse(readFileSync(join(on.app, 'records', `${on.sums[0]}.json`), 'utf8')) as { info: { storage: string } }
    const moved = on.publishes(2, { storage: 'c'.repeat(64) })
    const says = JSON.stringify({ ...info.info, version: moved, storage: 'c'.repeat(64) })
    await on.ask('update', ...on.managed, '--wait', '--json')
    on.made('verify-release', 'says', says)
    await on.ask('update', ...on.managed, '--wait', '--json')
    await on.ask('update', '--apply', ...on.managed, '--wait', '--json')
    await on.looks('not asked')
    await on.ask('update', '--apply', ...on.managed, '--wait', '--allow-incompatible', '--json')
    await on.looks('failed as it was moved')
    // Moved by it, and then it doesn't serve: the one before is never started on what it left.
    const { homeId } = JSON.parse(readFileSync(join(on.app, 'updates.json'), 'utf8')) as { homeId: string }
    on.made('prepare-update', 'says', JSON.stringify({ homeId }))
    await on.ask('update', '--apply', ...on.managed, '--wait', '--allow-incompatible', '--json')
    await on.looks('failed as it started')
    on.said.push(on.systemctl('start', 'althar-host.service'))
    await on.updater()
    await on.looks('still')
    // One that is right again.
    on.again('verify-release')
    on.again('prepare-update')
    on.publishes(3)
    await on.ask('update', ...on.managed, '--wait', '--json')
    await on.ask('update', '--apply', ...on.managed, '--wait', '--allow-incompatible', '--json')
    await on.looks('mended')
  })

  same('a journal, a record or a release that isn’t what it was stops all of it, and says so', async (on) => {
    await on.ask('update', ...on.managed, '--wait', '--json')
    const files = ['state.json', 'updates.json', `records/${on.sums[0]}.json`, `records/${on.sums[1]}.json`].map((file) =>
      join(on.app, file),
    )
    const tries = async (at: string) => {
      on.said.push(at)
      await on.ask('update-status', ...on.managed, '--json')
      await on.ask('update', '--apply', ...on.managed, '--json')
      on.systemctl('stop', 'althar-host.service')
      on.said.push(on.systemctl('start', 'althar-host.service'))
      await on.updater()
    }
    for (const [at, file] of files.entries()) {
      const was = readFileSync(file)
      for (const bad of [
        'not JSON',
        '{}',
        was
          .toString()
          .replace('"format":1', '"format":2')
          .replace(/"envelope":"./, '"envelope":"A'),
      ]) {
        if (bad === was.toString()) continue
        writeFileSync(file, bad)
        await tries(`${at} ${bad.length < 10 ? bad : 'changed'}`)
      }
      writeFileSync(file, was)
      chmodSync(file, 0o644)
      await tries(`${at} read by all`)
      chmodSync(file, 0o600)
    }
    // Each record the other's.
    const [one = '', other = ''] = files.slice(2)
    for (const _ of [0, 1]) {
      renameSync(one, `${one}.kept`)
      renameSync(other, one)
      renameSync(`${one}.kept`, other)
      if (_ === 0) await tries('swapped')
    }
    await on.lose()
    for (const name of readdirSync(join(on.app, 'requests'))) rmSync(join(on.app, 'requests', name))
    on.said.push(on.systemctl('start', 'althar-host.service'))
    await on.looks('as it was')
  })

  same('what an installation lets go of: all but the newest releases, copies and results nothing names', async (on) => {
    await on.ask('update', ...on.managed, '--wait', '--json')
    const at = (path: string, age: number) => utimesSync(path, 1_700_000_000 - age * 60, 1_700_000_000 - age * 60)
    const id = (kind: string, n: number) => n.toString(16).padStart(kind === 'releases' ? 64 : 32, '0')
    for (let n = 1; n <= 6; n++) {
      const folder = join(on.app, 'releases', id('releases', n))
      mkdirSync(folder, { mode: 0o700 })
      writeFileSync(join(on.app, 'records', `${id('releases', n)}.json`), '{}', { mode: 0o600 })
      writeFileSync(join(on.app, 'snapshots', `${id('', n)}.sqlite`), '', { mode: 0o600 })
      // Two of the same minute, which their names tell apart.
      at(folder, n === 4 ? 3 : n)
      at(join(on.app, 'snapshots', `${id('', n)}.sqlite`), 7 - n)
    }
    for (let n = 1; n <= 110; n++) {
      const receipt = join(on.app, 'receipts', `${id('', n)}.json`)
      writeFileSync(receipt, JSON.stringify({ id: id('', n), state: 'current', version: '1.0.0' }), { mode: 0o600 })
      at(receipt, n)
    }
    // One a request left midway names, and what was being staged as the power went.
    const named = join(on.app, 'receipts', `${id('', 200)}.json`)
    writeFileSync(named, JSON.stringify({ id: id('', 200), state: 'checking', release: id('releases', 6) }), { mode: 0o600 })
    at(named, 500)
    const request = { id: id('', 200), apply: false, allowIncompatible: false, createdAt: '2026-12-01T09:00:00.000Z' }
    writeFileSync(join(on.app, 'requests', `${id('', 200)}.json`), JSON.stringify(request), { mode: 0o600 })
    mkdirSync(join(on.app, `.staging-${id('', 1)}`, 'release'), { recursive: true })
    writeFileSync(join(on.app, 'releases/kept.txt'), '', { mode: 0o600 })
    on.own()
    const left = () =>
      ['', 'releases', 'records', 'snapshots', 'receipts', 'requests'].map((folder) =>
        // By name, as these are the same in both, but for a request's own.
        readdirSync(join(on.app, folder))
          .filter((name) => !/^[0-9a-f]{32}\.json$/.test(name) || name.startsWith('0'))
          .map((name) => on.sums.reduce((text, sum, place) => text.replace(sum, `<release ${place}>`), name))
          .toSorted(),
      )
    on.said.push(left())
    await on.updater()
    on.said.push(left())
    await on.looks('pruned')
  })

  same('a release left in its place and never noted is taken again, and one call out of its turn does nothing', async (on) => {
    const left = join(on.app, 'releases', on.sums[1] ?? '')
    mkdirSync(left, { mode: 0o700 })
    writeFileSync(join(left, 'half'), 'half', { mode: 0o600 })
    on.own(left)
    await on.ask('prepare-update', ...on.managed, '--json')
    await on.ask('update', ...on.managed, '--wait', '--json')
    on.said.push(existsSync(join(left, 'half')))
    await on.ask('prepare-update', ...on.managed, '--json')
    await on.looks('staged')
  })

  same('a database that isn’t the workspace’s own file any more, or is gone: no update touches it', async (on) => {
    await on.ask('update', ...on.managed, '--wait', '--json')
    const database = join(on.root, 'profile/althar.sqlite')
    linkSync(database, join(on.root, 'another.sqlite'))
    await on.ask('update', '--apply', ...on.managed, '--wait', '--json')
    await on.looks('two names')
    rmSync(join(on.root, 'another.sqlite'))
    on.systemctl('stop', 'althar-host.service')
    renameSync(database, `${database}.away`)
    await on.ask('update', '--apply', ...on.managed, '--wait', '--json')
    renameSync(`${database}.away`, database)
    await on.looks('gone, and back')
  })

  const setsUp = async (which: Which) => {
    const on = server()
    const first = release(which, join(on.root, 'first'), VERSION)
    const manifest = join(on.root, 'manifest.json')
    const at = { url: `${feed()}/none`, sha256: 'b'.repeat(64), bytes: 1 }
    const envelope = signed(VERSION, 7, sized(first), at)
    writeFileSync(manifest, envelope, { mode: 0o600 })
    on.own()
    const said: Array<unknown> = []
    const managed = ['--installation', on.app, ...on.at]
    const ask = async (...args: ReadonlyArray<string>) =>
      said.push([args.map((arg) => arg.replaceAll(on.root, '<root>')), await on.run(first, args)])
    const setup = () => ask('setup', ...managed, '--manifest', manifest, '--release-key', kept('key.pem'), '--json')
    const over = async () => {
      await on.over('--run-setup')
      await ask('setup-status', ...managed, '--json')
    }
    const has = (file: string) => join(on.root, file)

    // No systemd to ask anything of, then one that won't start the unit.
    for (const gone of ['manager.gone', 'launch.fails']) {
      writeFileSync(has(gone), '')
      await setup()
      await ask('setup-status', ...managed, '--json')
      rmSync(has(gone))
    }
    // The release it was asked with is another once its unit starts, or is changed by a byte.
    for (const swapped of [signed(after(1), 7, sized(first), at), envelope.replace('"signature":"', '"signature":"A')]) {
      writeFileSync(has('manifest.swapped'), swapped)
      writeFileSync(manifest, envelope)
      await setup()
      await over()
    }
    rmSync(has('manifest.swapped'))
    // Its release right again, its host won't start; then it does, and what was done isn't done again.
    writeFileSync(manifest, envelope)
    writeFileSync(has('service.fails'), '')
    await setup()
    await over()
    rmSync(has('service.fails'))
    await ask('setup', '--resume', ...managed, '--json')
    await over()
    await ask('status', '--profile', has('profile'), '--json')
    await on.lose()
    rmSync(on.root, { recursive: true, force: true })
    return said
  }

  it('a setup over SSH that systemd won’t have, whose release is swapped, or whose host won’t start', async () => {
    const [typescript, rust] = await Promise.all([setsUp('typescript'), setsUp('rust')])
    expect(rust).toEqual(typescript)
  })

  const lacking = async (which: Which) => {
    const on = server()
    const first = release(which, join(on.root, 'first'), VERSION)
    on.own()
    const said: Array<unknown> = []
    const verify = async () => said.push(await on.run(first, ['verify-release', '--json']))
    await verify()
    for (const adapter of ['claude-agent-acp', 'codex-acp']) {
      const file = join(first, 'node_modules/@agentclientprotocol', adapter, 'package.json')
      const was = readFileSync(file, 'utf8')
      writeFileSync(file, was.replace(/"version": "[^"]+"/, '"version": "0.0.1"'))
      await verify()
      writeFileSync(file, was)
    }
    // One that carries the worker, without its sandbox's programs, one more there each time.
    writeFileSync(join(first, 'althar-worker'), '#!/bin/sh\n', { mode: 0o755 })
    mkdirSync(join(first, 'tools/bin'), { recursive: true })
    for (const tool of ['bwrap', 'rg', 'socat']) {
      on.own()
      await verify()
      writeFileSync(join(first, 'tools/bin', tool), '#!/bin/sh\n', { mode: 0o755 })
    }
    on.own()
    await verify()
    rmSync(on.root, { recursive: true, force: true })
    return said
  }

  it('a release without what it runs agents with says what is missing', async () => {
    const [typescript, rust] = await Promise.all([lacking('typescript'), lacking('rust')])
    expect(rust).toEqual(typescript)
  })
})
