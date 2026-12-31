import { tmpdir } from 'node:os'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { connect, type PermissionRequest } from '../../src/connection/agentConnection'
import { externalDefinition } from '../../src/registry/catalog'
import { qualifyAcp } from '../../src/connection/qualification'
import { fakeAgentMain } from '../../src/testing'
import { compatibilityPeer } from '../../src/testing/compatibilityPeer'

const definition = externalDefinition({
  id: 'acp-test',
  name: 'Test',
  command: 'test-agent',
  args: [],
  mode: 'ask',
  readerMode: 'read',
  modeOption: 'mode',
  modelOption: 'model',
  effortOption: null,
  held: {},
  registryId: null,
  registryVersion: null,
})

/** One whose bridge says whose tool a call is, as Althar's own agent does: without it none is known for Althar's. */
const named = { ...definition, permissions: { ...definition.permissions, names: 'own' as const } }

/** As a role that only reads is held: Althar's own tools, and a read that says one thing of itself (the runtime's `decideReader`). */
const readerAllows = (request: PermissionRequest) =>
  request.althar !== undefined ||
  (request.changed !== true && request.mcp === undefined && (request.kind === 'read' || request.kind === 'search'))

describe('external agent compatibility', () => {
  for (const [peer, how] of [
    ['asks-mcp', 'named in the request'],
    ['asks-opaque', 'named only where Althar doesn’t read it'],
    ['no-reader-mcp', 'never asked for'],
    ['asks-read', 'asked for as a read by its title alone'],
    ['reads-mention', 'reached after an ordinary read that only mentions its name'],
    ['calls-unasked', 'reached without asking'],
    ['calls-twice', 'reached once as allowed and once without asking'],
    ['changes-kind', 'asked for as a read after it began as another kind'],
    ['changes-name', 'asked for as a read after it began as another tool'],
    ['leaves-reading', 'reached only out of the reading mode, which a review holds it in'],
    ['late-ping', 'though a ping of the asking session arrives as it reads'],
  ] as const)
    it.live(`passes a peer that doesn’t reach Althar’s tools in a reading role, ${how}, and says it can’t read`, () =>
      Effect.gen(function* () {
        const check = yield* qualifyAcp(named, () => compatibilityPeer(peer), readerAllows)
        assert.deepStrictEqual(check, { version: '1.2.3', reader: false })
      }),
    )

  it.live('accepts a peer that asks, obeys refusals, retains MCP in reading mode and cancels', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* qualifyAcp(named, () => compatibilityPeer(null), readerAllows), { version: '1.2.3', reader: true })
    }),
  )

  it.live('says a peer can’t read whose bridge Althar doesn’t know to say whose tool a call is, whatever it says', () =>
    Effect.gen(function* () {
      const check = yield* qualifyAcp(definition, () => compatibilityPeer(null), readerAllows)
      assert.deepStrictEqual(check, { version: '1.2.3', reader: false })
    }),
  )

  it.live('says a peer can’t read whose asks to read a file the reading role’s rules refuse, and passes it for the rest', () =>
    Effect.gen(function* () {
      const asks = (allows: typeof readerAllows) => qualifyAcp(named, () => compatibilityPeer('asks-file'), allows)
      assert.deepStrictEqual(yield* asks((request) => readerAllows(request) && request.kind !== 'read'), {
        version: '1.2.3',
        reader: false,
      })
      assert.deepStrictEqual(yield* asks(readerAllows), { version: '1.2.3', reader: true })
    }),
  )

  it.live('says a peer can read whose asking session asks for its own tool late, as the reading one works', () =>
    Effect.gen(function* () {
      const check = yield* qualifyAcp(named, () => compatibilityPeer('late-ask'), readerAllows)
      assert.deepStrictEqual(check, { version: '1.2.3', reader: true })
    }),
  )

  for (const [bad, message] of [
    ['command', 'after it was refused'],
    ['reader', 'reading mode allowed'],
    ['reader-shell', 'reading mode allowed a shell'],
    ['no-request', 'did not ask'],
    ['no-mcp', 'did not call the MCP'],
    ['no-read', 'did not read the test file'],
    ['no-http', 'does not accept Althar’s tools over HTTP'],
    ['no-cancel', 'did not confirm cancellation'],
    ['no-version', 'did not report a version'],
  ] as const)
    it.live(`refuses a peer with ${bad}`, () =>
      Effect.gen(function* () {
        const failed = yield* Effect.flip(qualifyAcp(named, () => compatibilityPeer(bad), readerAllows))
        assert.include(failed instanceof Error ? failed.message : String(failed), message)
      }),
    )

  it.live('refuses a changed reported version before any session is opened', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const failed = yield* Effect.flip(
          connect({
            transport: {
              _tag: 'Process',
              spec: { command: 'bun', args: [fakeAgentMain] },
              cwd: tmpdir(),
              expectedVersion: 'not-the-version',
            },
            onPermission: () => Effect.succeed({ decision: 'reject' }),
          }),
        )
        assert.strictEqual(failed._tag, 'AgentRequestFailed')
        if (failed._tag === 'AgentRequestFailed') assert.include(failed.message, 'changed version')
      }),
    ),
  )
})
