import { readsAsPattern } from '@althar/contracts'
import { Schema, SchemaAST } from 'effect'

/*
 * What a tool's input is read with, as data: its Effect Schema written out, so that the Rust reads an input as the TypeScript
 * does and refuses it in the same words. The input the agent is listed isn't enough for that: a tool lists limits its reading
 * doesn't hold to, and holds to some it doesn't list. Only what the tools use is written; anything else is refused here, by
 * name, since the Rust would have to learn it first.
 */

/** A check on a value: what it expects, as a refusal says it, and the one thing it looks at. */
export type Check = { readonly expected: string } & (
  | { readonly integer: true }
  | { readonly least: number }
  | { readonly most: number }
  | { readonly between: readonly [number, number] }
  | { readonly pattern: string }
  /** Its field `value` has to read as a regular expression where its `match` is `matches`. */
  | { readonly readsAsPattern: 'value' }
)

/** What a value is read as. */
export type Takes = (
  | { readonly type: 'string' | 'number' | 'boolean' | 'null' | 'undefined' | 'unknown' }
  /** The value itself, read as `as` where it is read as another. */
  | { readonly type: 'literal'; readonly value: string | number | boolean; readonly as?: unknown }
  | { readonly type: 'list'; readonly of: Takes }
  | {
      readonly type: 'object'
      readonly fields: ReadonlyArray<readonly [name: string, takes: Takes, optional?: true]>
      readonly rest?: Takes
    }
  | { readonly type: 'one'; readonly of: ReadonlyArray<Takes> }
) & { readonly checks?: ReadonlyArray<Check> }

const payloadOf = (check: SchemaAST.Check<never>) =>
  check.annotations?.representation as { readonly id: string; readonly payload: Readonly<Record<string, unknown>> | null } | undefined

const checkOf = (check: SchemaAST.Check<never>): Check => {
  const expected = check.annotations?.expected
  if (WORDS.some((one) => one !== 'expected' && check.annotations?.[one] !== undefined))
    throw new Error('A check on a tool’s input says words of its own, not written here.')
  if (check._tag !== 'Filter' || check.aborted || typeof expected !== 'string')
    throw new Error('A tool’s input has a check not written here.')
  if (check.run === readsAsPattern.run) return { expected, readsAsPattern: 'value' }
  const said = payloadOf(check)
  switch (said?.id) {
    case 'effect/schema/isInt':
      return { expected, integer: true }
    case 'effect/schema/isMinLength':
      return { expected, least: said.payload?.minLength as number }
    case 'effect/schema/isMaxLength':
      return { expected, most: said.payload?.maxLength as number }
    case 'effect/schema/isBetween':
      if (said.payload?.exclusiveMinimum !== undefined || said.payload?.exclusiveMaximum !== undefined) break
      return { expected, between: [said.payload?.minimum as number, said.payload?.maximum as number] }
    case 'effect/schema/isPattern':
      if (said.payload?.flags !== '') break
      return { expected, pattern: said.payload.source as string }
  }
  throw new Error(`A tool’s input has a check not written here: ${expected}, ${JSON.stringify(said)}.`)
}

/** A literal read as another: what is sent, and what the call is given for it. */
const readAs = (ast: SchemaAST.AST): Takes => {
  const from = ast.encoding?.length === 1 ? ast.encoding[0]?.to : undefined
  if (from === undefined || !SchemaAST.isLiteral(from) || from.encoding !== undefined || typeof from.literal === 'bigint')
    throw new Error('A tool’s input is read by a change not written here.')
  return { type: 'literal', value: from.literal, as: Schema.decodeUnknownSync(Schema.make(ast) as Schema.Codec<unknown>)(from.literal) }
}

const readOf = (ast: SchemaAST.AST): Takes => {
  if (ast.encoding !== undefined) return readAs(ast)
  switch (ast._tag) {
    case 'String':
      return { type: 'string' }
    case 'Number':
      return { type: 'number' }
    case 'Boolean':
      return { type: 'boolean' }
    case 'Null':
      return { type: 'null' }
    case 'Undefined':
      return { type: 'undefined' }
    case 'Unknown':
      return { type: 'unknown' }
    case 'Literal':
      if (typeof ast.literal === 'bigint') break
      return { type: 'literal', value: ast.literal }
    case 'Arrays': {
      const [of, ...more] = ast.rest
      if (ast.elements.length > 0 || of === undefined || more.length > 0) break
      return { type: 'list', of: takesOf(of) }
    }
    case 'Objects': {
      const [rest, ...more] = ast.indexSignatures
      if (more.length > 0 || (rest !== undefined && (!SchemaAST.isString(rest.parameter) || rest.parameter.checks !== undefined))) break
      return {
        type: 'object',
        fields: ast.propertySignatures.map(({ name, type }) =>
          SchemaAST.isOptional(type) ? [String(name), takesOf(type), true] : [String(name), takesOf(type)],
        ),
        ...(rest === undefined ? {} : { rest: takesOf(rest.type) }),
      }
    }
    case 'Union':
      if (ast.options?.mode === 'oneOf') break
      return { type: 'one', of: ast.types.map(takesOf) }
  }
  throw new Error(`A tool’s input has a kind of value not written here: ${ast._tag}.`)
}

/** Words of its own a schema says in place of the reader's: none of the tools' has any, and the Rust reads none. */
const WORDS = ['message', 'messageMissingKey', 'messageUnexpectedKey', 'expected', 'identifier']

export const takesOf = (ast: SchemaAST.AST): Takes => {
  const own = WORDS.find((one) => ast.annotations?.[one] !== undefined || ast.context?.annotations?.[one] !== undefined)
  if (own !== undefined) throw new Error(`A tool’s input says words of its own (${own}), not written here.`)
  return {
    ...readOf(ast),
    ...(ast.checks === undefined ? {} : { checks: ast.checks.map((check) => checkOf(check as SchemaAST.Check<never>)) }),
  }
}
