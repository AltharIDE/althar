/*
 * Code's colours for the native kit, from the web kit's own (packages/ui/src/lib/code/shiki.ts): Shiki's grammars for
 * every language the kit loads, the kit's theme as Shiki resolves it, and the golden the native colouring is held to,
 * Shiki's colours for a snippet in each language. It writes
 *
 * - apps/native/crates/kit/assets/syntax/grammars/<name>.json: each grammar the kit's languages load, as Shiki's
 *   `@shikijs/langs` registers it (a language that embeds others loads theirs first, as its module does);
 * - apps/native/crates/kit/assets/syntax/theme.json: the kit's theme as Shiki resolved it, with its colours as Shiki's
 *   own stand-ins (`#00000003`), and what each stands for;
 * - apps/native/crates/kit/src/code/generated.rs: the kit's languages, what each loads, and the inks;
 * - apps/native/crates/kit/tests/syntax/golden.json: the kit's own `slices()` run over each snippet in
 *   crates/kit/tests/syntax/corpus, slice by slice, as its worker runs it: each line's runs of one ink.
 *
 *   bun apps/native/scripts/syntax.ts [--check]
 *
 * With `--check` it writes nothing and fails where a file isn't what it would write. The crate's tests
 * (tests/syntax.rs) hold the native colouring to the golden, line by line.
 */

import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

/** A line of what it did, on standard output. */
const say = (line: string) => process.stdout.write(`${line}\n`)

const root = resolve(import.meta.dir, '../../..')
const lib = join(root, 'packages/ui/src/lib/code')
const kit = join(root, 'apps/native/crates/kit')
const assets = join(kit, 'assets/syntax')
const grammarsDir = join(assets, 'grammars')
const corpusDir = join(kit, 'tests/syntax/corpus')
const generated = join(kit, 'src/code/generated.rs')
const golden = join(kit, 'tests/syntax/golden.json')
const check = process.argv.includes('--check')

const fail = (why: string): never => {
  console.error(`syntax: ${why}`)
  process.exit(1)
}

/* ---- The kit's languages, as shiki.ts's table names them -------------------------------------------------------- */

const source = readFileSync(join(lib, 'shiki.ts'), 'utf8')
const table = /const GRAMMARS[^{]*\{([\s\S]*?)\n\}/.exec(source)?.[1] ?? fail('no GRAMMARS table in shiki.ts')
const languages = [...table.matchAll(/^\s*'?([\w-]+)'?: \(\) => import\('shiki\/langs\/([\w-]+)\.mjs'\),?$/gm)].map(([, name, module]) => ({
  name: name!,
  module: module!,
}))
if (languages.length !== table.split('\n').filter((line) => line.trim() !== '').length)
  fail('a line of the GRAMMARS table is not one this script reads')

/* ---- Shiki, as the kit makes it: the highlighter is kept as it's made, for the theme it resolved ----------------- */

const corePath = Bun.resolveSync('shiki/core', lib)
let made: { getTheme: (name: string) => ResolvedTheme } | undefined
Bun.plugin({
  name: 'the kit’s highlighter',
  setup(build) {
    build.module('shiki/core', async () => {
      const real = await import(corePath)
      const createHighlighterCore = async (options: unknown) => (made = await real.createHighlighterCore(options))
      return { exports: { ...real, createHighlighterCore }, loader: 'object' }
    })
  },
})
const { slices, SLICE } = (await import(join(lib, 'shiki.ts'))) as typeof import('../../../packages/ui/src/lib/code/shiki')
const shikiVersion = (
  JSON.parse(readFileSync(join(Bun.resolveSync('shiki/core', lib), '../../package.json'), 'utf8')) as {
    version: string
  }
).version

interface ResolvedTheme {
  name: string
  type: string
  fg: string
  bg: string
  colors?: Record<string, string>
  settings: Array<{ scope?: string | string[]; settings: Record<string, string> }>
  colorReplacements?: Record<string, string>
}

/* ---- What is written -------------------------------------------------------------------------------------------- */

const files = new Map<string, string>()

// Each registration once, by its name; each language with the registrations it loads, in order, and the one it is.
interface Registration {
  name: string
  scopeName: string
  aliases?: string[]
}
/**
 * Grammars left out: GLSL's project states no licence, nor does any found that wasn't made of it, so it isn't Althar's to
 * give on. C++ alone loads it, for a shader written in a string of its own (`R"glsl(…)glsl"`), which is left uncoloured.
 */
const LEFT_OUT: ReadonlySet<string> = new Set(['glsl'])
const registrations = new Map<string, Registration>()
const loads: Array<{ name: string; main: string; loads: string[] }> = []
for (const { name, module } of languages) {
  const { default: loaded } = (await import(Bun.resolveSync(`shiki/langs/${module}.mjs`, lib))) as { default: Registration[] }
  const all = loaded.filter((one) => !LEFT_OUT.has(one.name))
  for (const one of all) {
    const known = registrations.get(one.name)
    if (known !== undefined && JSON.stringify(known) !== JSON.stringify(one)) fail(`two grammars named ${one.name}`)
    registrations.set(one.name, one)
  }
  const main = all.find((one) => one.name === name || one.aliases?.includes(name)) ?? fail(`${module}.mjs has no ${name}`)
  loads.push({ name, main: main.name, loads: all.map((one) => one.name) })
}
for (const [name, one] of [...registrations].sort(([a], [b]) => a.localeCompare(b)))
  files.set(join(grammarsDir, `${name}.json`), `${JSON.stringify(one)}\n`)

// Colour a text once, so the highlighter is made, then read its theme as Shiki resolved it.
;(await slices('', 'json'))()
const theme = made?.getTheme('althar') ?? fail('the kit’s highlighter was not made')
const stands = theme.colorReplacements ?? {}
const inkOf = (value: string): string => {
  if (value === 'var(--t-1)') return 't-1'
  if (value === 'transparent') return 'transparent'
  const named = /^var\(--code-([\w-]+), var\(--syn-\1\)\)$/.exec(value)?.[1] ?? /^var\(--([\w-]+)\)$/.exec(value)?.[1]
  return named ?? fail(`a colour the inks don't read: ${value}`)
}
const fg = theme.settings[0]?.settings.foreground ?? fail('the theme has no default colour')
const bg = theme.settings[0]?.settings.background ?? fail('the theme has no default background')
files.set(
  join(assets, 'theme.json'),
  `${JSON.stringify(
    {
      name: theme.name,
      type: theme.type,
      colors: { 'editor.foreground': fg, 'editor.background': bg },
      tokenColors: theme.settings,
    },
    null,
    2,
  )}\n`,
)

/* ---- The golden: each snippet coloured by the kit, slice by slice ------------------------------------------------ */

/** A run's ink as the golden writes it: the colour's name (`keyword`), and `+i` for italic, `+b` for bold; "" for none. */
const keyOf = (style: { color?: string; fontStyle?: string; fontWeight?: number } | undefined) => {
  if (style === undefined) return ''
  // A line too long to colour comes with a colour of nothing, which draws as none.
  let key = style.color === undefined || style.color === '' ? '' : inkOf(style.color)
  if (style.fontStyle === 'italic') key += '+i'
  if (style.fontWeight !== undefined) key += '+b'
  return key
}

const corpus = readdirSync(corpusDir).sort()
const coloured: Record<string, { file: string; lines: Array<Array<[string, string] | [string]>> }> = {}
for (const { name } of languages) {
  const file = corpus.find((one) => one.slice(0, one.indexOf('.')) === name) ?? fail(`no snippet for ${name} in ${corpusDir}`)
  const text = readFileSync(join(corpusDir, file), 'utf8').replace(/\n$/, '')
  const next = await slices(text, name)
  const lines: Array<Array<[string, string] | [string]>> = []
  for (let slice = next(); slice !== null; slice = next())
    for (const line of slice)
      lines.push(
        line.map((token) => {
          const key = keyOf(token.style as never)
          return key === '' ? [token.content] : [token.content, key]
        }),
      )
  if (lines.length !== text.split('\n').length) fail(`${file}: ${lines.length} lines coloured of ${text.split('\n').length}`)
  coloured[name] = { file, lines }
}
const extra = corpus.filter((one) => !languages.some(({ name }) => one.startsWith(`${name}.`)))
if (extra.length > 0) fail(`snippets for no language: ${extra.join(', ')}`)

// One run a line, so a difference reads as the line it is on.
const goldenText = [
  '{',
  `  "shiki": ${JSON.stringify(shikiVersion)},`,
  `  "slice": ${SLICE},`,
  '  "languages": {',
  Object.entries(coloured)
    .map(
      ([name, { file, lines }]) =>
        `    ${JSON.stringify(name)}: {\n      "file": ${JSON.stringify(file)},\n      "lines": [\n${lines
          .map((line) => `        ${JSON.stringify(line)}`)
          .join(',\n')}\n      ]\n    }`,
    )
    .join(',\n'),
  '  }',
  '}',
  '',
].join('\n')
files.set(golden, goldenText)

/* ---- The Rust: the languages, what each loads, and the inks ------------------------------------------------------- */

const rustString = (text: string) => JSON.stringify(text)
const variant = (ink: string) =>
  ({
    't-1': 'None',
    transparent: 'None',
    comment: 'Some(Ink::Comment)',
    punct: 'Some(Ink::Punct)',
    keyword: 'Some(Ink::Keyword)',
    string: 'Some(Ink::String)',
    fn: 'Some(Ink::Fn)',
    type: 'Some(Ink::Type)',
    'del-ink-2': 'Some(Ink::Deleted)',
    'add-ink-2': 'Some(Ink::Inserted)',
  })[ink] ?? fail(`no ink for ${ink}`)
const rust = [
  "// Written by `bun apps/native/scripts/syntax.ts` from packages/ui/src/lib/code/shiki.ts and Shiki's own grammars;",
  '// never by hand.',
  '',
  'use super::Ink;',
  '',
  `/// The Shiki whose grammars and theme these are.`,
  `pub const SHIKI: &str = ${rustString(shikiVersion)};`,
  '',
  "/// The kit's languages, as shiki.ts's table names them: each with the grammar it is, and every grammar it loads,",
  '/// in the order its module registers them.',
  'pub(crate) const LANGUAGES: &[(&str, &str, &[&str])] = &[',
  ...loads.map(({ name, main, loads: all }) => `    (${rustString(name)}, ${rustString(main)}, &[${all.map(rustString).join(', ')}]),`),
  '];',
  '',
  "/// Each grammar, by its name: Shiki's registration of it, as JSON.",
  'pub(crate) const GRAMMARS: &[(&str, &str)] = &[',
  ...[...registrations.keys()]
    .sort((a, b) => a.localeCompare(b))
    .map((name) => `    (${rustString(name)}, include_str!("../../assets/syntax/grammars/${name}.json")),`),
  '];',
  '',
  "/// The kit's theme, as Shiki resolved it.",
  'pub(crate) const THEME: &str = include_str!("../../assets/syntax/theme.json");',
  '',
  "/// What each of the theme's stand-in colours is: the ink it draws with, where it is one.",
  'pub(crate) const INKS: &[(&str, Option<Ink>)] = &[',
  ...Object.entries(stands)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([hex, value]) => `    (${rustString(hex)}, ${variant(inkOf(value))}),`),
  '];',
  '',
].join('\n')
files.set(generated, rust)

/* ---- Writing or checking ----------------------------------------------------------------------------------------- */

const stale = existsSync(grammarsDir)
  ? readdirSync(grammarsDir)
      .map((one) => join(grammarsDir, one))
      .filter((one) => !files.has(one))
  : []
if (check) {
  const differ = [...files].filter(([path, text]) => !existsSync(path) || readFileSync(path, 'utf8') !== text).map(([path]) => path)
  if (differ.length + stale.length > 0)
    fail(`not what it would write, run it again:\n${[...differ, ...stale].map((one) => `  ${one}`).join('\n')}`)
  say(`syntax: ${languages.length} languages, ${registrations.size} grammars, the golden: as written`)
} else {
  mkdirSync(grammarsDir, { recursive: true })
  for (const one of stale) rmSync(one)
  for (const [path, text] of files) writeFileSync(path, text)
  const lines = Object.values(coloured).reduce((sum, one) => sum + one.lines.length, 0)
  say(`syntax: ${languages.length} languages, ${registrations.size} grammars, ${lines} lines in the golden (Shiki ${shikiVersion})`)
}
