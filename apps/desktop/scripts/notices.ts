import { existsSync, globSync, readFileSync, readdirSync, realpathSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, resolve } from 'node:path'

/*
 * The licences of what Althar is made with, as each asks to go with it: `THIRD-PARTY-NOTICES.txt`, at the root of the packaged app,
 * gathered as it is staged (package.ts) from what is in it: every npm package beside it, and in its bundles, as the maps made
 * beside them say; and what comes another way (`others`): the fonts, the marks, the grammars, Node, the speech engine and
 * its model. Electron's own licence and Chromium's credits go beside the app, as electron-builder puts them.
 *
 * It fails on a licence that isn't in `ALLOWED`, and on one with none. Whoever adds what fails reads its licence, and adds
 * it to the list, says it by name in `OWN`, or leaves it out.
 */

const desktop = resolve(import.meta.dirname, '..')
const root = resolve(desktop, '../..')
const texts = join(import.meta.dirname, 'notices')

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

export const text = (name: string) => readFileSync(join(texts, `${name}.txt`), 'utf8')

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
export const standard = (license: string, whose: string): string | undefined => {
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

export const noticesIn = (folder: string) =>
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
export const wordsOf = (folder: string, name: string, licences: readonly string[], whose: string) => {
  const files = noticesIn(folder)
  const licensed = files.filter((file) => !/^(?:notice|copyright)/i.test(file))
  if (licensed.length === 0) {
    const own = licences.map((id) => standard(id, whose))
    if (own.includes(undefined)) throw new Error(`${name} has no licence file, and ${licences.join(' and ')} isn't kept in scripts/notices`)
    return [...files.map((file) => readFileSync(join(folder, file), 'utf8')), ...own].join('\n\n')
  }
  const named = licensed.filter((file) => licences.some((id) => NAMED[id]?.test(file)))
  const kept = licences.every((id) => licensed.some((file) => NAMED[id]?.test(file))) ? named : licensed
  return [...files.filter((file) => !licensed.includes(file)), ...kept].map((file) => readFileSync(join(folder, file), 'utf8')).join('\n\n')
}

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

/** Who wrote a package, by name: npm's one line is `name <email> (site)`, and some name more than one so. */
const personOf = (author: unknown): string | undefined => {
  if (typeof author === 'string')
    return (
      author
        .split(';')
        .map((one) => one.split(/[<(]/, 1)[0]!.trim())
        .join('; ') || undefined
    )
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
export const installed = (resources: string) =>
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

/** The scripts a bundle has that were copied into it whole, by the folder they end in: of a package its maps name. */
const COPIED: ReadonlyArray<readonly [folder: RegExp, name: string]> = [[/(?:^|\/)assets\/pdfjs$/, 'pdfjs-dist']]

/** The packages in the bundles of `folders`, as the map beside each script says what it was made of. */
export const bundled = (folders: readonly string[]) => {
  const found = new Set<string>()
  const copied = new Set<string>()
  for (const folder of folders) {
    const scripts = globSync('**/*.js', { cwd: folder })
      .map((script) => script.replaceAll('\\', '/'))
      .filter((script) => !script.startsWith('node_modules'))
    for (const script of scripts) {
      const whole = COPIED.find(([at]) => at.test(dirname(script)))?.[1]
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
  const next = [desktop]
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

const TEXTMATE = `If not otherwise specified (see below), files in this repository fall under the following license:

Permission to copy, use, modify, sell and distribute this
software is granted. This software is provided "as is" without
express or implied warranty, and with no claim as to its
suitability for any purpose.

An exception is made for files in readable text which contain their own license information, or files where an accompanying file exists (in the same directory) with a “-license” suffix added to the base-name name of the original file, and an extension of txt, html, or similar. For example “tidy” is accompanied by “tidy-license.txt”.
`

/** In every package, and in no lock: each with what it is, for whoever reads the list. */
export const others = (): readonly Notice[] => [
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

/** What the bundles have that no map names, as a stylesheet asks for it or a script is copied whole. */
const STYLED = ['@fontsource-variable/inter', '@fontsource-variable/jetbrains-mono']

/** What shows Word, Excel and PowerPoint files, which gathers the licences of what it was built from itself (packages/documents). */
export const documents = (assets: string): Notice => ({
  name: 'What shows Word, Excel and PowerPoint files, and the fonts it shows them in',
  version: '',
  license: 'Apache-2.0, OFL-1.1 and others',
  text: readFileSync(join(assets, 'documents-licences.txt'), 'utf8'),
})

/** Shiki's grammar for GLSL, which C++'s loads: its project says nothing of a licence. */
const GLSL: Notice = {
  name: 'The GLSL grammar',
  version: '',
  license: 'none its project states',
  text: 'Published without a licence of its own.\n',
  source: 'https://github.com/polym0rph/GLSL.tmbundle',
}

/** Writes the notices of the app staged in `stage`, whose bundles were made in `dist`, where their maps are. */
export const writeNotices = (stage: string, dist: string) => {
  const styled = STYLED.map((name) => realpathSync(join(desktop, 'node_modules', name)))
  const npm = [...new Set([...installed(stage), ...bundled([dist]), ...styled])].map(npmNotice)
  writeFileSync(join(stage, NOTICES), written([...npm, documents(join(dist, 'renderer/assets')), ...others(), GLSL]))
}
