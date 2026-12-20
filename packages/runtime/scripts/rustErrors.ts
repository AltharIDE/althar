/*
 * Writes the kit's error codes in Rust, apps/runtime/crates/kit/src/errors/codes.rs (docs/plans/native/runtime.md, 1.4
 * and 6, task 4), from the TypeScript that has them: the contract's `ErrorCode` (packages/contracts/src/versions/
 * errorCodes.ts), walked as the schema it is, and the runtime's tables of codes (src/kit/errors/errorCodes.ts): the word
 * `NotFound` says for each kind of thing, the codes that need no fact, and those an error carries whole.
 *
 *   bun scripts/rustErrors.ts           writes the file
 *   bun scripts/rustErrors.ts --check   fails, naming it, where the file isn't what it would write
 *
 * How the schema becomes Rust:
 *
 * - `ErrorCode` is an enum told apart by `_tag`, a variant for each code, with its facts as fields in the struct's
 *   order and named as the wire names them, so it writes the same JSON as the contract's encoding, key for key. A tag
 *   it doesn't know reads as `Unknown`, which is never sent, as the contract never sends its fallback.
 * - A fact left out where it is absent (`Schema.optional`) is an `Option`, left out when `None`; there, as in the
 *   contract, null is no value. `Int` is `i64`, `Number` an `f64` written as JavaScript writes it, an array a `Vec`.
 * - Words a newer workspace may add to (`OpenLiterals`) are an enum each, with `Unknown` for one this release doesn't
 *   know: named as the contract's constant for them, where it has one, else by the code and the fact (`PersonRequiredWhy`).
 * - What the schema says is read from the schema; only the names of those constants and the doc comments are read from
 *   the source, by name.
 */
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'

import { ErrorCode } from '@althar/contracts'
import { SchemaAST } from 'effect'

import { BARE, CARRIED, gone } from '../src/kit/errors/errorCodes'

const root = join(import.meta.dirname, '../../..')
const contractFile = join(root, 'packages/contracts/src/versions/errorCodes.ts')
const runtimeFile = join(root, 'packages/runtime/src/kit/errors/errorCodes.ts')
const target = join(root, 'apps/runtime/crates/kit/src/errors/codes.rs')

const contractSource = readFileSync(contractFile, 'utf8')
const runtimeSource = readFileSync(runtimeFile, 'utf8')

// ---------------------------------------------------------------------------------------------------------------------
// Doc comments, read from the source by name

/** The lines of a comment's text, without its stars and the blank lines around it. */
const commentLines = (body: string): Array<string> => {
  const lines = body.split('\n').map((line) => line.replace(/^\s*\*? ?/, '').trimEnd())
  while (lines[0] === '') lines.shift()
  while (lines.at(-1) === '') lines.pop()
  return lines
}

/** The doc comment (`/** … *\/`) that ends just before `at` in `source`, if one does. */
const docBefore = (source: string, at: number): Array<string> => {
  const before = source.slice(0, at).trimEnd()
  if (!before.endsWith('*/')) return []
  const start = before.lastIndexOf('/**')
  const body = start === -1 ? '' : before.slice(start + 3, -2)
  // Only one comment: a plain one (`/* … */`) ending there has no doc comment of its own.
  if (start === -1 || body.includes('*/')) return []
  return commentLines(body)
}

/** The contract's constants of open words, by name: what each is, in its doc comment. */
const constants = new Map<string, Array<string>>()
for (const match of contractSource.matchAll(/const (\w+) = OpenLiterals\(/g))
  constants.set(match[1]!, docBefore(contractSource, match.index))

/** Where a code is declared in the contract's union: from its struct (or `bare`) to the next code's. */
const spanOf = (tag: string): { readonly start: number; readonly end: number } => {
  const literal = contractSource.indexOf(`_tag: Schema.Literal('${tag}')`)
  const start = literal === -1 ? contractSource.indexOf(`bare('${tag}')`) : contractSource.lastIndexOf('Schema.Struct(', literal)
  if (start === -1) throw new Error(`${tag} isn't declared in ${contractFile} as a struct or a bare code.`)
  const next = /\n\s*(?:\/\*\*|Schema\.Struct\(|bare\(|\],\n\s*'Unknown')/g
  next.lastIndex = start + 1
  const end = next.exec(contractSource)?.index ?? contractSource.length
  return { start, end }
}

/** The name of the contract's constant a code's fact is, where it is one: `why: TaskRefusal`. */
const constantOf = (tag: string, field: string): string | undefined => {
  const { start, end } = spanOf(tag)
  const declared = new RegExp(`\\b${field}: (?:Schema\\.optional\\()?(?:Schema\\.Array\\()?(\\w+)\\b`).exec(
    contractSource.slice(start, end),
  )
  const name = declared?.[1]
  return name !== undefined && constants.has(name) ? name : undefined
}

/** The doc comment of the runtime's table `name`. */
const runtimeDoc = (name: string): Array<string> => {
  const at = new RegExp(`(?:export )?const ${name}\\b`).exec(runtimeSource)
  if (at === null) throw new Error(`${runtimeFile} has no ${name}.`)
  return docBefore(runtimeSource, at.index)
}

/** The comment at the top of the contract's module, which says what a code is. */
const moduleDoc = commentLines(/\/\*\n([\s\S]*?)\*\//.exec(contractSource)?.[1] ?? '')

// ---------------------------------------------------------------------------------------------------------------------
// The schema, walked

/** Words a newer workspace may add to: those this release knows, and what one it doesn't reads as. */
interface Words {
  readonly name: string
  readonly literals: ReadonlyArray<string>
  readonly fallback: string
  readonly doc: ReadonlyArray<string>
}

type Fact =
  | { readonly kind: 'string' | 'int' | 'number' | 'boolean' }
  | { readonly kind: 'array'; readonly of: Fact }
  | { readonly kind: 'words'; readonly words: Words }

interface Field {
  readonly name: string
  readonly optional: boolean
  readonly fact: Fact
}

interface Code {
  readonly tag: string
  readonly fields: ReadonlyArray<Field>
  readonly doc: ReadonlyArray<string>
}

const pascal = (text: string): string =>
  text
    .replace(/([a-z0-9])([A-Z])/g, '$1_$2')
    .split('_')
    .filter((word) => word !== '')
    .map((word) => word[0]!.toUpperCase() + word.slice(1).toLowerCase())
    .join('')

const snake = (text: string): string => text.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase()

/** Each set of words, by its name in Rust, in the order the codes first use them. */
const wordSets = new Map<string, Words>()

/** Whether a type is an integer: a number checked with `isInt`. */
const isInt = (ast: SchemaAST.AST): boolean =>
  (ast.checks ?? []).some((check) => {
    const representation = check.annotations?.['representation'] as { readonly id?: unknown } | undefined
    return representation?.id === 'effect/schema/isInt'
  })

/** The string literals a type is: one, or a union of them. */
const literalsOf = (ast: SchemaAST.AST): ReadonlyArray<string> | undefined => {
  const members = SchemaAST.isUnion(ast) ? ast.types : [ast]
  const literals = members.flatMap((member) =>
    SchemaAST.isLiteral(member) && typeof member.literal === 'string' && member.encoding === undefined ? [member.literal] : [],
  )
  return literals.length === members.length ? literals : undefined
}

const factOf = (tag: string, field: string, ast: SchemaAST.AST): Fact => {
  if (SchemaAST.isString(ast) && ast.checks === undefined) return { kind: 'string' }
  if (SchemaAST.isNumber(ast)) {
    if (ast.checks === undefined) return { kind: 'number' }
    if (ast.checks.length === 1 && isInt(ast)) return { kind: 'int' }
  }
  if (SchemaAST.isBoolean(ast)) return { kind: 'boolean' }
  if (SchemaAST.isArrays(ast) && ast.elements.length === 0 && ast.rest.length === 1)
    return { kind: 'array', of: factOf(tag, field, ast.rest[0]!) }
  // OpenLiterals: the literals known, then the one any other string decodes to, which is never encoded.
  if (SchemaAST.isUnion(ast) && ast.types.length === 2) {
    const [known, other] = ast.types as unknown as [SchemaAST.AST, SchemaAST.AST]
    const literals = literalsOf(known)
    if (literals !== undefined && SchemaAST.isLiteral(other) && typeof other.literal === 'string' && other.encoding !== undefined) {
      const constant = constantOf(tag, field)
      const name = constant ?? `${tag}${pascal(field)}`
      const words: Words = {
        name,
        literals,
        fallback: other.literal,
        doc: constant === undefined ? [`What \`${tag}\` says in its \`${field}\`.`] : constants.get(constant)!,
      }
      const was = wordSets.get(name)
      if (was === undefined) wordSets.set(name, words)
      else if (was.literals.join() !== literals.join())
        throw new Error(`${name} is two sets of words: ${was.literals.join()} and ${literals.join()}.`)
      return { kind: 'words', words: was ?? words }
    }
  }
  throw new Error(`${tag}'s ${field} is a ${ast._tag} this script doesn't write in Rust yet: teach it, in factOf.`)
}

const codes: Array<Code> = []
let fallbackTag: string | undefined
for (const member of (ErrorCode.ast as SchemaAST.Union).types) {
  if (!SchemaAST.isObjects(member) || member.indexSignatures.length > 0)
    throw new Error(`A member of ErrorCode isn't a struct: ${member._tag}.`)
  const [tagged, ...facts] = member.propertySignatures
  const tag = tagged !== undefined && tagged.name === '_tag' && SchemaAST.isLiteral(tagged.type) ? tagged.type.literal : undefined
  if (typeof tag !== 'string') throw new Error('A member of ErrorCode says its _tag first, as a string literal.')
  // The member a code this release doesn't know decodes to, which is never encoded.
  if (member.encoding !== undefined) {
    fallbackTag = tag
    continue
  }
  const fields = facts.map((property): Field => {
    const name = String(property.name)
    const optional = SchemaAST.isOptional(property.type)
    let type = property.type
    if (optional) {
      // Schema.optional(X) is X or undefined, with its key left out where it is undefined.
      const present = SchemaAST.isUnion(type) ? type.types.filter((one) => !SchemaAST.isUndefined(one)) : [type]
      if (present.length !== 1) throw new Error(`${tag}'s ${name} is optional as this script doesn't read yet.`)
      type = present[0]!
    }
    return { name, optional, fact: factOf(tag, name, type) }
  })
  codes.push({ tag, fields, doc: docBefore(contractSource, spanOf(tag).start) })
}
if (fallbackTag !== 'Unknown') throw new Error(`ErrorCode's fallback is ${fallbackTag}, where the Rust reads Unknown.`)

// ---------------------------------------------------------------------------------------------------------------------
// Rust

const KEYWORDS = new Set(
  'as async await break const continue crate do dyn else enum extern false fn for gen if impl in let loop macro match mod move mut priv pub ref return self static struct super trait true try type typeof unsafe unsized use virtual where while yield abstract become box final override'.split(
    ' ',
  ),
)

const fieldName = (name: string): string => (KEYWORDS.has(snake(name)) ? `r#${snake(name)}` : snake(name))

const rustType = (fact: Fact): string => {
  switch (fact.kind) {
    case 'string':
      return 'String'
    case 'int':
      return 'i64'
    case 'number':
      return 'f64'
    case 'boolean':
      return 'bool'
    case 'array':
      return `Vec<${rustType(fact.of)}>`
    case 'words':
      return fact.words.name
  }
}

const docs = (lines: ReadonlyArray<string>, indent: string): Array<string> =>
  lines.map((line) => (line === '' ? `${indent}///` : `${indent}/// ${line}`))

const quote = (text: string): string => JSON.stringify(text)

/** A field of a code: its doc-free declaration, with what serde needs to write it as the wire does. */
const fieldLines = (field: Field): Array<string> => {
  const lines: Array<string> = []
  const name = fieldName(field.name)
  if (name.replace(/^r#/, '') !== field.name) lines.push(`        #[serde(rename = ${quote(field.name)})]`)
  // Each attribute short enough that rustfmt keeps it on its line.
  if (field.optional)
    lines.push('        #[serde(default, deserialize_with = "present")]', '        #[serde(skip_serializing_if = "Option::is_none")]')
  if (field.fact.kind === 'number') lines.push(`        #[serde(serialize_with = "${field.optional ? 'some_number' : 'number'}")]`)
  const type = rustType(field.fact)
  lines.push(`        ${name}: ${field.optional ? `Option<${type}>` : type},`)
  return lines
}

const codeLines = (code: Code): Array<string> => {
  const said = code.fields.find((field) => field.fact.kind === 'words')
  const doc =
    code.doc.length > 0
      ? code.doc
      : [`\`${code.tag}\`${said?.fact.kind === 'words' ? `: ${said.name}, as \`${said.fact.words.name}\` says it` : ''}.`]
  const lines = docs(doc, '    ')
  if (code.fields.length === 0) return [...lines, `    ${code.tag},`]
  const fields = code.fields.map(fieldLines)
  // On one line where rustfmt puts it there: fields with no attribute, whose body is at most its struct_variant_width
  // (35) and whose line fits its width (100). It does so as every variant has a doc comment, so none is on a line alone.
  const body = fields.map((one) => one.at(-1)!.trim().replace(/,$/, '')).join(', ')
  const line = `    ${code.tag} { ${body} },`
  if (fields.every((one) => one.length === 1) && body.length <= 35 && line.length <= 100) return [...lines, line]
  return [...lines, `    ${code.tag} {`, ...fields.flat(), '    },']
}

/** How serde names the words of a set: all at once where its rule names them all as serde_derive does, else each. */
const renameRule = (literals: ReadonlyArray<string>): string | undefined => {
  const snakeCase = (variant: string) => variant.replace(/(?!^)([A-Z])/g, '_$1').toLowerCase()
  if (literals.every((literal) => snakeCase(pascal(literal)) === literal)) return 'snake_case'
  const camelCase = (variant: string) => variant[0]!.toLowerCase() + variant.slice(1)
  if (literals.every((literal) => camelCase(pascal(literal)) === literal)) return 'camelCase'
  return undefined
}

const wordsLines = (words: Words): Array<string> => {
  const variants = words.literals.map(pascal)
  if (new Set([...variants, 'Unknown']).size !== variants.length + 1)
    throw new Error(`${words.name}'s words don't make distinct names in Rust: ${variants.join()}.`)
  const rule = renameRule(words.literals)
  return [
    ...docs([...words.doc, '', `A newer workspace may say others: one this release doesn't know reads as \`Unknown\`.`], ''),
    '#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]',
    ...(rule === undefined ? [] : [`#[serde(rename_all = "${rule}")]`]),
    `pub enum ${words.name} {`,
    ...words.literals.flatMap((literal, at) => [
      ...(rule === undefined ? [`    #[serde(rename = ${quote(literal)})]`] : []),
      `    ${variants[at]},`,
    ]),
    `    /// One a newer workspace says that this release doesn't know: read as \`${words.fallback}\`, and never sent.`,
    '    #[serde(other, skip_serializing)]',
    '    Unknown,',
    '}',
    '',
    `impl ${words.name} {`,
    `    /// The word as the wire has it, and \`${words.fallback}\` for one this release doesn't know.`,
    "    pub fn as_str(self) -> &'static str {",
    '        match self {',
    ...words.literals.map((literal, at) => `            Self::${variants[at]} => ${quote(literal)},`),
    `            Self::Unknown => ${quote(words.fallback)},`,
    '        }',
    '    }',
    '}',
  ]
}

const goneWords = wordSets.get('Gone')
if (goneWords === undefined) throw new Error("NotFound's what is no longer the contract's Gone: say which words the runtime's table names.")
const goneVariant = (word: string): string => {
  if (!goneWords.literals.includes(word)) throw new Error(`The runtime's gone names ${word}, which Gone doesn't list.`)
  return `Gone::${pascal(word)}`
}

const tags = new Set(codes.map((code) => code.tag))
const tagList = (name: string, list: ReadonlyArray<string>): Array<string> => {
  for (const tag of list) if (!tags.has(tag)) throw new Error(`The runtime's ${name} names ${tag}, which ErrorCode doesn't list.`)
  return [...docs(runtimeDoc(name), ''), `pub const ${name}: &[&str] = &[`, ...list.map((tag) => `    ${quote(tag)},`), '];']
}

const from = (file: string) => relative(root, file)
const text = [
  `// Written by ${from(join(import.meta.dirname, 'rustErrors.ts'))} from ${from(contractFile)} and`,
  `// ${from(runtimeFile)}. Don't edit it: run the script.`,
  `//! The codes of the errors the runtime tells a client of, as the contract has them, and the runtime's tables of them.`,
  '',
  'use serde::{Deserialize, Serialize};',
  '',
  'use super::json::{number, present, some_number};',
  '',
  ...docs(moduleDoc, ''),
  '#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]',
  '#[serde(tag = "_tag")]',
  '// A code is made once and sent, never kept in bulk, so that one has more facts than another is no matter.',
  '#[allow(clippy::large_enum_variant)]',
  'pub enum ErrorCode {',
  ...codes.flatMap(codeLines),
  "    /// A code a newer workspace has that this release doesn't know: read, and never sent.",
  '    #[serde(other, skip_serializing)]',
  '    Unknown,',
  '}',
  '',
  'impl ErrorCode {',
  "    /// The code's name, its `_tag`, and `Unknown` for one this release doesn't know.",
  "    pub fn tag(&self) -> &'static str {",
  '        match self {',
  ...codes.map((code) => `            Self::${code.tag}${code.fields.length === 0 ? '' : ' { .. }'} => ${quote(code.tag)},`),
  '            Self::Unknown => "Unknown",',
  '        }',
  '    }',
  '}',
  ...[...wordSets.values()].flatMap((words) => ['', ...wordsLines(words)]),
  '',
  ...docs(runtimeDoc('gone'), ''),
  'pub const GONE: &[(&str, Gone)] = &[',
  ...Object.entries(gone).map(([kind, word]) => `    (${quote(kind)}, ${goneVariant(word)}),`),
  '];',
  '',
  ...tagList('BARE', BARE),
  '',
  ...tagList('CARRIED', CARRIED),
  '',
].join('\n')

// ---------------------------------------------------------------------------------------------------------------------
// Writing, or checking

const was = existsSync(target) ? readFileSync(target, 'utf8') : undefined
if (process.argv.includes('--check')) {
  if (was !== text) {
    console.error(`stale: ${from(target)} isn't what ${from(contractFile)} and ${from(runtimeFile)} say now.`)
    console.error('Run bun scripts/rustErrors.ts in packages/runtime to write it again, and make the Rust that uses it agree.')
    process.exit(1)
  }
} else if (was !== text) writeFileSync(target, text)
process.stdout.write(
  `${codes.length} codes (${codes.filter((code) => code.fields.length === 0).length} bare) and ${wordSets.size} sets of words` +
    `${process.argv.includes('--check') ? ', current' : was === text ? ', unchanged' : `, written to ${from(target)}`}\n`,
)
