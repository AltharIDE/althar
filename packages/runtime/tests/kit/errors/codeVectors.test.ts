import { ErrorCode, HeardCode } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { Option, Schema, SchemaAST } from 'effect'

import { lastLine } from '../../../src/kit/errors/errorCodes'

/*
 * The error codes as the contract writes and reads them, kept for the kit's Rust to write and read the same
 * (apps/runtime/crates/kit/tests/errors.rs; docs/plans/native/runtime.md, 4c). Every code is written with each word its
 * facts may say, with its facts all there and with those that may be left out left out, its keys given in another order
 * than the contract's: the text is `JSON.stringify` of the contract's encoding, byte for byte. Then what a client makes
 * of a code it can't read: a tag it doesn't know, a word it doesn't know, a fact of another shape, and null for a fact
 * that may be left out. And `lastLine`, which says what a program said.
 */

const kept = vectors(new URL('../../../../../apps/runtime/crates/kit/tests/vectors/codes.json', import.meta.url))

const encode = Schema.encodeUnknownSync(ErrorCode)
const decode = Schema.decodeUnknownOption(ErrorCode)
const heard = Schema.decodeUnknownSync(HeardCode)

/** What a client makes of a code, as the Rust is held to it: the tag it reads (null where it refuses the code), the text
 * it writes back (null where it won't send what it read), and the tag it hears in an error. */
const told = (input: unknown) => {
  const read = decode(input)
  let text: string | null = null
  if (Option.isSome(read))
    try {
      text = JSON.stringify(encode(read.value))
    } catch {
      text = null
    }
  return { read: Option.isSome(read) ? read.value._tag : null, text, heard: heard(input)._tag }
}

// Values each kind of fact takes in turn: text with what JSON escapes, whole numbers and fractions JavaScript writes
// its own way (2^60 as its shortest digits and zeros, 1e20 whole, 0.00001 as digits).
const TEXTS = [
  'main',
  'origin/main',
  'src/a "quoted" file.ts',
  'C:\\Users\\Ann\\repo',
  'line one\nline two\ttabbed\r',
  'Ünïcödé — ½ 😀',
  'control \u0001\u001f and \u007f',
  'line\u2028separator',
  '',
  'GitHub PR #12',
]
const INTS = [0, 1, 42, -7, 9_007_199_254_740_991, 1200, 3]
const NUMBERS = [0, 1, 1.5, 0.25, 1234.5678, 1_073_741_824, 2 ** 60, 1e20, 123_456_789.123, 0.001, 0.00001, 3, -2.5]

interface Field {
  readonly name: string
  readonly optional: boolean
  readonly type: SchemaAST.AST
}

/** The words a set of them knows: the literals before the one a word it doesn't know reads as. */
const wordsOf = (ast: SchemaAST.AST): ReadonlyArray<string> | undefined => {
  if (!SchemaAST.isUnion(ast) || ast.types.length !== 2) return undefined
  const known = ast.types[0]!
  const literals = SchemaAST.isUnion(known) ? known.types : [known]
  return literals.flatMap((literal) => (SchemaAST.isLiteral(literal) && typeof literal.literal === 'string' ? [literal.literal] : []))
}

/** The `at`th value a fact of this type takes. */
const valueOf = (type: SchemaAST.AST, at: number): unknown => {
  const words = wordsOf(type)
  if (words !== undefined) return words[at % words.length]
  if (SchemaAST.isString(type)) return TEXTS[at % TEXTS.length]
  if (SchemaAST.isNumber(type)) return type.checks === undefined ? NUMBERS[at % NUMBERS.length] : INTS[at % INTS.length]
  if (SchemaAST.isBoolean(type)) return at % 2 === 0
  if (SchemaAST.isArrays(type)) return Array.from({ length: at % 4 }, (_, one) => valueOf(type.rest[0]!, at + one))
  throw new Error(`A fact of a kind the vectors don't make yet: ${type._tag}.`)
}

/** How many values it takes for a fact to take each it can: each of its words, or each of the values above. */
const spread = (type: SchemaAST.AST): number => {
  if (SchemaAST.isArrays(type)) return spread(type.rest[0]!)
  const words = wordsOf(type)
  if (words !== undefined) return words.length
  if (SchemaAST.isString(type)) return TEXTS.length
  if (SchemaAST.isNumber(type)) return type.checks === undefined ? NUMBERS.length : INTS.length
  return 2
}

const codes = (ErrorCode.ast as SchemaAST.Union).types.flatMap((member) => {
  // The member a code this release doesn't know reads as, which is never sent.
  if (!SchemaAST.isObjects(member) || member.encoding !== undefined) return []
  const [tag, ...facts] = member.propertySignatures
  const fields = facts.map((property): Field => {
    const optional = SchemaAST.isOptional(property.type)
    const type =
      optional && SchemaAST.isUnion(property.type) ? property.type.types.find((one) => !SchemaAST.isUndefined(one))! : property.type
    return { name: String(property.name), optional, type }
  })
  return [{ tag: (tag!.type as SchemaAST.Literal).literal as string, fields }]
})

/** A code with its facts' `at`th values, those that may be left out there where `there` says, its keys in reverse. */
const sample = (tag: string, fields: ReadonlyArray<Field>, at: number, there: (field: number) => boolean) => {
  const entries: Array<[string, unknown]> = [['_tag', tag]]
  fields.forEach((field, index) => {
    if (!field.optional || there(index)) entries.push([field.name, valueOf(field.type, at + index)])
  })
  return Object.fromEntries(entries.reverse())
}

describe('error codes as vectors', () => {
  it('keeps what the contract writes of every code, and makes of one it can read only in part', () => {
    for (const { tag, fields } of codes) {
      const count = Math.max(1, ...fields.map((field) => spread(field.type)))
      const anyOptional = fields.some((field) => field.optional)
      for (let at = 0; at < count; at++) {
        // The first with all its facts and with none that may be left out; the rest with every other one.
        const ways =
          at === 0
            ? [['all', () => true] as const, ['least', () => false] as const]
            : [['some', (index: number) => (at + index) % 2 === 0] as const]
        for (const [way, there] of ways) {
          if (way !== 'all' && !anyOptional && at === 0) continue
          const input = sample(tag, fields, at, there)
          const said = told(input)
          assert.strictEqual(said.read, tag, `${tag} reads as itself`)
          assert.isNotNull(said.text, `${tag} is sent`)
          kept.vector(`write/${tag}/${at}/${way}`, input, said)
        }
      }
      // A word a newer workspace says, in each fact that says words: read, never sent again.
      fields.forEach((field, index) => {
        const words = wordsOf(field.type) ?? (SchemaAST.isArrays(field.type) ? wordsOf(field.type.rest[0]!) : undefined)
        if (words === undefined) return
        const input = {
          ...sample(tag, fields, 0, () => true),
          [field.name]: SchemaAST.isArrays(field.type) ? [words[0], 'newer_word'] : 'newer_word',
        }
        kept.vector(`newer/${tag}/${field.name}`, input, told(input))
        // A fact of another shape: the code doesn't read, and a client hears one it doesn't know.
        const other = { ...sample(tag, fields, 0, () => true), [field.name]: index % 2 === 0 ? 7 : { word: words[0] } }
        kept.vector(`shape/${tag}/${field.name}`, other, told(other))
      })
      for (const field of fields) {
        if (SchemaAST.isString(field.type) || SchemaAST.isNumber(field.type) || SchemaAST.isBoolean(field.type)) {
          const other = { ...sample(tag, fields, 1, () => true), [field.name]: SchemaAST.isString(field.type) ? 12 : 'twelve' }
          kept.vector(`shape/${tag}/${field.name}`, other, told(other))
        }
        if (field.optional) {
          const nulled = { ...sample(tag, fields, 0, () => true), [field.name]: null }
          kept.vector(`null/${tag}/${field.name}`, nulled, told(nulled))
        }
      }
    }
    // Codes a newer workspace has, or none at all.
    for (const [name, input] of [
      ['newer', { _tag: 'NewerThanThis', fact: 1 }],
      ['unknown', { _tag: 'Unknown' }],
      ['extra', { _tag: 'SessionRunning', extra: true }],
      ['extraFacts', { extra: [1], needed: 2, _tag: 'NoRoom', free: 1 }],
      ['untagged', { why: 'merged' }],
      ['tagNotText', { _tag: 7 }],
      ['notAnObject', 'SessionRunning'],
      ['null', null],
    ] as const)
      kept.vector(`read/${name}`, input, told(input))

    for (const [name, output] of [
      ['empty', ''],
      ['one', 'fatal: not a git repository'],
      ['trailing', 'error: one\n  fatal: two  \n\n'],
      ['crlf', 'one\r\ntwo\r\n'],
      ['spaces', '\uFEFF\u00A0 said \u3000'],
      ['nel', '\u0085x'],
      ['blank', ' \n\t\n'],
      ['tabs', 'a\n\tb\t'],
    ] as const)
      kept.vector(`lastLine/${name}`, output, lastLine(output))

    kept.kept()
  })
})
