/*
 * Writes what the runtime's domain crate in Rust holds as data, apps/runtime/crates/domain/src/generated/, from this
 * package's own values (docs/plans/native/runtime.md, 1.2): it imports the domain and walks what it exports, so the
 * Rust has what the TypeScript has, not what a reading of its text guessed.
 *
 *   bun scripts/rust.ts           writes the files
 *   bun scripts/rust.ts --check   writes nothing, and fails, naming them, where they aren't what it would write
 *
 * How the domain becomes Rust (the crate's lib.rs says how it is read):
 *
 * - Each vocabulary (a `Schema.Literals` it exports) is an enum through the crate's `vocabulary!`, its words in their
 *   order, each a variant written as its word; the lifecycles' own states (`NodeAttemptState`) are among them.
 * - Each lifecycle is a static `Lifecycle` through `lifecycle!`: its name, where it starts and its edges, in their
 *   order, by the variants of the vocabulary whose words are its states.
 * - Each kind of id in `Ids` is a kind through `id_kinds!`, with its prefix and its brand, in their order.
 * - Its doc comments go with them: an export's, a word's in its list, and a file's opening comment, read from the
 *   source by name, since the values don't carry them.
 * - What the domain does with them is the crate's own, written by hand (`BY_HAND` names where), and what it checks by
 *   hand, an id's pattern and a timestamp's, this holds to the TypeScript's, failing where either has moved.
 *
 * The files come out as rustfmt leaves them: the data sits in the macros' braces, which rustfmt doesn't lay out, and
 * the rest is written as it would write it, so `cargo fmt --check` passes on them without rustfmt here.
 */
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { basename, join, relative } from 'node:path'

import { Schema } from 'effect'

import * as Domain from '../src/index'

const check = process.argv.includes('--check')

const domain = join(import.meta.dirname, '..')
const repository = join(domain, '../..')
const crate = join(repository, 'apps/runtime/crates/domain')
const generated = join(crate, 'src/generated')

/** What the domain exports that the crate has by hand, and where, or why it hasn't. */
const BY_HAND: Readonly<Record<string, string>> = {
  Timestamp: 'time.rs: Timestamp, its pattern held to the TypeScript by this script',
  now: "time.rs: Timestamp::from_millis, of the time the caller's clock reads",
  newId: 'ids.rs: IdGenerator::new_id, made as SecureRandom.uuidV7 makes them (uuid.rs)',
  canTransition: 'lifecycle.rs: Lifecycle::can_transition',
  isTerminal: 'lifecycle.rs: Lifecycle::is_terminal',
  transition: 'lifecycle.rs: Lifecycle::transition',
  InvalidTransition: 'lifecycle.rs: InvalidTransition',
  CommandEnvelope: "not in the crate yet: it arrives with the store's commands (althar-record), its payload as JSON",
}

// ---------------------------------------------------------------------------------------------------------------------
// The source, for what the values don't carry: where each export is, and its doc comments.

interface Source {
  /** Its path from the repository's root, as the generated files name it. */
  readonly path: string
  readonly text: string
}

const walk = (folder: string): ReadonlyArray<string> =>
  readdirSync(folder, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? walk(join(folder, entry.name)) : entry.name.endsWith('.ts') ? [join(folder, entry.name)] : [],
  )

const sources: ReadonlyArray<Source> = walk(join(domain, 'src'))
  .toSorted()
  // Its path with forward slashes on every platform, so the files say the same on Windows.
  .map((file) => ({ path: relative(repository, file).replaceAll('\\', '/'), text: readFileSync(file, 'utf8') }))

/** Where an export is made: its file, and where in it. */
interface Made {
  readonly source: Source
  readonly at: number
}

const madeAt = (name: string): Made => {
  const found = sources.flatMap((source) => {
    const match = new RegExp(`^export const ${name}\\b`, 'm').exec(source.text)
    return match === null ? [] : [{ source, at: match.index }]
  })
  const [made] = found
  if (made === undefined || found.length > 1) throw new Error(`${name}: not made once with \`export const\` in src/`)
  return made
}

/** The lines of a comment, without its delimiters, its stars, or blank lines at either end. */
const commentLines = (comment: string): ReadonlyArray<string> => {
  const lines = comment
    .replace(/^\/\*\*?/, '')
    .replace(/\*\/$/, '')
    .split('\n')
    .map((line) => line.replace(/^\s*\*(?: |$)/, '').trimEnd())
    .map((line) => (line.trim() === '' ? '' : line))
  const first = lines.findIndex((line) => line !== '')
  const last = lines.findLastIndex((line) => line !== '')
  return first === -1 ? [] : lines.slice(first, last + 1).map((line) => line.trim())
}

/** The doc comment right before `at`, where there is one. */
const docBefore = (text: string, at: number): ReadonlyArray<string> => {
  const before = text.slice(0, at).trimEnd()
  if (!before.endsWith('*/')) return []
  const start = before.lastIndexOf('/**')
  if (start === -1 || before.lastIndexOf('/*') !== start) return []
  return commentLines(before.slice(start))
}

/** An export's doc comment. */
const docOf = (name: string): ReadonlyArray<string> => {
  const { source, at } = madeAt(name)
  return docBefore(source.text, at)
}

/** The doc comment of each word in a vocabulary's list that has one, by its word. */
const wordDocs = (name: string): ReadonlyMap<string, ReadonlyArray<string>> => {
  const { source, at } = madeAt(name)
  // Its list, to the bracket that closes it: no word holds one.
  const span = source.text.slice(at, source.text.indexOf('])', at))
  const docs = new Map<string, ReadonlyArray<string>>()
  for (const match of span.matchAll(/\/\*\*[\s\S]*?\*\/\s*'([a-z_]+)'/g))
    docs.set(match[1] ?? '', commentLines(match[0].replace(/\s*'[a-z_]+'$/, '')))
  const comments = span.match(/\/\*\*/g)?.length ?? 0
  if (comments !== docs.size) throw new Error(`${name}: a doc comment in its list stands before no word`)
  return docs
}

/** A file's opening comment, `/*` and not a doc comment, which says what the file is. */
const fileDoc = (source: Source): ReadonlyArray<string> => {
  const match = /^\/\*\n[\s\S]*?\*\//m.exec(source.text)
  return match === null ? [] : commentLines(match[0])
}

// ---------------------------------------------------------------------------------------------------------------------
// The values.

interface Vocabulary {
  readonly name: string
  readonly words: ReadonlyArray<string>
}

interface Lifecycle {
  readonly name: string
  readonly lifecycle: Domain.Lifecycle<string>
  /** The vocabulary of its states. */
  readonly states: Vocabulary
}

const isVocabulary = (value: unknown): value is { readonly literals: ReadonlyArray<string> } =>
  Schema.isSchema(value) &&
  'literals' in value &&
  Array.isArray(value.literals) &&
  value.literals.every((word: unknown) => typeof word === 'string')

const isLifecycle = (value: unknown): value is Domain.Lifecycle<string> =>
  typeof value === 'object' && value !== null && !Schema.isSchema(value) && 'name' in value && 'starts' in value && 'edges' in value

const exported = Object.entries(Domain)
const idSchemas = new Map<unknown, string>(Object.values(Domain.Ids).map((kind) => [kind.schema, kind.schema.identifier]))

const vocabularies: Array<Vocabulary> = []
const lifecycleValues: Array<[string, Domain.Lifecycle<string>]> = []
const unaccounted: Array<string> = []
for (const [name, value] of exported) {
  if (isVocabulary(value)) vocabularies.push({ name, words: value.literals })
  else if (isLifecycle(value)) lifecycleValues.push([name, value])
  else if (name === 'Ids') continue
  else if (idSchemas.has(value)) {
    if (idSchemas.get(value) !== name) throw new Error(`${name}: the id schema of ${idSchemas.get(value)}, exported under another name`)
  } else if (!(name in BY_HAND)) unaccounted.push(name)
}
if (unaccounted.length > 0)
  throw new Error(
    `@althar/domain exports ${unaccounted.join(', ')}, which this script neither generates nor names in BY_HAND, where the crate has it by hand.`,
  )

for (const { name, words } of vocabularies) {
  if (words.length === 0 || new Set(words).size !== words.length) throw new Error(`${name}: its words are none, or one twice`)
  for (const word of words)
    if (!/^[a-z]+(_[a-z]+)*$/.test(word)) throw new Error(`${name}: ${JSON.stringify(word)} isn't a word in snake_case`)
}

const lifecycles: ReadonlyArray<Lifecycle> = lifecycleValues.map(([name, lifecycle]) => {
  const states = Object.keys(lifecycle.edges)
  const same = (vocabulary: Vocabulary) =>
    vocabulary.words.length === states.length && states.every((state) => vocabulary.words.includes(state))
  const matching = vocabularies.filter(same)
  const [vocabulary] = matching
  if (vocabulary === undefined || matching.length > 1)
    throw new Error(`${name}: its states are the words of ${matching.length === 0 ? 'no vocabulary' : 'more than one vocabulary'}`)
  for (const state of [...lifecycle.starts, ...Object.values(lifecycle.edges).flat()])
    if (!states.includes(state)) throw new Error(`${name}: ${state} is drawn, and no state of it`)
  return { name, lifecycle, states: vocabulary }
})

/** A schema's pattern, as `Schema.isPattern` keeps it on its check. */
const patternOf = (schema: Schema.Top): string => {
  const patterns = (schema.ast.checks ?? []).flatMap((check) => {
    const representation = check.annotations?.representation as
      | { id?: unknown; payload?: { source?: unknown; flags?: unknown } }
      | undefined
    return representation?.id === 'effect/schema/isPattern' && representation.payload?.flags === ''
      ? [String(representation.payload.source)]
      : []
  })
  const [pattern] = patterns
  if (pattern === undefined || patterns.length > 1) throw new Error('a schema checked by something else than one pattern')
  return pattern
}

const kinds = Object.entries(Domain.Ids).map(([key, kind]) => {
  if (!/^[a-z]{2,5}$/.test(kind.prefix)) throw new Error(`Ids.${key}: its prefix, ${kind.prefix}, isn't 2 to 5 letters`)
  if (patternOf(kind.schema) !== `^${kind.prefix}_[0-9a-f]{32}$`)
    throw new Error(`Ids.${key}: its pattern isn't ^${kind.prefix}_[0-9a-f]{32}$, which the crate's ids.rs checks by hand`)
  if (!/^[A-Z][A-Za-z]*Id$/.test(kind.schema.identifier)) throw new Error(`Ids.${key}: its brand isn't a name ending in Id`)
  return { key, prefix: kind.prefix, brand: kind.schema.identifier }
})
if (new Set(kinds.map((kind) => kind.prefix)).size !== kinds.length) throw new Error('Ids: two kinds share a prefix')

// The timestamp's pattern, which the crate's time.rs checks by hand.
const timeRs = readFileSync(join(crate, 'src/time.rs'), 'utf8')
const checkedByHand = /pub const TIMESTAMP_PATTERN: &str = r"([^"]*)";/.exec(timeRs)?.[1]
if (patternOf(Domain.Timestamp) !== checkedByHand)
  throw new Error(
    `Timestamp's pattern is ${patternOf(Domain.Timestamp)}, and the crate's time.rs checks ${checkedByHand ?? 'none'}: change its Timestamp::parse and TIMESTAMP_PATTERN with it.`,
  )

// ---------------------------------------------------------------------------------------------------------------------
// Rust.

const pascal = (text: string) =>
  text
    .split('_')
    .map((part) => (part[0] ?? '').toUpperCase() + part.slice(1))
    .join('')
const screaming = (camel: string) => camel.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toUpperCase()
const rustString = (text: string) => {
  if (!/^[\x20-\x7e]*$/.test(text)) throw new Error(`${JSON.stringify(text)}: only printable ASCII is written as a Rust string here`)
  return `"${text.replaceAll('\\', '\\\\').replaceAll('"', '\\"')}"`
}
const doc = (lines: ReadonlyArray<string>, indent: string) => lines.map((line) => `${indent}///${line === '' ? '' : ` ${line}`}\n`).join('')

const header = (source: string) =>
  `// Generated by packages/domain/scripts/rust.ts from ${source}.\n` +
  '// Never edit it by hand: change the TypeScript, and run `bun scripts/rust.ts` in packages/domain.\n'

const vocabularyRust = (vocabulary: Vocabulary) => {
  const docs = wordDocs(vocabulary.name)
  const own = docOf(vocabulary.name)
  const words = vocabulary.words
    .map((word) => `${doc(docs.get(word) ?? [], '        ')}        ${pascal(word)} = ${rustString(word)},\n`)
    .join('')
  return `vocabulary! {\n${doc(own.length > 0 ? own : [`The words of \`${vocabulary.name}\`.`], '    ')}    ${vocabulary.name} {\n${words}    }\n}\n`
}

const lifecycleRust = ({ name, lifecycle, states }: Lifecycle) => {
  const own = docOf(name)
  const edges = Object.entries(lifecycle.edges)
    .map(([from, to]) => `        ${pascal(from)} => [${to.map(pascal).join(', ')}],\n`)
    .join('')
  return (
    `lifecycle! {\n${doc(own.length > 0 ? own : [`The ${lifecycle.name} lifecycle.`], '    ')}` +
    `    ${screaming(name)}: ${states.name} = ${rustString(lifecycle.name)};\n` +
    `    starts [${lifecycle.starts.map(pascal).join(', ')}];\n` +
    `    edges {\n${edges}    }\n}\n`
  )
}

const idsRust = () =>
  `id_kinds! {\n${kinds.map((kind) => `    ${pascal(kind.key)} = ${rustString(kind.prefix)}, ${kind.brand}, ${rustString(kind.key)};\n`).join('')}}\n`

/** The crate's module of one of the domain's files: its name. */
const moduleOf = (source: Source) => basename(source.path, '.ts')

/** A file of the crate's from one of the domain's: what it says it is, the macros it uses, then each item in order. */
const fileRust = (source: Source) => {
  const items = [
    ...vocabularies.map((vocabulary) => ({ at: madeAt(vocabulary.name), rust: () => vocabularyRust(vocabulary) })),
    ...lifecycles.map((lifecycle) => ({ at: madeAt(lifecycle.name), rust: () => lifecycleRust(lifecycle) })),
    { at: madeAt('Ids'), rust: idsRust },
  ]
    .filter((item) => item.at.source === source)
    .toSorted((one, other) => one.at.at - other.at.at)
  if (items.length === 0) return undefined
  const here = (name: string) => madeAt(name).source === source
  const macros = [
    lifecycles.some((lifecycle) => here(lifecycle.name)) ? 'use crate::lifecycle::lifecycle;\n' : '',
    vocabularies.some((vocabulary) => here(vocabulary.name)) ? 'use crate::vocabulary::vocabulary;\n' : '',
    here('Ids') ? 'use crate::ids::id_kinds;\n' : '',
  ].join('')
  // The vocabularies of its lifecycles' states, from the other files that make them.
  const elsewhere = [
    ...new Set(
      lifecycles
        .filter((lifecycle) => here(lifecycle.name) && !here(lifecycle.states.name))
        .map((lifecycle) => moduleOf(madeAt(lifecycle.states.name).source)),
    ),
  ].toSorted()
  const states = elsewhere.map((module) => `use super::${module}::*;\n`).join('')
  const about = fileDoc(source)
  return (
    `${header(source.path)}\n` +
    (about.length > 0 ? `${about.map((line) => `//!${line === '' ? '' : ` ${line}`}\n`).join('')}\n` : '') +
    `${macros}\n` +
    (states === '' ? '' : `${states}\n`) +
    items.map((item) => item.rust()).join('\n')
  )
}

const files = new Map<string, string>()
for (const source of sources) {
  const rust = fileRust(source)
  if (rust !== undefined) files.set(`${moduleOf(source)}.rs`, rust)
}
const modules = [...files.keys()].map((file) => basename(file, '.rs')).toSorted()
files.set(
  'mod.rs',
  `${header('packages/domain/src')}\n` +
    '//! What packages/domain/scripts/rust.ts generates from `@althar/domain`: a module of each of its files that holds\n' +
    "//! vocabularies, lifecycles or kinds of id, each re-exported at the crate's root.\n\n" +
    modules.map((module) => `mod ${module};\n`).join('') +
    '\n' +
    modules.map((module) => `pub use ${module}::*;\n`).join(''),
)

// ---------------------------------------------------------------------------------------------------------------------
// Writing, or checking.

const stale = [...files].filter(([file, text]) => {
  const path = join(generated, file)
  return !existsSync(path) || readFileSync(path, 'utf8') !== text
})
const extra = existsSync(generated) ? readdirSync(generated).filter((file) => !files.has(file)) : []
const named = (file: string) => relative(repository, join(generated, file))
if (check) {
  if (stale.length > 0 || extra.length > 0) {
    for (const [file] of stale) console.error(`stale: ${named(file)}`)
    for (const file of extra) console.error(`not written by the script: ${named(file)}`)
    console.error('Run `bun scripts/rust.ts` in packages/domain to write them again.')
    process.exit(1)
  }
} else {
  mkdirSync(generated, { recursive: true })
  for (const file of extra) rmSync(join(generated, file))
  for (const [file, text] of stale) writeFileSync(join(generated, file), text)
}
const counted = (count: number) => `${count} ${count === 1 ? 'file' : 'files'}`
process.stdout.write(
  `${vocabularies.length} vocabularies, ${lifecycles.length} lifecycles and ${kinds.length} kinds of id: ` +
    `${stale.length + extra.length === 0 ? 'up to date' : `${counted(stale.length)} written, ${counted(extra.length)} removed`}\n`,
)
