/*
 * What the native kit's foundations take from the web kit's as data, read from
 * the web kit's own modules rather than retyped, so the two can't drift:
 *
 * - The icons (assets/icons, and src/foundations/icon/icons.rs): each drawing
 *   foundations/Icon/icons.ts names, rendered to static markup by React, at
 *   Iconoir's own stroke (1.5) and with no size, which the native Icon sets as
 *   the web one does (`stroke-width` by its size, width and height). One file
 *   per drawing, named after the component in kebab case (`NavArrowRight` →
 *   `nav-arrow-right.svg`, the kit's own `MoreDots` → `more-dots.svg`); several
 *   meanings may share one. Each meaning is an `IconName`, in icons.ts' order
 *   with its comment.
 * - The brands' drawings (src/foundations/brands/drawings.rs): brands.ts' and
 *   tools.ts', with the `Brand` each is.
 * - The vocabularies (src/foundations/vocabulary.rs): each enum of
 *   vocabulary.ts, its members in order with their values and comments.
 * - The seal's letters (src/seal/glyphs.rs): glyphs.ts' outlines.
 *
 *   bun crates/kit/scripts/foundations.ts            writes them
 *   bun crates/kit/scripts/foundations.ts --check    fails where they differ
 */
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { BRANDS, Brand } from '../../../../../packages/ui/src/foundations/brands/brands'
import { ICONS, ICON_NAMES } from '../../../../../packages/ui/src/foundations/Icon/icons'
import * as vocabulary from '../../../../../packages/ui/src/foundations/vocabulary'
import { MONO, SANS, type Glyphs } from '../../../../../packages/ui/src/seal/glyphs'

/** A line of what it did, on standard output. */
const say = (line: string) => process.stdout.write(`${line}\n`)

// React as the web kit has it, resolved from packages/ui, where it's installed.
const fromKit = (name: string) => Bun.resolveSync(name, join(import.meta.dir, '../../../../../packages/ui'))
const { createElement } = (await import(fromKit('react'))) as { createElement: (type: never, props: object) => unknown }
const { renderToStaticMarkup } = (await import(fromKit('react-dom/server'))) as {
  renderToStaticMarkup: (element: unknown) => string
}

const kit = join(import.meta.dir, '..')
const ui = join(kit, '../../../../packages/ui/src')
const check = process.argv.includes('--check')

const made = `// Made by \`bun crates/kit/scripts/foundations.ts\` from packages/ui: never edited by hand.`
const kebab = (name: string) => name.replace(/([a-z0-9])([A-Z])/g, '$1-$2').toLowerCase()
const variant = (name: string) => name[0]!.toUpperCase() + name.slice(1)
const quoted = (text: string) => JSON.stringify(text)
/** A comment as Rust's doc lines, at an indent. */
const doc = (text: string | undefined, indent = '') =>
  text === undefined ? [] : text.split('\n').map((line) => `${indent}///${line === '' ? '' : ` ${line}`}`)
/** A number as Rust writes a float. */
const float = (value: number) => (Number.isInteger(value) ? `${value}.` : String(value))

/** Each `/** … *\/` comment in a source, by the name that follows it. */
function comments(source: string, follows: RegExp): Map<string, string> {
  const found = new Map<string, string>()
  // A comment's text never holds its end, so a comment followed by something else is never joined to the next.
  for (const match of source.matchAll(new RegExp(`/\\*\\*((?:(?!\\*/)[\\s\\S])*)\\*/\\s*${follows.source}`, 'g'))) {
    const text = match[1]!
      .split('\n')
      .map((line) => line.replace(/^\s*\* ?/, '').trimEnd())
      .join('\n')
      .trim()
    found.set(match[2]!, text)
  }
  return found
}

/* ---- Icons ------------------------------------------------------------------------------------------------- */

const icons = (() => {
  // What each meaning draws, as icons.ts names it: `work: TaskList,`.
  const source = readFileSync(join(ui, 'foundations/Icon/icons.ts'), 'utf8')
  const table = source.slice(source.indexOf('export const ICONS = {'))
  const drawn = new Map([...table.matchAll(/^ {2}(\w+): (\w+),$/gm)].map(([, meaning, component]) => [meaning!, component!]))
  const said = comments(table, /\n {2}(\w+):/)

  const files = new Map<string, string>()
  const meanings: [string, string][] = []
  for (const name of ICON_NAMES) {
    const component = drawn.get(name)
    if (!component) throw new Error(`${name}: icons.ts names no drawing for it`)
    const file = `${kebab(component)}.svg`
    const markup = renderToStaticMarkup(createElement(ICONS[name] as never, { width: undefined, height: undefined, strokeWidth: 1.5 }))
    // The root's stroke, which the native Icon sets by its size; a part may keep its own (the mic's capsule).
    const root = markup.slice(0, markup.indexOf('>'))
    if ((root.match(/stroke-width="[^"]*"/g) ?? []).join() !== 'stroke-width="1.5"') throw new Error(`${name}: ${root}`)
    if (/\swidth=|\sheight=/.test(root)) throw new Error(`${name}: drawn at a size`)
    const known = files.get(file)
    if (known !== undefined && known !== markup) throw new Error(`${file}: two drawings`)
    files.set(file, markup)
    meanings.push([name, file])
  }

  const rust = [
    made,
    '',
    '/// What an icon means in Althar (`IconName`), not what it draws: a part asks for `Pr` and the set decides the',
    "/// drawing. As a story's JSON names it, `chevronL`.",
    '#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]',
    '#[serde(rename_all = "camelCase")]',
    'pub enum IconName {',
    ...meanings.flatMap(([name]) => [...doc(said.get(name), '    '), `    ${variant(name)},`]),
    '}',
    '',
    'impl IconName {',
    '    /// Every name in the set, in its order (`ICON_NAMES`).',
    `    pub const ALL: [IconName; ${meanings.length}] = [`,
    ...meanings.map(([name]) => `        IconName::${variant(name)},`),
    '    ];',
    '',
    '    /// The name as icons.ts writes it.',
    "    pub fn name(self) -> &'static str {",
    '        NAMES[self as usize].0',
    '    }',
    '',
    '    /// The file of its drawing, in `assets/icons`.',
    "    pub fn file(self) -> &'static str {",
    '        NAMES[self as usize].1',
    '    }',
    '}',
    '',
    '/// Each name as icons.ts writes it, with the file its drawing is in, by `IconName as usize`.',
    `const NAMES: [(&str, &str); ${meanings.length}] = [`,
    ...meanings.map(([name, file]) => `    ("${name}", "${file}"),`),
    '];',
    '',
    "/// Every drawing, by its file: the SVG as React renders the web kit's component.",
    'pub(super) const FILES: &[(&str, &str)] = &[',
    ...[...files.keys()].sort().map((file) => `    ("${file}", include_str!("../../../assets/icons/${file}")),`),
    '];',
    '',
  ].join('\n')
  return { files, rust }
})()

/* ---- Brands ------------------------------------------------------------------------------------------------ */

const brands = (() => {
  const source = readFileSync(join(ui, 'foundations/brands/brands.ts'), 'utf8')
  const members = Object.entries(Brand)
  const rust = [
    made,
    '',
    '#![allow(clippy::upper_case_acronyms)]',
    '',
    'use super::{BrandDrawing, BrandPath};',
    '',
    '/// Every product Althar can show a mark for: model labs, agent runtimes, and the places work comes from. As a',
    "/// story's JSON names it, `claude-code`.",
    '#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]',
    'pub enum Brand {',
    ...members.flatMap(([name, value]) => [`    #[serde(rename = "${value}")]`, `    ${name},`]),
    '}',
    '',
    'impl Brand {',
    '    /// Every brand, in the order brands.ts lists them.',
    `    pub const ALL: [Brand; ${members.length}] = [`,
    ...members.map(([name]) => `        Brand::${name},`),
    '    ];',
    '',
    '    /// As data names it: `claude-code`.',
    "    pub fn as_str(self) -> &'static str {",
    '        match self {',
    ...members.map(([name, value]) => `            Brand::${name} => "${value}",`),
    '        }',
    '    }',
    '',
    '    /// How its mark is drawn.',
    "    pub fn drawing(self) -> &'static BrandDrawing {",
    '        &DRAWINGS[self as usize]',
    '    }',
    '}',
    '',
    "/// Each brand's drawing, by `Brand as usize`: brands.ts' marks, generated from Lobe Icons (MIT) and Simple Icons",
    "/// (CC0), and tools.ts' from each tool's own source. Brand names and marks belong to their owners; they are used",
    '/// here only to name those products.',
    `const DRAWINGS: [BrandDrawing; ${members.length}] = [`,
    ...members.flatMap(([, value]) => {
      const drawing = BRANDS[value as Brand]
      const optional = (x: number | undefined) => (x === undefined ? 'None' : `Some(${float(x)})`)
      return [
        '    BrandDrawing {',
        `        name: ${quoted(drawing.name)},`,
        `        even_odd: ${drawing.evenOdd},`,
        '        paths: &[',
        ...drawing.paths.map(
          (path) =>
            `            BrandPath {\n                d: ${quoted(path.d)},\n                opacity: ${optional(path.opacity)},\n            },`,
        ),
        '        ],',
        `        view_box: ${drawing.viewBox === undefined ? 'None' : `Some(${quoted(drawing.viewBox)})`},`,
        `        stroke: ${optional(drawing.stroke)},`,
        `        weight: ${optional(drawing.weight)},`,
        '    },',
      ]
    }),
    '];',
    '',
  ].join('\n')
  if (!source.includes('export enum Brand')) throw new Error('brands.ts has no Brand')
  return rust
})()

/* ---- Vocabularies ------------------------------------------------------------------------------------------ */

const vocabularies = (() => {
  const source = readFileSync(join(ui, 'foundations/vocabulary.ts'), 'utf8')
  const enumsSaid = comments(source, /\nexport enum (\w+)/)
  const lines = [
    made,
    '',
    "//! The domain's vocabularies (`foundations/vocabulary.ts`): the fixed sets of kinds and states that data arrives in",
    "//! and components branch on. Each is read from and written to data as the web's string enum is (`serde`), and is",
    '//! matched exhaustively, so adding a member is a compile error wherever it is not yet handled.',
    '',
    '#![allow(clippy::upper_case_acronyms)]',
    '',
  ]
  // In the order vocabulary.ts declares them.
  const order = [...source.matchAll(/^export enum (\w+)/gm)].map(([, name]) => name!)
  for (const name of order) {
    const members = Object.entries((vocabulary as Record<string, unknown>)[name] as Record<string, string>)
    const body = source.slice(source.indexOf(`export enum ${name} {`))
    const membersSaid = comments(body.slice(0, body.indexOf('\n}')), /\n\s+(\w+) =/)
    lines.push(
      ...doc(enumsSaid.get(name)),
      '#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]',
      `pub enum ${name} {`,
      ...members.flatMap(([member, value]) => [
        ...doc(membersSaid.get(member), '    '),
        `    #[serde(rename = "${value}")]`,
        `    ${member},`,
      ]),
      '}',
      '',
      `impl ${name} {`,
      '    /// Every member, in its order (`Object.values`).',
      `    pub const ALL: [${name}; ${members.length}] = [`,
      ...members.map(([member]) => `        ${name}::${member},`),
      '    ];',
      '',
      '    /// As data names it.',
      "    pub fn as_str(self) -> &'static str {",
      '        match self {',
      ...members.map(([member, value]) => `            ${name}::${member} => "${value}",`),
      '        }',
      '    }',
      '}',
      '',
    )
  }
  return lines.join('\n')
})()

/* ---- The seal's letters ------------------------------------------------------------------------------------ */

/** A letter as Rust writes a char. */
const letter = (char: string) => (char === '\\' ? "'\\\\'" : char === "'" ? "'\\''" : `'${char}'`)

const glyphs = (() => {
  const face = (name: string, said: string, glyphs: Glyphs) => {
    const letters = Object.entries(glyphs).sort(([a], [b]) => a.codePointAt(0)! - b.codePointAt(0)!)
    return [
      `/// ${said}`,
      `pub const ${name}: Glyphs = Glyphs(&[`,
      ...letters.map(([char, [advance, d]]) => `    (${letter(char)}, ${float(advance)}, ${quoted(d)}),`),
      ']);',
      '',
    ]
  }
  return [
    made,
    '',
    "//! The review seal's letters as outlines (`seal/glyphs.ts`, made by brand/scripts/sealGlyphs.ts), each its advance",
    '//! and its path, in thousandths of an em, y down from the baseline.',
    '',
    '/// A face: each letter it has, in the order of its code point, with its advance and its outline.',
    "pub struct Glyphs(pub &'static [(char, f64, &'static str)]);",
    '',
    'impl Glyphs {',
    "    /// A letter's advance and outline, where the face has it.",
    "    pub fn get(&self, letter: char) -> Option<(f64, &'static str)> {",
    '        self.0',
    '            .binary_search_by_key(&letter, |(c, _, _)| *c)',
    '            .ok()',
    '            .map(|at| (self.0[at].1, self.0[at].2))',
    '    }',
    '}',
    '',
    ...face('SANS', "Inter at 600, with the interface's alternates.", SANS),
    ...face('MONO', "JetBrains Mono at 500: a commit's hex digits.", MONO),
  ].join('\n')
})()

/* ---- Written, or checked ----------------------------------------------------------------------------------- */

const out = {
  icons: join(kit, 'assets/icons'),
  rust: new Map([
    [join(kit, 'src/foundations/icon/icons.rs'), icons.rust],
    [join(kit, 'src/foundations/brands/drawings.rs'), brands],
    [join(kit, 'src/foundations/vocabulary.rs'), vocabularies],
    [join(kit, 'src/seal/glyphs.rs'), glyphs],
  ]),
}

if (check) {
  const stale: string[] = []
  const present = new Set(readdirSync(out.icons).filter((f) => f.endsWith('.svg')))
  for (const [file, markup] of icons.files) {
    if (!present.has(file) || readFileSync(join(out.icons, file), 'utf8') !== `${markup}\n`) stale.push(file)
    present.delete(file)
  }
  stale.push(...present)
  for (const [path, rust] of out.rust) {
    let now = ''
    try {
      now = readFileSync(path, 'utf8')
    } catch {}
    if (now !== rust) stale.push(path.slice(kit.length + 1))
  }
  if (stale.length > 0) {
    console.error(`differs from the web kit's: ${stale.join(', ')}; run bun crates/kit/scripts/foundations.ts`)
    process.exit(1)
  }
} else {
  rmSync(out.icons, { recursive: true, force: true })
  mkdirSync(out.icons, { recursive: true })
  for (const [file, markup] of icons.files) writeFileSync(join(out.icons, file), `${markup}\n`)
  for (const [path, rust] of out.rust) {
    mkdirSync(join(path, '..'), { recursive: true })
    writeFileSync(path, rust)
  }
  say(`${icons.files.size} icons, ${Object.keys(Brand).length} brands, the vocabularies and the seal's letters`)
}
