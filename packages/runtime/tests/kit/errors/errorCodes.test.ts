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
import { codeOf, saidOf } from '../../../src/kit/errors/errorCodes'
import { ConnectorFailed } from '@althar/connectors'

import { AccountRefused } from '../../../src/agents/accounts/accounts'
import { NoteRefused } from '../../../src/store/threads/notes'
import {
  AlreadyDelivered,
  AlwaysNotOffered,
  AttentionClosed,
  CantMerge,
  ChangedSinceSeen,
  CloneRefused,
  DocumentRefused,
  TableRefused,
  FileRefused,
  FolderRefused,
  ImageRefused,
  ProjectRefused,
  PublishRefused,
  PushRefused,
  DraftChanged,
  NoRoom,
  NoChangeToOpen,
  NoSession,
  NotInWorkspace,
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
import { refusedSignIn, words } from '../../../src/store/words/words'
import { products } from '@althar/connectors'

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

/** What the workspace says of a code a client has no words for: what another part of it said, as a carried code's workspace words. */
const WORKSPACE_SAID = 'The workspace said it its own way.'

/** The codes only a handler or a client makes, of the code itself (`codedError`), and none of the runtime's errors. */
const MADE = new Set([
  'ApiVersionMismatch',
  'WorkspaceLacks',
  'WorkspaceKeeps',
  'PersonRequired',
  'Forbidden',
  'SnapshotRequired',
  'RequestFailed',
  // Made by a client's own end of its connection.
  'ConnectionClosed',
  'CommandRefused',
  'DeviceRefused',
  'ConnectionRefused',
  'PairingRefused',
  'PhonesRefused',
  'ApprovalRefused',
  // Made by a phone's approvals and its approvers (ADR-119).
  'ApprovalRequired',
  'ApprovalExpired',
  'ApprovalStale',
  'ApprovalNotEnrolled',
  'ApproverRefused',
  'OpenElsewhere',
  'WorkersOff',
  'WorkerRefused',
  'FolderSnapshotRefused',
  'AgentConnectionRefused',
  'GoalRefused',
  'PresetRefused',
  'InstructionsRefused',
  'SkillRefused',
  'PlacementRefused',
  // Made by the account's handlers, of what Althar Cloud refused or couldn't be asked.
  'CloudRefused',
  // Made by the host that runs the relay, of what it couldn't keep in its profile.
  'RelayRefused',
])

/** What a workspace's workers and its windows elsewhere ask of it that isn't there, which only a handler refuses. */
const ASKED_ELSEWHERE = new Set(['worker', 'project_here', 'worker_file', 'task_file', 'terminal', 'picture', 'snapshot', 'preview'])

const madeByHand = (code: SentCode) => MADE.has(code._tag) || (code._tag === 'NotFound' && ASKED_ELSEWHERE.has(code.what ?? ''))

/**
 * The codes only a workspace of an earlier release sends, which none of this runtime's errors make: a task's last work on its
 * worker not copied workspace yet (`unsent`), as that workspace copied it, where this one has its worker push it.
 */
const saidByAnOlderWorkspace = (code: SentCode) => code._tag === 'NotInWorkspace' && code.why === 'unsent'

/** A product's id by its name, as a connection's error names it: none for The service. */
const productId = (name: string) => Object.values(products).find((info) => info.name === name)?.product ?? 'nothing'

/** The runtime's errors that carry their code whole, each as it is refused: by its code, with what its home says where it has no words. */
const CARRIES = [
  'ChangeRefused',
  'MergeReviewRefused',
  'ServerRefused',
  'UndoRefused',
  'BranchRefused',
  'ScreenshotsRefused',
  'AttachRefused',
  'ReviewRefused',
  'LaunchRefused',
]

/** The runtime's errors a pinned code is sent for: none for those a handler makes of the code itself (`codedError`). */
const errorsOf = (code: SentCode): ReadonlyArray<unknown> => {
  if (CARRIES.includes(code._tag)) return [{ _tag: code._tag, code, message: saidOf(code, WORKSPACE_SAID) }]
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
          ...(code.change === undefined ? {} : { change: code.change }),
        }),
      ]
    case 'NotInWorkspace':
      return code.why === 'unsent'
        ? []
        : [new NotInWorkspace({ taskId: 't', why: code.why, name: code.name, ...(code.said === undefined ? {} : { said: code.said }) })]
    case 'NoChangeToOpen':
      return [
        new NoChangeToOpen({
          taskId: 't',
          why: code.why,
          ...(code.files === undefined ? {} : { detail: code.files }),
          ...(code.paths === undefined ? {} : { files: code.paths }),
          ...(code.branch === undefined ? {} : { branch: code.branch }),
          ...(code.on === undefined ? {} : { on: code.on }),
        }),
      ]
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
    case 'NotARepository':
      return [{ _tag: code._tag, path: code.path }]
    case 'FolderRefused':
      return [
        {
          _tag: code._tag,
          reason: code.why,
          path: code.in === undefined ? `/home/p/${code.folder}` : `/home/${code.in}/${code.folder}`,
          ...(code.count === undefined ? {} : { count: code.count }),
          ...(code.names === undefined ? {} : { names: code.names }),
        },
      ]
    case 'CloneRefused':
    case 'PublishRefused':
      return [{ _tag: code._tag, reason: code.why, remote: code.remote, host: 'host' in code ? (code.host ?? '') : 'GitLab' }]
    case 'RepositoryRefused':
      return [{ _tag: code._tag, reason: code.why, name: code.name ?? '', parent: code.in === undefined ? '' : `/home/${code.in}` }]
    case 'RepositoriesNeeded':
      return [{ _tag: code._tag, unknown: code.unknown, choices: code.choices }]
    case 'BranchNotFound':
      return [{ _tag: code._tag, repository: code.repository, branch: code.branch }]
    case 'ProjectRefused':
    case 'DocumentRefused':
    case 'AccountRefused':
      return [{ _tag: code._tag, reason: code.why, path: '/a.md' }]
    case 'TableRefused':
      return [{ _tag: code._tag, reason: code.why, path: '/a.csv', ...(code.line === undefined ? {} : { line: code.line }) }]
    case 'UnknownAgent':
      return [{ _tag: code._tag, agentId: code.agentId }]
    case 'ImageRefused':
    case 'FileRefused':
      return [{ _tag: code._tag, reason: code.why, name: code.name ?? null }]
    case 'NoteRefused':
      return [{ _tag: code._tag, why: code.why, ...(code.most === undefined ? {} : { most: code.most }) }]
    case 'NotConnected':
      return [{ _tag: code._tag, product: code.service === undefined ? 'nothing' : productId(code.service), what: 'a link' }]
    case 'NotAnIssue':
      return [{ _tag: code._tag, link: 'https://x', what: code.what }]
    case 'CliSignedOut':
      return [{ _tag: code._tag, tool: 'gh', host: 'github.com' }]
    case 'CliUnanswered':
      return [{ _tag: code._tag, tool: code.tool, message: 'timed out' }]
    case 'CliElsewhere':
      return [{ _tag: code._tag, tool: code.tool, address: code.address }]
    case 'OtherAccount':
      return [{ _tag: code._tag, login: code.login, expected: code.expected }]
    case 'ConnectorFailed':
      return [{ _tag: code._tag, product: productId(code.service), reason: code.why, message: code.said ?? '' }]
    case 'PushRefused': {
      const signIn = code.why === 'sign_in_denied' || code.why === 'sign_in_forbidden'
      return [
        {
          _tag: code._tag,
          taskId: 't',
          why: signIn ? code.why.replace('sign_in_', '') : code.why,
          remote: code.remote,
          ...(code.said === undefined ? {} : { said: code.said }),
          ...(code.host === undefined ? {} : { host: code.host }),
          ...(code.needs === undefined ? {} : { needs: code.needs }),
          ...(signIn ? { signIn: { account: 'ann', kind: 'token', product: 'github', repository: 'o/r' } } : {}),
        },
      ]
    }
    case 'GitFailed':
      return [{ _tag: code._tag, args: ['push'], cwd: '/r', stderr: '' }]
    case 'GitMissing':
      return [{ _tag: 'GitFailed', args: ['init'], cwd: '/r', stderr: '', reason: 'spawn git ENOENT', missing: code.on }]
    case 'SignOutFailed':
      return [{ _tag: code._tag, line: code.line ?? 'claude logout', staying: code.staying }]
    case 'OutwardUncertain':
      return [{ _tag: code._tag, operation: 'merge' }]
    case 'DraftClosed':
    case 'ChangesClosed':
    case 'ReviewDraftClosed':
      return [{ _tag: code._tag, draftId: 'd', state: code.state ?? 'archived' }]
    case 'DraftUntitled':
    case 'CommandIdReused':
      return [{ _tag: code._tag }]
    case 'ReviewDraftIncomplete':
      return [{ _tag: code._tag, draftId: 'd', missing: code.missing }]
    case 'OptionUnavailable':
      return [{ _tag: code._tag, configId: 'effort', value: code.value, available: [] }]
    case 'TurnInProgress':
      return [{ _tag: code._tag, sessionId: 's' }]
    case 'CoordinatorUnavailable':
      return [{ _tag: code._tag, agentId: 'codex', agentName: code.name }]
    case 'DiskFull':
      // As SQLite says it through Effect's client: under the error it fails with.
      return [{ _tag: 'SqlError', reason: { cause: Object.assign(new Error('database or disk is full'), { errcode: 13 }) } }]
    case 'DatabaseInUse':
      return [{ _tag: code._tag, filename: '/p/althar.db' }]
    case 'RuleOnAnotherList':
      return [{ _tag: code._tag, pattern: code.pattern, exact: code.exact, list: code.list }]
    default:
      return []
  }
}

describe('an error with a code', () => {
  it('says each pinned sentence as a client released before codes read it, and sends its code with it', () => {
    // Each pinned code but those a handler or a client makes of the code itself is made of one of the runtime's errors.
    for (const { code } of PINNED_SENTENCES)
      assert.strictEqual(errorsOf(code).length === 0, madeByHand(code) || saidByAnOlderWorkspace(code), JSON.stringify(code))
    for (const { code, said: before } of PINNED_SENTENCES)
      for (const error of errorsOf(code)) {
        const name = JSON.stringify(error)
        // What only the runtime can say, naming its computer, it says itself: a branch missing here, a tool signed out
        // there, an account about to be removed; what git said, and whose sign-in a host refused, it has itself.
        const workspaceSays = (): string => {
          switch (code._tag) {
            case 'CantMerge':
              return `${Device} has no ${code.detail} branch to merge into.`
            case 'CliSignedOut':
              return `gh isn't signed in to github.com on ${thisDevice()}.`
            case 'SignOutFailed':
              return `Couldn't sign this account out. Try again, or remove it anyway: its sign-in may stay on ${thisDevice()}.`
            case 'GitFailed':
              return "git push didn't work."
            case 'PushRefused':
              return refusedSignIn(code.why === 'sign_in_denied' ? 'denied' : 'forbidden', {
                service: code.host ?? 'The code host',
                product: 'github',
                account: 'ann',
                kind: 'token',
                repository: 'o/r',
                cause: null,
                said: code.said ?? '',
              })
            default:
              return WORKSPACE_SAID
          }
        }
        const message = before ?? workspaceSays()
        assert.strictEqual(said(error), message, name)
        assert.deepStrictEqual(codeOf(error), code, name)
      }
  })

  it('is had by every why the runtime’s errors say, so none goes uncoded', () => {
    for (const why of TaskRefused.fields.why.literals) assert.isDefined(codeOf(new TaskRefused({ taskId: 't', why })), why)
    for (const why of ShipRefused.fields.why.literals) assert.isDefined(codeOf(new ShipRefused({ taskId: 't', why })), why)
    for (const why of CantMerge.fields.why.literals) assert.isDefined(codeOf(new CantMerge({ taskId: 't', why, detail: '' })), why)
    for (const why of NoChangeToOpen.fields.why.literals) assert.isDefined(codeOf(new NoChangeToOpen({ taskId: 't', why })), why)
    for (const why of NotInWorkspace.fields.why.literals)
      assert.isDefined(codeOf(new NotInWorkspace({ taskId: 't', why, name: 'hermes-box' })), why)
    for (const what of literalsIn(ChangedSinceSeen.fields.what.ast) as ReadonlyArray<'branch'>)
      assert.isDefined(codeOf(new ChangedSinceSeen({ taskId: 't', what })), what)
    assert.isNotEmpty(literalsIn(ChangedSinceSeen.fields.what.ast))
    for (const what of DraftChanged.fields.what.literals) assert.isDefined(codeOf(new DraftChanged({ draftId: 'd', what })), what)
    for (const reason of FolderRefused.fields.reason.literals) assert.isDefined(codeOf(new FolderRefused({ reason, path: '/p/a' })), reason)
    for (const reason of CloneRefused.fields.reason.literals)
      assert.isDefined(codeOf(new CloneRefused({ reason, remote: 'a/b', host: 'GitHub' })), reason)
    for (const reason of PublishRefused.fields.reason.literals)
      assert.isDefined(codeOf(new PublishRefused({ reason, remote: 'a/b', host: 'GitHub' })), reason)
    for (const reason of ProjectRefused.fields.reason.literals) assert.isDefined(codeOf(new ProjectRefused({ reason })), reason)
    for (const reason of DocumentRefused.fields.reason.literals)
      assert.isDefined(codeOf(new DocumentRefused({ reason, path: '/a' })), reason)
    for (const reason of TableRefused.fields.reason.literals) assert.isDefined(codeOf(new TableRefused({ reason, path: '/a' })), reason)
    for (const reason of ImageRefused.fields.reason.literals) assert.isDefined(codeOf(new ImageRefused({ reason, name: null })), reason)
    for (const reason of FileRefused.fields.reason.literals) assert.isDefined(codeOf(new FileRefused({ reason, name: 'a' })), reason)
    for (const why of NoteRefused.fields.why.literals) assert.isDefined(codeOf(new NoteRefused({ why, most: 1 })), why)
    for (const reason of AccountRefused.fields.reason.literals) assert.isDefined(codeOf(new AccountRefused({ reason })), reason)
    for (const why of PushRefused.fields.why.literals)
      assert.isDefined(codeOf(new PushRefused({ taskId: 't', why, remote: 'origin/main' })), why)
    for (const reason of ConnectorFailed.fields.reason.literals)
      assert.isDefined(codeOf(new ConnectorFailed({ product: 'github', reason, message: '' })), reason)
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
    assert.isUndefined(codeOf({ _tag: 'SessionFailed', agentId: 'codex', reason: 'x', summary: 'It stopped.' }))
    // What git said only the workspace has: its code says it was git, and its message what git said.
    assert.deepStrictEqual(codeOf({ _tag: 'GitFailed', args: ['fetch'], cwd: '/r', stderr: '' }), { _tag: 'GitFailed' })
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
        const kept = yield* Effect.flip(socket.ListEditors({}))
        assert.instanceOf(kept, ApiError)
        if (kept instanceof ApiError)
          assert.deepStrictEqual(
            [kept.reason, kept.message, kept.code],
            ['PersonRequired', 'This workspace doesn’t take that from this connection yet.', { _tag: 'PersonRequired', why: 'socket' }],
          )
      }),
    ),
  )
})
