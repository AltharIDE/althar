import { isoAfter } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Ids, newId, type ProjectId } from '@althar/domain'
import { Duration, Effect } from 'effect'
import { TestClock } from 'effect/testing'
import { SqlClient } from 'effect/sql'

import { Sessions } from '../../../src/sessions/sessions'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { commandEnv, expanded, runIn, expandedSpec, signInOf, toolKey } from '../../../src/agents/tools/agentTools'
import { compacted, describeWorktree, taskTitleOf, titleOfBranch } from '../../../src/workflow/tasks/elsewhere'
import { Accounts } from '../../../src/agents/accounts/accounts'
import { PlanUsage } from '../../../src/agents/accounts/planUsage'
import { Fetches, type Wanted } from '../../../src/connections/codeHosts/fetches'
import { ToolRefused } from '../../../src/kit/errors/toolErrors'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { ActionNotPerformed } from '../../../src/kit/errors/toolErrors'
import { timestamp } from '../../../src/store/records/records'
import {
  type AskedAction,
  CALLED_OFF,
  errandLines,
  Errands,
  type ErrandStep,
  type FreshAction,
} from '../../../src/connections/errands/errands'
import { addItem, lastWithin, piecesOf, transcript, transcriptLines } from '../../../src/store/threads/threads'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { callTool, repository, runtime } from '../../support/support'

/** A project with its coordinator thread and one draft task, for keeping errands as a press does. */
const kept = Effect.gen(function* () {
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const threadId = yield* (yield* Coordinator).thread(project.projectId)
  const created = yield* projects.createTask({
    envelope: yield* Runtime.envelope('task.create', {}),
    projectId: project.projectId,
    title: 'Release prep',
    draft: true,
  })
  const other = yield* projects.createTask({
    envelope: yield* Runtime.envelope('task.create', {}),
    projectId: project.projectId,
    title: 'Another task',
    draft: true,
  })
  const sql = yield* SqlClient.SqlClient
  const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${created.taskId}`
  const errands = yield* Errands
  const keep = (steps: ReadonlyArray<ErrandStep>) =>
    errands.keepPressed(project.projectId, threadId, `press-${Math.random()}`, 'Merge it.', steps)
  const refusal = (steps: ReadonlyArray<ErrandStep>) => Effect.map(Effect.flip(keep(steps)), (error) => error.message)
  return {
    keep,
    refusal,
    taskId: created.taskId,
    otherId: other.taskId,
    slug: row!.slug,
    sql,
    errands,
    projectId: project.projectId,
    threadId,
  }
})

const merge = (over: Partial<ErrandStep> & { slug: string; taskId: string }): ErrandStep => ({
  key: 'merge',
  tool: 'merge_pull_request',
  target: `task:${over.slug}`,
  request: {},
  waits: [{ kind: 'task_pull_request', target: over.slug }],
  ...over,
})

describe('keeping an errand refuses a step that cannot be watched', () => {
  it.live('names an unknown task, empty steps, repeated keys and incomplete steps', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const plain: ErrandStep = { key: 'a', tool: 'start_task', target: 'task:x', request: {}, waits: [{ kind: 'checks', target: 'x' }] }
      assert.include(yield* s.refusal([{ ...plain, taskId: 'nope' }]), 'has no task nope')
      assert.include(yield* s.refusal([]), 'distinct keys')
      assert.include(yield* s.refusal([plain, plain]), 'distinct keys')
      assert.include(yield* s.refusal([{ ...plain, target: '' }]), 'tool, target and what it waits on')
      assert.include(yield* s.refusal([{ ...plain, tool: '' }]), 'tool, target and what it waits on')
      assert.include(yield* s.refusal([{ ...plain, key: '' }]), 'tool, target and what it waits on')
      assert.include(yield* s.refusal([{ ...plain, waits: [] }]), 'tool, target and what it waits on')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('holds a task pull request merge to its one shape', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const base = { slug: s.slug, taskId: s.taskId }
      const shape = 'A task PR merge uses tool merge_pull_request'
      assert.include(yield* s.refusal([merge({ ...base, tool: 'push_tag' })]), shape)
      assert.include(yield* s.refusal([merge({ ...base, head: 'abc' })]), shape)
      assert.include(yield* s.refusal([merge({ ...base, branch: 'main' })]), shape)
      const loose: ErrandStep = { ...merge(base) }
      delete (loose as { taskId?: string }).taskId
      // Without a taskId the step is not tied to a task at all.
      assert.include(yield* s.refusal([loose]), shape)
      assert.include(yield* s.refusal([merge({ ...base, target: 'task:missing' })]), 'same task as taskId')
      assert.include(yield* s.refusal([merge({ ...base, request: { flavour: 'x' } })]), 'is {method?')
      assert.include(yield* s.refusal([merge({ ...base, request: { method: 3 } })]), 'is {method?')
      assert.include(yield* s.refusal([merge({ ...base, request: { method: 'fast' } })]), 'is {method?')
      assert.include(yield* s.refusal([merge({ ...base, request: { now: 'yes' } })]), 'is {method?')
      assert.include(yield* s.refusal([merge({ ...base, waits: [{ kind: 'checks', target: s.slug }] })]), 'waits on task_pull_request')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses waits Althar cannot watch, empty targets and waits on other tasks or tools', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const base = { slug: s.slug, taskId: s.taskId }
      const wait = (waits: ErrandStep['waits'], over: Partial<ErrandStep> = {}) =>
        s.refusal([{ key: 'a', tool: 'start_task', target: 'x', request: {}, waits, ...over }])
      assert.include(yield* wait([{ kind: 'moon', target: 'x' }]), 'cannot watch wait kind "moon"')
      assert.include(yield* wait([{ kind: 'checks', target: '  ' }]), 'nonempty target')
      assert.include(yield* wait([{ kind: 'lead_done', target: 'ghost' }]), 'has no task ghost')
      assert.include(yield* wait([{ kind: 'task_pull_request', target: 'ghost' }]), 'must name this step’s task')
      assert.include(yield* wait([{ kind: 'task_pull_request', target: s.slug }], { taskId: s.otherId }), 'must name this step’s task')
      assert.include(yield* wait([{ kind: 'task_pull_request', target: s.slug }], base), 'watches a merge_pull_request step')
      assert.include(yield* wait([{ kind: 'task_merged', target: s.slug }], base), 'watches a push_tag step')
      assert.include(yield* wait([{ kind: 'draft', target: 'x' }], { tool: 'push_tag' }), 'Althar cannot watch draft for push_tag')
      assert.include(yield* wait([{ kind: 'run', target: 'x' }]), 'watches a release step')
      assert.include(yield* wait([{ kind: 'post-merge', target: 'x' }]), 'watches a release step')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps a valid task merge once, adopting the same press again, and lists it', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const step = merge({ slug: s.slug, taskId: s.taskId, request: { method: 'squash', now: true } })
      const id = yield* s.errands.keepPressed(s.projectId, s.threadId, 'one', 'Merge it.', [step])
      assert.strictEqual(yield* s.errands.keepPressed(s.projectId, s.threadId, 'one', 'Merge it.', [step]), id)
      const access = { role: 'coordinator', projectId: s.projectId, threadId: s.threadId, taskId: null, sessionId: '' } as const
      const listed = JSON.parse(yield* s.errands.list(access)) as Array<{ id: string; steps: Array<{ stepKey: string }> }>
      assert.deepStrictEqual(
        listed.map((e) => [e.id, e.steps.map((one) => one.stepKey)]),
        [[id, ['merge']]],
      )
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a conversation brought in from another tool', () => {
  it('joins an agent’s run of messages into one reply and cuts what is too long', () => {
    const said = compacted([
      { role: 'person', text: 'Hi', at: null },
      { role: 'agent', text: 'One', at: null },
      { role: 'agent', text: 'Two', at: null },
      { role: 'person', text: 'Next', at: null },
    ])
    assert.deepStrictEqual(
      said.map((m) => m.text),
      ['Hi', 'One\n\nTwo', 'Next'],
    )
    const long = compacted([{ role: 'agent', text: `${'x'.repeat(8_000)}  tail`, at: null }])
    assert.include(long[0]!.text, '[… 6 more characters left out]')
    assert.strictEqual(compacted([{ role: 'agent', text: 'x'.repeat(8_000), at: null }])[0]!.text.length, 8_000)
  })

  const worktree = {
    tool: 'conductor',
    path: '/work/tree',
    branch: 'feature/retry-checkout',
    head: '0123456789abcdef0123',
    name: '',
    uncommitted: 0,
    unpushed: null,
    pullRequest: null,
  } as const

  it('says where a worktree stands: detached, by hand, named, with what it holds', () => {
    const plain = describeWorktree(worktree)
    assert.include(plain, 'on its branch, feature/retry-checkout')
    assert.include(plain, 'made in Conductor.')
    assert.notInclude(plain, 'It has ')
    const detached = describeWorktree({ ...worktree, branch: null, tool: 'hand' })
    assert.include(detached, 'detached at 0123456789ab,')
    assert.include(detached, 'made by hand')
    const holds = describeWorktree({
      ...worktree,
      name: 'Retry',
      uncommitted: 1,
      unpushed: 2,
      pullRequest: { number: 7, url: 'https://example.test/pull/7' },
    })
    assert.include(holds, 'made in Conductor as “Retry”')
    assert.include(
      holds,
      'It has 1 file changed and not committed, 2 commits not pushed, its pull request, #7 (https://example.test/pull/7).',
    )
    assert.include(describeWorktree({ ...worktree, unpushed: 0, uncommitted: 3 }), 'It has 3 files changed and not committed.')
  })

  it('titles a branch by its last part and a worktree by its name unless that is only its folder', () => {
    assert.strictEqual(titleOfBranch('feature/retry-checkout_flow'), 'Retry checkout flow')
    assert.strictEqual(titleOfBranch('trailing/'), 'trailing/')
    assert.strictEqual(titleOfBranch('---'), '---')
    assert.strictEqual(taskTitleOf({ ...worktree, name: 'Fix login' }), 'Fix login')
    assert.strictEqual(taskTitleOf({ ...worktree, name: 'tree' }), 'Retry checkout')
    assert.strictEqual(taskTitleOf({ ...worktree, name: '  ' }), 'Retry checkout')
    assert.strictEqual(taskTitleOf({ ...worktree, name: 'tree', branch: null }), 'tree')
    assert.strictEqual(taskTitleOf({ ...worktree, name: '', branch: null }), 'Work brought in')
    assert.strictEqual(taskTitleOf({ ...worktree, name: 'n'.repeat(200) }).length, 120)
    assert.strictEqual(taskTitleOf({ ...worktree, name: 'tree', path: 'C:\\work\\tree' }), 'Retry checkout')
  })
})

describe('thread lines in parts and within a budget', () => {
  it('keeps a line that fits whole and cuts a longer one into marked parts', () => {
    assert.deepStrictEqual(piecesOf('short', 10), ['short'])
    const parts = piecesOf('abcdefghijklmnopqrst', 14)
    assert.deepStrictEqual(parts, ['abcdef […]', '[…] ghijkl […]', '[…] mnopqr […]', '[…] st'])
    assert.strictEqual(piecesOf('abc', 2).length, 3)
  })

  it('keeps the last lines that fit, at most `last`, and counts what it leaves out', () => {
    const lines = ['aaa', 'bbb', 'ccc', 'ddd'].map((text) => ({ text }))
    assert.deepStrictEqual(lastWithin(lines, 100), { kept: lines, omitted: 0 })
    assert.deepStrictEqual(lastWithin(lines, 100, 2), { kept: lines.slice(2), omitted: 2 })
    assert.deepStrictEqual(lastWithin(lines, 8), { kept: lines.slice(2), omitted: 2 })
    assert.deepStrictEqual(lastWithin(lines, 2), { kept: [], omitted: 4 })
    assert.deepStrictEqual(lastWithin(lines, 100, 0), { kept: [], omitted: 4 })
  })
})

describe('what agents’ tools settings say', () => {
  const spec = { name: 'linear', transport: 'http', url: 'https://x.test/mcp' } as const
  const health = (entry: Record<string, unknown> | undefined) =>
    ({ checkedAt: null, servers: entry === undefined ? {} : { linear: { claude: { at: 'now', ...entry } } } }) as Parameters<
      typeof signInOf
    >[0]

  it('keys a repository’s own server apart from a person’s', () => {
    assert.strictEqual(toolKey('linear', null), 'linear')
    assert.strictEqual(toolKey('linear', 'p1'), '@p1/linear')
  })

  it('reads sign-in from the agent’s own check', () => {
    assert.strictEqual(signInOf(health(undefined), undefined, 'claude'), 'unknown')
    assert.strictEqual(signInOf(health(undefined), spec, 'claude'), 'unknown')
    assert.strictEqual(signInOf(health({ status: 'needs-auth', signIn: 'yes' }), spec, 'claude'), 'no')
    assert.strictEqual(signInOf(health({ status: 'connected', signIn: 'none' }), spec, 'claude'), 'none')
    assert.strictEqual(signInOf(health({ status: 'connected' }), spec, 'claude'), 'yes')
    assert.strictEqual(signInOf(health({ status: 'connected' }), { name: 'linear', transport: 'stdio' }, 'claude'), 'none')
    assert.strictEqual(signInOf(health({ status: 'failed' }), spec, 'claude'), 'unknown')
  })

  it('runs an agent’s command in the workspace its settings were read from', () => {
    const env = commandEnv(
      '/home/me',
      { CODEX_HOME: '/codex', PATH: '/bin' },
      { HOME: '/other', CODEX_HOME: '/old', KEPT: 'yes', GONE: undefined, PATH: '/usr' },
    )
    assert.strictEqual(env['HOME'], '/home/me')
    assert.strictEqual(env['CODEX_HOME'], '/codex')
    assert.strictEqual(env['KEPT'], 'yes')
    assert.notProperty(env, 'GONE')
    assert.match(env['PATH']!, /^\/bin[:;]/)
    const defaulted = commandEnv('/home/me', {}, { PATH: '/usr' })
    assert.match(defaulted['CODEX_HOME']!, /\.codex$/)
    assert.match(defaulted['PATH']!, /^\/usr/)
    assert.match(commandEnv('/home/me', {}, {})['PATH']!, /\.local/)
  })

  it('fills references from the environment and drops those that name nothing set', () => {
    process.env['ERRANDS_EDGE_SET'] = 'secret'
    delete process.env['ERRANDS_EDGE_UNSET']
    assert.deepStrictEqual(expanded(undefined), {})
    assert.deepStrictEqual(
      expanded({
        a: '${ERRANDS_EDGE_SET}',
        b: '${ERRANDS_EDGE_UNSET}',
        c: 'plain',
        d: 'Bearer ${ERRANDS_EDGE_SET}',
        e: 'Bearer ${ERRANDS_EDGE_UNSET}',
      }),
      { a: 'secret', c: 'plain', d: 'Bearer secret' },
    )
    const bare = expandedSpec({ name: 'x', transport: 'stdio', command: 'x' })
    assert.notProperty(bare, 'env')
    assert.notProperty(bare, 'headers')
    const full = expandedSpec({
      name: 'x',
      transport: 'http',
      url: 'https://x.test',
      env: { K: '${ERRANDS_EDGE_SET}' },
      headers: { H: '${ERRANDS_EDGE_SET}' },
      tokenVariable: 'ERRANDS_EDGE_SET',
    })
    assert.deepStrictEqual(full.env, { K: 'secret' })
    assert.deepStrictEqual(full.headers, { H: 'secret', Authorization: 'Bearer secret' })
    assert.notProperty(expandedSpec({ name: 'x', transport: 'http', url: 'u', tokenVariable: 'ERRANDS_EDGE_UNSET' }), 'headers')
    delete process.env['ERRANDS_EDGE_SET']
  })
})

describe('a thread said as text', () => {
  const inThread = Effect.gen(function* () {
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const threadId = yield* (yield* Coordinator).thread(project.projectId)
    return { place: { projectId: project.projectId as ProjectId, threadId }, threadId }
  })

  it.live('says each kind of item by who said it, what it showed and how it stands', () =>
    Effect.gen(function* () {
      const { place, threadId } = yield* inThread
      let calls = 0
      // Items of every shape, as older releases kept them, part of a card too: kept as given.
      const add = (kind: Parameters<typeof addItem>[1], content: unknown) =>
        addItem(place, kind, content as never, kind === 'tool_call' ? { toolCallId: `call-${calls++}` } : {})
      const sent: string[] = []
      for (const body of ['one', 'two', 'three'])
        yield* (yield* Sessions).send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId,
          body,
          sender: { kind: 'window' },
          origin: 'system',
        })
      const sql = yield* SqlClient.SqlClient
      const messages = yield* sql<{
        id: string
      }>`SELECT id FROM thread_items WHERE thread_id = ${threadId} AND kind = 'user_message' ORDER BY sequence`
      for (const [index, content] of [
        { text: 'Hello', pictures: [{}], files: [{ path: '/a/b.txt' }, { nope: 1 }, null] },
        { text: 'Again', pictures: [{}, {}], files: [{ path: '/a' }, { path: '/b' }] },
        { text: 'Plain' },
      ].entries()) {
        sent.push(messages[index]!.id)
        yield* sql`UPDATE thread_items SET content = ${JSON.stringify(content)} WHERE id = ${messages[index]!.id}`
      }
      yield* add('agent_message', { text: 'From codex', brought: 'codex' })
      yield* add('agent_message', { text: 'From claude', brought: 'claude_code' })
      yield* add('agent_message', { text: 'Nameless' })
      yield* add('tool_call', { title: 'Run tests', status: 'failed', diagnostic: { text: 'boom' } })
      yield* add('tool_call', { title: 'Read', status: 'done' })
      yield* add('notice', { title: 'Skills seen', role: 'skills' })
      yield* add('notice', { title: 'Merged', description: 'by hand' })
      yield* add('notice', { title: 'Bare' })
      yield* add('pictures', { pictures: [{ caption: 'one' }, { caption: 'two' }, { other: 1 }, null] })
      yield* add('pictures', {})
      yield* add('step_result', { step: 'review', verdict: 'approved', summary: 'Fine' })
      yield* add('step_result', { step: 'implement', summary: 'Done' })
      yield* add('task', { taskId: 'missing' })
      yield* add('issue_draft', { draftId: 'missing' })
      yield* add('issue_changes', { changesId: 'missing', issues: [{ key: 'A-1', changes: [] }, {}] })
      yield* add('issue_changes', { changesId: 'missing' })
      yield* add('review_draft', { draftId: 'missing' })
      yield* add('question', { fields: [{ question: 'Which one?' }, { question: '' }, { question: 'And?' }] })
      yield* add('question', { message: 'Plain ask', attentionId: 'none' })
      yield* add('push_request', { count: 1, where: 'origin', state: 'pushed' })
      yield* add('push_request', { count: 3, where: 'origin', state: 'replaced' })
      yield* add('push_request', { count: 2, where: 'origin', state: 'closed' })
      yield* add('push_request', { count: 2, where: 'origin', blocked: 'rewritten' })
      yield* add('push_request', { count: 2, where: 'origin', blocked: 'behind' })
      yield* add('push_request', { count: 2, where: 'origin', blocked: 'unknown' })
      yield* add('push_request', { where: 'origin' })
      yield* add('task_ask', { move: 'start_it', slug: 'retry', state: 'open' })
      yield* add('task_ask', { move: 'merge', slug: 'retry', state: 'declined' })
      yield* add('task_ask', { move: 'merge', slug: 'retry', said: 'they were away' })
      yield* add('artifact', {})
      const lines = yield* transcriptLines(threadId, { agent: 'lead' })
      assert.includeMembers(
        lines.map((line) => line.text),
        [
          '[person] Hello [sent an image] [sent a file: /a/b.txt]',
          '[person] Again [sent 2 images] [sent 2 files: /a, /b]',
          '[person] Plain',
          '[codex] From codex',
          '[claude-code] From claude',
          '[lead] Nameless',
          '[tool] Run tests (failed)\n[it printed] boom',
          '[tool] Read (done)',
          '[note] Merged: by hand',
          '[note] Bare',
          '[lead showed the person] one / two',
          '[lead showed the person] ',
          '[review, approved] Fine',
          '[implement] Done',
          '[lead asked the person] Which one? / And?',
          '[lead asked the person] Plain ask',
          '[the lead asked the person to push] 1 commit to origin: pushed',
          '[the lead asked the person to push] 3 commits to origin: asked again later',
          '[the lead asked the person to push] 2 commits to origin: not pushed: the pull request closed',
          '[the lead asked the person to push] 2 commits to origin: not pushed yet: the branch no longer has what the pull request has',
          "[the lead asked the person to push] 2 commits to origin: not pushed yet: the pull request has commits the branch doesn't",
          "[the lead asked the person to push] 2 commits to origin: not pushed yet: Althar can't tell what the pull request has",
          '[the lead asked the person to push] 0 commits to origin: not pushed yet',
          '[asked the person] start it retry: not answered yet',
          '[asked the person] merge retry: they said not now',
          '[asked the person] merge retry: they were away',
        ],
      )
      assert.deepStrictEqual(lines.map((line) => line.kind).slice(0, 3), ['user_message', 'user_message', 'user_message'])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads the last part of a thread within its budget, by kind, before a line and at most a few', () =>
    Effect.gen(function* () {
      const { place, threadId } = yield* inThread
      for (const text of ['first', 'second', 'third']) yield* addItem(place, 'agent_message', { text })
      yield* addItem(place, 'notice', { title: 'between' })
      const all = yield* transcript(threadId, 10_000, { agent: 'a', kinds: ['agent_message'] })
      assert.strictEqual(all.text, '[a] first\n[a] second\n[a] third')
      assert.strictEqual(all.omitted, 0)
      const last = yield* transcript(threadId, 10_000, { agent: 'a', kinds: ['agent_message'], last: 1 })
      assert.deepStrictEqual(last, { text: '[a] third', omitted: 2 })
      const before = yield* transcript(threadId, 10_000, { agent: 'a', kinds: ['agent_message'], before: 2 })
      assert.strictEqual(before.text, '[a] first\n[a] second')
      const negative = yield* transcript(threadId, 10_000, { agent: 'a', kinds: ['agent_message'], before: -4 })
      assert.deepStrictEqual(negative, { text: '', omitted: 0 })
      const beyond = yield* transcript(threadId, 10_000, { agent: 'a', kinds: ['agent_message'], before: 99 })
      assert.strictEqual(beyond.omitted, 0)
      const narrow = yield* transcript(threadId, 20, { agent: 'a', kinds: ['agent_message'] })
      assert.isAbove(narrow.omitted, 0)
    }).pipe(Effect.provide(runtime())),
  )
})

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd, stdio: 'pipe' })
    .toString()
    .trim()

/** A repository whose origin is a bare copy of it with a branch, and a pull request's ref as a host would keep it. */
const withOrigin = () => {
  const working = repository()
  const bare = mkdtempSync(join(tmpdir(), 'althar-edge-origin-'))
  git(working, 'clone', '-q', '--bare', working, bare)
  git(working, 'remote', 'add', 'origin', bare)
  git(bare, 'branch', 'retry-refunds')
  git(bare, 'branch', 'alpha')
  git(bare, 'update-ref', 'refs/pull/3/head', 'main')
  return { working, bare }
}

const fetched = (working: string, wanted: Wanted) => Effect.flatMap(Fetches, (fetches) => fetches.fetch(working, wanted))
const fetchRefusal = (working: string, wanted: Wanted) =>
  Effect.map(Effect.flip(fetched(working, wanted)), (error) => (error as { readonly message: string }).message)

describe('fetching from a remote that is a folder', () => {
  it.live('fetches a pull request by number or marker from the host’s own ref', () =>
    Effect.gen(function* () {
      const { working, bare } = withOrigin()
      const got = yield* fetched(working, { kind: 'pull_request', which: ' #3 ' })
      assert.strictEqual(got.ref, 'refs/althar/pull/3')
      assert.strictEqual(got.label, 'PR #3')
      assert.strictEqual(got.branch, null)
      assert.strictEqual(got.remote, 'origin')
      assert.strictEqual(got.pullRequest?.title, null)
      assert.strictEqual(got.commit, git(bare, 'rev-parse', 'main'))
      assert.strictEqual((yield* fetched(working, { kind: 'pull_request', which: '!3' })).ref, 'refs/althar/pull/3')
      assert.include(yield* fetchRefusal(working, { kind: 'pull_request', which: '9' }), 'origin has no pull request #9')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('finds a branch on another remote when origin is not a remote of the clone', () =>
    Effect.gen(function* () {
      const { working, bare } = withOrigin()
      git(working, 'remote', 'rename', 'origin', 'upstream')
      assert.strictEqual(git(working, 'remote'), 'upstream')
      const got = yield* fetched(working, { kind: 'branch', name: 'retry-refunds' })
      assert.strictEqual(got.ref, 'refs/remotes/upstream/retry-refunds')
      assert.strictEqual(got.remote, 'upstream')
      assert.strictEqual(got.branch, 'retry-refunds')
      assert.strictEqual(got.commit, git(bare, 'rev-parse', 'retry-refunds'))
      // A tag is only ever asked of origin.
      assert.strictEqual(
        yield* fetchRefusal(working, { kind: 'tag', name: 'v1' }),
        'The repository has no remote called origin to fetch from.',
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('offers a project’s branches with its default first, and says when a remote cannot be reached', () =>
    Effect.gen(function* () {
      const { working } = withOrigin()
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const fetches = yield* Fetches
      const [offer] = yield* fetches.offered(project.projectId)
      assert.deepStrictEqual(offer?.branches[0], 'main')
      assert.includeMembers([...(offer?.branches ?? [])], ['alpha', 'retry-refunds'])
      assert.deepStrictEqual(offer?.pullRequests, [])
      assert.isFalse(offer?.more)
      // Searching by words lists no branches: they are all listed already.
      const [searched] = yield* fetches.offered(project.projectId, '  refunds ')
      assert.deepStrictEqual(searched?.branches, [])
      git(working, 'remote', 'remove', 'origin')
      const [alone] = yield* fetches.offered(project.projectId)
      assert.deepStrictEqual(alone?.branches, [])
      assert.include(alone?.note, 'remote: this computer may be offline')
      assert.isNull(alone?.unconnected)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('lets a lead choose its repository by name and says when it has none by that name', () =>
    Effect.gen(function* () {
      const { working } = withOrigin()
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Find a pro' }),
        projectId: project.projectId,
        title: 'Find a pro',
      })
      const lead: ToolAccess = {
        role: 'lead',
        projectId: project.projectId,
        threadId: task.threadId,
        sessionId: 'none',
        taskId: task.taskId,
      }
      assert.include(yield* callTool(lead, 'fetch_from_remote', { branch: 'alpha', repository: 'nowhere' }), 'no repository called nowhere')
      const said = yield* callTool(lead, 'fetch_from_remote', { pull_request: '3' })
      assert.include(said, 'PR #3 from origin')
      assert.include(said, 'To look at it: `git switch --detach')
      assert.include(yield* callTool(lead, 'fetch_from_remote', { pull_request: ['x'] }), 'couldn')
      assert.include(yield* callTool(lead, 'fetch_from_remote', {}), 'Give one of branch, tag or pull_request.')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('plan windows a session says', () => {
  const quiet = (more: Parameters<typeof runtime>[2] = {}) =>
    runtime(
      ':memory:',
      {},
      {
        ...more,
        usage: {
          every: Duration.zero,
          kept: Duration.zero,
          readGoUsage: async () => ({ kind: 'none' }),
          readEndpoint: async () => ({ kind: 'none' }),
          readVersion: async () => '2.0.29',
        },
      },
    )
  const claude = Effect.gen(function* () {
    const usage = yield* PlanUsage
    const [account] = yield* (yield* Accounts).of('claude-code')
    const sql = yield* SqlClient.SqlClient
    const weeks = Effect.map(
      sql<{ usedPercent: number }>`SELECT used_percent FROM plan_usage_weeks WHERE account_id = ${account!.id} ORDER BY observed_at`,
      (rows) => rows.map((row) => row.usedPercent),
    )
    return { usage, id: account!.id, weeks }
  })
  const resetsAt = isoAfter(50 * 365 * 24 * 3_600_000)
  const week = (usedPercent: number, extra: Record<string, unknown> = {}) => ({ kind: 'weekly', usedPercent, resetsAt, ...extra }) as const

  it.effect('keeps the plan’s own week as it moves, standing a repeated reading still, and no other window', () =>
    Effect.gen(function* () {
      const { usage, id, weeks } = yield* claude
      yield* usage.heard(id, 'claude-code', [week(5)])
      yield* TestClock.adjust(Duration.minutes(1))
      yield* usage.heard(id, 'claude-code', [week(5)])
      yield* TestClock.adjust(Duration.minutes(1))
      yield* usage.heard(id, 'claude-code', [week(5)])
      assert.deepStrictEqual(yield* weeks, [5, 5])
      yield* TestClock.adjust(Duration.minutes(1))
      yield* usage.heard(id, 'claude-code', [week(9)])
      assert.deepStrictEqual(yield* weeks, [5, 5, 9])
      // A model’s own week, extra spend, or a labelled window is not the plan’s week.
      yield* TestClock.adjust(Duration.minutes(1))
      yield* usage.heard(id, 'claude-code', [week(50, { model: 'opus' }), week(60, { spend: true }), week(70, { label: 'extra' })])
      assert.deepStrictEqual(yield* weeks, [5, 5, 9])
    }).pipe(Effect.provide(quiet())),
  )

  it.live('leaves out a window whose reset has passed until it is read again', () =>
    Effect.gen(function* () {
      const { usage, id } = yield* claude
      yield* usage.heard(id, 'claude-code', [
        { kind: 'five_hour', usedPercent: 40, resetsAt: '1960-01-01T00:00:00.000Z' },
        week(10),
        { kind: 'weekly', label: 'Opus', usedPercent: 20 },
      ])
      const view = (yield* usage.now(false)).accounts.find((account) => account.agentId === 'claude-code')!
      assert.deepStrictEqual(
        view.windows.map((window) => [window.kind, window.label, window.usedPercent]),
        [
          ['weekly', null, 10],
          ['weekly', 'Opus', 20],
        ],
      )
      assert.isFalse(view.resetSince)
      assert.deepStrictEqual(
        (view.resetWindows ?? []).map((window) => [window.kind, window.usedPercent]),
        [['five_hour', 40]],
      )
    }).pipe(Effect.provide(quiet())),
  )
})

describe('errands as time and the world move on', () => {
  const plain = (slug: string, taskId: string): ErrandStep => merge({ slug, taskId })
  const stateOf = (s: Effect.Success<typeof kept>, id: string) =>
    Effect.map(s.sql<{ state: string; reason: string | null }>`SELECT state, reason FROM errands WHERE id = ${id}`, ([row]) => row)

  it.live('holds an errand whose wait nothing watches, and reminds the person of it once', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const id = yield* s.keep([plain(s.slug, s.taskId)])
      yield* s.sql`UPDATE errand_steps SET waits = ${JSON.stringify([{ kind: 'moon', target: 'x' }])} WHERE errand_id = ${id}`
      yield* s.errands.remind(s.projectId)
      const held = yield* stateOf(s, id)
      assert.strictEqual(held?.state, 'paused')
      assert.include(held?.reason, 'moon')
      const notes = () =>
        Effect.map(
          s.sql<{ n: number }>`SELECT count(*) AS n FROM thread_items WHERE thread_id = ${s.threadId} AND kind = 'notice'`,
          ([row]) => row!.n,
        )
      const before = yield* notes()
      // Held, it says so once, and not again within the day.
      yield* s.errands.remind(s.projectId)
      assert.strictEqual(yield* notes(), before)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('holds an errand whose task wait names a task that is gone, and says nothing else of it', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const id = yield* s.keep([plain(s.slug, s.taskId)])
      yield* s.sql`UPDATE errand_steps SET waits = ${JSON.stringify([{ kind: 'lead_done', target: 'ghost' }])} WHERE errand_id = ${id}`
      const news = yield* s.errands.taskNews(s.projectId)
      assert.strictEqual(news.ready.size, 0)
      assert.deepStrictEqual(news.wakes, [])
      const held = yield* stateOf(s, id)
      assert.strictEqual(held?.state, 'paused')
      assert.include(held?.reason, 'There is no task “ghost” in this project.')
      yield* s.errands.remind(s.projectId)
      assert.strictEqual((yield* stateOf(s, id))?.state, 'paused')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('calls an errand off with its reason, or the person’s own words, and only once', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const first = yield* s.keep([plain(s.slug, s.taskId)])
      yield* s.errands.callOff(first, 'Checks failed.')
      assert.deepStrictEqual(yield* stateOf(s, first), { state: 'cancelled', reason: 'Checks failed.' })
      yield* s.errands.callOff(first, 'Later reason.')
      assert.strictEqual((yield* stateOf(s, first))?.reason, 'Checks failed.')
      const second = yield* s.keep([{ ...plain(s.slug, s.taskId), key: 'again' }])
      yield* s.errands.callOff(second, 'ignored', true)
      assert.strictEqual((yield* stateOf(s, second))?.reason, CALLED_OFF)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('settles an errand only as it was read, closing done, going on, or closing where it can’t go on', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const revisionOf = (id: string) =>
        Effect.map(s.sql<{ revision: number }>`SELECT revision FROM errands WHERE id = ${id}`, ([row]) => row!.revision)
      const happened = [{ said: '#7 merged already', links: [] }]
      const held = yield* s.keep([plain(s.slug, s.taskId)])
      yield* s.sql`UPDATE errands SET state = 'paused', reason = 'held' WHERE id = ${held}`
      // Moved since it was read: the person's own.
      yield* s.errands.settle(held, { revision: -1, done: ['merge'], happened, left: undefined })
      assert.strictEqual((yield* stateOf(s, held))?.state, 'paused')
      // Open, and read as it stands: done.
      const open = yield* s.keep([{ ...plain(s.slug, s.taskId), key: 'open' }])
      yield* s.errands.settle(open, { revision: yield* revisionOf(open), done: ['open'], happened, left: undefined })
      assert.strictEqual((yield* stateOf(s, open))?.state, 'done')
      // Done already, and done: nothing more.
      yield* s.errands.settle(open, { revision: yield* revisionOf(open), done: [], happened: [], left: undefined })
      assert.strictEqual((yield* stateOf(s, open))?.state, 'done')
      // Its first step done by someone else, it goes on with its next, said once.
      const two = yield* s.keep([
        { ...plain(s.slug, s.taskId), key: 'first' },
        { ...plain(s.slug, s.taskId), key: 'second' },
      ])
      yield* s.errands.settle(two, { revision: yield* revisionOf(two), done: ['first'], happened, left: undefined })
      assert.strictEqual((yield* stateOf(s, two))?.state, 'open')
      const [line] = yield* s.sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${s.threadId}
        AND kind = 'notice' ORDER BY sequence DESC LIMIT 1`
      assert.match((JSON.parse(line!.content) as { title: string }).title, /^#7 merged already\. Next: /)
      // One that can't go on closes, with why and what the person can do, which its agents read too.
      yield* s.errands.settle(two, {
        revision: yield* revisionOf(two),
        done: [],
        happened: [],
        left: { steps: [], happened: { said: '#8 was closed without merging', links: [] }, can: 'Reopen it and ask again.' },
      })
      assert.deepStrictEqual(yield* stateOf(s, two), {
        state: 'cancelled',
        reason: 'It can’t go on: #8 was closed without merging. Reopen it and ask again.',
      })
    }).pipe(Effect.provide(runtime())),
  )
})

/** A project's coordinator thread with a live session, where the person's word is said as a turn the store holds. */
const speaking = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const base = yield* kept
  const sessionId = yield* newId(Ids.providerSession)
  yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: base.projectId, threadId: base.threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
  const access = { role: 'coordinator', projectId: base.projectId, threadId: base.threadId, taskId: null, sessionId } satisfies ToolAccess
  const say = (body: string) =>
    Effect.gen(function* () {
      yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${base.threadId} AND state = 'delivered'`
      const accepted = yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: base.threadId,
        body,
        sender: { kind: 'window' },
        origin: 'system',
      })
      const turnId = yield* newId(Ids.turnDelivery)
      yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: base.projectId, threadId: base.threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'delivered', origin: 'person', requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
      yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: base.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
      return accepted.inputId
    })
  return { ...base, access, say }
})

const asked: ErrandStep = {
  key: 's1',
  tool: 'test_asked',
  target: 'repo/#1',
  head: 'h1',
  branch: 'main',
  request: { method: 'x' },
  waits: [{ kind: 'checks', target: 'h1' }],
}

const doing = (
  step: ErrandStep,
  errandId: string | undefined,
  fresh: FreshAction,
  result: Effect.Effect<string | { readonly pending: true; readonly answer: string }, ToolRefused | ActionNotPerformed> = Effect.succeed(
    'Done it.',
  ),
  messageId?: string,
): AskedAction => ({
  ...(errandId === undefined ? {} : { errandId, step: step.key }),
  ...(messageId === undefined ? {} : { messageId }),
  target: step.target,
  head: step.head,
  branch: step.branch,
  request: step.request,
  read: Effect.succeed(fresh),
  act: () => result,
})

describe('an errand’s step asked for, read fresh and acted on', () => {
  const ready: FreshAction = { state: 'ready', head: 'h1', branch: 'main' }

  it.live('pauses on an objection and refuses while it is paused, until a fresh word resumes it', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const first = yield* s.say('Do the thing once checks pass')
      const id = yield* s.errands.keep(s.access, first, [asked])
      const objection = yield* Effect.flip(
        s.errands.execute('test_asked', s.access, doing(asked, id, { state: 'objection', reason: 'The person objected.' })),
      )
      assert.strictEqual(objection.message, 'The person objected.')
      const bare = yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, ready)))
      assert.include(bare.message, 'This errand is paused: The person objected.')
      // The earlier word is not a fresh one.
      assert.include((yield* Effect.flip(s.errands.resume(s.access, id, first))).message, 'fresh message')
      const second = yield* s.say('Go ahead')
      assert.strictEqual(yield* s.errands.resume(s.access, id, second), 'Resumed the errand on the person’s word.')
      assert.include((yield* Effect.flip(s.errands.resume(s.access, id, yield* s.say('Again')))).message, 'Only a paused errand')
      assert.strictEqual(yield* s.errands.pause(s.access, id, 'Wait a moment.'), 'Paused the errand.')
      assert.include(
        (yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, ready)))).message,
        'paused: Wait a moment.',
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('calls the errand off when the target ended or someone else acted, with a reason or without', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const id = yield* s.errands.keep(s.access, yield* s.say('Do it'), [asked])
      const ended = yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, { state: 'ended' })))
      assert.strictEqual(ended.message, 'The target changed or someone else acted on it.')
      const cancelled = yield* Effect.map(s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`, ([row]) => row?.state)
      assert.strictEqual(cancelled, 'cancelled')
      const other = yield* s.errands.keep(s.access, yield* s.say('Do it again'), [{ ...asked, key: 's2' }])
      const why = yield* Effect.flip(
        s.errands.execute(
          'test_asked',
          s.access,
          doing({ ...asked, key: 's2' }, other, { ...ready, pushedBy: 'other', reason: 'Someone pushed first.' }),
        ),
      )
      assert.strictEqual(why.message, 'Someone pushed first.')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses a read that has moved, a branch it does not name, or a step that still waits', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const id = yield* s.errands.keep(s.access, yield* s.say('Do it'), [asked])
      const run = (fresh: FreshAction) =>
        Effect.map(Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, fresh))), (e) => e.message)
      assert.include(yield* run({ state: 'ready', head: 'h2', branch: 'main' }), 'The head moved.')
      assert.include(yield* run({ state: 'ready', head: 'h1' }), 'binds a target branch')
      assert.include(yield* run({ state: 'ready', head: 'h1', branch: 'other' }), 'target changed')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses a step that is out of turn, unknown, or mismatched, and a waiting or unknown read', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const second: ErrandStep = { ...asked, key: 's2', target: 'repo/#2' }
      const id = yield* s.errands.keep(s.access, yield* s.say('Both'), [asked, second])
      const run = (step: ErrandStep, fresh: FreshAction, over: Partial<AskedAction> = {}) =>
        Effect.map(Effect.flip(s.errands.execute('test_asked', s.access, { ...doing(step, id, fresh), ...over })), (error) => error.message)
      assert.include(yield* run(second, ready), 'An earlier step still waits.')
      assert.include(yield* run(asked, ready, { target: 'elsewhere' }), 'does not match the recorded errand step')
      assert.include(yield* run({ ...asked, key: 'nope' }, ready), 'does not match the recorded errand step')
      assert.strictEqual(yield* run(asked, { state: 'waiting', head: 'h1', branch: 'main' }), 'This step still waits; nothing was changed.')
      assert.strictEqual(yield* run(asked, { state: 'unknown', head: 'h1', branch: 'main', reason: 'Cannot tell.' }), 'Cannot tell.')
      assert.include(
        yield* Effect.map(Effect.flip(s.errands.execute('test_asked', s.access, { ...doing(asked, 'missing', ready) })), (e) => e.message),
        'does not belong to this thread',
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('acts once, says the same answer again, and finishes the errand with its last step', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const id = yield* s.errands.keep(s.access, yield* s.say('Do it'), [asked])
      assert.strictEqual(yield* s.errands.execute('test_asked', s.access, doing(asked, id, ready)), 'Done it.')
      assert.strictEqual(yield* s.errands.execute('test_asked', s.access, doing(asked, id, ready, Effect.die('never'))), 'Done it.')
      const row = yield* Effect.map(s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`, ([one]) => one?.state)
      assert.strictEqual(row, 'done')
      assert.deepStrictEqual(yield* errandLines(s.projectId), [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says a refusal plainly and keeps the step waiting, and says a pending answer as the host taking it', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const id = yield* s.errands.keep(s.access, yield* s.say('Do it'), [asked])
      const refused = yield* Effect.flip(
        s.errands.execute(
          'test_asked',
          s.access,
          doing(asked, id, ready, Effect.fail(new ActionNotPerformed({ message: 'Not mergeable.' }))),
        ),
      )
      assert.strictEqual(refused.message, 'Not mergeable.')
      assert.strictEqual(
        yield* s.errands.execute('test_asked', s.access, doing(asked, id, ready, Effect.succeed({ pending: true, answer: 'Queued.' }))),
        'Queued.',
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('asks for nothing where the errand is called off as its step is about to be asked for', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const id = yield* s.errands.keep(s.access, yield* s.say('Do it'), [asked])
      const not = Effect.fail(new ActionNotPerformed({ message: 'Not yet.' }))
      yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, ready, not)))
      // Called off once its word was looked at for the last time before it is asked: as the receipt of the time before is settled.
      yield* s.sql.unsafe(`CREATE TEMP TRIGGER called_off AFTER UPDATE ON mutation_receipts BEGIN
        UPDATE errands SET state = 'cancelled', reason = 'Called off.' WHERE id = '${id}'; END`)
      let acted = 0
      const acting = Effect.sync(() => {
        acted += 1
        return 'Done it.'
      })
      const refused = yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, ready, acting)))
      assert.include(refused.message, 'This errand is cancelled')
      assert.strictEqual(acted, 0)
      const [asks] = yield* s.sql<{ n: number }>`SELECT count(*) AS n FROM mutation_receipts`
      assert.strictEqual(asks?.n, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('acts for a word with no errand, and refuses one with no message or a message that is not the person’s turn', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const message = yield* s.say('Just do it')
      const act = doing(asked, undefined, ready, Effect.succeed('Done once.'), message)
      assert.strictEqual(yield* s.errands.execute('test_asked', s.access, act), 'Done once.')
      assert.strictEqual(yield* s.errands.execute('test_asked', s.access, act), 'Done once.')
      assert.include(
        (yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, undefined, ready)))).message,
        'Name the person',
      )
      assert.include(
        (yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, undefined, ready, undefined, 'not-a-message')))).message,
        "person's message in this turn",
      )
      assert.include((yield* Effect.flip(s.errands.cancel({ ...s.access, role: 'reviewer' }, 'x', message))).message, 'person')
      assert.strictEqual(yield* s.errands.stands('test_asked', s.access, { messageId: message, target: 'x', request: {} }), 'Just do it')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('fetching a branch only a later remote has', () => {
  it.live('tries the clone’s other remotes when origin lacks the branch', () =>
    Effect.gen(function* () {
      const { working } = withOrigin()
      const second = mkdtempSync(join(tmpdir(), 'althar-edge-second-'))
      git(working, 'clone', '-q', '--bare', working, second)
      git(second, 'branch', 'only-here')
      git(working, 'remote', 'add', 'fork', second)
      const got = yield* fetched(working, { kind: 'branch', name: 'only-here' })
      assert.strictEqual(got.remote, 'fork')
      assert.strictEqual(got.ref, 'refs/remotes/fork/only-here')
      assert.strictEqual(got.label, 'only-here')
      const missing = yield* fetchRefusal(working, { kind: 'branch', name: 'nowhere-else' })
      assert.strictEqual(missing, 'origin has no branch called nowhere-else.')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('running an agent’s own command', () => {
  const run = (command: string, ...args: Array<string>) =>
    Effect.promise(() => runIn('/nonexistent-home', { PATH: process.env['PATH'] })(command, args))

  it.live('says what it printed and how it ended, and says plainly where its command is not installed', () =>
    Effect.gen(function* () {
      const ok = yield* run(process.execPath, '-e', 'console.log("hi"); console.error("there")')
      assert.deepStrictEqual(ok, { code: 0, output: 'hi\nthere\n' })
      assert.strictEqual((yield* run(process.execPath, '-e', 'process.exit(3)')).code, 3)
      assert.strictEqual((yield* run(process.execPath, '-e', 'process.kill(process.pid, "SIGKILL")')).code, 1)
      assert.deepStrictEqual(yield* run('althar-no-such-command'), {
        code: 127,
        output: 'Its `althar-no-such-command` command isn’t on this computer, so althar-no-such-command wasn’t changed.',
      })
    }),
  )
})

describe('an errand’s edges the person and the store can reach', () => {
  const ready: FreshAction = { state: 'ready', head: 'h1', branch: 'main' }
  const stateOf = (s: { readonly sql: SqlClient.SqlClient }, id: string) =>
    Effect.map(s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`, ([row]) => row?.state)

  it.live('says its waiting and paused lines with and without a head, and its next step where nothing is named', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const loose = yield* s.errands.keep(s.access, yield* s.say('Loose one'), [asked])
      const tasked = yield* s.keep([merge({ slug: s.slug, taskId: s.taskId })])
      const lines = yield* errandLines(s.projectId)
      assert.strictEqual(lines.length, 2)
      assert.match(lines[0]!, /^Waiting: test asked repo\/#1 at h1 — checks h1\. Asked: "Loose one"/)
      assert.match(lines[1]!, /^Waiting: merge pull request task:.* — task pull request .*\. Asked: "Merge it\."/)
      yield* s.sql`UPDATE errand_steps SET waits = '[]' WHERE errand_id = ${loose}`
      assert.include((yield* errandLines(s.projectId))[0], '— the next step.')
      yield* s.errands.pause(s.access, loose, 'On hold.')
      assert.match((yield* errandLines(s.projectId))[0]!, /^Paused: test asked repo\/#1 at h1 — On hold\./)
      yield* s.sql`UPDATE errands SET state = 'paused', reason = NULL WHERE id = ${tasked}`
      assert.deepStrictEqual(yield* errandLines(s.projectId, s.taskId), [`Paused for task:${s.slug}: task pull request ${s.slug}.`])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says an errand is paused or called off already, and calls off one that is open or held', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const message = yield* s.say('Do it')
      const id = yield* s.errands.keep(s.access, message, [asked])
      assert.strictEqual(yield* s.errands.pause(s.access, id, 'Hold.'), 'Paused the errand.')
      assert.strictEqual(yield* s.errands.pause(s.access, id, 'Hold again.'), 'This errand is paused.')
      assert.strictEqual(yield* s.errands.cancel(s.access, id, message), 'Called off the errand.')
      assert.strictEqual(yield* stateOf(s, id), 'cancelled')
      assert.strictEqual(yield* s.errands.cancel(s.access, id, message), 'This errand is cancelled.')
      assert.include((yield* Effect.flip(s.errands.cancel(s.access, id, 'someone-elses'))).message, 'person')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses an errand that is not open, by its reason or by the words it was kept on', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const id = yield* s.errands.keep(s.access, yield* s.say('Do this one'), [asked])
      yield* s.sql`UPDATE errands SET state = 'cancelled', reason = NULL WHERE id = ${id}`
      const said = yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, ready)))
      assert.strictEqual(said.message, 'This errand is cancelled: Do this one')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses a step that waits for a task that is gone or has not finished', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const id = yield* s.errands.keep(s.access, yield* s.say('After the task'), [asked])
      const run = () => Effect.map(Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, ready))), (e) => e.message)
      yield* s.sql`UPDATE errand_steps SET waits = ${JSON.stringify([{ kind: 'lead_done', target: 'ghost' }])} WHERE errand_id = ${id}`
      assert.include(yield* run(), 'There is no task “ghost” in this project.')
      yield* s.sql`UPDATE errand_steps SET waits = ${JSON.stringify([{ kind: 'lead_done', target: s.slug }])} WHERE errand_id = ${id}`
      assert.strictEqual(yield* run(), 'This step still waits for its task. Nothing was changed.')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('needs a live turn for an errand of the person’s words, and refuses a finished step done again', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const id = yield* s.errands.keep(s.access, yield* s.say('Once'), [asked])
      assert.strictEqual(yield* s.errands.execute('test_asked', s.access, doing(asked, id, ready)), 'Done it.')
      // Its receipt no longer speaks for it: the step is done, and so is the errand.
      yield* s.sql`UPDATE mutation_receipts SET state = 'failed'`
      assert.strictEqual(
        (yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, ready)))).message,
        'This step is done already.',
      )
      const open = yield* s.errands.keep(s.access, yield* s.say('Twice'), [{ ...asked, key: 'again' }])
      yield* s.sql`UPDATE turn_deliveries SET state = 'completed'`
      assert.include(
        (yield* Effect.flip(s.errands.execute('test_asked', s.access, doing({ ...asked, key: 'again' }, open, ready)))).message,
        'only during a live turn',
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says a default reason for an objection or a call-off that gave none, with or without an errand', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const message = yield* s.say('Do it')
      const again = 'A new objection needs the person’s word again.'
      assert.strictEqual(
        (yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, undefined, { state: 'objection' }, undefined, message))))
          .message,
        again,
      )
      assert.strictEqual(
        (yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, undefined, { state: 'ended' }, undefined, message))))
          .message,
        'The target changed or someone else acted on it.',
      )
      const id = yield* s.errands.keep(s.access, yield* s.say('Errand now'), [asked])
      assert.strictEqual(
        (yield* Effect.flip(s.errands.execute('test_asked', s.access, doing(asked, id, { state: 'objection' })))).message,
        again,
      )
      assert.strictEqual(yield* stateOf(s, id), 'paused')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('does again what recurs, and gives the answer it already has when a fresh read finds it done', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const message = yield* s.say('Tag it')
      const act = (fresh: FreshAction, result: string) => ({
        ...doing(asked, undefined, fresh, Effect.succeed(result), message),
        recurs: true,
      })
      assert.strictEqual(yield* s.errands.execute('test_asked', s.access, act(ready, 'First.')), 'First.')
      assert.strictEqual(
        yield* s.errands.execute('test_asked', s.access, act({ state: 'done', head: 'h1', branch: 'main', answer: 'Found it.' }, 'x')),
        'Found it.',
      )
      assert.strictEqual(
        yield* s.errands.execute('test_asked', s.access, act({ state: 'done', head: 'h1', branch: 'main' }, 'x')),
        'First.',
      )
      assert.strictEqual(yield* s.errands.execute('test_asked', s.access, act(ready, 'Third.')), 'Third.')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says a pending answer for a word with no errand, and a done read with its own answer', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const message = yield* s.say('Merge it')
      assert.strictEqual(
        yield* s.errands.execute(
          'test_asked',
          s.access,
          doing(asked, undefined, ready, Effect.succeed({ pending: true, answer: 'Queued.' }), message),
        ),
        'Queued.',
      )
      const id = yield* s.errands.keep(s.access, yield* s.say('Other'), [{ ...asked, key: 'found' }])
      assert.strictEqual(
        yield* s.errands.execute(
          'test_asked',
          s.access,
          doing({ ...asked, key: 'found' }, id, { state: 'done', head: 'h1', branch: 'main', answer: 'It was there.' }),
        ),
        'It was there.',
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says nothing for an errand that is not there when retold, and a defect as something to try again', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      yield* s.errands.retell('missing', { title: 'Merged.', links: [] })
      const failure = yield* Effect.flip(s.errands.news('missing'))
      assert.isString(failure.message)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('plan windows the store kept', () => {
  it.live('shows them as kept, each at its own time or, kept before windows had one, at the reading’s', () =>
    Effect.gen(function* () {
      const day = 24 * 3_600_000
      const first = isoAfter(day)
      const second = isoAfter(2 * day)
      const resets = isoAfter(30 * day)
      const sql = yield* SqlClient.SqlClient
      const [claude] = yield* (yield* Accounts).of('claude-code')
      const [codex] = yield* (yield* Accounts).of('codex')
      const row = (accountId: string, agentId: string, windows: ReadonlyArray<Record<string, unknown>>, plan: string | null) =>
        sql`INSERT INTO plan_usage_readings ${sql.insert({ accountId, agentId, source: 'agent', plan, windows: JSON.stringify(windows), observedAt: second })}`
      yield* row(claude!.id, 'claude-code', [{ kind: 'weekly', usedPercent: 30, resetsAt: resets, observedAt: first }], 'max')
      yield* row(codex!.id, 'codex', [{ kind: 'five_hour', usedPercent: 10, resetsAt: resets }], null)
      const view = yield* (yield* PlanUsage).now(false)
      const of = (agentId: string) => view.accounts.find((account) => account.agentId === agentId)!
      assert.strictEqual(of('claude-code').observedAt, first)
      assert.strictEqual(of('claude-code').plan, 'max')
      assert.strictEqual(of('codex').observedAt, second)
      assert.isNull(of('codex').plan)
      assert.deepStrictEqual(
        of('codex').windows.map((window) => window.usedPercent),
        [10],
      )
    }).pipe(
      Effect.provide(
        runtime(
          ':memory:',
          {},
          {
            usage: {
              every: Duration.zero,
              kept: Duration.hours(1000),
              readAgent: async () => ({ kind: 'none' }),
              readEndpoint: async () => ({ kind: 'none' }),
            },
          },
        ),
      ),
    ),
  )
})

describe('reminding of an errand that waits on a missing required check', () => {
  const notices = (s: { readonly sql: SqlClient.SqlClient; readonly threadId: string }) =>
    Effect.map(
      s.sql<{ n: number }>`SELECT count(*) AS n FROM thread_items WHERE thread_id = ${s.threadId} AND kind = 'notice'`,
      ([row]) => row!.n,
    )

  it.live('says so once the check has been missing an hour, and not again within the day', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const id = yield* s.keep([
        { key: 'tag', tool: 'push_tag', target: 'o/r tag v1', request: { tag: 'v1' }, waits: [{ kind: 'checks', target: 'x' }] },
      ])
      const waits = [{ kind: 'required-check-missing', target: 'x', since: '1960-01-01T00:00:00.000Z' }]
      yield* s.sql`UPDATE errand_steps SET waits = ${JSON.stringify(waits)} WHERE errand_id = ${id}`
      const before = yield* notices(s)
      yield* s.errands.remind(s.projectId)
      assert.strictEqual(yield* notices(s), before + 1)
      yield* s.errands.remind(s.projectId)
      assert.strictEqual(yield* notices(s), before + 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('stays quiet for an errand whose next step waits on a task it can no longer find', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const id = yield* s.keep([merge({ slug: s.slug, taskId: s.taskId })])
      const waits = [
        { kind: 'lead_done', target: 'ghost' },
        { kind: 'required-check-missing', target: 'x', since: '1960-01-01T00:00:00.000Z' },
      ]
      yield* s.sql`UPDATE errand_steps SET waits = ${JSON.stringify(waits)} WHERE errand_id = ${id}`
      const before = yield* notices(s)
      yield* s.errands.remind(s.projectId)
      assert.strictEqual(yield* notices(s), before)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('an errand waiting on a task’s lead', () => {
  it.live('wakes its thread once the lead reports, and says so only once', () =>
    Effect.gen(function* () {
      const s = yield* kept
      const step: ErrandStep = {
        key: 'next',
        tool: 'start_task',
        target: 'next-task',
        request: { title: 'Later' },
        waits: [{ kind: 'lead_done', target: s.slug }],
      }
      const id = yield* s.keep([step])
      assert.strictEqual((yield* s.errands.taskNews(s.projectId)).ready.size, 0)
      const [thread] = yield* s.sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${s.taskId} AND kind = 'task'`
      yield* addItem({ projectId: s.projectId as ProjectId, threadId: thread!.id }, 'step_result', {
        step: 'implement',
        summary: 'Done.',
      })
      const news = yield* s.errands.taskNews(s.projectId)
      assert.deepStrictEqual([...news.ready], [`${id}/next`])
      assert.deepStrictEqual(
        news.wakes.map((wake) => wake.threadId),
        [s.threadId],
      )
      assert.include(news.wakes[0]?.body, `Errand ${id}, step next: its waits are met. Take it now: start_task with`)
      assert.deepStrictEqual([...(yield* s.errands.taskNews(s.projectId)).ready], [`${id}/next`])
      assert.deepStrictEqual((yield* s.errands.taskNews(s.projectId)).wakes, [])
    }).pipe(Effect.provide(runtime())),
  )
})

describe('an errand whose action breaks', () => {
  it.live('says Althar could not keep or read it, rather than what broke', () =>
    Effect.gen(function* () {
      const s = yield* speaking
      const message = yield* s.say('Do it')
      const breaking = doing(asked, undefined, { state: 'ready', head: 'h1', branch: 'main' }, undefined, message)
      const said = yield* Effect.flip(s.errands.execute('test_asked', s.access, { ...breaking, read: Effect.die('The disk is on fire.') }))
      assert.strictEqual(said.message, 'Althar could not keep or read the errand. Try again, or tell the person.')
    }).pipe(Effect.provide(runtime())),
  )
})
