import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { FEEDS, ourName } from '../../../desktop/scripts/feeds.ts'

/*
 * Whether the last Electron release is one a person can go to this native release from, and back to. To, by an updater that reads
 * our feed, leaves alone what this computer is too old for, and tries the app before it puts it in place. Back, only to one whose store has every migration this one's
 * has, as an older app opens no window on a newer store (docs/plans/native/shell.md, "Going back"). Packaging a release asks it
 * first and refuses without it (package.ts); a check's package doesn't. Asked by itself, before anyone approves a release:
 *
 *   node scripts/package/storeKnown.ts      # fails where native can't go out
 *   node scripts/package/storeKnown.ts --ships   # whether this version is a native release at all: true or false
 *
 * `gh` says what is released, with the token it has (GH_TOKEN).
 */

const MIGRATIONS = 'packages/persistence-sqlite/src/migrations'
const REPOSITORY = process.env.GITHUB_REPOSITORY ?? 'altharide/althar'

/**
 * The first version that goes out as the native app, in apps/native/release.json: the one switch between the two. From that version
 * on release.yml packages this app, and before it, as while it is null, Electron's; Electron's last release is the newest before it.
 */
export const { firstNative: FIRST_NATIVE } = JSON.parse(readFileSync(join(import.meta.dirname, '../../release.json'), 'utf8')) as {
  readonly firstNative: string | null
}
if (FIRST_NATIVE !== null && !/^\d+\.\d+\.\d+$/.test(FIRST_NATIVE))
  throw new Error(`release.json's firstNative is a version, such as 1.2.3, or null: not ${FIRST_NATIVE}.`)

interface Asset {
  readonly name: string
  readonly id: number
}
interface Release {
  readonly tag_name: string
  readonly draft: boolean
  readonly prerelease: boolean
  readonly assets?: ReadonlyArray<Asset>
}

const numbersOf = (version: string) => version.replace(/^v/, '').split('.').map(Number)

/** Below, by version: 0.9.0 before 0.12.0. */
export const older = (one: string, other: string): boolean => {
  const [a, b] = [numbersOf(one), numbersOf(other)]
  const at = [0, 1, 2].find((part) => (a[part] ?? 0) !== (b[part] ?? 0))
  return at !== undefined && (a[at] ?? 0) < (b[at] ?? 0)
}

/** Whether a version goes out as the native app. */
export const shipsNative = (version: string, firstNative: string | null): boolean => firstNative !== null && !older(version, firstNative)

/** Whether a release is the native app's, by what only it carries: its symbols. release.json alone can't say once the switch is taken back. */
const isNative = ({ assets = [] }: Release) => assets.some(({ name }) => name.endsWith('-symbols.tar.gz'))

/** The newest Electron release people have: the app's, published, and before the first native one. */
export const lastElectron = (releases: ReadonlyArray<Release>, firstNative: string | null): string | undefined =>
  releases
    .filter((release) => /^v\d+\.\d+\.\d+$/.test(release.tag_name) && !release.draft && !release.prerelease && !isNative(release))
    .map(({ tag_name }) => tag_name)
    .filter((tag) => firstNative === null || older(tag, firstNative))
    .toSorted((a, b) => (older(a, b) ? 1 : -1))[0]

const isMigration = (name: string) => /^\d{4}_.*\.ts$/.test(name)

/** The migrations of ours that a release's store hasn't, by name. */
export const unknownTo = (theirs: ReadonlyArray<string>, ours: ReadonlyArray<string>): ReadonlyArray<string> =>
  ours.filter((name) => isMigration(name) && !theirs.includes(name))

const github = (path: string): unknown =>
  JSON.parse(execFileSync('gh', ['api', `repos/${REPOSITORY}/${path}`], { encoding: 'utf8', maxBuffer: 1 << 28 }))

/** The last Electron release, as GitHub has it. */
export const lastElectronOut = (): Release => {
  const releases = github('releases?per_page=100') as ReadonlyArray<Release>
  const tag = lastElectron(releases, FIRST_NATIVE)
  const last = releases.find(({ tag_name }) => tag_name === tag)
  if (last === undefined) throw new Error('No Electron release was found on GitHub.')
  return last
}

/** What a file of a release says. */
export const assetOf = ({ tag_name, assets = [] }: Release, name: string): string => {
  const id = assets.find((asset) => asset.name === name)?.id
  if (id === undefined) throw new Error(`${tag_name} has no ${name}.`)
  const asked = ['api', `repos/${REPOSITORY}/releases/assets/${id}`, '-H', 'Accept: application/octet-stream']
  return execFileSync('gh', asked, { encoding: 'utf8' })
}

/** Our feeds that a release lacks: its app then reads `latest*.yml` alone, and would never hear of a native version. */
export const feedsMissing = ({ assets = [] }: { readonly assets?: ReadonlyArray<Pick<Asset, 'name'>> }): ReadonlyArray<string> =>
  FEEDS.map(ourName).filter((name) => !assets.some((asset) => asset.name === name))

/** What of the Electron app's updater a native release leans on, in apps/desktop/src/main/updates. */
const LEANS_ON = ['channel.ts', 'runsHere.ts', 'trial.ts']

/** Those a release's updater is without, by the names of its files. */
export const updaterLacks = (theirs: ReadonlyArray<string>): ReadonlyArray<string> => LEANS_ON.filter((name) => !theirs.includes(name))

/** Fails, saying what to do, where the last Electron release would refuse this one's store, or can't be left for it; that release's version. */
export const assertStoreKnown = (): string => {
  const release = lastElectronOut()
  const last = release.tag_name
  const theirs = (github(`contents/${MIGRATIONS}?ref=${last}`) as ReadonlyArray<{ readonly name: string }>).map(({ name }) => name)
  if (!theirs.some(isMigration)) throw new Error(`${last} has no migrations at ${MIGRATIONS}: say here where it keeps them.`)
  const missing = unknownTo(theirs, readdirSync(join(import.meta.dirname, '../../../..', MIGRATIONS)))
  if (missing.length > 0)
    throw new Error(
      `A native release can't be cut: ${last}, the last Electron release, lacks ${missing.length} of its store's migrations ` +
        `(${missing.map((name) => name.replace(/\.ts$/, '')).join(', ')}). A person who went back to it would find no window. ` +
        'Release an Electron version that has them first, then cut this one.',
    )
  const updates = 'apps/desktop/src/main/updates'
  const lacks = updaterLacks(
    (github(`contents/${updates}?ref=${last}`) as ReadonlyArray<{ readonly name: string }>).map(({ name }) => name),
  )
  if (lacks.length > 0)
    throw new Error(
      `A native release can't be cut: the updater of ${last}, the last Electron release, lacks ${lacks.join(', ')} (${updates}), so it ` +
        'could put an app in place that can’t open. Release an Electron version that has them first.',
    )
  const unread = feedsMissing(release)
  if (unread.length > 0)
    throw new Error(
      `A native release can't be cut: ${last}, the last Electron release, has no ${unread.join(', ')}, so the people on it would never ` +
        'be told of this one (apps/desktop/src/main/updates/channel.ts). Release an Electron version that reads them first.',
    )
  process.stdout.write(
    `${last}, the last Electron release, has every migration of this store: a person can go back to it. It reads the feed this one is told of by.\n`,
  )
  return last.replace(/^v/, '')
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.includes('--ships')) {
    const own = readFileSync(join(import.meta.dirname, '../../../desktop/package.json'), 'utf8')
    process.stdout.write(`${shipsNative((JSON.parse(own) as { readonly version: string }).version, FIRST_NATIVE)}\n`)
  } else assertStoreKnown()
}
