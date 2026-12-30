import { execFileSync, spawn } from 'node:child_process'
import { cpSync, existsSync, readFileSync } from 'node:fs'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { backup, DatabaseSync } from 'node:sqlite'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { ToolServer, type ToolAccess } from '../../../packages/runtime/src/agents/tools/toolServer'
import { exchange } from '../../../packages/runtime/tests/support/toolTestServer'
import { runtime } from '../../../packages/runtime/tests/support/support'
import { artifactsOf } from './compare'
import { folder } from './folders'
import { keepAll } from './kept'
import { type Busy, busy } from './seeds'

/*
 * What agents read of the record through Althar's tools, held to what the TypeScript's server says over the same store:
 * the tools each session is offered, why the rest are refused it, and each tool the Rust does already, in every kind of
 * session. Both are asked over HTTP, as an agent asks, and their raw answers compared.
 */

const root = join(import.meta.dirname, '../../..')

/** The Rust's tools over a profile (apps/runtime/crates/runtime/examples/record_tools.rs), built now unless it is named. */
const program = () => {
  if (process.env.ALTHAR_RECORD_TOOLS !== undefined) return process.env.ALTHAR_RECORD_TOOLS
  const built = ['build', '--locked', '--quiet', '-p', 'althar-runtime', '--example', 'record_tools', '--message-format=json']
  const said = execFileSync('cargo', built, { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
  for (const line of said.split('\n')) {
    const message = (line.startsWith('{') ? JSON.parse(line) : {}) as { target?: { name?: string }; executable?: string | null }
    if (message.target?.name === 'record_tools' && typeof message.executable === 'string') return message.executable
  }
  throw new Error('cargo built no `record_tools`.')
}

interface Granted {
  readonly url: string
  readonly authorization: string
}

const rust = (profile: string) =>
  Effect.acquireRelease(
    Effect.sync(() => {
      const child = spawn(program(), [profile], { stdio: ['pipe', 'pipe', 'inherit'] })
      const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
      return {
        exited: new Promise((resolve) => child.once('exit', resolve)),
        end: () => child.stdin.end(),
        grant: (access: ToolAccess) =>
          Effect.promise(async () => {
            child.stdin.write(`${JSON.stringify(access)}\n`)
            const line = await lines.next()
            if (line.done === true) throw new Error('The Rust tools ended early.')
            return JSON.parse(line.value) as Granted
          }),
      }
    }),
    (one) =>
      Effect.promise(async () => {
        one.end()
        assert.strictEqual(await one.exited, 0)
      }),
  )

const ask = ({ url, authorization }: Granted, method: string, params: object) => {
  const body = JSON.stringify({ jsonrpc: '2.0', id: 1, method, params })
  const head = [
    `POST /mcp HTTP/1.1`,
    `Host: ${new URL(url).host}`,
    `Authorization: ${authorization}`,
    'Content-Type: application/json',
    'Accept: application/json, text/event-stream',
    `Content-Length: ${Buffer.byteLength(body)}`,
  ]
  return Effect.promise(() => exchange(Number(new URL(url).port), `${head.join('\r\n')}\r\n\r\n${body}`, 60_000))
}

const id = (kind: string, number: number) => `${kind}_${String(number).padStart(32, '0')}`

/** A schedule for each event, and each way one is narrowed, past the few the store is given to read as pages. */
const SCHEDULES = [
  'pullRequestPushed',
  'reviewRequested',
  'pullRequestConflicted',
  'pullRequestApproved',
  'changesRequested',
  'pullRequestCommented',
  'mentioned',
  'pullRequestMerged',
  'pullRequestClosed',
  'branchPushed',
  'branchChecksFailed',
  'issueOpened',
  'issueAssigned',
].map((every): object => ({ every }))
SCHEDULES.push(
  { every: 'hour', minute: 0 },
  { every: 'week', days: [7, 6], at: '10:00' },
  { every: 'week', days: [5, 4, 3, 2, 1], at: '08:05' },
  { every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at: '05:59' },
  { every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at: '06:00' },
  { every: 'week', days: [2], at: '22:30' },
  { every: 'week', days: [4, 1], at: '00:00' },
  { every: 'issueLabeled', label: ' needs triage ', match: 'contains' },
  { every: 'issueLabeled', label: '^bug', match: 'matches', only: [{ field: 'title', match: 'is', value: ' Größe ' }] },
  {
    every: 'checksFailed',
    only: [
      { field: 'title', match: 'contains', value: 'fix' },
      { field: 'author', match: 'excludes', value: 'bot' },
      { field: 'source', match: 'isNot', value: 'main' },
      { field: 'target', match: 'matches', value: '^release/' },
      { field: 'check', match: 'is', value: 'lint' },
    ],
  },
  {
    every: 'mentioned',
    only: [
      { field: 'comment', match: 'contains', value: 'please' },
      { field: 'commenter', match: 'is', value: 'ninemate' },
    ],
  },
  { every: 'issueOpened', only: [{ field: 'label', match: 'is', value: 'bug' }] },
)

/** What a session's own reads are of: turns by each kind of sender, a helper at work, a review from outside, and copies. */
const more = ({ projects: [project = ''], tasks, coordinator, database }: Busy, here: string) => {
  const store = new DatabaseSync(database)
  store.exec('PRAGMA busy_timeout = 10000')
  store.exec('BEGIN IMMEDIATE')
  type Value = string | number | null
  const put = (table: string, row: Readonly<Record<string, Value>>) => {
    const keys = Object.keys(row)
    store.prepare(`INSERT INTO ${table} (${keys.join(', ')}) VALUES (${keys.map(() => '?').join(', ')})`).run(...Object.values(row))
  }
  /** Another of a row, changed. */
  const like = (table: string, where: string, changed: Readonly<Record<string, Value>>) =>
    put(table, { ...(store.prepare(`SELECT * FROM ${table} WHERE ${where} LIMIT 1`).get() as Record<string, Value>), ...changed })
  store.exec('PRAGMA defer_foreign_keys = ON')

  const [lead, helped, reviewing, teams] = tasks
  if (lead === undefined || helped === undefined || reviewing === undefined || teams === undefined)
    throw new Error('A store at work has four tasks')
  const projectOf = (taskId: string) =>
    (store.prepare('SELECT project_id AS project FROM tasks WHERE id = ?').get(taskId) as { project: string }).project
  const session = (threadId: string) =>
    (store.prepare('SELECT id FROM provider_sessions WHERE thread_id = ? LIMIT 1').get(threadId) as { id: string }).id
  const turn = (threadId: string, number: number, origin: string, senders: ReadonlyArray<readonly [kind: string, person: boolean]>) => {
    const delivery = id('turn', number)
    like('turn_deliveries', `thread_id = '${threadId}'`, {
      id: delivery,
      provider_session_id: session(threadId),
      origin,
      state: 'delivered',
      ended_at: null,
      requested_at: '2098-01-01T00:00:00.000Z',
    })
    for (const [index, [kind, person]] of senders.entries()) {
      const input = id('input', number * 10 + index)
      const by = person ? `kind = 'person'` : `kind <> 'person'`
      const actor = (store.prepare(`SELECT id FROM actors WHERE ${by} LIMIT 1`).get() as { id: string }).id
      const sequence = 1_000 + index
      like('user_inputs', '1 = 1', {
        id: input,
        command_id: id('cmd', number * 10 + index),
        project_id: project,
        thread_id: threadId,
        sequence,
        sender_kind: kind,
        author_actor_id: actor,
      })
      like('turn_delivery_inputs', '1 = 1', { project_id: project, delivery_id: delivery, user_input_id: input })
    }
  }
  turn(coordinator, 1, 'person', [
    ['window', true],
    ['paired_device', true],
    ['socket', true],
    ['window', false],
  ])
  turn(lead.threadId, 2, 'person', [['socket', true]])
  turn(helped.threadId, 3, 'news', [['window', true]])

  put('helpers', {
    id: 'helper-1',
    task_id: helped.taskId,
    project_id: project,
    thread_id: 'helper-thread',
    name: 'Sketcher “one”',
    brief: 'Sketch it.',
    agent_id: 'codex',
    state: 'working',
    // Now: the TypeScript stops one that has worked for an hour, and looks every half a minute.
    started_at: new Date().toISOString(),
  })

  const connection = (store.prepare('SELECT id FROM connections LIMIT 1').get() as { id: string }).id
  const reviewed = {
    repository: ['meridian', 'api'],
    number: 1,
    url: 'https://github.test/meridian/api/pull/1',
    title: 'Send back',
    author: 'ninemate',
    member: false,
    fork: null,
    outside: true,
    head: 'a'.repeat(40),
    base: 'main',
    baseCommit: 'b'.repeat(40),
    additions: 1,
    deletions: null,
    changedFiles: 1,
    words: { noun: 'pull request', short: 'PR', prefix: '#' },
  }
  for (const [index, { taskId }] of [reviewing, teams].entries()) {
    store.prepare(`DELETE FROM external_links WHERE task_id = ?`).run(taskId)
    store.prepare(`UPDATE folders SET access = 'read', trust = NULL WHERE task_id = ?`).run(taskId)
    like('external_links', '1 = 1', {
      id: id('xlink', index + 1),
      task_id: taskId,
      project_id: projectOf(taskId),
      kind: 'review',
      connection_id: connection,
      external_id: `review-${index}`,
      snapshot: JSON.stringify({ ...reviewed, outside: index === 0 }),
    })
  }

  for (const [index, [threadId, taskId, path]] of (
    [
      [coordinator, null, 'canvas-0'],
      [lead.threadId, lead.taskId, 'again/canvas-0'],
      [lead.threadId, lead.taskId, 'canvas-0@2'],
      [helped.threadId, helped.taskId, 'gone'],
    ] as const
  ).entries())
    put('canvas_copies', {
      thread_id: threadId,
      canvas_id: id('cnv', 1),
      folder: here,
      path,
      version: index + 1,
      task_id: taskId,
      manifest: '0'.repeat(64),
      updated_at: '2026-01-01T00:00:00.000Z',
    })

  for (const [index, schedule] of SCHEDULES.entries()) {
    const automation = id('auto', 100 + index)
    like('automations', `id = '${id('auto', 1)}'`, {
      id: automation,
      state: ['on', 'paused', 'proposed'][index % 3] ?? 'on',
      paused_by: index % 3 === 1 ? 'person' : null,
      created_at: '2098-01-01T00:00:00.000Z',
    })
    const work = { kind: 'review', reviewRequested: index % 2 === 0, newPushes: index % 5 === 0 }
    const { parts } = store.prepare('SELECT parts FROM automation_definitions LIMIT 1').get() as { parts: string }
    like('automation_definitions', '1 = 1', {
      automation_id: automation,
      number: 1,
      name: `More ${index}`,
      parts: JSON.stringify({ ...(JSON.parse(parts) as object), schedule, work }),
    })
  }
  store.exec('COMMIT')

  const none = { projectId: project, sessionId: 'none' } as const
  const at = (role: ToolAccess['role'], threadId: string, taskId: string | null): ToolAccess =>
    ({ role, projectId: project, threadId, sessionId: session(threadId), taskId }) as ToolAccess
  const sessions = {
    coordinator: at('coordinator', coordinator, null),
    'a lead': at('lead', lead.threadId, lead.taskId),
    'a lead with a helper at work': at('lead', helped.threadId, helped.taskId),
    'a review from outside': at('lead', reviewing.threadId, reviewing.taskId),
    'a review of the team’s own': { ...at('lead', teams.threadId, teams.taskId), projectId: projectOf(teams.taskId) } as ToolAccess,
    'a reviewer': at('reviewer', lead.threadId, lead.taskId),
    'a helper': { ...at('lead', helped.threadId, helped.taskId), threadId: 'helper-thread' },
    'a lead with no turn': { ...none, role: 'lead', threadId: lead.threadId, taskId: lead.taskId } as ToolAccess,
    'a lead with no task': { ...none, role: 'lead', threadId: 'thr_gone', taskId: null } as ToolAccess,
    'another project': { ...at('coordinator', coordinator, null), projectId: 'project_gone' } as ToolAccess,
  }
  const some = store.prepare('SELECT id, slug FROM tasks WHERE project_id = ? ORDER BY rowid LIMIT 12').all(project) as Array<{
    id: string
    slug: string
  }>
  store.close()
  return { sessions, some }
}

/** What is asked of some tasks: by their slugs, and one by its id. */
const ofTasks = (some: ReadonlyArray<{ readonly id: string; readonly slug: string }>): typeof READ => {
  const named = some.map(({ slug }) => ({ task: slug }))
  const [first] = some
  return {
    read_thread: [...named, { task: first?.id }, { task: first?.slug, before: 2 }, { task: first?.slug, coordinator: true }],
    read_task_diff: [...named, { task: first?.id }, { task: first?.slug, paths: ['./README.md', 'gone.ts'], page: 2 }],
  }
}

/** The tools both do, each with inputs worth asking. */
const READ: Readonly<Record<string, ReadonlyArray<object>>> = {
  read_turn: [{}],
  list_notes: [{}],
  list_automations: [{}],
  read_thread: [
    {},
    { coordinator: true },
    { coordinator: false },
    { coordinator: true, task: 'nope' },
    { task: 'nope' },
    { before: 0 },
    { before: 3 },
    { before: 1_000_000 },
    { coordinator: true, before: 2 },
    { before: 1.5 },
    { task: 7 },
  ],
  read_task_diff: [{}, { task: 'nope' }],
  canvas_list: [{}, { archived: true }, { archived: null }, { archived: 'yes' }],
  canvas_read: [
    'canvas-0',
    ' canvas-1 ',
    'canvas-2',
    'canvas-3',
    'nope',
    'No Such',
    'a--b',
    '-a',
    '',
    'x'.repeat(61),
    'x'.repeat(201),
    'a\u0000b',
    7,
    null,
    true,
  ].map((name) => ({ name })),
}

/** Every tool there is, by name. */
const names = (() => {
  const { tools } = JSON.parse(readFileSync(join(root, 'packages/runtime/tools.json'), 'utf8')) as {
    tools: ReadonlyArray<{ name: string }>
  }
  return new Set(tools.map(({ name }) => name))
})()

describe('what agents read of the record through their tools', () => {
  it.live('is what the TypeScript’s say, in each kind of session', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 0, turns: 0, old: 0 })
      keepAll(store)
      // Opened first by the TypeScript, which migrates it and puts right what an earlier launch left; then written to.
      const compared = yield* Effect.gen(function* () {
        const server = yield* ToolServer
        const here = folder('worktree')
        for (const path of ['canvas-0', 'again/canvas-0', 'canvas-0@2'])
          yield* Effect.promise(() => mkdir(join(here, '.althar/canvases', path), { recursive: true }))
        const made = more(store, here)
        const sessions: Record<string, ToolAccess> = made.sessions
        const [place] = yield* Effect.sync(() => {
          const reading = new DatabaseSync(store.database, { readOnly: true })
          const found = reading.prepare(`SELECT id FROM projects WHERE kind = 'computer'`).all() as Array<{ id: string }>
          reading.close()
          return found
        })
        assert.isDefined(place)
        sessions['a chat with no project'] = { ...sessions['a lead with no task'], projectId: place?.id } as ToolAccess

        const profile = folder('profile')
        yield* Effect.promise(async () => {
          const from = new DatabaseSync(store.database, { readOnly: true })
          await backup(from, join(profile, 'althar.sqlite'))
          from.close()
        })
        if (existsSync(artifactsOf(store.database))) cpSync(artifactsOf(store.database), join(profile, 'artifacts'), { recursive: true })
        const other = yield* rust(profile)

        let count = 0
        for (const [who, access] of Object.entries(sessions)) {
          const { server: at } = yield* server.grant(access)
          if (at.type !== 'http') return assert.fail('Althar’s tools are served over HTTP.')
          const ts = { url: at.url, authorization: at.headers?.Authorization ?? '' }
          const rs = yield* other.grant(access)
          const both = (method: string, params: object) =>
            Effect.gen(function* () {
              const said = yield* ask(ts, method, params)
              assert.deepStrictEqual(yield* ask(rs, method, params), said, `${who}: ${JSON.stringify(params)}`)
              count += 1
              return said.body
            })
          const listed = yield* both('tools/list', {})
          const { result } = JSON.parse(listed.slice(listed.indexOf('{'))) as { result: { tools: ReadonlyArray<{ name: string }> } }
          const offered = new Set(result.tools.map(({ name }) => name))
          for (const [name, inputs] of [...Object.entries(READ), ...Object.entries(ofTasks(made.some))])
            for (const input of inputs) yield* both('tools/call', { name, arguments: input })
          // What it isn't offered is refused before it reads anything: in the guard's words, or as no tool of its role's.
          for (const name of names) if (!offered.has(name)) yield* both('tools/call', { name, arguments: {} })
        }
        return count
      }).pipe(
        Effect.provide(
          runtime(
            store.database,
            {},
            {
              artifactsRoot: artifactsOf(store.database),
              computer: () => Effect.succeed({ text: 'Done.' }),
              ownComputer: { name: 'Studio' },
            },
          ),
        ),
      )
      assert.isAbove(compared, 800)
      process.stderr.write(`Compared: ${compared} answers of the tools\n`)
    }).pipe(Effect.scoped),
  )
})
