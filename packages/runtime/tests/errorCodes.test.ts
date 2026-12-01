import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import {
  Api,
  ApiError,
  clientProtocol,
  codedError,
  codeWords,
  emitterPort,
  ErrorCode,
  type MessageSender,
  type SentCode,
} from '@althar/contracts'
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
 * is. Each message here is what the runtime said before codes, word for word: a released client reads no other. Every
 * code the contract lists, each of its whys and each shape of its facts has its sentence here, which a test holds:
 * a code or a why added without one fails it.
 */

const said = (error: unknown) => words(error, (agentId) => agentId).message

type Gone = NonNullable<Extract<SentCode, { readonly _tag: 'NotFound' }>['what']>

/** The words a schema takes, through its unions and optionality: a field's literals, as a schema says them. */
const literalsIn = (ast: SchemaAST.AST): ReadonlyArray<string> =>
  SchemaAST.isUnion(ast) ? ast.types.flatMap(literalsIn) : SchemaAST.isLiteral(ast) && typeof ast.literal === 'string' ? [ast.literal] : []

/** This computer, as the runtime names it at the start of a sentence. */
const Device = thisDevice().replace(/^t/, 'T')

/**
 * One pinned sentence: a code, with its facts in one shape, and the words a client released before codes read for it;
 * with the runtime's error it is sent for, where the runtime makes it of one. A code whose words name what only the
 * home knows (`home`) is said by the runtime alone, and by a client by its message.
 */
interface Pinned {
  readonly code: SentCode
  readonly said: string
  readonly error?: unknown
  readonly home?: true
}

const pin = (code: SentCode, said: string, error?: unknown): Pinned => ({ code, said, ...(error === undefined ? {} : { error }) })

/** Each of a code's whys, and what a released client read of each. */
const byWhy = <W extends string>(sentences: Readonly<Record<W, string>>, made: (why: W, said: string) => Pinned): ReadonlyArray<Pinned> =>
  (Object.keys(sentences) as Array<W>).map((why) => made(why, sentences[why]))

const TASK = {
  merged: 'The task is merged.',
  branch_gone: 'The task’s worktree and branch are gone.',
  abandoned: 'The task is abandoned. Reopen it to carry on.',
  no_title: 'Give the task a title.',
  title_too_long: 'Keep the title to a few words.',
  folder_in_use: 'Something is running in the task’s folder. Stop it, then remove the folder.',
  folder_in_way: 'Something else is where the task’s folder goes. Move it away, then try again.',
  no_lead: 'The task has no lead to change.',
  pull_open: 'Its pull request is open, so it waits there: merge or close it first.',
} as const

const SHIP = {
  held: 'These commits wait for Ship, which runs the review first.',
  working: 'The task is at work. Ship once it’s done.',
  nothing: 'Nothing waits to ship.',
  not_shipping: 'The task isn’t shipping now, so there is no route to change.',
  merging: 'It’s merging already: the merge reached its host before the change.',
} as const

/** A merge refused into main, three files in the way. */
const MERGE_INTO = {
  pull_request: 'The task has a pull request: merge it there.',
  settled: 'The task is settled.',
  changed: 'The task’s branch changed since you looked. Look again, then merge.',
  conflicts: 'It conflicts with main in a.ts, b.ts and 1 more.',
  resolving: 'It conflicts with main in a.ts, b.ts and 1 more. The lead is resolving it.',
  busy: 'Your main checkout has uncommitted changes to a.ts, b.ts and 1 more.',
  submodule: 'Submodule src/a.ts has uncommitted changes, or isn’t at the commit recorded for it.',
  unreadable: 'Couldn’t read the default branch’s checkout. Nothing was merged.',
  untracked: 'Your main checkout has untracked files in the way: a.ts, b.ts and 1 more.',
  moved: 'a.ts moved meanwhile. Merge again.',
  missing: `${Device} has no a.ts branch to merge into.`,
  nothing: "Its work is already in main: there's nothing to merge.",
} as const

/** The same, with no branch named and no files, only what it is about. */
const MERGE_BARE = {
  pull_request: 'The task has a pull request: merge it there.',
  settled: 'The task is settled.',
  changed: 'The task’s branch changed since you looked. Look again, then merge.',
  conflicts: 'It conflicts with the default branch in main.',
  resolving: 'It conflicts with the default branch in main. The lead is resolving it.',
  busy: 'Your the default branch checkout has changes in the way.',
  submodule: 'Submodule main has uncommitted changes, or isn’t at the commit recorded for it.',
  unreadable: 'Couldn’t read the default branch’s checkout. Nothing was merged.',
  untracked: 'Your the default branch checkout has untracked files in the way: .',
  moved: 'main moved meanwhile. Merge again.',
  missing: `${Device} has no main branch to merge into.`,
  nothing: "Its work is already in the default branch: there's nothing to merge.",
} as const

/** A pull request with nothing to open, the files it concerns named. */
const OPEN_FILES = {
  working: "The task's work isn't done yet.",
  settled: 'The task is settled.',
  opened: 'The task already has its pull request.',
  nothing: 'Every commit is in a pull request already.',
  uncommitted: 'The lead left changes it didn’t commit, in a.ts, b.ts. Ask it to commit them, then open the pull request again.',
  conflicts:
    'It conflicts with the default branch, in a.ts, b.ts. Ask the lead to merge the default branch in, then open the pull request again.',
} as const

/** The same, with none named. */
const OPEN_BARE = {
  ...OPEN_FILES,
  uncommitted: 'The lead left changes it didn’t commit. Ask it to commit them, then open the pull request again.',
  conflicts: 'It conflicts with the default branch. Ask the lead to merge the default branch in, then open the pull request again.',
} as const

/** What isn't there any more, by the runtime's kind for it: what the code says, and what a released client read. */
const GONE: ReadonlyArray<readonly [kind: string, what: Gone | undefined, said: string]> = [
  ['project', 'project', "That project isn't there any more."],
  ['task', 'task', "That task isn't there any more."],
  ['task thread', 'task', "That task isn't there any more."],
  ['thread', 'task', "That task isn't there any more."],
  ['task thread with a ready worktree', 'worktree', "That task’s worktree isn't there any more."],
  ['thread item', 'message', "That message isn't there any more."],
  ['plan', 'plan', "That plan isn't there any more."],
  ['automation', 'automation', "That automation isn't there any more."],
  ['attention_request', 'call', "That call isn't there any more."],
  ['provider_session', 'agent', "That agent isn't there any more."],
  ['folder', 'folder', "That folder isn't there any more."],
  ['account', 'account', "That account isn't there any more."],
  ['repository', 'repository', "That repository isn't there any more."],
  ['output', 'output', "That output isn't there any more."],
  ['document', 'document', "That document isn't there any more."],
  ['file', 'file', "That file isn't there any more."],
  ['note', 'note', "That note isn't there any more."],
  ['preset', 'preset', "That preset isn't there any more."],
  ['helper', 'helper', "That helper isn't there any more."],
  ['change', 'change', "That change isn't there any more."],
  ['remote', 'remote', 'Its repositories have no remote to push to. Add one with git, then push again.'],
  [
    'offered_model',
    'offered_model',
    'No account this project uses offers that model. Allow the account that does in the project’s settings, or pick another model.',
  ],
  ['canvas', undefined, "That thing isn't there any more."],
]

/** Every code, every why of it and every shape of its facts, and what a client released before codes read for each. */
const PINNED: ReadonlyArray<Pinned> = [
  pin(
    { _tag: 'ApiVersionMismatch', runtimeVersion: 2, clientVersion: 1 },
    'This home runs a newer Althar than this one. Update this one, then connect again.',
  ),
  pin(
    { _tag: 'ApiVersionMismatch', runtimeVersion: 1, clientVersion: 2 },
    'This home runs an older Althar than this one. Update Althar on the home, then connect again.',
  ),
  pin(
    { _tag: 'ApiVersionMismatch', runtimeVersion: 1, clientVersion: 1 },
    'This home’s host and its runtime are different releases of Althar. Update Althar on the home, then connect again.',
  ),
  pin(
    { _tag: 'ApiVersionMismatch', runtimeVersion: 1 },
    'This client didn’t say which API version it speaks; this runtime serves version 1.',
  ),
  pin(
    { _tag: 'HomeLacks', call: 'GetPlanUsage' },
    'This home runs an older Althar, without this yet. Update Althar on the home to use it.',
  ),
  pin({ _tag: 'HomeKeeps', call: 'ListEditors' }, 'This home doesn’t take that from a window on another computer yet.'),
  pin({ _tag: 'PersonRequired', why: 'socket' }, 'This home doesn’t take that from this connection yet.'),
  pin({ _tag: 'PersonRequired', why: 'trackers' }, 'Connect or remove a tracker in the person’s own window.'),
  pin({ _tag: 'Forbidden', why: 'admin' }, 'Pair and remove devices from a window over SSH, or on the home itself.'),
  pin({ _tag: 'Forbidden', why: 'goals' }, 'Set goals from Althar’s window or a paired device.'),
  ...GONE.map(([kind, what, said]) =>
    pin({ _tag: 'NotFound', ...(what === undefined ? {} : { what }) }, said, new NotFound({ kind, id: 'x' })),
  ),
  ...byWhy(TASK, (why, said) => pin({ _tag: 'TaskRefused', why }, said, new TaskRefused({ taskId: 't', why }))),
  ...byWhy(SHIP, (why, said) => pin({ _tag: 'ShipRefused', why }, said, new ShipRefused({ taskId: 't', why }))),
  ...byWhy(MERGE_INTO, (why, said) => {
    const facts = { into: 'main', files: ['src/a.ts', 'src/b.ts', 'c.ts'], detail: 'a.ts' }
    return {
      ...pin({ _tag: 'CantMerge', why, ...facts }, said, new CantMerge({ taskId: 't', why, ...facts })),
      ...(why === 'missing' ? { home: true } : {}),
    }
  }),
  ...byWhy(MERGE_BARE, (why, said) => ({
    ...pin({ _tag: 'CantMerge', why, files: [], detail: 'main' }, said, new CantMerge({ taskId: 't', why, detail: 'main' })),
    ...(why === 'missing' ? { home: true } : {}),
  })),
  pin(
    { _tag: 'CantMerge', why: 'untracked', into: 'web’s main', files: ['src/new.ts'], detail: '/code/web' },
    'Your web’s main checkout has an untracked file in the way: new.ts.',
    new CantMerge({ taskId: 't', why: 'untracked', into: 'web’s main', files: ['src/new.ts'], detail: '/code/web' }),
  ),
  ...byWhy(OPEN_FILES, (why, said) =>
    pin({ _tag: 'NoChangeToOpen', why, files: 'a.ts, b.ts' }, said, new NoChangeToOpen({ taskId: 't', why, detail: 'a.ts, b.ts' })),
  ),
  ...byWhy(OPEN_BARE, (why, said) => pin({ _tag: 'NoChangeToOpen', why }, said, new NoChangeToOpen({ taskId: 't', why }))),
  pin(
    { _tag: 'ChangedSinceSeen' },
    'The pull request changed since you looked. Look again, then accept it.',
    new ChangedSinceSeen({ taskId: 't' }),
  ),
  pin(
    { _tag: 'ChangedSinceSeen', what: 'branch' },
    'The branch changed since you looked. Look again, then push.',
    new ChangedSinceSeen({ taskId: 't', what: 'branch' }),
  ),
  pin(
    { _tag: 'ChangedSinceSeen', what: 'folder' },
    'The task’s folder changed since you looked. Look again, then remove it.',
    new ChangedSinceSeen({ taskId: 't', what: 'folder' }),
  ),
  pin({ _tag: 'SessionRunning' }, 'An agent is already working on this task.', new SessionRunning({ threadId: 't' })),
  pin({ _tag: 'NoSession' }, 'The task isn’t running.', new NoSession({ threadId: 't' })),
  pin({ _tag: 'RetryRefused' }, 'There is no failed turn or lost connection to try again.', new RetryRefused()),
  pin({ _tag: 'NothingToClear' }, 'The view is already clear.', new NothingToClear({ threadId: 't' })),
  pin({ _tag: 'AlreadyDelivered' }, 'The agent already has that message.', new AlreadyDelivered({ itemId: 'i' })),
  pin({ _tag: 'AttentionClosed' }, 'That call is closed.', new AttentionClosed({ attentionId: 'a' })),
  pin(
    { _tag: 'QuestionUnanswered' },
    'Answer each question: pick an option, or write your own.',
    new QuestionUnanswered({ attentionId: 'a', field: 'f' }),
  ),
  pin(
    { _tag: 'AlwaysNotOffered' },
    "That can't be kept as a rule. Answer it once.",
    new AlwaysNotOffered({ attentionId: 'a', scope: 's' }),
  ),
  pin(
    { _tag: 'NothingToWaitFor' },
    "The agent didn't say when its limit resets. Pick another model, or try again.",
    new NothingToWaitFor({ attentionId: 'a' }),
  ),
  pin({ _tag: 'NotHeld' }, "The step isn't waiting for its usage limit any more.", new NotHeld({ taskId: 't' })),
  pin(
    { _tag: 'RulesChanged' },
    "The project's rules changed meanwhile. Make the change again.",
    new RulesChanged({ projectId: 'p', revision: 2, expected: 1 }),
  ),
]

/** Each code the contract lists, and of each of its facts that are words, the words it takes and whether it may be left out. */
const listed = (): ReadonlyArray<{
  readonly tag: string
  readonly facts: ReadonlyArray<{ readonly name: string; readonly words: ReadonlyArray<string>; readonly optional: boolean }>
}> =>
  (SchemaAST.isUnion(ErrorCode.ast) ? ErrorCode.ast.types : []).flatMap((member) => {
    if (!SchemaAST.isObjects(member)) return []
    const [tag] = literalsIn(member.propertySignatures.find((field) => field.name === '_tag')?.type ?? member)
    if (tag === undefined || tag === 'Unknown') return []
    const facts = member.propertySignatures
      .filter((field) => field.name !== '_tag')
      .map((field) => ({
        name: String(field.name),
        // What a client makes of a word it doesn't know is never sent, so never pinned.
        words: literalsIn(field.type).filter((word) => word !== 'unknown'),
        optional: SchemaAST.isUnion(field.type) && field.type.types.some((type) => type._tag === 'Undefined'),
      }))
      .filter((fact) => fact.words.length > 0)
    return [{ tag, facts }]
  })

describe('an error with a code', () => {
  it('has every sentence of every code pinned: each why, and each shape of its facts, a new one too', () => {
    const codes = listed()
    assert.isAtLeast(codes.length, 22)
    for (const { tag, facts } of codes) {
      const ofTag = PINNED.filter((pinned) => pinned.code._tag === tag)
      assert.isNotEmpty(ofTag, `${tag} has no pinned sentence`)
      for (const fact of facts) {
        const said = ofTag.map((pinned) => (pinned.code as Readonly<Record<string, unknown>>)[fact.name])
        for (const word of fact.words) assert.include(said, word, `${tag}'s ${fact.name} ${word} has no pinned sentence`)
        if (fact.optional) assert.include(said, undefined, `${tag} without its ${fact.name} has no pinned sentence`)
      }
    }
  })

  it('says each as a client released before codes read it, as a client of this release says its code', () => {
    for (const { code, said: before, error, home } of PINNED) {
      const name = JSON.stringify(code)
      // What a client of this release says: the code's words, or the home's message for what only the home can say.
      assert.strictEqual(codeWords(code), home === true ? undefined : before, name)
      if (home !== true) assert.strictEqual(codedError(code).message, before, name)
      if (error === undefined) continue
      // What the runtime sends a released client, and the code it sends with it.
      assert.strictEqual(said(error), before, name)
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
