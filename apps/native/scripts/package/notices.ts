import { execFileSync } from 'node:child_process'
import { existsSync, globSync, readFileSync, readdirSync, realpathSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, relative, resolve } from 'node:path'

/*
 * The licences of what Althar is made with, as each asks to go with it: `THIRD-PARTY-NOTICES.txt`, beside what a packaged native
 * app carries, gathered as it is staged (stage.ts) from what is in it: every crate linked into its programs for that
 * system, the vendored and patched ones too; every npm package beside it, and in its processes' bundles; and what comes
 * another way (`OTHERS`): the fonts, the icons, the marks, the grammars, Node, the speech engine, and what is fetched on first
 * use. About Althar opens it.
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
const texts = join(here, 'notices/texts')
const ledger = join(here, 'notices/crates.json')

export const NOTICES = 'THIRD-PARTY-NOTICES.txt'

/**
 * The licences that may ship in Althar with their notice alone, the ones chosen first where a package offers several. MPL-2.0 is
 * for what is used as it was published: it asks where its source is, which its entry says.
 */
const ALLOWED = [
  'MIT',
  'Apache-2.0',
  'BSD-3-Clause',
  'BSD-2-Clause',
  'ISC',
  'Zlib',
  'MIT-0',
  '0BSD',
  'Unlicense',
  'CC0-1.0',
  'BSL-1.0',
  'BlueOak-1.0.0',
  'Python-2.0',
  'Unicode-3.0',
  'bzip2-1.0.6',
  'NCSA',
  'CDLA-Permissive-2.0',
  'OFL-1.1',
  'MPL-2.0',
]

/** One of the things Althar is made with: its notice, and where its source is, which some licences ask for. */
export interface Notice {
  readonly name: string
  readonly version: string
  readonly license: string
  readonly text: string
  readonly source?: string
}

const text = (name: string) => readFileSync(join(texts, `${name}.txt`), 'utf8')

const MIT = `Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
`

/** The licence's own words, for one whose package leaves them out; `whose` is who its notice names. */
const standard = (license: string, whose: string): string | undefined => {
  if (license === 'MIT') return `Copyright (c) ${whose}\n\n${MIT}`
  return ['Apache-2.0', 'MPL-2.0'].includes(license) ? text(license) : undefined
}

/**
 * The licences to go by of an SPDX expression, of which every one holds: of those it offers, the first allowed. None where it
 * offers none that is allowed.
 */
export const licencesOf = (expression: string): readonly string[] | undefined => {
  const words = expression.replaceAll(/\s*\/\s*/g, ' OR ').match(/\(|\)|[^\s()]+/g) ?? []
  let at = 0
  const one = (): readonly string[] | undefined => {
    if (words[at] === '(') {
      at += 1
      const inside = either()
      at += 1
      return inside
    }
    const id = words[at++]
    // An exception takes nothing back: what the licence asks is enough.
    if (words[at] === 'WITH') at += 2
    return id !== undefined && ALLOWED.includes(id) ? [id] : undefined
  }
  const both = (): readonly string[] | undefined => {
    let all = one()
    while (words[at] === 'AND') {
      at += 1
      const next = one()
      all = all && next && [...new Set([...all, ...next])]
    }
    return all
  }
  const either = (): readonly string[] | undefined => {
    const offered = [both()]
    while (words[at] === 'OR') {
      at += 1
      offered.push(both())
    }
    const rank = (ids: readonly string[]) => Math.max(...ids.map((id) => ALLOWED.indexOf(id)))
    return offered.filter((ids) => ids !== undefined).sort((a, b) => rank(a) - rank(b))[0]
  }
  const found = either()
  return at === words.length && words.length > 0 ? found : undefined
}

/** How a licence's file is named where a package has one for each it offers. */
const NAMED: Record<string, RegExp> = {
  MIT: /mit/i,
  'Apache-2.0': /apache/i,
  'BSD-3-Clause': /bsd/i,
  'BSD-2-Clause': /bsd/i,
  Zlib: /zlib/i,
  'BSL-1.0': /boost|bsl/i,
  Unlicense: /unlicen[cs]e/i,
  ISC: /isc/i,
  '0BSD': /0bsd/i,
  'Unicode-3.0': /unicode/i,
}

const noticesIn = (folder: string) =>
  readdirSync(folder, { withFileTypes: true })
    .filter(
      (one) => one.isFile() && /^(?:licen[cs]e|copying|notice|unlicen[cs]e|copyright)/i.test(one.name) && !/\.(?:rs|js|ts)$/.test(one.name),
    )
    .map((one) => one.name)
    .sort()

/**
 * The words that go with a package: its files for the licences gone by, all of them where they aren't told apart by name, and what
 * it says of itself beside them (`NOTICE`, `COPYRIGHT`); or the licences' own words.
 */
const wordsOf = (folder: string, name: string, licences: readonly string[], whose: string) => {
  const files = noticesIn(folder)
  const licensed = files.filter((file) => !/^(?:notice|copyright)/i.test(file))
  if (licensed.length === 0) {
    const own = licences.map((id) => standard(id, whose))
    if (own.includes(undefined)) throw new Error(`${name} has no licence file, and ${licences.join(' and ')} isn't kept in notices/texts`)
    return [...files.map((file) => readFileSync(join(folder, file), 'utf8')), ...own].join('\n\n')
  }
  const named = licensed.filter((file) => licences.some((id) => NAMED[id]?.test(file)))
  const kept = licences.every((id) => licensed.some((file) => NAMED[id]?.test(file))) ? named : licensed
  return [...files.filter((file) => !licensed.includes(file)), ...kept].map((file) => readFileSync(join(folder, file), 'utf8')).join('\n\n')
}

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

/** The programs a package has, whose crates are in it. */
const PROGRAMS = ['althar-native', 'althar-web-helper']

const metadata = (...args: string[]) =>
  JSON.parse(
    execFileSync('cargo', ['metadata', '--locked', '--format-version', '1', ...args], {
      cwd: native,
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

/** The crates linked into the programs for a system: what they build with, and what only makes code, isn't in them. */
const linked = (triple: string) => {
  const { packages, workspace_members: members, resolve: resolved } = metadata('--filter-platform', triple)
  const crates = new Map(packages.map((crate) => [crate.id, crate]))
  const needs = new Map(resolved.nodes.map((node) => [node.id, node.deps]))
  const found = new Set<string>()
  const next = members.filter((id) => PROGRAMS.includes(crates.get(id)?.name ?? ''))
  if (next.length !== PROGRAMS.length) throw new Error(`The workspace lacks one of ${PROGRAMS.join(', ')}`)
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

export const crateNotices = (triple: string): readonly Notice[] =>
  linked(triple).map((crate) => {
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

/* ---- The npm packages ---- */

interface Package {
  readonly name: string
  readonly version: string
  readonly license?: unknown
  readonly licenses?: unknown
  readonly author?: unknown
  readonly dependencies?: Record<string, string>
  readonly optionalDependencies?: Record<string, string>
}

const packageAt = (folder: string) => JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8')) as Package

/** Those whose licence isn't one their package names, or that isn't in `ALLOWED`: what each is, read by a person, and its words. */
const OWN: ReadonlyArray<{
  readonly name: RegExp
  readonly license: string
  readonly text: (folder: string) => string
  readonly source?: string
}> = [
  {
    // A library of its own beside sharp, loaded as the app runs, which anyone may put another in the place of, as LGPL asks.
    // On Windows, and as WebAssembly, sharp's own package holds it.
    name: /^@img\/sharp-(?:libvips-|win32-|wasm32$)/,
    license: 'LGPL-3.0-or-later, and those of what it is made with',
    text: (folder) =>
      [
        ...['README.md', 'LICENSE']
          .map((file) => join(folder, file))
          .filter(existsSync)
          .map((file) => readFileSync(file, 'utf8')),
        text('LGPL-3.0'),
      ].join('\n\n'),
    source: 'https://github.com/lovell/sharp-libvips',
  },
  {
    // Offered under EPL-2.0 or GPL-3.0: the first is gone by. Used as published.
    name: /^elkjs$/,
    license: 'EPL-2.0',
    text: (folder) => readFileSync(join(folder, 'LICENSE.md'), 'utf8'),
    source: 'https://github.com/kieler/elkjs',
  },
  {
    // Anthropic's own terms, by which its SDK may be built on.
    name: /^@anthropic-ai\/claude-agent-sdk(?:-|$)/,
    license: 'its own terms',
    text: (folder) => readFileSync(join(folder, 'LICENSE.md'), 'utf8'),
  },
  {
    // Its fonts and what reads its pictures have licences of their own, in the folders they are in.
    name: /^pdfjs-dist$/,
    license: 'Apache-2.0, and those of the fonts and the decoders it carries',
    text: (folder) =>
      globSync('**/LICENSE*', { cwd: folder })
        .filter((path) => !path.includes('node_modules'))
        .sort()
        .map((path) => `${path.replaceAll('\\', '/')}\n\n${readFileSync(join(folder, path), 'utf8')}`)
        .join('\n\n'),
  },
  { name: /^khroma$/, license: 'MIT', text: (folder) => readFileSync(join(folder, 'license'), 'utf8') },
  {
    name: /^@bufbuild\/protobuf$/,
    license: 'Apache-2.0 AND BSD-3-Clause',
    // Its tarball leaves its licence out: the host keeps the tagged one.
    text: () =>
      readFileSync(
        join(
          root,
          'apps/host/scripts/notices',
          readdirSync(join(root, 'apps/host/scripts/notices')).find((name) => name.startsWith('bufbuild-protobuf-'))!,
        ),
        'utf8',
      ),
  },
]

const personOf = (author: unknown): string | undefined => {
  if (typeof author === 'string') return nameOf(author) || undefined
  return typeof author === 'object' && author !== null && 'name' in author ? String(author.name) : undefined
}

export const npmNotice = (folder: string): Notice => {
  const own = packageAt(folder)
  const { name, version } = own
  const known = OWN.find((one) => one.name.test(name))
  if (known !== undefined)
    return {
      name,
      version,
      license: known.license,
      text: known.text(folder),
      ...(known.source === undefined ? {} : { source: known.source }),
    }
  const said = typeof own.license === 'object' && own.license !== null && 'type' in own.license ? own.license.type : own.license
  const licences = licencesOf(typeof said === 'string' ? said : '')
  if (licences === undefined)
    throw new Error(`The npm package ${name} ${version} is licensed ${typeof said === 'string' ? said : 'under nothing it says'}`)
  return {
    name,
    version,
    license: licences.join(' AND '),
    text: wordsOf(folder, name, licences, personOf(own.author) ?? `the ${name} authors`),
    ...(licences.includes('MPL-2.0') ? { source: `https://www.npmjs.com/package/${name}/v/${version}` } : {}),
  }
}

/** The packages installed beside the app, the folders under any `node_modules` there. */
const installed = (resources: string) =>
  globSync(['node_modules/**/package.json'], { cwd: resources })
    .map((path) => join(resources, dirname(path)))
    // One inside a package only says how its files are read.
    .filter((folder) => /(?:^|[\\/])node_modules[\\/](?:@[^\\/]+[\\/])?[^\\/]+$/.test(folder))
    .filter((folder) => typeof packageAt(folder).version === 'string')

/** The package a bundle's source is from, or none where it is Althar's own. */
const packageOf = (source: string) => {
  if (!source.includes('node_modules')) return undefined
  for (let folder = dirname(source); folder !== dirname(folder); folder = dirname(folder)) {
    const manifest = join(folder, 'package.json')
    // Those inside a package that only say how its files are read name nothing.
    if (existsSync(manifest) && typeof packageAt(folder).name === 'string' && typeof packageAt(folder).version === 'string') return folder
  }
  return undefined
}

/** The scripts a bundle has that were copied into it whole, by their folder there: of a package its maps name. */
const COPIED: Record<string, string> = { 'assets/pdfjs': 'pdfjs-dist' }

/** The packages in the bundles of `folders`, as the map beside each script says what it was made of. */
export const bundled = (folders: readonly string[]) => {
  const found = new Set<string>()
  const copied = new Set<string>()
  for (const folder of folders) {
    const scripts = globSync('**/*.js', { cwd: folder }).filter((script) => !script.startsWith('node_modules'))
    for (const script of scripts) {
      const whole = COPIED[dirname(script).replaceAll('\\', '/')]
      if (whole !== undefined) {
        copied.add(whole)
        continue
      }
      const map = join(folder, `${script}.map`)
      // What the bundler splits off with nothing in it of its own (a few lines of glue) has a map no more than a script does.
      if (!existsSync(map)) {
        if (readFileSync(join(folder, script), 'utf8').length > 4096) throw new Error(`${script} has no map beside it to say what is in it`)
        continue
      }
      const { sources } = JSON.parse(readFileSync(map, 'utf8')) as { readonly sources: ReadonlyArray<string | null> }
      for (const source of sources) {
        const from = source === null ? undefined : packageOf(resolve(dirname(map), source.split('?')[0]!))
        if (from !== undefined) found.add(realpathSync(from))
      }
    }
  }
  const names = new Set([...found].map((folder) => packageAt(folder).name))
  for (const whole of copied) if (!names.has(whole)) throw new Error(`The bundles have scripts of ${whole}, which their maps don't name`)
  return [...found].filter((folder) => !packageAt(folder).name.startsWith('@althar/'))
}

/** Every package the desktop app's own needs, its own and its packages', as they are installed here. */
export const needed = () => {
  const found = new Set<string>()
  const next = [join(root, 'apps/desktop')]
  for (let folder = next.pop(); folder !== undefined; folder = next.pop()) {
    if (found.has(folder)) continue
    found.add(folder)
    const { dependencies = {}, optionalDependencies = {} } = packageAt(folder)
    for (const name of Object.keys({ ...dependencies, ...optionalDependencies })) {
      const at = (createRequire(join(folder, 'package.json')).resolve.paths(name) ?? [])
        .map((one) => join(one, name))
        .find((one) => existsSync(join(one, 'package.json')))
      if (at !== undefined) next.push(realpathSync(at))
    }
  }
  return [...found].filter((folder) => !packageAt(folder).name.startsWith('@althar/'))
}

/* ---- What comes another way ---- */

const fonts = join(native, 'crates/kit/assets/fonts')

const TEXTMATE = `If not otherwise specified (see below), files in this repository fall under the following license:

Permission to copy, use, modify, sell and distribute this
software is granted. This software is provided "as is" without
express or implied warranty, and with no claim as to its
suitability for any purpose.

An exception is made for files in readable text which contain their own license information, or files where an accompanying file exists (in the same directory) with a “-license” suffix added to the base-name name of the original file, and an extension of txt, html, or similar. For example “tidy” is accompanied by “tidy-license.txt”.
`

/** In every package, and in no lock: each with what it is, for whoever reads the list. */
export const others = (): readonly Notice[] => [
  { name: 'Inter (font)', version: '', license: 'OFL-1.1', text: readFileSync(join(fonts, 'inter-variable-OFL.txt'), 'utf8') },
  {
    name: 'JetBrains Mono (font)',
    version: '',
    license: 'OFL-1.1',
    text: readFileSync(join(fonts, 'jetbrains-mono-variable-OFL.txt'), 'utf8'),
  },
  { name: 'Iconoir (icons)', version: '', license: 'MIT', text: standard('MIT', 'Luca Burgio')! },
  { name: 'Lobe Icons (marks)', version: '', license: 'MIT', text: standard('MIT', 'LobeHub')! },
  {
    name: 'Simple Icons (marks)',
    version: '',
    license: 'CC0-1.0',
    text: 'Given to the public domain by its contributors: https://creativecommons.org/publicdomain/zero/1.0/\n',
  },
  { name: 'Shiki (grammars for code)', version: '', license: 'MIT', text: standard('MIT', 'Pine Wu, Anthony Fu')! },
  { name: 'The grammars Shiki carries, each from its own project', version: '', license: 'MIT', text: text('grammars') },
  {
    name: 'The TOML and YAML grammars, from TextMate’s bundles',
    version: '',
    license: 'TextMate’s bundle licence',
    text: TEXTMATE,
    source: 'https://github.com/textmate/toml.tmbundle, https://github.com/textmate/yaml.tmbundle',
  },
  {
    name: 'The GLSL grammar',
    version: '',
    license: 'none its project states',
    text: 'Published without a licence of its own.\n',
    source: 'https://github.com/polym0rph/GLSL.tmbundle',
  },
  {
    name: 'Rust’s standard library',
    version: '',
    license: 'Apache-2.0',
    text: text('Apache-2.0'),
    source: 'https://github.com/rust-lang/rust',
  },
  {
    name: 'ONNX Runtime (in the speech engine)',
    version: '',
    license: 'MIT',
    text: `${standard('MIT', 'Microsoft Corporation')}\n\n${text('onnxruntime')}`,
  },
  {
    name: 'NVIDIA’s Parakeet TDT 0.6B v3 (the speech model, fetched when dictation is set up; made smaller by sherpa-onnx’s maintainers)',
    version: '',
    license: 'CC-BY-4.0',
    text: text('CC-BY-4.0'),
    source: 'https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3',
  },
  {
    name: 'The Chromium Embedded Framework, and Chromium (fetched the first time a page opens)',
    version: '',
    license: 'BSD-3-Clause, and those of what Chromium is made with',
    text: 'Its licence and Chromium’s credits are kept beside it: LICENSE.txt and CREDITS.html.\n',
    source: 'https://bitbucket.org/chromiumembedded/cef',
  },
  {
    name: 'Node.js',
    version: '',
    license: 'MIT, and those of what Node.js is made with',
    text: 'Its licence is beside it: node/LICENSE, where this file is.\n',
    source: 'https://nodejs.org',
  },
]

/* ---- The file ---- */

const HEAD = `Althar is made with the work of many people, under the licences below.
Each entry names what it covers, then gives its licence as its authors wrote it.
`
const RULE = '='.repeat(80)

/** The notices as one file: what shares its words is named over them once. */
export const written = (notices: readonly Notice[]) => {
  const groups = new Map<string, Notice[]>()
  for (const notice of notices) {
    const words = `${notice.text.replaceAll('\r\n', '\n').trim()}\n`
    const same = groups.get(words) ?? []
    if (!same.some((one) => one.name === notice.name && one.version === notice.version)) same.push(notice)
    groups.set(words, same)
  }
  const said = ({ name, version, license, source }: Notice) =>
    `${[name, version].filter(Boolean).join(' ')} (${license})${source === undefined ? '' : `\n  Its source: ${source}`}`
  const entries = [...groups].map(([words, same]) => ({ names: same.map(said).sort((a, b) => a.localeCompare(b, 'en')), words }))
  entries.sort((a, b) => a.names[0]!.localeCompare(b.names[0]!, 'en'))
  return [HEAD, ...entries.map(({ names, words }) => `${names.join('\n')}\n\n${words}`)].join(`\n${RULE}\n\n`)
}

/** Writes the notices of a package beside what it carries: `resources` as staged, its bundles' maps in `dist`. */
export const writeNotices = (resources: string, dist: readonly string[], platform: string, arch: string) => {
  const npm = [...new Set([...installed(resources), ...bundled(dist)])].map(npmNotice)
  const crates = crateNotices(tripleOf(platform, arch))
  // What shows Word, Excel and PowerPoint files gathers the licences of what it was built from itself (packages/documents).
  const documents: Notice = {
    name: 'What shows Word, Excel and PowerPoint files, and the fonts it shows them in',
    version: '',
    license: 'Apache-2.0, OFL-1.1 and others',
    text: readFileSync(join(resources, 'viewer/assets/documents-licences.txt'), 'utf8'),
  }
  writeFileSync(join(resources, NOTICES), written([...crates, ...npm, documents, ...others()]))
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
  const crates = metadata()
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
