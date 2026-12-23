import { execFileSync } from 'node:child_process'
import { readdirSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

/*
 * Whether a person can go back from this native release to the Electron app: only to one whose store has every migration this one's
 * has, as an older app opens no window on a newer store (docs/plans/native/shell.md, "Going back"). Packaging a release asks it
 * first and refuses without it (package.ts); a check's package doesn't. Asked by itself, before anyone approves a release:
 *
 *   node scripts/package/storeKnown.ts
 *
 * `gh` says what is released, with the token it has (GH_TOKEN).
 */

const MIGRATIONS = 'packages/persistence-sqlite/src/migrations'
const REPOSITORY = process.env.GITHUB_REPOSITORY ?? 'altharide/althar'

/**
 * The first native release's version, once it is out: Electron's last is the newest before it, whatever comes after. Null until then,
 * when every release is Electron's.
 */
const FIRST_NATIVE: string | null = null

interface Release {
  readonly tag_name: string
  readonly draft: boolean
  readonly prerelease: boolean
}

const numbersOf = (version: string) => version.replace(/^v/, '').split('.').map(Number)

/** Below, by version: 0.9.0 before 0.12.0. */
export const older = (one: string, other: string): boolean => {
  const [a, b] = [numbersOf(one), numbersOf(other)]
  const at = [0, 1, 2].find((part) => (a[part] ?? 0) !== (b[part] ?? 0))
  return at !== undefined && (a[at] ?? 0) < (b[at] ?? 0)
}

/** The newest Electron release people have: the app's, published, and before the first native one. */
export const lastElectron = (releases: ReadonlyArray<Release>, firstNative: string | null): string | undefined =>
  releases
    .filter(({ tag_name, draft, prerelease }) => /^v\d+\.\d+\.\d+$/.test(tag_name) && !draft && !prerelease)
    .map(({ tag_name }) => tag_name)
    .filter((tag) => firstNative === null || older(tag, firstNative))
    .toSorted((a, b) => (older(a, b) ? 1 : -1))[0]

const isMigration = (name: string) => /^\d{4}_.*\.ts$/.test(name)

/** The migrations of ours that a release's store hasn't, by name. */
export const unknownTo = (theirs: ReadonlyArray<string>, ours: ReadonlyArray<string>): ReadonlyArray<string> =>
  ours.filter((name) => isMigration(name) && !theirs.includes(name))

const github = (path: string): unknown =>
  JSON.parse(execFileSync('gh', ['api', `repos/${REPOSITORY}/${path}`], { encoding: 'utf8', maxBuffer: 1 << 28 }))

/** Fails, saying what to do, where the last Electron release would refuse this one's store. */
export const assertStoreKnown = (): void => {
  const last = lastElectron(github('releases?per_page=100') as ReadonlyArray<Release>, FIRST_NATIVE)
  if (last === undefined) throw new Error('No Electron release was found on GitHub, so nobody can say that one opens this store.')
  const theirs = (github(`contents/${MIGRATIONS}?ref=${last}`) as ReadonlyArray<{ readonly name: string }>).map(({ name }) => name)
  if (!theirs.some(isMigration)) throw new Error(`${last} has no migrations at ${MIGRATIONS}: say here where it keeps them.`)
  const missing = unknownTo(theirs, readdirSync(join(import.meta.dirname, '../../../..', MIGRATIONS)))
  if (missing.length > 0)
    throw new Error(
      `A native release can't be cut: ${last}, the last Electron release, lacks ${missing.length} of its store's migrations ` +
        `(${missing.map((name) => name.replace(/\.ts$/, '')).join(', ')}). A person who went back to it would find no window. ` +
        'Release an Electron version that has them first, then cut this one.',
    )
  process.stdout.write(`${last}, the last Electron release, has every migration of this store: a person can go back to it.\n`)
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) assertStoreKnown()
