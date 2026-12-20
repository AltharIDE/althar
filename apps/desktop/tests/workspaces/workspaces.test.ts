import { chmodSync, linkSync, mkdtempSync, promises, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { API_VERSION } from '@althar/contracts'
import { removeTreeSync } from '@althar/testing'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { workspaceController, type WorkspaceUsageEvent } from '../../src/main/workspaces/controller'
import { workspaceGlances, reportedProjects } from '../../src/main/workspaces/glances'
import { setupTarget, workspaceName, workspaceStore, workspaceTarget, wslTarget } from '../../src/main/workspaces/store'
import { workspacePartition, workspaceWindowAllows, remoteExternalUrl } from '../../src/main/ipc/policy'
import type { RemoteWorkspace, WindowWorkspace } from '../../src/workspaces/workspaces'

const workspaceId = `home_${'1'.repeat(32)}`
const otherId = `home_${'a'.repeat(32)}`
const status = { workspaceId, hostDeviceId: `dev_${'2'.repeat(32)}`, apiVersion: API_VERSION, version: 'fixture' }
const identity = { workspaceId, actorId: `act_${'3'.repeat(32)}`, deviceId: status.hostDeviceId, role: 'socket' as const }
const remote = (digit = '4'): Extract<RemoteWorkspace, { ssh: unknown }> => ({
  id: `remote_${digit.repeat(32)}`,
  name: 'VPS',
  workspaceId,
  ssh: { target: 'fixture' },
})
/** A saved workspace as homes.json keeps it, its id named `homeId`. */
const stored = ({ workspaceId: homeId, ...rest }: ReturnType<typeof remote>) => ({ ...rest, homeId })
const roots: string[] = []
const temporary = () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-homes-'))
  roots.push(root)
  return root
}
afterEach(() => {
  vi.restoreAllMocks()
  for (const root of roots.splice(0)) removeTreeSync(root)
})

describe('saved workspaces', () => {
  it('atomically preserves concurrent choices, deduplicates connections and forgets only local settings', async () => {
    const store = workspaceStore(temporary())
    expect(await store.list()).toEqual([])
    await Promise.all([store.save(remote()), store.save({ ...remote('5'), ssh: { target: 'other-host' } })])
    expect(await store.list()).toHaveLength(2)
    expect(await store.save({ ...remote('6'), name: 'Another label' })).toEqual(remote())
    await store.forget(remote().id)
    expect((await store.list()).map((workspace) => workspace.id)).toEqual([remote('5').id])
  })
  it('never replaces the file while a read has it open, as Windows refuses to', async () => {
    const root = temporary()
    const store = workspaceStore(root)
    const path = join(root, 'homes.json')
    await store.save(remote())
    const { open, rename } = promises
    let reading = 0
    const reads: Array<Promise<unknown>> = []
    vi.spyOn(promises, 'open').mockImplementation(async (...given: Parameters<typeof open>) => {
      // A read the glances' cache starts while a change is writing its file, as a window opening does.
      if (String(given[0]).endsWith('.tmp')) reads.push(store.list())
      const handle = await open(...given)
      if (given[0] !== path) return handle
      reading++
      const read = handle.read.bind(handle)
      const close = handle.close.bind(handle)
      Object.assign(handle, {
        read: async (...args: Parameters<typeof read>) => {
          await new Promise((resolve) => setTimeout(resolve, 40))
          return read(...args)
        },
        close: async () => {
          reading--
          return close()
        },
      })
      return handle
    })
    vi.spyOn(promises, 'rename').mockImplementation(async (from, to) => {
      await new Promise((resolve) => setTimeout(resolve, 10))
      if (to === path && reading > 0)
        throw Object.assign(new Error(`EPERM: operation not permitted, rename '${String(from)}'`), { code: 'EPERM' })
      return rename(from, to)
    })
    expect((await store.rename(remote().id, 'Renamed')).name).toBe('Renamed')
    expect(reads).toHaveLength(1)
    expect((await reads[0]) as ReadonlyArray<RemoteWorkspace>).toEqual([{ ...remote(), name: 'Renamed' }])
  })
  it('refuses malformed, linked, exposed or oversized files without replacing them', async () => {
    const root = temporary()
    const store = workspaceStore(root)
    const path = join(root, 'homes.json')
    for (const content of [
      'private invalid JSON',
      '{}',
      'x'.repeat(256 * 1024 + 1),
      JSON.stringify({ version: 1, homes: [stored(remote()), stored(remote())] }),
    ]) {
      writeFileSync(path, content, { mode: 0o600 })
      await expect(store.save(remote())).rejects.toThrow('could not be read safely')
      expect(readFileSync(path, 'utf8')).toBe(content)
    }
    rmSync(path)
    if (process.platform !== 'win32') {
      const outside = join(root, 'outside')
      writeFileSync(outside, JSON.stringify({ version: 1, homes: [] }), { mode: 0o600 })
      symlinkSync(outside, path)
      await expect(store.list()).rejects.toThrow('safely')
      rmSync(path)
      linkSync(outside, path)
      await expect(store.list()).rejects.toThrow('safely')
      rmSync(path)
      writeFileSync(path, JSON.stringify({ version: 1, homes: [] }), { mode: 0o644 })
      chmodSync(path, 0o644)
      await expect(store.list()).rejects.toThrow('safely')
      chmodSync(path, 0o600)
      chmodSync(root, 0o777)
      await expect(store.list()).rejects.toThrow('safely')
      chmodSync(root, 0o700)
    }
  })
  it('validates literal connection settings and rejects credential fields or shell fragments', () => {
    expect(workspaceName('  My host ')).toBe('My host')
    for (const name of ['', 'x'.repeat(121), 'unsafe\nname', null]) expect(() => workspaceName(name)).toThrow()
    for (const target of [
      { target: '-oProxyCommand=bad' },
      { target: 'host;bad' },
      { target: 'host', password: 'private' },
      { target: 'host', profile: 'relative' },
      { target: 'host', port: 0 },
      null,
    ])
      expect(() => workspaceTarget(target)).toThrow()
    expect(workspaceTarget({ target: 'user@fixture', profile: "/literal ' $profile", port: 2222 })).toEqual({
      target: 'user@fixture',
      profile: "/literal ' $profile",
      port: 2222,
    })
  })
  it('keeps a WSL distro’s workspace apart from the others, where a release that knows none passes it by', async () => {
    const root = temporary()
    const store = workspaceStore(root)
    const distro = { id: `remote_${'7'.repeat(32)}`, name: 'Ubuntu', workspaceId: otherId, wsl: { distro: 'Ubuntu', user: 'althar' } }
    await store.save(remote())
    await store.save(distro)
    const file = JSON.parse(readFileSync(join(root, 'homes.json'), 'utf8'))
    expect(file.version).toBe(2)
    expect(file.homes).toEqual([stored(remote())])
    expect(file.wsl).toEqual([{ id: distro.id, name: 'Ubuntu', homeId: otherId, wsl: { distro: 'Ubuntu', user: 'althar' } }])
    expect(await store.list()).toEqual([remote(), distro])
    // The same distro saved again is the workspace already kept, as a host is.
    expect(await store.save({ ...distro, id: `remote_${'8'.repeat(32)}`, name: 'Again' })).toEqual(distro)
    await store.forget(remote().id)
    expect(JSON.parse(readFileSync(join(root, 'homes.json'), 'utf8')).homes).toEqual([])
    expect(await store.list()).toEqual([distro])
    await store.forget(distro.id)
    expect(JSON.parse(readFileSync(join(root, 'homes.json'), 'utf8')).wsl).toBeUndefined()
  })
  it('takes a distro and its user only as names wsl.exe reads as they are', () => {
    expect(wslTarget({ distro: 'Ubuntu-24.04' })).toEqual({ distro: 'Ubuntu-24.04' })
    expect(wslTarget({ distro: 'Debian', user: 'althar' })).toEqual({ distro: 'Debian', user: 'althar' })
    for (const target of [
      { distro: '' },
      { distro: '-d other' },
      { distro: 'Ubuntu; calc' },
      { distro: 'x'.repeat(65) },
      { distro: 'Ubuntu', user: 'root --exec bad' },
      { distro: 'Ubuntu', user: '-u' },
      { distro: 'Ubuntu', password: 'private' },
    ])
      expect(() => wslTarget(target)).toThrow()
    expect(setupTarget({ distro: 'Ubuntu' })).toEqual({ distro: 'Ubuntu' })
    expect(setupTarget({ target: 'user@fixture' })).toEqual({ target: 'user@fixture' })
    expect(() => setupTarget({ distro: 'Ubuntu', target: 'host' })).toThrow()
  })
})

describe('managing saved workspaces', () => {
  const otherWorkspace = `home_${'9'.repeat(32)}`
  const project = (id: string, working = 0, yours = 0) => ({ id, name: id, ink: 'clay', working, yours })
  const fixture = (inspect = async (_target: unknown) => status, wslFolder?: (id: unknown, distro: string) => string | undefined) => {
    let at = 1_000
    const profile = temporary()
    const opened: Array<{ workspace: WindowWorkspace; projectId?: string; fresh?: true; from: number; apart?: true; folder?: string }> = []
    const told: Array<{ owner: number; name: string }> = []
    let overviews = 0
    const glances = workspaceGlances({ profile, now: () => at, writeAfter: 0, wanted: () => controller.wanted() })
    const controller = workspaceController({
      store: workspaceStore(profile),
      inspect,
      open: (workspace, projectId, fresh, from, apart, folder) => {
        opened.push({
          workspace,
          ...(projectId === undefined ? {} : { projectId }),
          ...(fresh ? { fresh } : {}),
          from,
          ...(apart ? { apart } : {}),
          ...(folder === undefined ? {} : { folder }),
        })
      },
      changed: (owner, state) => {
        if (state.current.kind === 'ssh') told.push({ owner, name: state.current.workspace.name })
      },
      overviewChanged: () => {
        overviews++
      },
      glances,
      ...(wslFolder === undefined ? {} : { wslFolder }),
      now: () => at,
    })
    controller.register(1, { kind: 'local' })
    return {
      controller,
      glances,
      profile,
      opened,
      told,
      overviews: () => overviews,
      advance: (milliseconds: number) => {
        at += milliseconds
      },
      saved: async (name = 'VPS') => {
        const checked = await controller.inspect(1, { target: 'fixture' })
        await controller.save(1, checked.checkId, name)
        return (await controller.list()).at(-1)!
      },
    }
  }
  it('saves a checked workspace without opening it, renames it at once and tells its open window', async () => {
    const at = fixture()
    const workspace = await at.saved()
    expect(at.opened).toEqual([])
    at.controller.register(2, { kind: 'ssh', workspace })
    await at.controller.rename(1, workspace.id, '  Hetzner box ')
    expect((await at.controller.list())[0]!.name).toBe('Hetzner box')
    expect(at.controller.state(2).current).toEqual({ kind: 'ssh', workspace: { ...workspace, name: 'Hetzner box' } })
    expect(at.told.at(-1)).toEqual({ owner: 2, name: 'Hetzner box' })
    await expect(at.controller.rename(1, workspace.id, 'bad\nname')).rejects.toThrow('control characters')
    await expect(at.controller.rename(1, `remote_${'0'.repeat(32)}`, 'Gone')).rejects.toThrow('forgotten')
    await expect(at.controller.rename(1, '../escape', 'Gone')).rejects.toThrow('saved workspace')
  })
  it('changes a connection only to a host with the same workspace, by this window’s own unexpired check', async () => {
    let workspaceId = status.workspaceId
    const at = fixture(async () => ({ ...status, workspaceId }))
    const workspace = await at.saved()
    at.controller.register(2, { kind: 'ssh', workspace })
    const same = await at.controller.inspect(1, { target: 'root@fixture.example', port: 2222 })
    await at.controller.change(1, workspace.id, same.checkId)
    expect((await at.controller.list())[0]!.ssh).toEqual({ target: 'root@fixture.example', port: 2222 })
    expect(at.controller.begin(2).workspace.ssh?.target).toBe('root@fixture.example')
    await expect(at.controller.change(1, workspace.id, same.checkId)).rejects.toThrow('expired')
    workspaceId = otherWorkspace
    const other = await at.controller.inspect(1, { target: 'another' })
    await expect(at.controller.change(1, workspace.id, other.checkId)).rejects.toThrow('another has a different workspace.')
    expect((await at.controller.list())[0]!.workspaceId).toBe(status.workspaceId)
    workspaceId = status.workspaceId
    const late = await at.controller.inspect(1, { target: 'fixture' })
    at.advance(5 * 60_000 + 1)
    await expect(at.controller.change(1, workspace.id, late.checkId)).rejects.toThrow('expired')
  })
  it('puts a forgotten workspace back where it was within a moment, and never one the window names', async () => {
    const at = fixture()
    const first = await at.saved('First')
    const checked = await at.controller.inspect(1, { target: 'second' })
    await at.controller.save(1, checked.checkId, 'Second')
    await at.controller.forget(1, first.id)
    expect((await at.controller.list()).map((workspace) => workspace.name)).toEqual(['Second'])
    await at.controller.restore(1, first.id)
    expect((await at.controller.list()).map((workspace) => workspace.name)).toEqual(['First', 'Second'])
    await expect(at.controller.restore(1, first.id)).rejects.toThrow('can’t be put back')
    await at.controller.forget(1, first.id)
    at.advance(30_001)
    await expect(at.controller.restore(1, first.id)).rejects.toThrow('can’t be put back')
    await expect(at.controller.restore(1, { ...first })).rejects.toThrow('can’t be put back')
  })
  it('keys a window’s projects by its own workspace, live only while it is connected, and remembers them afterwards', async () => {
    const at = fixture()
    const workspace = await at.saved()
    at.controller.register(2, { kind: 'ssh', workspace })
    at.controller.report(1, [project('althar', 2, 1)])
    at.controller.report(2, [project('ledger', 1)])
    let overview = await at.controller.overview()
    expect(overview.windows).toEqual({ local: 'local', [workspaceId]: 'connecting' })
    expect(overview.projects.local).toEqual({ live: true, list: [project('althar', 2, 1)] })
    expect(overview.projects[workspaceId]).toEqual({ live: false, list: [project('ledger')] })
    const { generation } = at.controller.begin(2)
    at.controller.connected(2, generation, identity)
    overview = await at.controller.overview()
    expect(overview.windows[workspaceId]).toBe('connected')
    expect(overview.projects[workspaceId]).toEqual({ live: true, list: [project('ledger', 1)] })
    expect(overview.opened[workspace.id]).toBe(1_000)
    // A check called off leaves what the window reads live; loading its page again doesn't, until it reads again.
    at.controller.cancel(1)
    expect((await at.controller.overview()).projects.local?.live).toBe(true)
    at.controller.navigating(1)
    expect((await at.controller.overview()).projects.local?.live).toBe(false)
    at.controller.closed(2)
    overview = await at.controller.overview()
    expect(overview.windows[workspaceId]).toBeUndefined()
    expect(overview.projects[workspaceId]).toEqual({ live: false, list: [project('ledger')] })
    expect(at.overviews()).toBeGreaterThan(4)
    for (const bad of [
      'not a list',
      [{ ...project('x'), ink: 'neon' }],
      [{ ...project('x'), name: 'bad\u0007' }],
      [{ ...project('x'), id: '../x' }],
      [{ ...project('x'), working: -1 }],
      Array.from({ length: 201 }, (_, i) => project(`p${i}`)),
      // Where its code is: a page on a host, never an address with a sign-in in it, or anything but https.
      [
        {
          ...project('x'),
          remotes: [{ url: 'https://token@github.com/acme/site', product: 'github', host: 'github.com', path: 'acme/site' }],
        },
      ],
      [{ ...project('x'), remotes: [{ url: 'git@github.com:acme/site.git', product: 'github', host: 'github.com', path: 'acme/site' }] }],
      [{ ...project('x'), remotes: [{ url: 'https://github.com/acme/site', product: 'github', host: 'github.com', path: '../etc' }] }],
      [{ ...project('x'), remotes: [{ url: 'https://github.com/acme/site', product: 'github', host: 'a b', path: 'acme/site' }] }],
      [
        {
          ...project('x'),
          remotes: Array.from({ length: 9 }, () => ({
            url: 'https://github.com/acme/site',
            product: null,
            host: 'github.com',
            path: 'acme/site',
          })),
        },
      ],
    ])
      expect(() => at.controller.report(1, bad)).toThrow()
    expect(reportedProjects([project('a'), project('a')])).toHaveLength(1)
    const told = [
      { ...project('a'), remotes: [{ url: 'https://github.com/acme/site', product: 'github', host: 'github.com', path: 'acme/site' }] },
    ]
    expect(reportedProjects(told)).toEqual(told)
  })
  it('keeps names and inks across launches, prunes forgotten workspaces, and ignores a cache it can’t read', async () => {
    const at = fixture()
    const workspace = await at.saved()
    at.controller.register(2, { kind: 'ssh', workspace })
    at.controller.report(2, [project('ledger', 3, 2)])
    await at.glances.flush()
    const written = JSON.parse(readFileSync(join(at.profile, 'home-glances.json'), 'utf8'))
    expect(written.projects[workspaceId]).toEqual([{ id: 'ledger', name: 'ledger', ink: 'clay' }])
    const again = workspaceGlances({ profile: at.profile })
    await again.loaded
    expect(again.projectsOf(workspaceId, () => false)).toEqual({ live: false, list: [project('ledger')] })
    await at.controller.forget(1, workspace.id)
    at.advance(30_001)
    at.glances.opened('remote_' + 'a'.repeat(32))
    await at.glances.flush()
    expect(JSON.parse(readFileSync(join(at.profile, 'home-glances.json'), 'utf8')).projects[workspaceId]).toBeUndefined()
    writeFileSync(join(at.profile, 'home-glances.json'), 'not json', { mode: 0o600 })
    const broken = workspaceGlances({ profile: at.profile, writeAfter: 0 })
    await broken.loaded
    expect(broken.keys()).toEqual([])
    broken.report(1, 'local', [project('althar')])
    await broken.flush()
    expect(JSON.parse(readFileSync(join(at.profile, 'home-glances.json'), 'utf8')).projects.local).toHaveLength(1)
  })
  it('opens a workspace on one of its projects, and refuses a project id that isn’t one', async () => {
    const at = fixture()
    const workspace = await at.saved()
    await at.controller.open(1, workspace.id, 'prj_ledger')
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'ssh', workspace }, projectId: 'prj_ledger', from: 1 })
    await at.controller.open(1, 'local', 'althar')
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'local' }, projectId: 'althar', from: 1 })
    await expect(at.controller.open(1, workspace.id, '../../etc')).rejects.toThrow('project')
  })
  it('opens a workspace on New project, and only where it was asked for in so many words', async () => {
    const at = fixture()
    const workspace = await at.saved()
    await at.controller.open(1, workspace.id, undefined, true)
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'ssh', workspace }, fresh: true, from: 1 })
    await at.controller.open(1, 'local', undefined, 'yes')
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'local' }, from: 1 })
  })
  it('opens a workspace in the place of the window that asked, or apart only where it was asked for in so many words', async () => {
    const at = fixture()
    const workspace = await at.saved()
    at.controller.register(2, { kind: 'local' })
    await at.controller.open(2, workspace.id)
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'ssh', workspace }, from: 2 })
    await at.controller.open(2, workspace.id, undefined, false, true)
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'ssh', workspace }, from: 2, apart: true })
    await at.controller.open(1, 'local', undefined, undefined, 'yes')
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'local' }, from: 1 })
  })
  it('takes the place of the window that connected a workspace, with the workspace it made', async () => {
    const at = fixture()
    const checked = await at.controller.inspect(1, { target: 'fixture' })
    await at.controller.connect(1, checked.checkId, 'VPS')
    const workspace = (await at.controller.list()).at(-1)!
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'ssh', workspace }, from: 1 })
  })
  it('opens a distro’s workspace on New project with a folder picked on this computer, and only in that distro', async () => {
    const granted = new Map([
      ['grant-ledger', { distro: 'Ubuntu', path: '/home/althar/ledger' }],
      ['grant-debian', { distro: 'Debian', path: '/srv/site' }],
    ])
    const asked: Array<{ distro: string; target: unknown }> = []
    const at = fixture(
      async (target) => {
        asked.push({ distro: (target as { distro?: string }).distro ?? '', target })
        return status
      },
      (id, distro) => {
        const folder = typeof id === 'string' ? granted.get(id) : undefined
        return folder?.distro === distro ? folder.path : undefined
      },
    )
    const checked = await at.controller.inspect(1, { distro: 'Ubuntu', user: 'althar' })
    expect(asked).toEqual([{ distro: 'Ubuntu', target: { distro: 'Ubuntu', user: 'althar' } }])
    await at.controller.connect(1, checked.checkId, 'Ubuntu', 'grant-ledger')
    const workspace = (await at.controller.list()).at(-1)!
    expect(workspace).toMatchObject({ name: 'Ubuntu', workspaceId, wsl: { distro: 'Ubuntu', user: 'althar' } })
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'wsl', workspace }, fresh: true, from: 1, folder: '/home/althar/ledger' })
    await at.controller.open(1, workspace.id, undefined, false, false, 'grant-ledger')
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'wsl', workspace }, fresh: true, from: 1, folder: '/home/althar/ledger' })
    // A folder in another distro, or one this computer never granted, opens the workspace as it would without one.
    for (const folder of ['grant-debian', 'grant-unknown', 7]) {
      await at.controller.open(1, workspace.id, undefined, false, false, folder)
      expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'wsl', workspace }, from: 1 })
    }
    // An SSH workspace never takes a folder from this computer.
    await at.saved()
    // homes.json lists the hosts before the distros.
    const ssh = (await at.controller.list()).find((one) => one.ssh !== undefined)!
    await at.controller.open(1, ssh.id, undefined, false, false, 'grant-ledger')
    expect(at.opened.at(-1)).toEqual({ workspace: { kind: 'ssh', workspace: ssh }, from: 1 })
    await expect(at.controller.inspect(1, { distro: 'Ubuntu; calc' })).rejects.toThrow()
  })
})

describe('workspace confirmations', () => {
  const fixture = (inspect = async () => status) => {
    let at = 0
    const opened: WindowWorkspace[] = []
    const events: WorkspaceUsageEvent[] = []
    const controller = workspaceController({
      store: workspaceStore(temporary()),
      inspect,
      open: (workspace: WindowWorkspace) => {
        opened.push(workspace)
      },
      changed: () => {},
      usage: (event) => void events.push(event),
      now: () => at,
    })
    controller.register(1, { kind: 'local' })
    controller.register(2, { kind: 'local' })
    return {
      controller,
      opened,
      events,
      advance: (milliseconds: number) => {
        at += milliseconds
      },
    }
  }
  it('binds one-use confirmation to a window and expires or cancels it on navigation', async () => {
    const at = fixture()
    const checked = await at.controller.inspect(1, { target: 'fixture' })
    await expect(at.controller.connect(2, checked.checkId, 'Host')).rejects.toThrow('another window')
    await at.controller.connect(1, checked.checkId, 'Host')
    expect(at.opened).toHaveLength(1)
    await expect(at.controller.connect(1, checked.checkId, 'Host')).rejects.toThrow('expired')
    const expired = await at.controller.inspect(1, { target: 'fixture' })
    at.advance(5 * 60_000 + 1)
    await expect(at.controller.connect(1, expired.checkId, 'Host')).rejects.toThrow('expired')
    const cancelled = await at.controller.inspect(1, { target: 'fixture' })
    at.controller.navigating(1)
    await expect(at.controller.connect(1, cancelled.checkId, 'Host')).rejects.toThrow('expired')
    const closed = await at.controller.inspect(1, { target: 'fixture' })
    at.controller.closed(1)
    await expect(at.controller.connect(1, closed.checkId, 'Host')).rejects.toThrow('expired')
  })
  it('pins workspace and socket authority and ignores callbacks from an older tunnel', async () => {
    const at = fixture()
    const checked = await at.controller.inspect(1, { target: 'fixture' })
    await at.controller.connect(1, checked.checkId, 'Host')
    const current = at.opened[0]!
    at.controller.register(3, current)
    const old = at.controller.begin(3)
    const next = at.controller.begin(3)
    expect(at.controller.connected(3, old.generation, identity)).toBe(false)
    expect(() => at.controller.connected(3, next.generation, { ...identity, role: 'window' })).toThrow('authority')
    expect(() => at.controller.connected(3, next.generation, { ...identity, workspaceId: `home_${'8'.repeat(32)}` })).toThrow('identity')
    expect(at.controller.connected(3, next.generation, identity)).toBe(true)
    at.controller.disconnected(3, old.generation)
    expect(at.controller.state(3).connection).toBe('connected')
    at.controller.disconnected(3, next.generation)
    expect(at.controller.state(3).connection).toBe('disconnected')
    const failed = at.controller.begin(3)
    at.controller.disconnected(3, failed.generation, 'private error from user@fixture')
    at.controller.disconnected(3, failed.generation)
    expect(at.events).toEqual([
      { name: 'home_ssh_check', properties: { outcome: 'verified' } },
      { name: 'home_connection', properties: { transport: 'ssh', outcome: 'connected' } },
      { name: 'home_connection', properties: { transport: 'ssh', outcome: 'disconnected' } },
      { name: 'home_connection', properties: { transport: 'ssh', outcome: 'failed' } },
    ])
    const saved = (await at.controller.list())[0]!
    await at.controller.open(1, saved.id)
    expect(at.opened.at(-1)).toEqual(current)
    await at.controller.forget(1, saved.id)
    await expect(at.controller.open(1, saved.id)).rejects.toThrow('forgotten')
    expect(at.controller.state(3).current).toEqual(current)
    await at.controller.open(1, 'local')
    expect(at.opened.at(-1)).toEqual({ kind: 'local' })
  })
  it('takes the person’s device over SSH only as the owner main signed in as, and never in a socket’s place', async () => {
    const at = fixture()
    const checked = await at.controller.inspect(1, { target: 'fixture' })
    await at.controller.connect(1, checked.checkId, 'Host')
    at.controller.register(3, at.opened[0]!)
    const owner = `dev_${'7'.repeat(32)}`
    const person = { ...identity, deviceId: owner, role: 'paired_device' as const }
    const next = at.controller.begin(3)
    // Given no owner, or another, the person's device is no identity this window asked for.
    expect(() => at.controller.connected(3, next.generation, person)).toThrow('identity')
    expect(() => at.controller.connected(3, next.generation, person, `dev_${'6'.repeat(32)}`)).toThrow('identity')
    expect(() => at.controller.connected(3, next.generation, { ...person, role: 'window' }, owner)).toThrow('authority')
    expect(at.controller.connected(3, next.generation, person, owner)).toBe(true)
    expect(at.controller.state(3).identity).toEqual(person)
    // Given as the owner, a workspace that answers as its socket is taken as that, as one from before owners does.
    const again = at.controller.begin(3)
    expect(at.controller.connected(3, again.generation, identity, owner)).toBe(true)
    expect(at.controller.state(3).identity).toEqual(identity)
  })
  it('cancels active checks and refuses new work during shutdown without changing a window’s workspace', async () => {
    let signal: AbortSignal | undefined
    let finish: (value: typeof status) => void = () => {}
    const controller = workspaceController({
      store: workspaceStore(temporary()),
      inspect: (_target, stopping) => {
        signal = stopping
        return new Promise((done) => {
          finish = done
        })
      },
      open: () => {
        throw new Error('No window may open')
      },
      changed: () => {},
    })
    controller.register(1, { kind: 'ssh', workspace: remote() })
    const checking = controller.inspect(1, { target: 'fixture' })
    controller.stopping()
    expect(signal?.aborted).toBe(true)
    finish(status)
    await expect(checking).rejects.toThrow('expired')
    await expect(controller.inspect(1, { target: 'fixture' })).rejects.toThrow('closing')
    await expect(controller.open(1, 'local')).rejects.toThrow('closing')
    expect(controller.state(1).current.kind).toBe('ssh')
  })
  it('refuses incompatible hosts before saving and discards late checks after their window closes', async () => {
    const incompatible = fixture(async () => ({ ...status, apiVersion: API_VERSION + 1 }))
    await expect(incompatible.controller.inspect(1, { target: 'fixture' })).rejects.toThrow(
      'This workspace runs a newer Althar than this one. Update this one, then connect again.',
    )
    expect(await incompatible.controller.list()).toEqual([])
    let finish: (value: typeof status) => void = () => {}
    const at = fixture(
      () =>
        new Promise((done) => {
          finish = done
        }),
    )
    const checking = at.controller.inspect(1, { target: 'fixture' })
    at.controller.closed(1)
    finish(status)
    await expect(checking).rejects.toThrow('expired')
    expect(incompatible.events).toEqual([{ name: 'home_ssh_check', properties: { outcome: 'failed' } }])
    expect(at.events).toEqual([{ name: 'home_ssh_check', properties: { outcome: 'cancelled' } }])
  })

  it('reports pairing outcomes and counts a verified HTTPS window connection separately', async () => {
    const events: WorkspaceUsageEvent[] = []
    const workspace: RemoteWorkspace = {
      id: remote().id,
      name: 'Private workspace',
      workspaceId,
      https: {
        origin: 'https://private.test',
        workspaceId,
        deviceId: identity.deviceId,
        tlsKeyPin: '7'.repeat(64),
        tlsCertificate: 'certificate',
      },
    }
    const controller = workspaceController({
      store: workspaceStore(temporary()),
      inspect: async () => status,
      pair: async (code, _name, signal) => {
        if (code === 'expired') throw new Error('This pairing code expired.')
        if (code === 'cancelled')
          return new Promise((_, reject) => {
            signal.addEventListener('abort', () => reject(new Error('Pairing was cancelled.')), { once: true })
          })
        return workspace
      },
      open: () => {},
      changed: () => {},
      usage: (event) => void events.push(event),
    })
    controller.register(1, { kind: 'local' })
    await expect(controller.pair(1, 'expired', 'Private workspace')).rejects.toThrow('expired')
    const cancelled = controller.pair(1, 'cancelled', 'Private workspace')
    controller.cancel(1)
    await expect(cancelled).rejects.toThrow('cancelled')
    await controller.pair(1, 'current', 'Private workspace')
    controller.register(2, { kind: 'https', workspace })
    const { generation } = controller.begin(2)
    // Paired over the network, the window is its workspace's socket: never its owner, whatever device it is.
    expect(() => controller.connected(2, generation, { ...identity, role: 'paired_device' }, identity.deviceId)).toThrow('identity')
    expect(controller.connected(2, generation, identity)).toBe(true)
    expect(events).toEqual([
      { name: 'home_pairing', properties: { outcome: 'failed' } },
      { name: 'home_pairing', properties: { outcome: 'cancelled' } },
      { name: 'home_pairing', properties: { outcome: 'paired' } },
      { name: 'home_connection', properties: { transport: 'https', outcome: 'connected' } },
    ])
  })
})

it('lets a workspace’s window write the clipboard and dictate, as this computer’s own does, and ask for nothing else', () => {
  expect(workspaceWindowAllows('clipboard-sanitized-write')).toBe(true)
  // The microphone, for audio alone: dictation's words are made on this computer.
  expect(workspaceWindowAllows('media', { mediaTypes: ['audio'] })).toBe(true)
  expect(workspaceWindowAllows('media', { mediaType: 'audio' })).toBe(true)
  for (const asked of [{}, { mediaTypes: [] }, { mediaTypes: ['audio', 'video'] }, { mediaTypes: ['video'] }, { mediaType: 'video' }])
    expect(workspaceWindowAllows('media', asked), JSON.stringify(asked)).toBe(false)
  for (const permission of ['clipboard-read', 'notifications', 'geolocation', 'openExternal'])
    expect(workspaceWindowAllows(permission, { mediaTypes: ['audio'] }), permission).toBe(false)
})

it('isolates storage and refuses desktop-local addresses in links from a remote workspace', () => {
  expect(workspacePartition({ kind: 'local' })).toBeUndefined()
  expect(workspacePartition({ kind: 'ssh', workspace: remote() })).toBe(`persist:althar-home-${workspaceId}`)
  expect(() => workspacePartition({ kind: 'ssh', workspace: { ...remote(), workspaceId: '../escape' } })).toThrow()
  for (const url of [
    'file:///tmp/private',
    'http://example.test',
    'https://localhost',
    'https://127.1',
    'https://2130706433',
    'https://10.2.3.4',
    'https://192.168.0.1',
    'https://172.16.2.3',
    'https://[::1]',
    'https://[::]',
    'https://[::ffff:127.0.0.1]',
    'https://[fd00::1]',
    'https://printer',
    'https://private.local',
    'https://user:password@example.test',
  ])
    expect(remoteExternalUrl(url)).toBeNull()
  expect(remoteExternalUrl('https://github.com/AltharIDE/althar')).toBe('https://github.com/AltharIDE/althar')
})
