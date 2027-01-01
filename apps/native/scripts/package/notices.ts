import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'

import {
  bundled,
  documents,
  installed,
  licencesOf,
  needed,
  NOTICES,
  type Notice,
  noticesIn,
  npmNotice,
  others,
  standard,
  text,
  wordsOf,
  written,
} from '../../../desktop/scripts/notices.ts'

/*
 * The licences of what the native Althar is made with, as each asks to go with it: `THIRD-PARTY-NOTICES.txt`, beside what a
 * package carries, gathered as it is staged (stage.ts) from what is in it: every crate linked into its programs for that
 * system, the vendored and patched ones too; every npm package beside it, and in its processes' bundles; and what comes
 * another way. The packages, what is common to both apps and the file itself are as Electron's app says them
 * (apps/desktop/scripts/notices.ts), with the licences that may ship; the crates, and what only this one has, are said here.
 * About Althar opens it.
 *
 *   bun run notices:check   (in apps/native)               every crate of the lock and every npm package the desktop app
 *                                                          installs has a licence that is allowed; it reads the lock
 *                                                          and `notices/crates.json`, and builds nothing
 *   bun run notices                                        writes `notices/crates.json` again, once the lock has changed
 *
 * It fails on a licence that isn't in `ALLOWED`, and on one with none. Whoever adds what fails reads its licence, and adds
 * it to the list, says it by name in `OWN`, or leaves it out.
 */

const here = import.meta.dirname
const native = resolve(here, '../..')
const root = resolve(native, '../..')
const ledger = join(here, 'notices/crates.json')

/* ---- The crates ---- */

interface Crate {
  readonly id: string
  readonly name: string
  readonly version: string
  readonly license: string | null
  readonly authors: readonly string[]
  readonly repository: string | null
  readonly source: string | null
  readonly manifest_path: string
  readonly targets: ReadonlyArray<{ readonly kind: readonly string[] }>
}

interface Metadata {
  readonly packages: readonly Crate[]
  readonly workspace_members: readonly string[]
  readonly resolve: {
    readonly nodes: ReadonlyArray<{
      readonly id: string
      readonly deps: ReadonlyArray<{ readonly pkg: string; readonly dep_kinds: ReadonlyArray<{ readonly kind: string | null }> }>
    }>
  }
}

/** The programs a package has, whose crates are in it, by the workspace each is built in: the runtime in Rust's is the repository's. */
const PROGRAMS: Readonly<Record<string, readonly string[]>> = {
  [native]: ['althar-native', 'althar-web-helper'],
  [root]: ['althar-runtime'],
}

const metadata = (workspace: string, ...args: string[]) =>
  JSON.parse(
    execFileSync('cargo', ['metadata', '--locked', '--format-version', '1', ...args], {
      cwd: workspace,
      encoding: 'utf8',
      maxBuffer: 1 << 28,
      stdio: ['ignore', 'pipe', 'inherit'],
    }),
  ) as Metadata

/** What Cargo calls the system a package is for. */
export const tripleOf = (platform: string, arch: string) => {
  const cpu = arch === 'arm64' ? 'aarch64' : 'x86_64'
  if (platform === 'darwin') return `${cpu}-apple-darwin`
  return platform === 'win32' ? `${cpu}-pc-windows-msvc` : `${cpu}-unknown-linux-gnu`
}

const ours = (crate: Crate) => crate.name.startsWith('althar-')
/** Where a crate's source is: as published, or, for one kept in `vendor`, as Althar changed it, which its licence asks to be said. */
const sourceOf = (crate: Crate) =>
  crate.source === null
    ? `https://github.com/AltharIDE/althar/tree/main/apps/native/vendor/${crate.name}, changed by Althar as the patches beside it say`
    : `https://crates.io/crates/${crate.name}/${crate.version}`

/** The crates linked into a workspace's programs for a system: what they build with, and what only makes code, isn't in them. */
const linked = (triple: string, workspace: string) => {
  const { packages, workspace_members: members, resolve: resolved } = metadata(workspace, '--filter-platform', triple)
  const programs = PROGRAMS[workspace] ?? []
  const crates = new Map(packages.map((crate) => [crate.id, crate]))
  const needs = new Map(resolved.nodes.map((node) => [node.id, node.deps]))
  const found = new Set<string>()
  const next = members.filter((id) => programs.includes(crates.get(id)?.name ?? ''))
  if (next.length !== programs.length) throw new Error(`The workspace lacks one of ${programs.join(', ')}`)
  for (let id = next.pop(); id !== undefined; id = next.pop()) {
    if (found.has(id)) continue
    found.add(id)
    for (const { pkg, dep_kinds: kinds } of needs.get(id) ?? [])
      if (kinds.some(({ kind }) => kind === null) && !crates.get(pkg)?.targets.some(({ kind }) => kind.includes('proc-macro')))
        next.push(pkg)
  }
  return [...found].map((id) => crates.get(id)!).filter((crate) => !ours(crate))
}

/** An author as a manifest writes one, `Name <mail> (site)`, by name alone. */
const nameOf = (author: string) => author.split(/[<(]/, 1)[0]!.trim()

const STANDARD_LIBRARY: Notice = {
  name: 'Rust’s standard library',
  version: '',
  license: 'Apache-2.0',
  text: text('Apache-2.0'),
  source: 'https://github.com/rust-lang/rust',
}

/** Crates' notices, one that several programs have, once. */
const noticesOf = (all: readonly Crate[]): readonly Notice[] =>
  [...new Map(all.map((crate) => [`${crate.name} ${crate.version}`, crate])).values()].map((crate) => {
    const licences = licencesOf(crate.license ?? '')
    if (licences === undefined)
      throw new Error(`The crate ${crate.name} ${crate.version} is licensed ${crate.license ?? 'under nothing it says'}`)
    const folder = dirname(crate.manifest_path)
    const authors = crate.authors.map(nameOf).join(', ')
    // Offered under Apache-2.0 too, one with no file goes by that, whose words name nobody.
    const without = noticesIn(folder).length === 0 && /Apache-2\.0/.test(crate.license ?? '') && licences.length === 1
    const by = without ? ['Apache-2.0'] : licences
    return {
      name: crate.name,
      version: crate.version,
      license: by.join(' AND '),
      text: wordsOf(folder, crate.name, by, authors || `the ${crate.name} authors`),
      ...(by.includes('MPL-2.0') || crate.source === null ? { source: sourceOf(crate) } : {}),
    }
  })
/** The crates in a package's programs for a system, with the runtime in Rust's where it carries it. */
export const crateNotices = (triple: string, runtime = false): readonly Notice[] =>
  noticesOf([...linked(triple, native), ...(runtime ? linked(triple, root) : [])])

/** Those in the runtime in Rust alone, as a workspace's own release has it (apps/host/scripts/runtimeRelease.ts). */
export const runtimeNotices = (triple: string): readonly Notice[] => [...noticesOf(linked(triple, root)), STANDARD_LIBRARY]

/* ---- What comes another way ---- */

const fonts = join(native, 'crates/kit/assets/fonts')

/** In every native package, and in no lock, beside what Electron's has too (`others`): each with what it is. */
const nativeOthers = (): readonly Notice[] => [
  { name: 'Inter (font)', version: '', license: 'OFL-1.1', text: readFileSync(join(fonts, 'inter-variable-OFL.txt'), 'utf8') },
  {
    name: 'JetBrains Mono (font)',
    version: '',
    license: 'OFL-1.1',
    text: readFileSync(join(fonts, 'jetbrains-mono-variable-OFL.txt'), 'utf8'),
  },
  { name: 'Iconoir (icons)', version: '', license: 'MIT', text: standard('MIT', 'Luca Burgio')! },
  {
    name: 'ICU’s lists of Thai, Lao, Khmer and Burmese words',
    version: '',
    license: 'Unicode-3.0 AND BSD-3-Clause',
    text: text('icu'),
    source: 'https://github.com/unicode-org/icu',
  },
  STANDARD_LIBRARY,
  {
    name: 'The Chromium Embedded Framework, and Chromium (fetched the first time a page opens)',
    version: '',
    license: 'BSD-3-Clause, and those of what Chromium is made with',
    text: 'Its licence and Chromium’s credits are kept beside it: LICENSE.txt and CREDITS.html.\n',
    source: 'https://bitbucket.org/chromiumembedded/cef',
  },
]

/* ---- The file ---- */

/** Writes the notices of a package beside what it carries: `resources` as staged, its bundles' maps in `dist`. */
export const writeNotices = (resources: string, dist: readonly string[], platform: string, arch: string, runtime = false) => {
  const npm = [...new Set([...installed(resources), ...bundled(dist)])].map(npmNotice)
  const crates = crateNotices(tripleOf(platform, arch), runtime)
  writeFileSync(
    join(resources, NOTICES),
    written([...crates, ...npm, documents(join(resources, 'viewer/assets')), ...others(), ...nativeOthers()]),
  )
  return { crates: crates.length, npm: npm.length }
}

/* ---- The check, which builds nothing ---- */

/** The crates of the lock that aren't Althar's own, by name and version. */
const locked = () =>
  [...readFileSync(join(native, 'Cargo.lock'), 'utf8').matchAll(/\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"/g)]
    .map(([, name, version]) => `${name} ${version}`)
    .filter((crate) => !crate.startsWith('althar-'))

/** What is wrong with the licences of what the lock and the desktop app's packages name; nothing where all are allowed. */
export const wrongs = (): readonly string[] => {
  const known = JSON.parse(readFileSync(ledger, 'utf8')) as Record<string, string>
  const crates = locked()
  const wrong = crates.flatMap((crate) => {
    const license = known[crate]
    if (license === undefined) return [`the crate ${crate} isn't in notices/crates.json: run bun run notices in apps/native`]
    return licencesOf(license) === undefined ? [`the crate ${crate} is licensed ${license || 'under nothing it says'}`] : []
  })
  for (const gone of Object.keys(known).filter((crate) => !crates.includes(crate)))
    wrong.push(`the crate ${gone} is in notices/crates.json and no longer in the lock: run bun run notices in apps/native`)
  for (const folder of needed()) {
    try {
      npmNotice(folder)
    } catch (error) {
      wrong.push(error instanceof Error ? error.message : String(error))
    }
  }
  return wrong
}

const update = () => {
  const crates = metadata(native)
    .packages.filter((crate) => !ours(crate))
    .map((crate) => [`${crate.name} ${crate.version}`, crate.license ?? ''] as const)
  writeFileSync(ledger, `${JSON.stringify(Object.fromEntries(crates.sort(([a], [b]) => (a < b ? -1 : 1))), null, 2)}\n`)
}

if (import.meta.main) {
  if (process.argv.includes('--update')) update()
  const wrong = wrongs()
  for (const one of wrong) process.stderr.write(`notices: ${one}\n`)
  if (wrong.length > 0) process.exit(1)
  process.stdout.write(
    `notices: ${locked().length} crates and ${needed().length} npm packages, each under a licence that may ship (${relative(root, ledger)})\n`,
  )
}
