import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from 'vite-plus/test'

import { from } from '../../../native/scripts/package/olderFeeds'
import { feedsMissing, updaterLacks } from '../../../native/scripts/package/storeKnown'
import { FEEDS, nameBoth, ourName } from '../../scripts/feeds'
import { follow, orPatches } from '../../src/main/updates/channel'

/* Which version each Althar is told of, asked by electron-updater's own code as an installed app asks it, of releases made here. */

interface Info {
  readonly version: string
}
interface Provider {
  readonly getLatestVersion: () => Promise<Info>
  readonly resolveFiles: (info: Info) => ReadonlyArray<{ readonly url: URL }>
}
const updaterOf = createRequire(createRequire(join(import.meta.dirname, '../../package.json')).resolve('electron-updater/package.json'))
const { GitHubProvider } = updaterOf('./out/providers/GitHubProvider.js') as {
  readonly GitHubProvider: new (options: object, updater: object, runtime: object) => Provider
}

const SYSTEMS = [
  { platform: 'darwin', feed: 'latest-mac.yml', file: '-arm64-mac.zip' },
  { platform: 'win32', feed: 'latest.yml', file: '-x64-setup.exe' },
  { platform: 'linux', feed: 'latest-linux.yml', file: '.AppImage' },
] as const

const feedOf = (version: string, file: string) =>
  `version: ${version}\nfiles:\n  - url: Althar-${version}${file}\n    sha512: abc\n    size: 3\npath: Althar-${version}${file}\nsha512: abc\n`

/** A release's feeds by name. */
type Release = Readonly<Record<string, string>>

const electron = (version: string): Release => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-feeds-'))
  try {
    for (const { feed, file } of SYSTEMS) writeFileSync(join(folder, feed), feedOf(version, file))
    nameBoth(folder)
    return Object.fromEntries(
      FEEDS.flatMap((name) => [name, ourName(name)]).map((name) => [name, readFileSync(join(folder, name), 'utf8')]),
    )
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
}

const native = (version: string, last: string): Release =>
  Object.fromEntries(
    SYSTEMS.flatMap(({ feed, file }) => [
      [ourName(feed), feedOf(version, file)],
      [feed, from(`v${last}`, electron(last)[feed] ?? '')],
    ]),
  )

/** What an app is told of, and where it fetches it, while `tag` is the latest release. */
const told = async (tag: string, release: Release, platform: string, app: 'old' | 'new', current = '0.12.1') => {
  // As electron-updater starts.
  const updater = { allowPrerelease: false, fullChangelog: false, currentVersion: { raw: current }, channel: null, allowDowngrade: false }
  if (app === 'new') follow(updater)
  const releases = 'https://github.com/AltharIDE/althar/releases'
  const request = async ({ path }: { readonly path: string }) => {
    if (path.endsWith('.atom'))
      return `<feed><entry><title>${tag}</title><link href="${releases}/tag/${tag}"/><content>.</content></entry></feed>`
    if (path.endsWith('/releases/latest')) return JSON.stringify({ tag_name: tag })
    const feed = release[path.replace(`/AltharIDE/althar/releases/download/${tag}/`, '')]
    if (feed === undefined) throw new Error(`${path} isn't there.`)
    return feed
  }
  const provider = new GitHubProvider({ owner: 'AltharIDE', repo: 'althar' }, updater, { platform, executor: { request } })
  const info = await provider.getLatestVersion()
  return { version: info.version, url: provider.resolveFiles(info).map(({ url }) => url.href.replace(`${releases}/download/`, ''))[0] }
}

test.each(SYSTEMS)(
  'on $platform, an app older than 0.13 is told of the last Electron version by a native release, and a later one of the native',
  async ({ platform, file }) => {
    const tag = 'v0.14.0'
    const release = native('0.14.0', '0.13.2')
    expect(await told(tag, release, platform, 'old')).toEqual({ version: '0.13.2', url: `v0.13.2/Althar-0.13.2${file}` })
    expect(await told(tag, release, platform, 'new')).toEqual({ version: '0.14.0', url: `v0.14.0/Althar-0.14.0${file}` })
  },
)

test('0.12.1 and a 0.13.0 that reads only latest*.yml both go to the last Electron version first, and from it to the native app', async () => {
  const release = native('0.14.0', '0.13.2')
  for (const from of ['0.12.1', '0.13.0']) {
    const first = await told('v0.14.0', release, 'linux', 'old', from)
    expect(first).toEqual({ version: '0.13.2', url: 'v0.13.2/Althar-0.13.2.AppImage' })
    expect(await told('v0.14.0', release, 'linux', 'new', first.version)).toEqual({
      version: '0.14.0',
      url: 'v0.14.0/Althar-0.14.0.AppImage',
    })
  }
})

test('an Electron release tells every app of itself', async () => {
  for (const app of ['old', 'new'] as const)
    expect(await told('v0.13.0', electron('0.13.0'), 'linux', app)).toEqual({ version: '0.13.0', url: 'v0.13.0/Althar-0.13.0.AppImage' })
})

test('a computer the native app can’t open on hears of the last Electron version’s patches, and of nothing else', async () => {
  const updater = { channel: null as string | null, allowDowngrade: true }
  follow(updater)
  const asked: Array<string | null> = []
  const asks = (cant: boolean) =>
    orPatches(
      updater,
      () => {
        asked.push(updater.channel)
        expect(updater.allowDowngrade).toBe(false)
        return told('v0.15.1', native('0.15.1', '0.14.1'), 'linux', updater.channel === 'althar' ? 'new' : 'old', '0.14.0')
      },
      () => cant,
    )
  expect((await asks(false)).version).toBe('0.15.1')
  expect(await asks(true)).toEqual({ version: '0.14.1', url: 'v0.14.1/Althar-0.14.1.AppImage' })
  expect(asked).toEqual(['althar', 'althar', 'latest'])
  // The newest is asked for first again, after one that failed too.
  await expect(
    orPatches(
      updater,
      () => (updater.channel === 'althar' ? Promise.resolve() : Promise.reject(new Error('offline'))),
      () => true,
    ),
  ).rejects.toThrow('offline')
  expect(updater).toEqual({ channel: 'althar', allowDowngrade: false })
})

test('an app that reads our feed still takes nothing older than itself', () => {
  // electron-updater allows a downgrade as a channel is named.
  const updater = {
    allowDowngrade: false,
    set channel(_: string | null) {
      this.allowDowngrade = true
    },
  }
  follow(updater as { channel: string | null; allowDowngrade: boolean })
  expect(updater.allowDowngrade).toBe(false)
})

test('another release’s feed is carried whole but for where its files are, and only that release’s', () => {
  const feed = `${feedOf('0.13.2', '.AppImage')}minimumGlibc: '2.31'\n`
  expect(from('v0.13.2', feed)).toBe(feed.replaceAll(/: (Althar-)/g, ': ../v0.13.2/$1'))
  expect(() => from('v0.13.1', feed)).toThrow('another version')
  expect(() => from('v0.13.2', from('v0.13.2', feed))).toThrow('elsewhere')
  expect(() => from('v0.13.2', 'version: 0.13.2\n')).toThrow('names no file')
})

test('a native release waits for an Electron one that reads our feed', () => {
  const assets = (names: ReadonlyArray<string>) => ({ assets: names.map((name) => ({ name })) })
  expect(feedsMissing(assets(FEEDS))).toEqual(['althar-mac.yml', 'althar.yml', 'althar-linux.yml'])
  expect(updaterLacks(['updater.ts', 'updates.ts'])).toEqual(['channel.ts', 'runsHere.ts', 'trial.ts'])
  expect(updaterLacks(['channel.ts', 'runsHere.ts', 'trial.ts', 'updater.ts'])).toEqual([])
  expect(feedsMissing(assets([...FEEDS, 'althar-mac.yml', 'althar.yml', 'althar-linux.yml']))).toEqual([])
})
