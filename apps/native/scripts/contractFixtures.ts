/*
 * The fixtures the native contract's tests read, made with the contract's own code, so the Rust side is held to what
 * the TypeScript side does rather than to what it was thought to do:
 *
 *   bun apps/native/scripts/contractFixtures.ts                  writes crates/contract/tests/fixtures/{wire,samples}.json
 *   bun apps/native/scripts/contractFixtures.ts --verify <file>  reads what the Rust side wrote back, with the contract's
 *                                                                 schemas, and fails naming each that doesn't read
 *
 * wire.json: values of every kind the wire has (undefined, bigint, bytes, nested arrays and objects, the protocol's own
 * messages), as `encodeWire` writes them, with the plain JSON each reads as; plain JSON as `encodeWire` writes it, for the
 * other way; and text `decodeWire` refuses, each checked here to be refused.
 *
 * samples.json: values of every definition in api.schema.json and of each call's payload and answer, made by Effect's
 * Arbitrary from the schemas and encoded by them, as a workspace sends them. There are no recorded answers to use, so
 * these stand in for them, from a fixed seed.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const contractsDirectory = join(import.meta.dirname, '../../../packages/contracts')
const resolve = (name: string) => Bun.resolveSync(name, contractsDirectory)
const { Arbitrary, Effect, Schema } = await import(resolve('effect'))
const { RpcSchema } = await import(resolve('effect/rpc'))
const contracts = await import(join(contractsDirectory, 'src/index.ts'))

const fixtures = join(import.meta.dirname, '../crates/contract/tests/fixtures')

/** Every type the wire has, by the name the Rust table gives it, with its schema. */
const types = (): Array<readonly [string, unknown]> => {
  const document = JSON.parse(readFileSync(join(contractsDirectory, 'api.schema.json'), 'utf8')) as {
    $defs: Record<string, unknown>
  }
  const found: Array<readonly [string, unknown]> = []
  // A definition is named for the export it's of; an error's for its encoded side, as the schema has it.
  const exports: Record<string, string> = { ApiErrorEncoded: 'ApiError' }
  for (const name of Object.keys(document.$defs).sort()) {
    const schema = contracts[exports[name] ?? name]
    if (Schema.isSchema(schema)) found.push([`def:${name}`, schema])
  }
  for (const rpc of [...contracts.Api.requests.values()].sort((a: { _tag: string }, b: { _tag: string }) => (a._tag < b._tag ? -1 : 1))) {
    const stream = RpcSchema.isStreamSchema(rpc.successSchema) ? rpc.successSchema : undefined
    found.push([`payload:${rpc._tag}`, rpc.payloadSchema])
    found.push([`${stream === undefined ? 'success' : 'chunk'}:${rpc._tag}`, stream?.success ?? rpc.successSchema])
  }
  return found
}

if (process.argv.includes('--verify')) {
  // What the Rust side wrote back, by type: each must read as the contract's schema reads a workspace's answer, or a
  // client's payload.
  const file = process.argv[process.argv.indexOf('--verify') + 1]!
  const written = JSON.parse(readFileSync(file, 'utf8')) as Array<{ type: string; json: unknown }>
  const schemas = new Map(types())
  const failed: Array<string> = []
  for (const { type, json } of written) {
    const schema = schemas.get(type)
    if (schema === undefined) {
      failed.push(`${type}: no such type`)
      continue
    }
    try {
      Schema.decodeUnknownSync(Schema.toCodecJson(schema))(json)
    } catch (error) {
      failed.push(`${type}: ${String(error).slice(0, 600)}\n  ${JSON.stringify(json).slice(0, 600)}`)
    }
  }
  if (failed.length > 0) {
    console.error(`${failed.length} of ${written.length} written back don't read:\n${failed.join('\n')}`)
    process.exit(1)
  }
  process.stdout.write(`${written.length} written back, every one read\n`)
  process.exit(0)
}

// ---------------------------------------------------------------------------------------------------------------------
// wire.json

/** The plain JSON a wire value reads as, as the native client reads it: undefined is null, a bigint its digits, bytes their base64. */
const plain = (value: unknown): unknown => {
  if (value === undefined) return null
  if (typeof value === 'bigint') return value.toString()
  if (value instanceof Uint8Array) return Buffer.from(value).toString('base64')
  if (Array.isArray(value)) return value.map(plain)
  if (typeof value === 'object' && value !== null) return Object.fromEntries(Object.entries(value).map(([key, part]) => [key, plain(part)]))
  return value
}
const deep = (levels: number): unknown => (levels === 0 ? 'bottom' : [deep(levels - 1)])

const values: Array<readonly [string, unknown]> = [
  ['null', null],
  ['true', true],
  ['false', false],
  ['zero', 0],
  ['a negative integer', -42],
  ['a fraction', 1.5],
  ['a fraction JSON writes long', 0.1],
  ['the largest safe integer', Number.MAX_SAFE_INTEGER],
  ['the smallest safe integer', Number.MIN_SAFE_INTEGER],
  ['text', 'hello'],
  ['text past ASCII', 'Grüße — 日本 🚀'],
  ['text that escapes', 'quote " backslash \\ newline \n tab \t control \u0001 nul \u0000'],
  ['an empty array', []],
  ['an empty object', {}],
  ['nested arrays and objects', { a: [1, { b: [true, null, 'x'] }], c: { d: { e: 'f' } } }],
  ['undefined', undefined],
  ['undefined in an object', { a: undefined, b: 1 }],
  ['undefined in an array', [undefined, null, undefined]],
  ['a bigint', 123n],
  ['a negative bigint', -98765432109876543210n],
  ['a zero bigint', 0n],
  ['the longest bigint', BigInt('9'.repeat(128))],
  ['bytes', new Uint8Array([0, 1, 2, 253, 254, 255])],
  ['no bytes', new Uint8Array()],
  ['bytes padded twice', new Uint8Array([1])],
  ['bytes padded once', new Uint8Array([1, 2])],
  ['bytes in a list of mixed things', [new Uint8Array([7, 8, 9]), 5n, undefined, { x: new Uint8Array([10]) }]],
  ['keys out of order', { z: 1, a: 2, m: 3 }],
  ['an object whose keys look like a tag', { type: 'object', value: [] }],
  ['an object whose keys look like a tagged value', { type: 'bigint', value: '1' }],
  ['a whole emoji', 'cut \ud83d\ude80 whole'],
  ['as deep as the wire goes', deep(64)],
  [
    'a request',
    [0, { _tag: 'Request', id: 0, tag: 'GetThread', payload: { threadId: 'th_1', limit: 100 }, headers: [['x-althar-api-version', '2']] }],
  ],
  ['a chunk', [1, { _tag: 'Chunk', requestId: 7, values: [{ _tag: 'Context', threadId: 't', size: 'Infinity' }] }]],
  ['an exit', [1, { _tag: 'Exit', requestId: 3, exit: { _tag: 'Success', value: undefined } }]],
  [
    'a failure',
    [
      1,
      {
        _tag: 'Exit',
        requestId: 4,
        exit: { _tag: 'Failure', cause: [{ _tag: 'Fail', error: { _tag: 'ApiError', reason: 'NotFound', message: 'No.' } }] },
      },
    ],
  ],
  ['ready', [0]],
  ['closing', [1]],
]
const wire: Array<{ name: string; text: string; json: unknown; lossy?: boolean }> = values.map(([name, value]) => {
  const text = contracts.encodeWire(value) as string
  return { name, text, json: plain(value) }
})
// Half an emoji, as a string cut through one: JSON.stringify writes it as an escape, which the native client reads as
// U+FFFD, so it isn't written back as it came.
wire.push({ name: 'half an emoji', text: contracts.encodeWire('cut \ud83d here') as string, json: 'cut \ufffd here', lossy: true })

// Plain JSON as the native client writes a payload: its objects' keys in order, as serde_json keeps them.
const sortedKeys = (value: unknown): unknown =>
  Array.isArray(value)
    ? value.map(sortedKeys)
    : typeof value === 'object' && value !== null
      ? Object.fromEntries(
          Object.entries(value)
            .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
            .map(([key, part]) => [key, sortedKeys(part)]),
        )
      : value
const sent = [
  ['a payload', { threadId: 'th_1', limit: 100, before: 5, fresh: true }],
  ['a payload with lists and nulls', { commandId: `cmd_${'a'.repeat(32)}`, body: 'Hi', files: [{ grant: 'g', where: 'w' }], end: null }],
  ['a request', [0, { _tag: 'Request', id: 12, tag: 'Send', payload: { body: 'x' }, headers: [['x-althar-api-version', '2']] }]],
  ['an acknowledgement', [0, { _tag: 'Ack', requestId: 3 }]],
  ['an interruption', [0, { _tag: 'Interrupt', requestId: 3 }]],
  ['closing', [1]],
  ['text that escapes', 'quote " backslash \\ newline \n tab \t control \u0001 🚀'],
].map(([name, value]) => {
  const json = sortedKeys(value)
  return { name, json, text: contracts.encodeWire(json) as string }
})

const refused: Array<readonly [string, string]> = [
  ['not JSON', '{'],
  ['no version', '{"data":1}'],
  ['another version', '{"version":2,"data":1}'],
  ['no data', '{"version":1}'],
  ['a bare array', '{"version":1,"data":[1]}'],
  ['a bare object', '{"version":1,"data":{"a":1}}'],
  ['a type the wire lacks', '{"version":1,"data":{"type":"date","value":"2026-01-01"}}'],
  ['undefined holding something', '{"version":1,"data":{"type":"undefined","value":1}}'],
  ['a bigint with a leading zero', '{"version":1,"data":{"type":"bigint","value":"01"}}'],
  ['a bigint that is a fraction', '{"version":1,"data":{"type":"bigint","value":"1.5"}}'],
  ['a bigint that is a number', '{"version":1,"data":{"type":"bigint","value":1}}'],
  ['a bigint too long', `{"version":1,"data":{"type":"bigint","value":"${'9'.repeat(129)}"}}`],
  ['bytes that are not base64', '{"version":1,"data":{"type":"bytes","value":"!!!!"}}'],
  ['bytes without their padding', '{"version":1,"data":{"type":"bytes","value":"AQ"}}'],
  ['bytes with stray bits', '{"version":1,"data":{"type":"bytes","value":"AR=="}}'],
  ['an array whose value is not one', '{"version":1,"data":{"type":"array","value":{}}}'],
  ['an entry of one', '{"version":1,"data":{"type":"object","value":[["a"]]}}'],
  ['an entry of three', '{"version":1,"data":{"type":"object","value":[["a",1,2]]}}'],
  ['an entry keyed by a number', '{"version":1,"data":{"type":"object","value":[[1,2]]}}'],
  ['a key said twice', '{"version":1,"data":{"type":"object","value":[["a",1],["a",2]]}}'],
  ['a number past what a float holds', '{"version":1,"data":1e999}'],
  // One array more round the deepest value the wire takes.
  ['deeper than the wire goes', (contracts.encodeWire(deep(64)) as string).replace('["bottom"]', '[{"type":"array","value":["bottom"]}]')],
]
for (const [name, text] of refused) {
  let threw = false
  try {
    contracts.decodeWire(text)
  } catch {
    threw = true
  }
  if (!threw) throw new Error(`decodeWire takes "${name}", which the fixture says it refuses`)
}
// The deepest the wire goes is taken, one deeper refused.
contracts.decodeWire(contracts.encodeWire(deep(64)))
let tooDeep = false
try {
  contracts.encodeWire(deep(65))
} catch {
  tooDeep = true
}
if (!tooDeep) throw new Error('encodeWire wrote 65 deep')

// ---------------------------------------------------------------------------------------------------------------------
// samples.json

const SAMPLES = 3
/** Samples of a schema's type side, from a fixed seed. */
const sampled = (schema: unknown, seed: string, count = 12): ReadonlyArray<unknown> =>
  Effect.runSync(Arbitrary.sampleEffect(Arbitrary.schema(schema), { count, size: 6, seed }))
/**
 * A thread's items are a known list (`KnownArray`), whose type side is a list of anything, which Arbitrary fills with
 * what no item is: those lists are filled with items made of the items' own schema instead.
 */
const items = (seed: string) => sampled(contracts.ThreadItem, `${seed}:items`, 4)
const PATCHED: Record<string, (value: Record<string, unknown>, seed: string) => unknown> = {
  'def:ThreadSnapshot': (value, seed) => ({
    ...value,
    items: items(seed),
    reports: [],
    attention: sampled(contracts.AttentionRequest, `${seed}:attention`, 2),
  }),
  'success:GetThread': (value, seed) => ({ ...value, items: items(seed), reports: items(`${seed}:reports`), attention: [] }),
  'def:ItemObject': (value, seed) => ({ ...value, item: items(seed)[0] ?? null }),
}
const samples: Array<{ type: string; json: unknown; crossing?: boolean }> = []
const unsampled: Array<string> = []
for (const [type, schema] of types()) {
  const encode = Schema.encodeUnknownSync(Schema.toCodecJson(schema))
  let made: ReadonlyArray<unknown> = []
  try {
    made = Effect.runSync(Arbitrary.sampleEffect(Arbitrary.schema(schema), { count: 12, size: 6, seed: `${type}` }))
  } catch (error) {
    unsampled.push(`${type}: ${String(error).split('\n')[0]}`)
    continue
  }
  let kept = 0
  for (const [at, value] of made.entries()) {
    if (kept === SAMPLES) break
    try {
      const patch = PATCHED[type]
      samples.push({ type, json: encode(patch === undefined ? value : patch(value as Record<string, unknown>, `${type}:${at}`)) })
      kept += 1
    } catch {
      // A value a client makes of what it doesn't know, which is never sent: an open union's fallback.
    }
  }
  if (kept === 0) unsampled.push(`${type}: no sample of its type encodes`)
  // And one of what crosses, made from the JSON form's own side: it has what a newer workspace may send (an open union's
  // member this client doesn't know, a literal it doesn't), and fills in what the type side can't make, as a list of
  // thread items is. Its text isn't held to the contract's patterns, so it isn't read back by `--verify`.
  try {
    const [crossing] = Effect.runSync(
      Arbitrary.sampleEffect(Arbitrary.schema(Schema.toEncoded(Schema.toCodecJson(schema))), {
        count: 1,
        size: 6,
        seed: `${type}:encoded`,
      }),
    )
    samples.push({ type, json: crossing, crossing: true })
  } catch (error) {
    unsampled.push(`${type} (as it crosses): ${String(error).split('\n')[0]}`)
  }
}

mkdirSync(fixtures, { recursive: true })
writeFileSync(
  join(fixtures, 'wire.json'),
  `${JSON.stringify({ wire, sent, refused: refused.map(([name, text]) => ({ name, text })) }, null, 1)}\n`,
)
writeFileSync(join(fixtures, 'samples.json'), `${JSON.stringify(samples)}\n`)
process.stdout.write(
  `wire.json: ${wire.length} values, ${sent.length} sent, ${refused.length} refused; samples.json: ${samples.length} samples of ${new Set(samples.map((sample) => sample.type)).size} types\n`,
)
if (unsampled.length > 0) process.stdout.write(`not sampled (${unsampled.length}):\n  ${unsampled.join('\n  ')}\n`)
