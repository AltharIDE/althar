import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import {
  Api,
  API_CALLS,
  API_VERSION_HEADER,
  ApiError,
  apiVersionRefusal,
  type ClientIdentity,
  hereOnly,
  ownClientsOnly,
  PAIRED_CALLS,
  pairedCallsOf,
  socketCallsOf,
  socketCanCall,
} from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Schema } from 'effect'
import { Headers } from 'effect/http'

import { refusalOf, refusedBy } from '../../../src/store/instance/clientContext'

/*
 * Every call of the API against every kind of client, as the runtime's middleware holds it (`refusedBy`): what each may
 * make, and the rule that refuses it the rest. A call added is held here with the rest.
 */

const workspace = { personId: 'act_person', deviceId: 'dev_here' }
const client = (role: ClientIdentity['role'], deviceId = workspace.deviceId): ClientIdentity => ({
  workspaceId: 'home_test',
  actorId: workspace.personId,
  deviceId,
  role,
})
const rpcs = [...Api.requests.values()]
const refusals = (identity: ClientIdentity, listener = true) =>
  new Map<string, ReturnType<typeof refusedBy>>(rpcs.map((rpc) => [rpc._tag, refusedBy(rpc.annotations, identity, workspace, listener)]))

describe("each call's authority", () => {
  it('lets the window on the computer the runtime runs on make every call, and the app itself', () => {
    for (const role of ['window', 'internal'] as const)
      for (const [tag, refused] of refusals(client(role))) assert.isUndefined(refused, `${role} ${tag}`)
  })

  it("lets the person's paired window make every call but its workspace's computer's own, which it refuses as that", () => {
    const paired = refusals(client('paired_device', 'dev_window'))
    for (const tag of API_CALLS) assert.strictEqual(paired.get(tag), hereOnly(tag) ? 'here' : undefined, tag)
    assert.deepStrictEqual(
      API_CALLS.filter((tag) => paired.get(tag) === undefined),
      [...PAIRED_CALLS],
    )
    // The person's word: answering, shipping, pushing and merging, and loosening what a task's agents may do.
    for (const tag of ['Answer', 'AnswerQuestion', 'Ship', 'Push', 'Merge', 'MergeWhenGreen', 'SetTaskAllowEverything', 'TurnOnAutomation'])
      assert.isUndefined(paired.get(tag), tag)
    // This computer's own: an editor opened here, a server's sign-in in a browser here, its disk, its Althar account.
    for (const tag of ['ListEditors', 'OpenInEditor', 'OpenCode', 'SignInToolServer', 'GetStorageSize', 'GetCloudAccount'])
      assert.strictEqual(paired.get(tag), 'here', tag)
  })

  it("refuses the person's paired window what only their own clients may make, on a listener that takes none", () => {
    const paired = refusals(client('paired_device', 'dev_window'), false)
    for (const tag of API_CALLS)
      assert.strictEqual(paired.get(tag), hereOnly(tag) ? 'here' : ownClientsOnly(tag) ? 'admin' : undefined, tag)
    assert.deepStrictEqual(
      API_CALLS.filter((tag) => paired.get(tag) === undefined),
      [...pairedCallsOf(false)],
    )
  })

  it('refuses a socket every call it may not make, and one from another computer what only the person’s own may', () => {
    const own = refusals(client('socket'))
    const other = refusals(client('socket', 'dev_phone'))
    for (const tag of API_CALLS) {
      assert.strictEqual(own.get(tag), socketCanCall(tag) ? undefined : 'socket', tag)
      assert.strictEqual(other.get(tag), !socketCanCall(tag) ? 'socket' : ownClientsOnly(tag) ? 'admin' : undefined, tag)
    }
    assert.deepStrictEqual(
      API_CALLS.filter((tag) => other.get(tag) === undefined),
      [...socketCallsOf(false)],
    )
    for (const tag of ['Answer', 'Ship', 'Push', 'Merge', 'ListEditors', 'GetCloudAccount'])
      assert.strictEqual(other.get(tag), 'socket', tag)
  })

  it("takes nothing only the person's own may make from a client of another person", () => {
    const stranger = { ...client('paired_device', 'dev_window'), actorId: 'act_someone' }
    for (const [tag, refused] of refusals(stranger)) if (ownClientsOnly(tag)) assert.strictEqual(refused, 'admin', tag)
  })
})

/*
 * The same table as vectors, which the Rust runtime's protocol runs too (apps/runtime/crates/protocol/tests/vectors.rs):
 * each kind of client, and the rule that refuses it each call it may not make; the error each rule refuses with; and the
 * refusal of a request by the API version its headers say, as Effect's server reads them. ALTHAR_WRITE_VECTORS=1 writes
 * the file; otherwise it is held to what the runtime does now.
 */
const VECTORS = join(import.meta.dirname, '../../../../../apps/runtime/crates/protocol/tests/vectors/callAuthority.json')
const encoded = (error: ApiError | undefined) => (error === undefined ? null : Schema.encodeSync(Schema.toCodecJson(ApiError))(error))
const kinds: ReadonlyArray<{ readonly name: string; readonly identity: ClientIdentity; readonly listener: boolean }> = [
  { name: 'window', identity: client('window'), listener: true },
  { name: 'internal', identity: client('internal'), listener: true },
  { name: 'paired window', identity: client('paired_device', 'dev_window'), listener: true },
  { name: 'paired window, on a listener that takes no admin call', identity: client('paired_device', 'dev_window'), listener: false },
  { name: 'socket here', identity: client('socket'), listener: true },
  { name: 'socket here, on a listener that takes no admin call', identity: client('socket'), listener: false },
  { name: 'socket from another computer', identity: client('socket', 'dev_phone'), listener: true },
  {
    name: "another person's paired window",
    identity: { ...client('paired_device', 'dev_window'), actorId: 'act_someone' },
    listener: true,
  },
]
const HEADERS: ReadonlyArray<ReadonlyArray<readonly [string, string]>> = [
  [],
  [[API_VERSION_HEADER, '2']],
  [[API_VERSION_HEADER, '02']],
  [['X-Althar-Api-Version', '2']],
  [[API_VERSION_HEADER, '1']],
  [[API_VERSION_HEADER, '3']],
  [[API_VERSION_HEADER, '2.0']],
  [[API_VERSION_HEADER, ' 2']],
  [[API_VERSION_HEADER, '']],
  [[API_VERSION_HEADER, 'two']],
  [
    [API_VERSION_HEADER, '2'],
    [API_VERSION_HEADER, '2'],
  ],
  [['x-althar-lane', 'background']],
]
const vectors = () => ({
  workspace,
  clients: kinds.map(({ name, identity, listener }) => ({
    name,
    identity,
    listener,
    refused: Object.fromEntries([...refusals(identity, listener)].filter(([, refused]) => refused !== undefined)),
  })),
  calls: [...API_CALLS].toSorted(),
  errors: Object.fromEntries(
    (['socket', 'here', 'admin'] as const).map((refused) => [refused, encoded(refusalOf(refused, 'OpenInEditor'))]),
  ),
  versions: HEADERS.map((headers) => ({ headers, refusal: encoded(apiVersionRefusal(Headers.fromInput(headers))) })),
})

describe("each call's authority, as vectors", () => {
  it('is what the Rust protocol is held to', () => {
    const now = vectors()
    if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(VECTORS, `${JSON.stringify(now, null, 2)}\n`)
    assert.deepStrictEqual(
      JSON.parse(readFileSync(VECTORS, 'utf8')),
      JSON.parse(JSON.stringify(now)),
      'Run this test with ALTHAR_WRITE_VECTORS=1 to write the vectors again, and review their diff.',
    )
  })
})
