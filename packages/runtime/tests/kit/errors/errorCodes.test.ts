import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, ApiError, clientProtocol, emitterPort, type MessageSender, type SentCode } from '@althar/contracts'
import { PINNED_SENTENCES } from '@althar/contracts/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, SchemaAST } from 'effect'
import { RpcClient } from 'effect/rpc'

import { connection, services } from '../../../src/api/api'
import { thisDevice } from '../../../src/store/words/device'
import { codeOf } from '../../../src/kit/errors/errorCodes'
import {
  AlreadyDelivered,
  AlwaysNotOffered,
  AttentionClosed,
  CantMerge,
  ChangedSinceSeen,
  DraftChanged,
  NoRoom,
  NoChangeToOpen,
  NoSession,
  NotFound,
  NothingToClear,
  NothingToWaitFor,
  NotHeld,
  QuestionUnanswered,
  RetryRefused,
  RulesChanged,
  SessionRunning,
  ShipRefused,
  TaskRefused,
} from '../../../src/kit/errors/errors'
import { Secrets } from '../../../src/connections/secrets'
import { words } from '../../../src/store/words/words'

import { fakeAgents, fakeConnectors, ROOMY } from '../../support/support'

/*
 * What goes across the wire is a code (docs/plans/refactor.md, 3.6): the runtime sends each error it has one for
 * with its code, for a client to say in its own words, and its message, which a client already released shows as it
 * is. Each message is what the runtime said before codes, word for word: a released client reads no other. The
 * sentences are the contract's pinned ones (@althar/contracts/testing), every code, why and shape of its facts, which
 * the contract's tests hold a client's words to; these hold the runtime's message, and the code it sends, to them.
 */

const said = (error: unknown) => words(error, (agentId) => agentId).message

type Gone = NonNullable<Extract<SentCode, { readonly _tag: 'NotFound' }>['what']>

/** The words a schema takes, through its unions and optionality: a field's literals, as a schema says them. */
const literalsIn = (ast: SchemaAST.AST): ReadonlyArray<string> =>
  SchemaAST.isUnion(ast) ? ast.types.flatMap(literalsIn) : SchemaAST.isLiteral(ast) && typeof ast.literal === 'string' ? [ast.literal] : []

/** This computer, as the runtime names it at the start of a sentence. */
const Device = thisDevice().replace(/^t/, 'T')

/** The runtime's kinds of what isn't there any more, and the word its code says for each: none for one with no word. */
const KINDS: ReadonlyArray<readonly [kind: string, what: Gone | undefined]> = [
  ['project', 'project'],
  ['task', 'task'],
  ['task thread', 'task'],
  ['thread', 'task'],
  ['task thread with a ready worktree', 'worktree'],
  ['thread item', 'message'],
  ['plan', 'plan'],
  ['automation', 'automation'],
  ['attention_request', 'call'],
  ['provider_session', 'agent'],
  ['folder', 'folder'],
  ['account', 'account'],
  ['repository', 'repository'],
  ['output', 'output'],
  ['document', 'document'],
  ['file', 'file'],
  ['note', 'note'],
  ['preset', 'preset'],
  ['helper', 'helper'],
  ['change', 'change'],
  ['remote', 'remote'],
  ['offered_model', 'offered_model'],
  ['canvas', undefined],
]

/** The runtime's errors a pinned code is sent for: none for those a handler makes of the code itself (`codedError`). */
const errorsOf = (code: SentCode): ReadonlyArray<unknown> => {
  switch (code._tag) {
    case 'NotFound':
      return KINDS.filter(([, what]) => what === code.what).map(([kind]) => new NotFound({ kind, id: 'x' }))
    case 'TaskRefused':
      return [new TaskRefused({ taskId: 't', why: code.why })]
    case 'ShipRefused':
      return [new ShipRefused({ taskId: 't', why: code.why })]
    case 'CantMerge':
      return [
        new CantMerge({
          taskId: 't',
          why: code.why,
          detail: code.detail,
          files: code.files,
          ...(code.into === undefined ? {} : { into: code.into }),
        }),
      ]
    case 'NoChangeToOpen':
      return [new NoChangeToOpen({ taskId: 't', why: code.why, ...(code.files === undefined ? {} : { detail: code.files }) })]
    case 'ChangedSinceSeen':
      return [new ChangedSinceSeen({ taskId: 't', ...(code.what === undefined ? {} : { what: code.what }) })]
    case 'SessionRunning':
      return [new SessionRunning({ threadId: 't' })]
    case 'NoSession':
      return [new NoSession({ threadId: 't' })]
    case 'RetryRefused':
      return [new RetryRefused()]
    case 'NothingToClear':
      return [new NothingToClear({ threadId: 't' })]
    case 'AlreadyDelivered':
      return [new AlreadyDelivered({ itemId: 'i' })]
    case 'AttentionClosed':
      return [new AttentionClosed({ attentionId: 'a' })]
    case 'QuestionUnanswered':
      return [new QuestionUnanswered({ attentionId: 'a', field: 'f' })]
    case 'AlwaysNotOffered':
      return [new AlwaysNotOffered({ attentionId: 'a', scope: 's' })]
    case 'NothingToWaitFor':
      return [new NothingToWaitFor({ attentionId: 'a' })]
    case 'NotHeld':
      return [new NotHeld({ taskId: 't' })]
    case 'RulesChanged':
      return [new RulesChanged({ projectId: 'p', revision: 2, expected: 1 })]
    case 'DraftChanged':
      return [new DraftChanged({ draftId: 'd', what: code.what })]
    case 'NoRoom':
      return [new NoRoom({ path: '/tasks/a', free: code.free, needed: code.needed })]
    default:
      return []
  }
}

describe('an error with a code', () => {
  it('says each pinned sentence as a client released before codes read it, and sends its code with it', () => {
    // Each pinned code but those a handler or a client makes of the code itself is made of one of the runtime's errors.
    const made = new Set(['ApiVersionMismatch', 'HomeLacks', 'HomeKeeps', 'PersonRequired', 'Forbidden'])
    for (const { code } of PINNED_SENTENCES) assert.strictEqual(errorsOf(code).length === 0, made.has(code._tag), JSON.stringify(code))
    for (const { code, said: before } of PINNED_SENTENCES)
      for (const error of errorsOf(code)) {
        const name = JSON.stringify(error)
        // What only the runtime can say, naming its computer, it says itself: a branch missing here.
        const message = before ?? (code._tag === 'CantMerge' ? `${Device} has no ${code.detail} branch to merge into.` : '')
        assert.strictEqual(said(error), message, name)
        assert.deepStrictEqual(codeOf(error), code, name)
      }
  })

  it('is had by every why the runtime’s errors say, so none goes uncoded', () => {
    for (const why of TaskRefused.fields.why.literals) assert.isDefined(codeOf(new TaskRefused({ taskId: 't', why })), why)
    for (const why of ShipRefused.fields.why.literals) assert.isDefined(codeOf(new ShipRefused({ taskId: 't', why })), why)
    for (const why of CantMerge.fields.why.literals) assert.isDefined(codeOf(new CantMerge({ taskId: 't', why, detail: '' })), why)
    for (const why of NoChangeToOpen.fields.why.literals) assert.isDefined(codeOf(new NoChangeToOpen({ taskId: 't', why })), why)
    for (const what of literalsIn(ChangedSinceSeen.fields.what.ast) as ReadonlyArray<'branch'>)
      assert.isDefined(codeOf(new ChangedSinceSeen({ taskId: 't', what })), what)
    assert.isNotEmpty(literalsIn(ChangedSinceSeen.fields.what.ast))
    for (const what of DraftChanged.fields.what.literals) assert.isDefined(codeOf(new DraftChanged({ draftId: 'd', what })), what)
  })

  it('has none where its facts aren’t the contract’s, and is said as before', () => {
    assert.isUndefined(codeOf({ _tag: 'TaskRefused', why: 'something new' }))
    assert.strictEqual(said({ _tag: 'TaskRefused', why: 'something new' }), "Althar can't change the task that way.")
    // What changed, of a kind the contract doesn't list: as the pull request, as before codes.
    assert.isUndefined(codeOf({ _tag: 'ChangedSinceSeen', taskId: 't', what: 'something new' }))
    assert.strictEqual(
      said({ _tag: 'ChangedSinceSeen', taskId: 't', what: 'something new' }),
      'The pull request changed since you looked. Look again, then accept it.',
    )
    assert.isUndefined(codeOf({ _tag: 'GitFailed', args: ['fetch'], cwd: '/r', stderr: '' }))
    assert.isUndefined(codeOf(new Error('boom')))
  })
})

describe('an error over the API', () => {
  it.live('reaches the window with its code, and a socket refused one it may not make with its own', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const context = yield* Layer.build(
          services({
            database: ':memory:',
            worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
            appVersion: '0.0.0-test',
            deviceName: 'Test Mac',
            agents: fakeAgents(),
            secrets: Secrets.memory(),
            connectors: fakeConnectors({}),
            accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
            artifactsRoot: mkdtempSync(join(tmpdir(), 'althar-artifacts-')),
            busy: { machine: ROOMY },
            checksAppear: Duration.zero,
          }),
        )
        const client = (sender: MessageSender) =>
          Effect.gen(function* () {
            const channel = new MessageChannel()
            yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
            yield* Effect.forkScoped(
              Layer.launch(
                connection(
                  emitterPort(channel.port1, (data) => data),
                  sender,
                ),
              ).pipe(Effect.provideContext(context)),
            )
            const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
            return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
          })
        const window = yield* client({ kind: 'window' })
        const missing = yield* Effect.flip(window.GetThread({ threadId: 'thr_missing' }))
        assert.instanceOf(missing, ApiError)
        if (missing instanceof ApiError)
          assert.deepStrictEqual(
            [missing.reason, missing.message, missing.code],
            ['NotFound', "That task isn't there any more.", { _tag: 'NotFound', what: 'task' }],
          )
        const socket = yield* client({ kind: 'socket' })
        const kept = yield* Effect.flip(socket.GetAgentCatalog({}))
        assert.instanceOf(kept, ApiError)
        if (kept instanceof ApiError)
          assert.deepStrictEqual(
            [kept.reason, kept.message, kept.code],
            ['PersonRequired', 'This home doesn’t take that from this connection yet.', { _tag: 'PersonRequired', why: 'socket' }],
          )
      }),
    ),
  )
})
