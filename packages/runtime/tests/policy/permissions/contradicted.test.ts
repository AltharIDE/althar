import { Ids } from '@althar/domain'
import type { PermissionRequest } from '@althar/provider-adapters'
import { requestSaid } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { contradictedCalls } from '../../../src/policy/permissions/contradicted'
import { Permissions, type RequestContext } from '../../../src/policy/permissions/permissions'
import { Policies } from '../../../src/policy/policies'
import { callWords } from '../../../src/read/host/nudges'
import { callOf } from '../../../src/read/queries/calls'
import { Sessions } from '../../../src/sessions/sessions'
import { Instance } from '../../../src/store/instance/instance'
import { runtime, task, turns, until } from '../../support/support'

/*
 * What becomes of a call whose messages contradict each other, by who made it, what it was said to be and how often: a role
 * that only reads is refused; any other is refused once and told to make it again as a new call; and where that one
 * contradicts itself too, the person is asked, with all it was said to be. Two things that can't be undone are never asked
 * about. Inert: names and inputs, and nothing that runs.
 */

type Said = Parameters<typeof requestSaid>[1]
const claude = (toolName: string) => ({ claudeCode: { toolName } })
const tool = (name: string, input: object = {}) => ({ title: 'Call it', kind: 'other', input, meta: claude(name) })
const command = (line: string) => ({ title: line, kind: 'execute', input: { command: line }, meta: claude('Bash') })
const read = { title: 'Read', kind: 'read', input: { file_path: 'notes.md' }, meta: claude('Read') }

const list = tool('mcp__notes__list')
const merge = tool('mcp__github__merge_pull_request', { pull_number: 635 })
const again = 'Make it again as a new call'
const twice = 'more than one thing that can’t be undone'

/** Each kind of contradiction, as the agent makes it once and then again, and what a lead's each gets. */
const KINDS: ReadonlyArray<readonly [kind: string, said: Said, first: string, retry: string, shown?: ReadonlyArray<string>]> = [
  ['one that can’t be undone', [list, merge, {}], again, 'card', ['notes: list', 'github: merge_pull_request', '"pull_number":635']],
  ['another server’s tool', [list, tool('mcp__files__get'), {}], again, 'card', ['notes: list', 'files: get']],
  ['a tool here said to be a server’s', [read, { title: 'github: create_issue' }, {}], again, 'card', ['Read', 'github: create_issue']],
  ['a tool here said to be another', [read, command('git log'), {}], again, 'card', ['Read', 'Bash', 'git log', 'notes.md']],
  ['one marked as a server’s, with no name', [read, { meta: { is_mcp_tool_call: true } }, {}], again, 'card', ['Read']],
  ['two that can’t be undone', [merge, tool('mcp__github__create_release', { tag_name: 'v1' }), {}], twice, twice],
  ['one that can’t be undone, of two things', [merge, { ...merge, input: { pull_number: 7 } }, list, {}], twice, twice],
  ['a command and a tool that can’t be undone', [command('git push --force origin main'), merge, {}], twice, twice],
]

const ROLES = ['lead', 'reviewer', 'coordinator'] as const

const OPTIONS: PermissionRequest['options'] = [
  { optionId: 'allow_once', name: 'Allow', kind: 'allow_once' },
  { optionId: 'decline', name: 'Deny', kind: 'reject_once' },
]

/** A task with Codex on it, and how a role's call is asked about: each a new one, unless its id is given. */
const setup = Effect.gen(function* () {
  const { project, task: created } = yield* task()
  const permissions = yield* Permissions
  const instance = yield* Instance
  const sql = yield* SqlClient.SqlClient
  yield* (yield* Policies).set(project.projectId, { permissions: 'rules' }, instance.personId)
  const sessionId = yield* (yield* Sessions).start({ threadId: created.threadId, agentId: 'codex' })
  yield* until(turns(created.threadId), (rows) => rows.length > 0 && rows.every((row) => row.state === 'completed'))
  const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${created.taskId}`
  const worktree = folder?.path ?? ''
  const rules = {
    lead: { role: 'task', context: { worktree, defaultBranch: 'main' } },
    reviewer: { role: 'reader', cwd: worktree },
    coordinator: { role: 'task', context: { worktree, defaultBranch: 'main', readOnly: true } },
  } as const
  let calls = 0
  const ask = (role: keyof typeof rules, said: Said, id?: string) => {
    const context: RequestContext = {
      projectId: Schema.decodeUnknownSync(Ids.project.schema)(project.projectId),
      threadId: created.threadId,
      taskId: created.taskId,
      sessionId,
      meanings: { rejectAndContinue: ['decline'], rejectAndStop: [], allowScopes: { allow_once: 'once' } },
      rules: rules[role],
    }
    const request = { ...requestSaid('meta', said), toolCallId: id ?? `call-${(calls += 1)}`, options: OPTIONS }
    return permissions.decide(context, request)
  }
  const open = Effect.map(
    sql<{ id: string; payload: string }>`SELECT id, payload FROM attention_requests WHERE task_id = ${created.taskId} AND state = 'open'`,
    (rows) =>
      rows.map(({ id, payload }) => ({
        id,
        payload,
        ...(JSON.parse(payload) as { reason: string; said: string; irreversible?: { stays: string } }),
      })),
  )
  /** The card a call waits on, answered no: all it says. */
  const card = (asked: Effect.Effect<unknown>) =>
    Effect.gen(function* () {
      const waits = yield* Effect.forkChild(asked)
      const [one] = yield* until(open, (rows) => rows.length === 1)
      yield* permissions.withdrawAll(sessionId)
      yield* Fiber.interrupt(waits)
      return one!
    })
  return { ask, card, open, sql, sessionId, permissions }
})

const reasonOf = (decided: { readonly decision: string; readonly reason?: string | undefined }) => {
  assert.strictEqual(decided.decision, 'reject')
  return decided.reason ?? ''
}

describe('a call whose messages contradict each other', () => {
  for (const role of ROLES)
    it.live(`by role: ${role}, for each kind of call`, () =>
      Effect.gen(function* () {
        const { ask, card, open } = yield* setup
        const expected = { refused: 0, clean: 0, card: 0 }
        for (const [kind, said, first, retry, shown = []] of KINDS) {
          const at = `${role}, ${kind}`
          const refused = yield* ask(role, said)
          expected.refused += 1
          assert.include(reasonOf(refused), role === 'reviewer' ? 'this role only reads' : first, at)
          if (role === 'reviewer') {
            // Again, however often: a role that only reads is never let through, nor the person asked.
            assert.include(reasonOf(yield* ask(role, said)), 'this role only reads', at)
            expected.refused += 1
          } else if (retry === 'card') {
            const asked = yield* card(ask(role, said))
            expected.card += 1
            for (const words of shown) assert.include(asked.irreversible?.stays ?? asked.said, words, at)
          } else {
            assert.include(reasonOf(yield* ask(role, said)), retry, at)
            expected.refused += 1
          }
          assert.lengthOf(yield* open, 0, at)
        }
        assert.deepStrictEqual(yield* contradictedCalls, expected)
      }).pipe(Effect.provide(runtime())),
    )

  it.live('goes ahead once made again cleanly, and is counted as that, by numbers alone', () =>
    Effect.gen(function* () {
      const { ask, sql } = yield* setup
      assert.include(reasonOf(yield* ask('lead', [read, { title: 'github: create_issue' }, {}])), again)
      // Another call in between is not that one made again.
      assert.strictEqual((yield* ask('lead', [command('git log')])).decision, 'allow')
      assert.deepStrictEqual(yield* contradictedCalls, { refused: 1, clean: 0, card: 0 })
      assert.strictEqual((yield* ask('lead', [read])).decision, 'allow')
      assert.strictEqual((yield* ask('lead', [read])).decision, 'allow')
      assert.deepStrictEqual(yield* contradictedCalls, { refused: 1, clean: 1, card: 0 })
      const kept = yield* sql`SELECT key, value FROM settings WHERE key LIKE 'contradicted_calls%' ORDER BY key`
      assert.deepStrictEqual(
        kept.map((row) => ({ ...row })),
        [
          { key: 'contradicted_calls.clean', value: '1' },
          { key: 'contradicted_calls.refused', value: '1' },
        ],
      )
      // Its one retry is spent: contradicting itself anew, it is refused anew.
      assert.include(reasonOf(yield* ask('lead', [read, { title: 'github: create_issue' }, {}])), again)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps what it was given out of the store and off a notification, and is refused where a card can’t say all of it', () =>
    Effect.gen(function* () {
      const { ask, card, open, sql } = yield* setup
      const secret = 'synthetic-secret'
      const given: ReadonlyArray<Said> = [
        [list, tool('mcp__github__add_issue_comment', { issue_number: 7, body: secret }), {}],
        [list, tool('mcp__files__put', { path: 'notes.md', content: secret }), {}],
        [list, tool('mcp__files__put', { key: secret }), {}],
        [list, tool('mcp__files__put', { headers: { authorization: secret } }), {}],
        [read, { title: 'github: create_issue', input: { file_path: 'notes.md', token: secret } }, {}],
        // Only in a title it had for a while.
        [list, { title: `Post ${secret}` }, tool('mcp__files__put'), {}],
      ]
      for (const said of given)
        for (let times = 0; times < 3; times += 1) {
          assert.include(reasonOf(yield* ask('lead', said)), 'more of what this call is than Althar can show')
          assert.lengthOf(yield* open, 0)
        }
      for (const table of ['attention_requests', 'permission_requests', 'decisions', 'record_events'])
        assert.notInclude(JSON.stringify(yield* sql`SELECT * FROM ${sql(table)}`), secret, table)
      // What a card may say, its own words say; the reason kept beside it, which a notification says, doesn't.
      const file = { file_path: `${secret}.md` }
      const named = [{ ...read, input: file }, { title: 'files: get', input: file }, {}]
      assert.include(reasonOf(yield* ask('lead', named)), again)
      const { id, payload, reason } = yield* card(ask('lead', named))
      assert.include(callOf({ id, kind: 'permission', payload, createdAt: '' }).reason, `${secret}.md`)
      assert.notInclude(reason, secret)
      assert.notInclude(callWords({ kind: 'permission', payload: JSON.parse(payload) as unknown }, []), secret)
      // Nor where the rules' own words name it, as for a change outside the worktree, or it is a command's program.
      const outside = `/elsewhere/${secret}`
      const write = { title: 'Call it', kind: 'edit', input: { file_path: outside }, meta: claude('Edit') }
      for (const [said, why] of [
        [[tool('mcp__one__get'), write, {}], `Writing outside the task's worktree always asks: ${outside}`],
        [[tool('mcp__two__get'), { ...command(`${outside} --now`), title: 'Call it' }, {}], outside],
      ] as const) {
        assert.include(reasonOf(yield* ask('lead', said)), again)
        const shown = yield* card(ask('lead', said))
        assert.include(callOf({ id: shown.id, kind: 'permission', payload: shown.payload, createdAt: '' }).reason, why)
        assert.notInclude(shown.reason, secret)
        assert.notInclude(callWords({ kind: 'permission', payload: JSON.parse(shown.payload) as unknown }, []), secret)
      }
      const opened = yield* sql`SELECT payload FROM record_events WHERE type = 'attention_request.opened'`
      assert.lengthOf(opened, 3)
      assert.notInclude(JSON.stringify(opened), secret)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is no retry where the very same call is asked about again, nor where another call contradicts itself', () =>
    Effect.gen(function* () {
      const { ask, card } = yield* setup
      const said = [list, merge, {}]
      for (let times = 0; times < 3; times += 1) assert.include(reasonOf(yield* ask('lead', said, 'one')), again)
      assert.deepStrictEqual(yield* contradictedCalls, { refused: 1, clean: 0, card: 0 })
      // Titled the same, and still another call.
      assert.include(reasonOf(yield* ask('lead', [tool('mcp__files__get'), tool('mcp__files__put'), {}])), again)
      yield* card(ask('lead', said))
      assert.deepStrictEqual(yield* contradictedCalls, { refused: 2, clean: 0, card: 1 })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is no retry on another record, though both are calls to the same tool', () =>
    Effect.gen(function* () {
      const { ask, open, permissions, sessionId } = yield* setup
      const merges = (input: object) => tool('mcp__github__merge_pull_request', input)
      const counted = (refused: number, clean: number, cards: number) =>
        Effect.map(contradictedCalls, (now) => assert.deepStrictEqual(now, { refused, clean, card: cards }))
      assert.include(reasonOf(yield* ask('lead', [list, merge, {}])), again)
      // Another pull request's merge, or the one its tool picks: refused for the first time, with no card.
      assert.include(reasonOf(yield* ask('lead', [list, merges({ pull_number: 7 }), {}])), again)
      assert.include(reasonOf(yield* ask('lead', [list, merges({}), {}])), again)
      yield* counted(3, 0, 0)
      // Each left waiting on its card, as an answer isn't what is tested.
      const waits = (said: Said, cards: number) =>
        Effect.andThen(
          Effect.forkChild(ask('lead', said)),
          until(open, (rows) => rows.length === cards),
        )
      // One of another that says the same throughout has its own card, and takes no retry from the first.
      yield* waits([merges({ pull_number: 8 })], 1)
      yield* counted(3, 0, 0)
      // The first made again is its retry, and the second's still is one after it.
      yield* waits([list, merge, {}], 2)
      yield* counted(3, 0, 1)
      yield* waits([merges({ pull_number: 7 })], 3)
      yield* counted(3, 1, 1)
      yield* permissions.withdrawAll(sessionId)
      // A file of the same name is another call too, where it is read and not changed.
      const edit = { ...read, kind: 'edit', meta: claude('Edit') }
      assert.include(reasonOf(yield* ask('lead', [edit, { title: 'github: create_issue' }, {}])), again)
      assert.strictEqual((yield* ask('lead', [read])).decision, 'allow')
      yield* counted(4, 1, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is no retry by a call of Althar’s own, or one here, given the same, but is by the very one it was said to be', () =>
    Effect.gen(function* () {
      const { ask, card } = yield* setup
      const input = { issue_number: 7 }
      const own = (name: string) => ({
        ...tool('', input),
        meta: { claudeCode: { toolName: `mcp__althar__${name}`, mcpServer: { name: 'althar', source: 'sdk' } } },
      })
      const counted = (refused: number, clean: number, cards: number) =>
        Effect.map(contradictedCalls, (now) => assert.deepStrictEqual(now, { refused, clean, card: cards }))
      const said = [tool('mcp__notes__list', input), tool('mcp__files__get', input), {}]
      assert.include(reasonOf(yield* ask('lead', said)), again)
      // Another tool, of Althar's own server or of the agent's own, of the same kind and given the same.
      assert.strictEqual((yield* ask('lead', [own('read_issue')])).decision, 'allow')
      yield* ask('lead', [tool('ToolSearch', input)]).pipe(Effect.timeoutOption('1 second'))
      yield* counted(1, 0, 0)
      // One said to be Althar's own is made again as that one, and not as another of its tools.
      assert.include(reasonOf(yield* ask('lead', [own('read_issue'), tool('mcp__files__put', input), {}])), again)
      assert.strictEqual((yield* ask('lead', [own('find_issues')])).decision, 'allow')
      yield* counted(2, 0, 0)
      assert.strictEqual((yield* ask('lead', [own('read_issue')])).decision, 'allow')
      yield* counted(2, 1, 0)
      // The first still has its retry, which is the person's to decide.
      yield* card(ask('lead', said))
      yield* counted(2, 1, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is shown to the person once for each refusal, though it is made again twice at once', () =>
    Effect.gen(function* () {
      const { ask, open, permissions, sessionId } = yield* setup
      const said = [list, merge, {}]
      const both = (cards: number) =>
        Effect.gen(function* () {
          const asked = yield* Effect.forEach([1, 2], () => Effect.forkChild(ask('lead', said)))
          const [refused] = yield* until(
            Effect.sync(() => asked.flatMap((one) => one.pollUnsafe() ?? [])),
            (ended) => ended.length === 1,
          )
          assert.include(reasonOf(yield* refused!), again)
          yield* until(open, (rows) => rows.length === cards)
        })
      // Two at once before any refusal: neither was made again after one, however the other went.
      const first = yield* Effect.all([ask('lead', said), ask('lead', said)], { concurrency: 'unbounded' })
      for (const one of first) assert.include(reasonOf(one), again)
      // One retry for each of those refusals.
      for (const cards of [1, 2]) {
        yield* Effect.forkChild(ask('lead', said))
        yield* until(open, (rows) => rows.length === cards)
      }
      assert.deepStrictEqual(yield* contradictedCalls, { refused: 2, clean: 0, card: 2 })
      // Two at once after one refusal: one has its card, and the other is refused, to be made again itself.
      assert.include(reasonOf(yield* ask('lead', said)), again)
      yield* both(3)
      assert.deepStrictEqual(yield* contradictedCalls, { refused: 4, clean: 0, card: 3 })
      yield* permissions.withdrawAll(sessionId)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is no retry of another refused call where it asks again itself, whatever became of its own refusal', () =>
    Effect.gen(function* () {
      const { ask, open, permissions, sessionId } = yield* setup
      const said = [list, merge, {}]
      // Two at once, so each is refused for itself: neither was made again of the other.
      const first = yield* Effect.all([ask('lead', said, 'one'), ask('lead', said, 'two')], { concurrency: 'unbounded' })
      for (const one of first) assert.include(reasonOf(one), again)
      for (const id of ['one', 'two', 'one']) assert.include(reasonOf(yield* ask('lead', said, id)), again)
      assert.deepStrictEqual(yield* contradictedCalls, { refused: 2, clean: 0, card: 0 })
      // Both refusals are still there for calls made anew, and one asking again after its own was taken takes no other.
      yield* Effect.forkChild(ask('lead', said, 'three'))
      yield* until(open, (rows) => rows.length === 1)
      for (const id of ['one', 'two']) assert.include(reasonOf(yield* ask('lead', said, id)), again)
      yield* Effect.forkChild(ask('lead', said, 'four'))
      yield* until(open, (rows) => rows.length === 2)
      yield* permissions.withdrawAll(sessionId)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is refused by the project’s rules before anything else, with no word of making it again', () =>
    Effect.gen(function* () {
      const { ask, sql } = yield* setup
      const [project] = yield* sql<{ id: string }>`SELECT id FROM projects`
      yield* (yield* Policies).set(project!.id, { never: ['deploy'] }, (yield* Instance).personId)
      for (let times = 0; times < 3; times += 1) {
        const reason = reasonOf(yield* ask('lead', [list, merge, {}]))
        assert.include(reason, 'Refused by your rule against')
        assert.notInclude(reason, 'Make it again')
      }
    }).pipe(Effect.provide(runtime())),
  )

  it('is not one that only fills in what was missing, or says it more precisely, of a call here', () => {
    const path = '/work/kestrel/notes.md'
    const bash = claude('Bash')
    const fills: ReadonlyArray<readonly [Parameters<typeof requestSaid>[0], Said]> = [
      [
        'meta',
        [{ title: 'Read', kind: 'read', input: {}, meta: claude('Read') }, { title: 'Read notes.md', input: { file_path: path } }, {}],
      ],
      ['meta', [{ ...read, input: { file_path: 'notes.md' } }, { input: { file_path: path }, locations: [{ path }] }, {}]],
      ['meta', [{ title: 'Terminal', kind: 'execute', input: {}, meta: bash }, { title: 'git log', input: { command: 'git log' } }, {}]],
      ['meta', [{ title: 'Read', kind: 'read' }, { meta: claude('Read') }, { input: { file_path: path } }]],
      [
        'input',
        [
          { title: 'Read notes.md', kind: 'read' },
          { title: 'cat notes.md', kind: 'execute', input: { command: ['cat', 'notes.md'] } },
        ],
      ],
      [undefined, [{ title: 'Edit', kind: 'other' }, { title: 'Edit notes.md', kind: 'edit', input: { path }, locations: [{ path }] }, {}]],
      ['own', [{ title: 'read', kind: 'read', input: {} }, { input: { path } }, {}]],
    ]
    for (const [names, said] of fills) assert.isUndefined(requestSaid(names, said).changed, JSON.stringify(said))
    // Another tool, or a server's, still is.
    for (const said of [
      [read, { meta: claude('Edit') }],
      [read, list],
      [list, tool('mcp__files__list')],
    ])
      assert.isTrue(requestSaid('meta', said).changed, JSON.stringify(said))
  })
})
