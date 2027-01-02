import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { vectors } from '@althar/testing/vectors'

import type { ClientIdentity } from '@althar/contracts'
import { canonicalJson, payloadDigest, sha256Hex } from '@althar/persistence-sqlite'
import { keepWhatChangesAreOf } from '../../../packages/persistence-sqlite/src/writes/changeOf'
import { environmentDigest } from '../../../packages/provider-adapters/src/processes/process'
import { requestDigest } from '../../../packages/runtime/src/api/clients/apiCommands'

/*
 * What the store keeps as digests, and the JSON they are made of, for the Rust runtime to make the same: the harness
 * compares digests by their shape alone, as they hold each run's own paths. A command either runtime took is retried
 * against the other's receipt, so one byte apart refuses a retry (`ALTHAR_WRITE_VECTORS=1` writes them).
 */

const record = join(import.meta.dirname, '../crates/record')
const id = (prefix: string, digit: string) => `${prefix}_${digit.repeat(32)}`

/** Payloads of every shape a call's can have, and those that sort or write unlike they look. */
const PAYLOADS: Readonly<Record<string, unknown>> = {
  nothing: {},
  'null itself': null,
  'a command’s usual': { commandId: id('cmd', '1'), taskId: id('task', '2'), title: 'Round each line to the cent' },
  'the same, its keys in another order': { title: 'Round each line to the cent', taskId: id('task', '2'), commandId: id('cmd', '1') },
  'a key that is null': { projectId: id('proj', '3'), toward: null },
  'the same key left out': { projectId: id('proj', '3') },
  'an empty text, an empty list and an empty object': { a: '', b: [], c: {} },
  'nested, each level’s keys out of order': { z: { b: [{ y: 1, x: 2 }, { d: { f: null, e: true } }], a: false }, a: [[], [[1, [2]]]] },
  numbers: [0, -0, 1, -1, 1.5, 100, 1e21, 1e20, 123456789012345680000, 1e-6, 1e-7, 0.1, 0.1 + 0.2, 5e-324, 1.7976931348623157e308],
  'whole numbers at the edge of what is exact': [9007199254740991, 9007199254740992, 9007199254740993, -9007199254740991],
  'escapes in a text': { text: 'a "quote", a \\, a /, \b\f\n\r\t and \u0000\u0001\u001f\u007f' },
  'line separators and a mark no JSON escapes': { text: '\u2028\u2029\ufeff' },
  'text beyond ASCII': { text: 'café, ‘said’, 東京, 👩‍👩‍👧, e\u0301', é: 1, 東: 2 },
  'keys that sort by UTF-16 and not by their characters': { '\u{1f600}': 1, '\ufffd': 2, '\ue000': 3, z: 4, Z: 5, _: 6, é: 7, '': 8 },
  'keys that are an array’s places': { b: 1, 10: 2, 9: 3, a: 4, '01': 5, '-1': 6, 4294967294: 7, 4294967295: 8, '1.5': 9 },
  'a key a prefix of another': { ab: 1, a: 2, 'a ': 3, aB: 4, 'a.b': 5, a_b: 6 },
  'keys JavaScript knows': { constructor: 1, toString: 2, length: 3, hasOwnProperty: 4 },
  'a list of texts': { files: ['b', 'a', 'B', ''], says: 'kept in order' },
  true: true,
  'a text alone': 'said',
}

const IDENTITIES: Readonly<Record<string, ClientIdentity>> = {
  window: { workspaceId: id('home', 'a'), actorId: id('actor', 'b'), deviceId: id('dev', 'c'), role: 'window' },
  'a paired device': { workspaceId: id('home', 'a'), actorId: id('actor', 'b'), deviceId: id('dev', 'd'), role: 'paired_device' },
}

describe('digests the store keeps', () => {
  it('JSON as it is kept, as it is digested, and its digest', () => {
    const { vector, kept } = vectors(join(record, 'tests/vectors/json.json'))
    for (const [name, value] of Object.entries(PAYLOADS)) {
      const input = JSON.parse(JSON.stringify(value)) as unknown
      const canonical = canonicalJson(input)
      vector(name, input, { canonical, digest: sha256Hex(canonical) })
    }
    kept()
  })

  it('a command’s, in its receipt (payload_digest)', () => {
    const { vector, kept } = vectors(join(record, 'tests/vectors/payloadDigests.json'))
    for (const [name, payload] of Object.entries(PAYLOADS))
      vector(name, { commandType: 'task.rename', onBehalfOf: null, payload }, payloadDigest({ commandType: 'task.rename', payload }))
    const onBehalfOfActorId = id('actor', 'e') as never
    vector(
      'for another',
      { commandType: 'task.create', onBehalfOf: onBehalfOfActorId, payload: PAYLOADS['a command’s usual'] },
      payloadDigest({ commandType: 'task.create', onBehalfOfActorId, payload: PAYLOADS['a command’s usual'] }),
    )
    kept()
  })

  it('a call’s, in its receipt (request_digest)', () => {
    const { vector, kept } = vectors(join(import.meta.dirname, '../crates/api/tests/vectors/requestDigests.json'))
    for (const [who, identity] of Object.entries(IDENTITIES))
      for (const [name, payload] of Object.entries(PAYLOADS))
        vector(`${who}: ${name}`, { method: 'RenameTask', identity, payload }, requestDigest('RenameTask', identity, payload))
    kept()
  })

  it('a process’s environment, in its record (environment_digest)', () => {
    const { vector, kept } = vectors(join(record, 'tests/vectors/environmentDigests.json'))
    const environments: Readonly<Record<string, Readonly<Record<string, string>>>> = {
      none: {},
      'a few': { PATH: '/usr/bin:/bin', HOME: '/home/a', LANG: 'C.UTF-8' },
      'out of order': { b: '2', a: '1', B: '3', _: '4', A: '5' },
      'values to escape': { A: 'a "b" \\ c\n', B: 'é 😀', C: '' },
      'names to order by UTF-16': { '\u{1f600}': '1', '\uffff': '2', 9: '3', 10: '4' },
    }
    for (const [name, env] of Object.entries(environments)) vector(name, env, environmentDigest(env))
    kept()
  })
})

describe('SQL both keep by', () => {
  it('what a change is of', () => {
    const file = join(record, 'src/sql/keepWhatChangeIsOf.sql')
    const said = `${keepWhatChangesAreOf('c.cursor = ?')}\n`
    if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(file, said)
    assert.strictEqual(readFileSync(file, 'utf8'), said)
  })
})
