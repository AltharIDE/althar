/*
 * Writes the shapes of the cards a thread keeps whole in Rust, apps/runtime/crates/store/src/items/whole.rs
 * (docs/plans/native/runtime.md, task 10), from the contract's schemas of them, which `WHOLE_CARDS` of
 * src/store/threads/itemContent.ts names.
 *
 *   bun scripts/rustCards.ts           writes the file
 *   bun scripts/rustCards.ts --check   fails, naming it, where the file isn't what it would write
 *
 * A shape says what a field holds and in which order the fields of an object are read, which is the order they are
 * written back in. What a schema checks beyond that (a name's length, an hour's words) isn't in it: the window holds a
 * card to the contract as it reads it.
 */
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'

import { SchemaAST } from 'effect'

import { WHOLE_CARDS } from '../src/store/threads/itemContent'

const root = join(import.meta.dirname, '../../..')
const target = join(root, 'apps/runtime/crates/store/src/items/whole.rs')

/** The shapes named so far, by what they say, so one said twice is written once. */
const named = new Map<string, string>()
const declared: Array<string> = []

const constant = (words: ReadonlyArray<string>) => words.map((word) => word.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toUpperCase()).join('_')

const literalsOf = (types: ReadonlyArray<SchemaAST.AST>) => types.flatMap((type) => (SchemaAST.isLiteral(type) ? [type.literal] : []))

/** What a type is read as, in Rust; the types of an object's fields and a list's entries named where they are declared. */
const shapeOf = (type: SchemaAST.AST, path: ReadonlyArray<string>): string => {
  if (type.encoding !== undefined) throw new Error(`${path.join('.')} is read as another type than it is kept as: say how.`)
  if (SchemaAST.isString(type)) return 'Shape::Text'
  if (SchemaAST.isNumber(type)) return 'Shape::Number'
  if (SchemaAST.isBoolean(type)) return 'Shape::Flag'
  if (SchemaAST.isNull(type)) return 'Shape::Null'
  if (SchemaAST.isUnknown(type)) return 'Shape::Any'
  if (SchemaAST.isLiteral(type)) return shapeOfLiterals([type.literal], path)
  if (SchemaAST.isUnion(type)) {
    const types = type.types.filter((one) => !SchemaAST.isUndefined(one))
    if (types.length === 1) return shapeOf(types[0]!, path)
    const literals = literalsOf(types)
    if (literals.length === types.length) return shapeOfLiterals(literals, path)
    return `Shape::AnyOf(&[${types.map((one, at) => shapeOf(one, SchemaAST.isObjects(one) ? [...path, tagOf(one) ?? String(at)] : path)).join(', ')}])`
  }
  if (SchemaAST.isArrays(type) && type.elements.length === 0 && type.rest.length === 1)
    return `Shape::List(&${shapeOf(type.rest[0]!, path)})`
  if (SchemaAST.isObjects(type)) {
    const [every] = type.indexSignatures
    if (every !== undefined && type.propertySignatures.length === 0) return `Shape::Every(&${shapeOf(every.type, path)})`
    if (every !== undefined) throw new Error(`${path.join('.')} has fields and any others besides: say how.`)
    const fields = type.propertySignatures.map((field) => {
      const inside = [...path, String(field.name)]
      // A field of Althar's own beside the card's (`kept`): one of another shape reads as absent.
      const given = SchemaAST.isUnion(field.type) ? field.type.types.find((one) => !SchemaAST.isUndefined(one)) : undefined
      if (given?.encoding !== undefined && SchemaAST.isString(given)) return `kept("${String(field.name)}", Shape::Text)`
      const kind = field.type.context?.isOptional === true ? 'maybe' : 'must'
      return `${kind}("${String(field.name)}", ${shapeOf(field.type, inside)})`
    })
    return `Shape::Only(${name(`&[\n${fields.map((field) => `    ${field},\n`).join('')}]`, path)})`
  }
  throw new Error(`${path.join('.')} is a ${type._tag}, which no shape says yet.`)
}

/** What tells one object of a union from another: the word its first field always says. */
const tagOf = (type: SchemaAST.Objects) => {
  const first = type.propertySignatures[0]?.type
  return first !== undefined && SchemaAST.isLiteral(first) ? String(first.literal) : undefined
}

const shapeOfLiterals = (literals: ReadonlyArray<SchemaAST.LiteralValue>, path: ReadonlyArray<string>): string => {
  if (literals.every((one) => typeof one === 'string')) return `Shape::Words(&[${literals.map((one) => JSON.stringify(one)).join(', ')}])`
  if (literals.every((one) => typeof one === 'number')) return `Shape::Numbers(&[${literals.map((one) => `${one}.0`).join(', ')}])`
  if (literals.every((one) => one === true)) return 'Shape::Yes'
  throw new Error(`${path.join('.')} is one of ${literals.join(', ')}, which no shape says yet.`)
}

const name = (fields: string, path: ReadonlyArray<string>) => {
  const had = named.get(fields)
  if (had !== undefined) return had
  const chosen = constant(path)
  if ([...named.values()].includes(chosen)) throw new Error(`Two shapes are named ${chosen}.`)
  named.set(fields, chosen)
  declared.push(`${path.length === 1 ? 'pub(super) ' : ''}const ${chosen}: &[Field] = ${fields};`)
  return chosen
}

for (const [kind, schema] of Object.entries(WHOLE_CARDS)) {
  const type: SchemaAST.AST = schema.ast
  if (shapeOf(type, [kind]) !== `Shape::Only(${constant([kind])})`) throw new Error(`${kind} is what another card is: name it by that.`)
}

const from = (file: string) => relative(root, file).replaceAll('\\', '/')
const text = `// Written by ${from(join(import.meta.dirname, 'rustCards.ts'))} from the contract's cards. Don't edit it: run the script.
//! The cards Althar writes whole from a record, as the contract has them: which fields each has, in what order, and what
//! each holds.

use super::shape::{Field, Shape, kept, maybe, must};

${declared.join('\n\n')}
`

const was = existsSync(target) ? readFileSync(target, 'utf8') : undefined
if (process.argv.includes('--check')) {
  if (was !== text) {
    console.error(`stale: ${from(target)} isn't what the contract's cards say now.`)
    console.error('Run bun scripts/rustCards.ts in packages/runtime to write it again.')
    process.exit(1)
  }
} else if (was !== text) writeFileSync(target, text)
process.stdout.write(
  `${Object.keys(WHOLE_CARDS).length} cards${process.argv.includes('--check') ? ', current' : was === text ? ', unchanged' : `, written to ${from(target)}`}\n`,
)
