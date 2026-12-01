import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, ApiError, clientProtocol, codeWords, emitterPort, type MessageSender } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, SchemaAST } from 'effect'
import { RpcClient } from 'effect/rpc'

import { connection, services } from '../src/Api'
import { thisDevice } from '../src/device'
import { codeOf } from '../src/errorCodes'
import {
  AlreadyDelivered,
  AlwaysNotOffered,
  AttentionClosed,
  CantMerge,
  ChangedSinceSeen,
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
} from '../src/errors'
import { Secrets } from '../src/Secrets'
import { words } from '../src/words'

import { fakeAgents, fakeConnectors, ROOMY } from './support'

/*
 * What goes across the wire is a code (docs/plans/refactor.md, 3.6): the runtime sends each error it has one for
 * with its code, for a client to say in its own words, and its message, which a client already released shows as it
 * is. Each message here is what the runtime said before codes, word for word: a released client reads no other.
 */

const said = (error: unknown) => words(error, (agentId) => agentId).message

/** The words a schema takes, through its unions and optionality: a field's literals, as a schema says them. */
const literalsIn = (ast: SchemaAST.AST): ReadonlyArray<string> =>
  SchemaAST.isUnion(ast) ? ast.types.flatMap(literalsIn) : SchemaAST.isLiteral(ast) && typeof ast.literal === 'string' ? [ast.literal] : []

/** Each coded error, the words a client released before codes read for it, and its code. */
const BEFORE: ReadonlyArray<readonly [error: unknown, message: string, code: unknown]> = [
  [new NotFound({ kind: 'task', id: 't' }), "That task isn't there any more.", { _tag: 'NotFound', what: 'task' }],
  [new NotFound({ kind: 'task thread', id: 't' }), "That task isn't there any more.", { _tag: 'NotFound', what: 'task' }],
  [
    new NotFound({ kind: 'task thread with a ready worktree', id: 't' }),
    "That task’s worktree isn't there any more.",
    { _tag: 'NotFound', what: 'worktree' },
  ],
  [new NotFound({ kind: 'thread item', id: 'i' }), "That message isn't there any more.", { _tag: 'NotFound', what: 'message' }],
  [new NotFound({ kind: 'attention_request', id: 'a' }), "That call isn't there any more.", { _tag: 'NotFound', what: 'call' }],
  [new NotFound({ kind: 'provider_session', id: 's' }), "That agent isn't there any more.", { _tag: 'NotFound', what: 'agent' }],
  [new NotFound({ kind: 'canvas', id: 'c' }), "That thing isn't there any more.", { _tag: 'NotFound' }],
  [
    new NotFound({ kind: 'remote', id: 't' }),
    'Its repositories have no remote to push to. Add one with git, then push again.',
    { _tag: 'NotFound', what: 'remote' },
  ],
  [
    new NotFound({ kind: 'offered_model', id: 'm' }),
    'No account this project uses offers that model. Allow the account that does in the project’s settings, or pick another model.',
    { _tag: 'NotFound', what: 'offered_model' },
  ],
  [new TaskRefused({ taskId: 't', why: 'merged' }), 'The task is merged.', { _tag: 'TaskRefused', why: 'merged' }],
  [
    new TaskRefused({ taskId: 't', why: 'pull_open' }),
    'Its pull request is open, so it waits there: merge or close it first.',
    { _tag: 'TaskRefused', why: 'pull_open' },
  ],
  [new ShipRefused({ taskId: 't', why: 'nothing' }), 'Nothing waits to ship.', { _tag: 'ShipRefused', why: 'nothing' }],
  [
    new ShipRefused({ taskId: 't', why: 'merging' }),
    'It’s merging already: the merge reached its host before the change.',
    { _tag: 'ShipRefused', why: 'merging' },
  ],
  [
    new CantMerge({ taskId: 't', why: 'conflicts', detail: 'a.ts', into: 'main', files: ['src/a.ts', 'src/b.ts', 'c.ts'] }),
    'It conflicts with main in a.ts, b.ts and 1 more.',
    { _tag: 'CantMerge', why: 'conflicts', into: 'main', files: ['src/a.ts', 'src/b.ts', 'c.ts'], detail: 'a.ts' },
  ],
  [
    new CantMerge({ taskId: 't', why: 'busy', detail: 'main' }),
    'Your the default branch checkout has changes in the way.',
    { _tag: 'CantMerge', why: 'busy', files: [], detail: 'main' },
  ],
  [
    new CantMerge({ taskId: 't', why: 'nothing', detail: 'main' }),
    "Its work is already in the default branch: there's nothing to merge.",
    { _tag: 'CantMerge', why: 'nothing', files: [], detail: 'main' },
  ],
  [
    new NoChangeToOpen({ taskId: 't', why: 'uncommitted', detail: 'a.ts, b.ts' }),
    'The lead left changes it didn’t commit, in a.ts, b.ts. Ask it to commit them, then open the pull request again.',
    { _tag: 'NoChangeToOpen', why: 'uncommitted', files: 'a.ts, b.ts' },
  ],
  [
    new NoChangeToOpen({ taskId: 't', why: 'conflicts' }),
    'It conflicts with the default branch. Ask the lead to merge the default branch in, then open the pull request again.',
    { _tag: 'NoChangeToOpen', why: 'conflicts' },
  ],
  [new NoChangeToOpen({ taskId: 't', why: 'opened' }), 'The task already has its pull request.', { _tag: 'NoChangeToOpen', why: 'opened' }],
  [
    new ChangedSinceSeen({ taskId: 't' }),
    'The pull request changed since you looked. Look again, then accept it.',
    { _tag: 'ChangedSinceSeen' },
  ],
  [
    new ChangedSinceSeen({ taskId: 't', what: 'folder' }),
    'The task’s folder changed since you looked. Look again, then remove it.',
    { _tag: 'ChangedSinceSeen', what: 'folder' },
  ],
  [new SessionRunning({ threadId: 't' }), 'An agent is already working on this task.', { _tag: 'SessionRunning' }],
  [new NoSession({ threadId: 't' }), 'The task isn’t running.', { _tag: 'NoSession' }],
  [new RetryRefused(), 'There is no failed turn or lost connection to try again.', { _tag: 'RetryRefused' }],
  [new NothingToClear({ threadId: 't' }), 'The view is already clear.', { _tag: 'NothingToClear' }],
  [new AlreadyDelivered({ itemId: 'i' }), 'The agent already has that message.', { _tag: 'AlreadyDelivered' }],
  [new AttentionClosed({ attentionId: 'a' }), 'That call is closed.', { _tag: 'AttentionClosed' }],
  [
    new QuestionUnanswered({ attentionId: 'a', field: 'f' }),
    'Answer each question: pick an option, or write your own.',
    { _tag: 'QuestionUnanswered' },
  ],
  [new AlwaysNotOffered({ attentionId: 'a', scope: 's' }), "That can't be kept as a rule. Answer it once.", { _tag: 'AlwaysNotOffered' }],
  [
    new NothingToWaitFor({ attentionId: 'a' }),
    "The agent didn't say when its limit resets. Pick another model, or try again.",
    { _tag: 'NothingToWaitFor' },
  ],
  [new NotHeld({ taskId: 't' }), "The step isn't waiting for its usage limit any more.", { _tag: 'NotHeld' }],
  [
    new RulesChanged({ projectId: 'p', revision: 2, expected: 1 }),
    "The project's rules changed meanwhile. Make the change again.",
    { _tag: 'RulesChanged' },
  ],
]

describe('an error with a code', () => {
  it('says what a client released before codes read, and a client of this release says the same of its code', () => {
    for (const [error, before, code] of BEFORE) {
      assert.strictEqual(said(error), before, JSON.stringify(error))
      assert.deepStrictEqual(codeOf(error), code, JSON.stringify(error))
      assert.strictEqual(codeWords(codeOf(error) ?? { _tag: 'Unknown' }), before, JSON.stringify(error))
    }
  })

  it('leaves a branch missing here to the runtime, which names its own computer', () => {
    const missing = new CantMerge({ taskId: 't', why: 'missing', detail: 'main' })
    assert.deepStrictEqual(codeOf(missing), { _tag: 'CantMerge', why: 'missing', files: [], detail: 'main' })
    assert.strictEqual(said(missing), `${thisDevice().replace(/^t/, 'T')} has no main branch to merge into.`)
  })

  it('is had by every why the runtime’s errors say, so none goes uncoded', () => {
    for (const why of TaskRefused.fields.why.literals) assert.isDefined(codeOf(new TaskRefused({ taskId: 't', why })), why)
    for (const why of ShipRefused.fields.why.literals) assert.isDefined(codeOf(new ShipRefused({ taskId: 't', why })), why)
    for (const why of CantMerge.fields.why.literals) assert.isDefined(codeOf(new CantMerge({ taskId: 't', why, detail: '' })), why)
    for (const why of NoChangeToOpen.fields.why.literals) assert.isDefined(codeOf(new NoChangeToOpen({ taskId: 't', why })), why)
    for (const what of literalsIn(ChangedSinceSeen.fields.what.ast) as ReadonlyArray<'branch'>)
      assert.isDefined(codeOf(new ChangedSinceSeen({ taskId: 't', what })), what)
    assert.isNotEmpty(literalsIn(ChangedSinceSeen.fields.what.ast))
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
