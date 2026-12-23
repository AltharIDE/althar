import { MessageChannel } from 'node:worker_threads'

import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Schema } from 'effect'
import { Rpc, RpcClient, RpcGroup, RpcServer } from 'effect/rpc'

import {
  API_VERSION,
  API_VERSION_HEADER,
  ApiError,
  apiVersionRefusal,
  codedError,
  codeWords,
  ErrorCode,
  errorWords,
  workspaceLacks,
  workspaceVersionRefusal,
  sendable,
} from '../../src/index'
import { clientProtocol, emitterPort, serverProtocol } from '../../src/protocol/transport'

/*
 * What goes across the wire is a code (docs/plans/refactor.md, 3.6): a client of this release says an error in its
 * own words, from its code, and one already released reads the workspace's words as it did, the code passed over.
 */

/** ApiError as a client released before codes reads it. */
class ReleasedError extends Schema.TaggedError<ReleasedError>()('ApiError', {
  reason: Schema.String,
  message: Schema.String,
  why: Schema.optional(Schema.String),
  detail: Schema.optional(Schema.String),
  clientVersion: Schema.optional(Schema.Int),
  runtimeVersion: Schema.optional(Schema.Int),
}) {}

/** One call that fails, as a workspace of this release serves it, and as a client of this release and a released one call it. */
const Workspace = RpcGroup.make(Rpc.make('Fail', { payload: Schema.Struct({}), error: ApiError }))
const Released = RpcGroup.make(Rpc.make('Fail', { payload: Schema.Struct({}), error: ReleasedError }))

/** A workspace that fails its call with `sent`, over a port: what a client on the other end speaks. */
const failingWith = (sent: ApiError) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    yield* Effect.forkScoped(
      Layer.launch(
        RpcServer.layer(Workspace).pipe(
          Layer.provide(Workspace.toLayer({ Fail: () => Effect.fail(sent) })),
          Layer.provide(serverProtocol(emitterPort(channel.port1, (data) => data))),
        ),
      ),
    )
    return yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
  })

/** What a client released before codes reads of a workspace that fails with `sent`. */
const readReleased = (sent: ApiError) =>
  Effect.gen(function* () {
    const client = yield* RpcClient.make(Released).pipe(Effect.provideContext(yield* failingWith(sent)))
    const read = yield* Effect.flip(client.Fail({}))
    return read instanceof ReleasedError ? read : yield* Effect.die(read)
  })

/** What a client of this release reads of it. */
const readNow = (sent: ApiError) =>
  Effect.gen(function* () {
    const client = yield* RpcClient.make(Workspace).pipe(Effect.provideContext(yield* failingWith(sent)))
    const read = yield* Effect.flip(client.Fail({}))
    return read instanceof ApiError ? read : yield* Effect.die(read)
  })

const decode = Schema.decodeUnknownSync(ErrorCode)

describe('an error across the wire', () => {
  it.effect('reads in a client already released as the workspace said it, its code passed over', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const sent = codedError({ _tag: 'TaskRefused', why: 'merged' })
        const read = yield* readReleased(sent)
        assert.instanceOf(read, ReleasedError)
        assert.strictEqual(read.reason, 'TaskRefused')
        assert.strictEqual(read.message, 'The task is merged.')
        assert.notProperty(read, 'code')
        const merge = codedError(
          { _tag: 'CantMerge', why: 'conflicts', into: 'main', files: ['src/a.ts'], detail: 'src/a.ts' },
          { why: 'conflicts', detail: 'src/a.ts' },
        )
        const merging = yield* readReleased(merge)
        assert.deepStrictEqual(
          [merging.reason, merging.message, merging.why, merging.detail],
          ['CantMerge', 'It conflicts with main in a.ts.', 'conflicts', 'src/a.ts'],
        )
      }),
    ),
  )

  it.effect('reads in a client of this release with its code, which it says in its own words', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const read = yield* readNow(codedError({ _tag: 'NotFound', what: 'task' }))
        assert.deepStrictEqual(read.code, { _tag: 'NotFound', what: 'task' })
        assert.strictEqual(errorWords(read), "That task isn't there any more.")
      }),
    ),
  )

  it('is sent only as the contract lists it: never a code a client made of one it didn’t know', () => {
    assert.throws(() => Schema.encodeSync(ApiError)(new ApiError({ reason: 'x', message: 'y', code: { _tag: 'Unknown' } })))
    assert.throws(() => Schema.encodeSync(ErrorCode)({ _tag: 'TaskRefused', why: 'unknown' }))
    // Nor can an error be made of one: its code is what can be sent.
    const made = () => [
      // @ts-expect-error a client's fallback for a code it didn't know is never sent
      codedError({ _tag: 'Unknown' }),
      // @ts-expect-error nor its fallback for a fact it didn't know
      codedError({ _tag: 'TaskRefused', why: 'unknown' }),
    ]
    assert.isFunction(made)
  })

  it('goes without a code it can’t send, as one read from a newer workspace and not known here, and says the same', () => {
    const read = Schema.decodeUnknownSync(ApiError)({
      _tag: 'ApiError',
      reason: 'PollClosed',
      message: 'That poll is closed.',
      detail: 'p1',
      code: { _tag: 'PollClosed', poll: 'p1' },
    })
    assert.deepStrictEqual(read.code, { _tag: 'Unknown' })
    const sent = Schema.encodeSync(ApiError)(sendable(read))
    assert.deepStrictEqual(sent, { _tag: 'ApiError', reason: 'PollClosed', message: 'That poll is closed.', detail: 'p1' })
    // One it can send goes as it is.
    const merged = codedError({ _tag: 'TaskRefused', why: 'merged' })
    assert.strictEqual(sendable(merged), merged)
  })
})

describe('what a client has no words for', () => {
  it('reads a code it doesn’t know as Unknown, said by the workspace’s message', () => {
    const code = decode({ _tag: 'PollClosed', poll: 'p1' })
    assert.deepStrictEqual(code, { _tag: 'Unknown' })
    assert.isUndefined(codeWords(code))
    const error = new ApiError({ reason: 'PollClosed', message: 'That poll is closed.', code })
    assert.strictEqual(errorWords(error), 'That poll is closed.')
  })

  it('reads a fact of a code it knows that it doesn’t as unknown, said by the workspace’s message too', () => {
    const code = decode({ _tag: 'TaskRefused', why: 'archived' })
    assert.deepStrictEqual(code, { _tag: 'TaskRefused', why: 'unknown' })
    assert.strictEqual(errorWords(new ApiError({ reason: 'TaskRefused', message: 'The task is archived.', code })), 'The task is archived.')
    // What isn't there any more, of a kind it has no word for.
    const gone = decode({ _tag: 'NotFound', what: 'poll' })
    assert.strictEqual(
      errorWords(new ApiError({ reason: 'NotFound', message: 'That poll isn’t there any more.', code: gone })),
      'That poll isn’t there any more.',
    )
  })

  it('says an error with no code by the workspace’s message, and never as nothing', () => {
    assert.strictEqual(errorWords(new ApiError({ reason: 'SessionFailed', message: 'Codex couldn’t start.' })), 'Codex couldn’t start.')
    assert.strictEqual(errorWords(new ApiError({ reason: 'Other', message: ' ', code: { _tag: 'Unknown' } })), 'Althar couldn’t do that.')
  })

  it('reads a code it knows with facts of another shape as Unknown, and never loses the error for it', () => {
    // As a workspace of another release might send them: a field left out, given another type, or out of its range.
    const crafted = [
      { _tag: 'CantMerge', why: 'conflicts', detail: 'a.ts' },
      { _tag: 'NoChangeToOpen', why: 'uncommitted', files: ['a.ts'] },
      { _tag: 'ApiVersionMismatch', runtimeVersion: 1.5 },
      { _tag: 'NotFound', what: 7 },
      'TaskRefused',
    ]
    for (const code of crafted) {
      const error = Schema.decodeUnknownSync(ApiError)({ _tag: 'ApiError', reason: 'Refused', message: 'The workspace said no.', code })
      assert.deepStrictEqual(error.code, { _tag: 'Unknown' }, JSON.stringify(code))
      assert.strictEqual(errorWords(error), 'The workspace said no.')
    }
    // What isn't a code at all is still refused: only the code is read leniently, not the error around it.
    assert.throws(() => Schema.decodeUnknownSync(ApiError)({ _tag: 'ApiError', reason: 'Refused', code: { _tag: 'NotFound' } }))
  })

  it('leaves to the home what names the workspace’s own computer', () => {
    const code = decode({ _tag: 'CantMerge', why: 'missing', files: [], detail: 'main' })
    assert.isUndefined(codeWords(code))
    assert.strictEqual(
      errorWords(new ApiError({ reason: 'CantMerge', message: 'This Mac has no main branch to merge into.', code })),
      'This Mac has no main branch to merge into.',
    )
  })
})

describe('the contract’s own refusals', () => {
  it('say what they said before codes, and carry their code', () => {
    const lacks = workspaceLacks('GetPlanUsage')
    assert.deepStrictEqual(
      [lacks.reason, lacks.message, lacks.detail],
      [
        'WorkspaceLacks',
        'This workspace runs an older Althar, without this yet. Update Althar on the workspace to use it.',
        'GetPlanUsage',
      ],
    )
    assert.deepStrictEqual(lacks.code, { _tag: 'WorkspaceLacks', call: 'GetPlanUsage' })
    const newer = workspaceVersionRefusal(API_VERSION + 1)
    assert.deepStrictEqual(
      [newer.reason, newer.message, newer.clientVersion, newer.runtimeVersion],
      [
        'ApiVersionMismatch',
        'This workspace runs a newer Althar than this one. Update this one, then connect again.',
        API_VERSION,
        API_VERSION + 1,
      ],
    )
    assert.deepStrictEqual(newer.code, { _tag: 'ApiVersionMismatch', runtimeVersion: API_VERSION + 1, clientVersion: API_VERSION })
    const unsaid = apiVersionRefusal({})
    assert.deepStrictEqual(
      [unsaid?.message, unsaid?.clientVersion, unsaid?.runtimeVersion],
      [`This client didn’t say which API version it speaks; this runtime serves version ${API_VERSION}.`, undefined, API_VERSION],
    )
    assert.deepStrictEqual(unsaid?.code, { _tag: 'ApiVersionMismatch', runtimeVersion: API_VERSION })
    const older = apiVersionRefusal({ [API_VERSION_HEADER]: String(API_VERSION + 1) })
    assert.strictEqual(
      older?.message,
      'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.',
    )
    assert.strictEqual(errorWords(older ?? lacks), older?.message)
  })
})
