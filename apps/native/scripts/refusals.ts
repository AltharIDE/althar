/*
 * What the contract's `codeWords` says of every code a workspace refuses with, so the native client is held to say the same
 * (crates/client/tests/code_words.rs). Each code of api.schema.json, by each reason it gives, once with every fact it may
 * carry, once with each list of facts longer than its sentence names, and once with none it may leave out.
 *
 *   bun apps/native/scripts/refusals.ts           writes crates/client/tests/refusals.json
 *   bun apps/native/scripts/refusals.ts --check   writes nothing, and fails where the file isn't what it would write
 */
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const contracts = join(import.meta.dirname, '../../../packages/contracts')
const { Schema } = await import(Bun.resolveSync('effect', contracts))
const { ErrorCode, codeWords } = await import(join(contracts, 'src/index.ts'))

interface Shape {
  readonly type?: string
  readonly enum?: ReadonlyArray<string>
  readonly anyOf?: ReadonlyArray<Shape>
  readonly items?: Shape
}
interface Code {
  readonly properties: Readonly<Record<string, Shape>>
  readonly required: ReadonlyArray<string>
}

/** What a field may be, without null and the words a newer release may add. */
const shapes = (shape: Shape): ReadonlyArray<Shape> =>
  (shape.anyOf ?? [shape]).filter((one) => one.type !== 'null' && !('allOf' in one) && one.enum?.includes('Infinity') !== true)

/** The words a field is one of, where it is one of some. */
const literals = (shape: Shape): ReadonlyArray<string> | undefined => shapes(shape).find((one) => one.enum !== undefined)?.enum

const fact = (name: string, shape: Shape, many: number): unknown => {
  const [one] = shapes(shape)
  if (one === undefined) throw new Error(`${name} has no shape this reads`)
  if (one.enum !== undefined) return one.enum[0]
  switch (one.type) {
    case 'string':
      return `a ${name}`
    case 'boolean':
      return true
    case 'integer':
      return 3
    case 'number':
      return 1536.5
    case 'array': {
      const words = literals(one.items ?? {})
      return words ?? Array.from({ length: many }, (_, at) => `${name} ${at + 1}`)
    }
    default:
      throw new Error(`${name} is of a type this doesn't make: ${JSON.stringify(one)}`)
  }
}

const { $defs } = JSON.parse(readFileSync(join(contracts, 'api.schema.json'), 'utf8')) as {
  readonly $defs: { readonly ErrorCode: { readonly anyOf: ReadonlyArray<Code> } }
}
const decode = Schema.decodeUnknownSync(ErrorCode)
const cases = $defs.ErrorCode.anyOf.flatMap(({ properties, required }) => {
  const tag = literals(properties._tag!)?.[0]
  if (tag === undefined) return []
  const facts = Object.entries(properties).filter(([name]) => name !== '_tag')
  // Each reason of each field that is one of some words, the others at their first.
  const reasons = facts.flatMap(([name, shape]) => (literals(shape) ?? []).map((word) => ({ [name]: word })))
  const made = (reasons.length === 0 ? [{}] : reasons).flatMap((reason) =>
    [
      facts.map(([name, shape]) => [name, fact(name, shape, 2)]),
      facts.map(([name, shape]) => [name, fact(name, shape, 7)]),
      facts.filter(([name]) => required.includes(name)).map(([name, shape]) => [name, fact(name, shape, 0)]),
    ].map((held) => JSON.stringify({ _tag: tag, ...Object.fromEntries(held), ...reason })),
  )
  return [...new Set(made)].map((code) => ({ code: JSON.parse(code) as object, says: codeWords(decode(JSON.parse(code))) ?? null }))
})

const file = join(import.meta.dirname, '../crates/client/tests/refusals.json')
const text = `[\n${cases.map((one) => `  ${JSON.stringify(one)}`).join(',\n')}\n]\n`
if (!process.argv.includes('--check')) {
  writeFileSync(file, text)
  process.stdout.write(`${cases.length} refusals\n`)
} else if (readFileSync(file, 'utf8') !== text) {
  console.error('crates/client/tests/refusals.json is not what the contract says now: run `bun run refusals`.')
  process.exit(1)
}
