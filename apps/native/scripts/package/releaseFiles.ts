import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join } from 'node:path'

import { macBuild } from '../../../desktop/scripts/archs.ts'
import { mismatches } from '../../../desktop/scripts/feed.ts'
import { FEEDS, ourName } from '../../../desktop/scripts/feeds.ts'

/*
 * The files a native release carries: the ones an Electron release does, by the same names, as the person's updater, the site's
 * Download and the Homebrew tap look for them; its feeds as every app from 0.13 on reads them, `althar*.yml`; and each build's symbols,
 * which name its crashes (symbols.ts). What an older app reads, `latest*.yml`, is added to the draft after (olderFeeds.ts).
 *
 *   node scripts/package/releaseFiles.ts [--arch=arm64,x64]   # after packaging: this system's, gathered in out/release and checked
 *   node scripts/package/releaseFiles.ts --all <folder>       # every system's, together, as the draft release is given them
 *
 * Checked: every file is there and nothing else is; each feed's digests and sizes are the files' beside it; and electron-updater,
 * which people on the Electron app update by, reads this feed and picks the right file out of it, with the map it tells the
 * difference by. The second reads no feed with it, as nothing is installed where the draft is made.
 */

const native = join(import.meta.dirname, '..', '..')
const desktop = join(native, '..', 'desktop')
const { productName, version } = JSON.parse(readFileSync(join(desktop, 'package.json'), 'utf8')) as {
  readonly productName: string
  readonly version: string
}

/** A build's symbols as the release has them: no name of theirs ends as an installer's, which the site picks by. */
const symbolsOf = (platform: string, arch: string) => `${productName}-${version}-${platform}-${arch}-symbols.tar.gz`

interface Feed {
  readonly name: string
  /** The packages it names. */
  readonly packages: ReadonlyArray<string>
}
interface Files {
  readonly feed: Feed
  readonly names: ReadonlyArray<string>
}

/** What a system's part of the release holds. */
export const filesFor = (platform: string, arches: ReadonlyArray<string>): Files => {
  const symbols = arches.map((arch) => symbolsOf(platform, arch))
  if (platform === 'darwin') {
    const packages = arches.flatMap((arch) => {
      const { dmg, zip } = macBuild(productName, version, arch)
      return [zip, dmg]
    })
    const feed = { name: ourName('latest-mac.yml'), packages }
    return { feed, names: [...packages, ...packages.map((name) => `${name}.blockmap`), feed.name, ...symbols] }
  }
  if (platform === 'win32') {
    const setup = `${productName}-${version}-x64-setup.exe`
    const feed = { name: ourName('latest.yml'), packages: [setup] }
    return { feed, names: [setup, `${setup}.blockmap`, feed.name, ...symbols] }
  }
  const packages = [`${productName}-${version}.AppImage`, `althar_${version}_amd64.deb`, `althar-${version}.x86_64.rpm`]
  const feed = { name: ourName('latest-linux.yml'), packages }
  return { feed, names: [...packages, feed.name, ...symbols] }
}

/** Every system's, as the draft has them. */
export const EVERY = [filesFor('darwin', ['arm64', 'x64']), filesFor('win32', ['x64']), filesFor('linux', ['x64'])] as const

/** What is wrong with a folder of a release's files; empty where nothing is. */
export const wrongIn = (folder: string, parts: ReadonlyArray<Files>): ReadonlyArray<string> => {
  const there = readdirSync(folder)
  const wanted = parts.flatMap(({ names }) => names)
  const missing = wanted.filter((name) => !there.includes(name))
  return [
    ...missing.map((name) => `${name} is missing.`),
    ...there.filter((name) => !wanted.includes(name)).map((name) => `${name} is no file of a release.`),
    ...parts
      .filter(({ feed }) => !missing.includes(feed.name))
      .flatMap(({ feed }) => {
        const text = readFileSync(join(folder, feed.name), 'utf8')
        const other = text.startsWith(`version: ${version}\n`) ? [] : [`${feed.name} isn't for ${version}.`]
        return [...other, ...mismatches(text, folder, feed.packages)]
      }),
  ]
}

interface Info {
  readonly url: string
  readonly blockMapSize?: number
}
interface Resolved {
  readonly url: URL
  readonly info: Info
}

/** The file electron-updater takes from a feed, by its own code, for a system and a processor; what it tells the difference by there. */
export const updaterTakes = (feed: string, platform: string, arch: string): { readonly file: string; readonly embedded: boolean } => {
  const updater = createRequire(createRequire(join(desktop, 'package.json')).resolve('electron-updater/package.json'))
  const { parseUpdateInfo, resolveFiles, findFile } = updater('./out/providers/Provider.js') as {
    readonly parseUpdateInfo: (text: string, channel: string, url: URL) => unknown
    readonly resolveFiles: (info: unknown, base: URL) => ReadonlyArray<Resolved>
    readonly findFile: (files: ReadonlyArray<Resolved>, extension: string, not?: ReadonlyArray<string>) => Resolved | null | undefined
  }
  const { MacUpdater } = updater('./out/MacUpdater.js') as {
    readonly MacUpdater: {
      readonly filterFilesForArch: (files: ReadonlyArray<Resolved>, isArm64Mac: boolean) => ReadonlyArray<Resolved>
    }
  }
  const base = new URL(`https://github.com/AltharIDE/althar/releases/download/v${version}/`)
  const files = resolveFiles(parseUpdateInfo(feed, 'latest', base), base)
  // As MacUpdater, NsisUpdater and AppImageUpdater each ask in their doDownloadUpdate.
  const taken =
    platform === 'darwin'
      ? findFile(MacUpdater.filterFilesForArch(files, arch === 'arm64'), 'zip', ['pkg', 'dmg'])
      : platform === 'win32'
        ? findFile(files, 'exe')
        : findFile(files, 'AppImage', ['rpm', 'deb', 'pacman'])
  if (taken === null || taken === undefined) throw new Error(`electron-updater takes nothing from the feed for ${platform} ${arch}.`)
  return { file: decodeURIComponent(taken.url.pathname.split('/').at(-1) ?? ''), embedded: (taken.info.blockMapSize ?? 0) > 0 }
}

/** Fails unless the Electron app's updater would take this very package, and only what of it is new. */
const assertUpdatable = (folder: string, platform: string, arches: ReadonlyArray<string>, { feed }: Files) => {
  const text = readFileSync(join(folder, feed.name), 'utf8')
  for (const arch of arches) {
    const { file, embedded } = updaterTakes(text, platform, arch)
    const wanted =
      platform === 'darwin' ? macBuild(productName, version, arch).zip : feed.packages.find((name) => /\.(exe|AppImage)$/.test(name))
    if (file !== wanted) throw new Error(`On ${platform} ${arch}, electron-updater takes ${file} from ${feed.name}, not ${wanted}.`)
    if (!embedded && !existsSync(join(folder, `${file}.blockmap`))) throw new Error(`${file} has no map to tell an update's difference by.`)
    process.stdout.write(`On ${platform} ${arch}, electron-updater takes ${file}.\n`)
  }
}

const refuse = (folder: string, wrong: ReadonlyArray<string>) => {
  if (wrong.length > 0) throw new Error(`${folder} isn't a release:\n${wrong.join('\n')}`)
}

/** Gathers what this system's packages left, in a folder of its own, which is what the job hands on. */
const gather = (arches: ReadonlyArray<string>) => {
  const { platform } = process
  const [dist, folder] = [join(native, 'out', 'dist'), join(native, 'out', 'release')]
  rmSync(folder, { recursive: true, force: true })
  mkdirSync(folder, { recursive: true })
  for (const arch of arches) {
    const build = `${productName}-${version}-${platform}-${arch}`
    const kept = join(native, 'out', 'symbols')
    const held = readdirSync(kept).filter((name) => name === build || name.startsWith(`${build}.`))
    if (held.length !== 1) throw new Error(`${kept} holds ${held.length} builds' symbols for ${arch}, not one.`)
    // The runtime in Rust's beside them, where the package carries it (runtimes.ts).
    held.push(...readdirSync(kept).filter((name) => name === `${build}-runtime` || name.startsWith(`${build}-runtime.`)))
    // By a relative name: Windows' tar takes a drive's letter for another computer.
    execFileSync('tar', ['-czf', `../release/${symbolsOf(platform, arch)}`, ...held], { cwd: kept, stdio: 'inherit' })
  }
  const files = filesFor(platform, arches)
  for (const name of files.names)
    if (!name.endsWith('-symbols.tar.gz') && existsSync(join(dist, name))) copyFileSync(join(dist, name), join(folder, name))
  // electron-builder writes the feed by the name older updaters read it by.
  const written = FEEDS.find((name) => ourName(name) === files.feed.name)
  if (written !== undefined && existsSync(join(dist, written))) copyFileSync(join(dist, written), join(folder, files.feed.name))
  refuse(folder, wrongIn(folder, [files]))
  assertUpdatable(folder, platform, arches, files)
  for (const name of files.names) process.stdout.write(`${join(folder, name)}\n`)
}

if (import.meta.main) {
  const [first, all] = process.argv.slice(2)
  if (first === '--all') {
    if (all === undefined) throw new Error('Say the folder that holds every system’s files.')
    refuse(all, wrongIn(all, EVERY))
    process.stdout.write(`Every file of ${productName} ${version} is there, for each system, and its feeds say so.\n`)
  } else gather((first?.startsWith('--arch=') === true ? first.slice('--arch='.length) : process.arch).split(','))
}
