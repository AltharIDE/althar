import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { ConnectorFailed } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { type FakeAgentOptions, holds } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Instance } from '../../../src/store/instance/instance'
import type { TaskEnd } from '../../../src/store/plans/parameters'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, HOST, leadRests, runtime, until } from '../../support/support'

/*
 * A task of several repositories through its steps, where packages/runtime/tests/workspace/projects/repositories.test.ts
 * doesn't go: a lead that leaves work uncommitted in more than one, and a
 * turn after the plan that changes one of them, shipped and reviewed by what
 * changed in each.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })

/** A folder holding a repository for each name. */
const folderOf = (...names: ReadonlyArray<string>) => {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
  for (const name of names) {
    const path = join(folder, name)
    mkdirSync(path)
    git(path, 'init', '-q', '-b', 'main')
    writeFileSync(join(path, 'README.md'), `# ${name}\n`)
    git(path, 'add', '.')
    git(path, 'commit', '-q', '-m', 'Start')
  }
  return folder
}

/** Each of the folder's repositories on the fake GitHub, as meridian/<name>, with a remote of its own to push to: each by name. */
const onGitHub = (folder: string, names: ReadonlyArray<string>, bares: Record<string, string> = {}) => {
  for (const name of names) {
    const path = join(folder, name)
    git(path, 'remote', 'add', 'origin', `${HOST}/meridian/${name}.git`)
    const bare = mkdtempSync(join(tmpdir(), 'althar-remote-'))
    git(path, 'clone', '-q', '--bare', path, bare)
    bares[name] = bare
  }
  const github = makeFakeService({ pushUrl: (path) => bares[path[1] ?? ''] ?? '' })
  for (const name of names) github.addRepository(['meridian', name])
  return github
}

const withQueries = (agents: FakeAgentOptions = {}, github?: FakeService) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', agents, github === undefined ? {} : { connectors: fakeConnectors({ github }) })),
  )

/** A task changing both repositories, planned as given and started at once: its ids, and each worktree by repository. */
const across = (description: string, review: boolean, end: TaskEnd | null, folder = folderOf('api', 'web')) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const projects = yield* Projects
    const plans = yield* Plans
    const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folder })
    const [person] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
    const actor = (person?.id ?? '') as Parameters<typeof plans.hold>[1]
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: opened.projectId,
      title: 'Share the retry',
      description,
      draft: true,
      repositories: ['api', 'web'],
    })
    const planId = yield* plans.propose({
      projectId: opened.projectId as ProjectId,
      taskId: created.taskId,
      steps: [
        { key: 'implement', agentId: 'codex', model: null, skipped: false },
        ...(review ? [{ key: 'review' as const, agentId: 'claude-code', model: null, skipped: false }] : []),
      ],
      reason: null,
      actorId: actor,
      end,
    })
    const rows = yield* sql<{ name: string; path: string }>`
      SELECT b.display_name AS name, w.path FROM folders w JOIN repository_bindings b ON b.id = w.binding_id WHERE w.task_id = ${created.taskId}`
    // A task with a review builds something first: nothing built runs no review.
    if (review)
      for (const row of rows) {
        writeFileSync(join(row.path, 'retry.txt'), 'retry\n')
        git(row.path, 'add', '.')
        git(row.path, 'commit', '-q', '-m', 'Retry')
      }
    yield* plans.start(planId, actor)
    return {
      projectId: opened.projectId,
      ...created,
      worktree: Object.fromEntries(rows.map((row) => [row.name, row.path])) as Readonly<Record<string, string>>,
    }
  })

const runsOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

describe('a task of several repositories', () => {
  it.live('asks its lead to commit what it left uncommitted, naming each file by its repository', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* across('Work on it. [lead:wait]', false, 'draft')
      const [lead] = yield* until(
        sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} AND state = 'active'`,
        (rows) => rows.length === 1,
      )
      writeFileSync(join(task.worktree.api ?? '', 'retry.ts'), 'export const retry = 3\n')
      writeFileSync(join(task.worktree.web ?? '', 'retry.tsx'), 'export const Retry = () => null\n')
      const access: ToolAccess = {
        role: 'lead',
        projectId: task.projectId,
        threadId: task.threadId,
        sessionId: lead?.id ?? '',
        taskId: task.taskId,
      }
      assert.strictEqual(
        yield* callTool(access, 'finish_step', { summary: 'Shared the retry.', built: 'A shared retry.' }),
        "These aren't committed: `api/retry.ts`, `web/retry.tsx`. Althar pushes commits only, so commit what belongs to the task, delete the rest (scratch files, logs), and call finish_step again.",
      )
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('reviews a Ship after its plan by what changed in each repository since its last review', () => {
    const lead = holds()
    // On a code host, where its pull requests open: Ship sends a turn's commits to them, its review first.
    const folder = folderOf('api', 'web')
    const github = onGitHub(folder, ['api', 'web'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const runs = yield* Runs
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
      const task = yield* across('Do it. [lead:finish] [review:pass]', true, 'draft', folder)
      yield* until(runsOf(task.taskId), (rows) => rows[0]?.state === 'succeeded')
      const heads = Object.fromEntries(
        Object.entries(task.worktree).map(([name, path]) => [name, git(path, 'rev-parse', 'HEAD').toString().trim().slice(0, 12)]),
      )
      // The person asks for more; while its lead works on it, it changes the web app only, and commits that.
      const body = 'Add the docs. [lead:slowly]'
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId: task.threadId, body })
      yield* until(
        sql<{ heads: string | null }>`SELECT heads FROM turn_deliveries WHERE thread_id = ${task.threadId} AND heads IS NOT NULL`,
        (rows) => rows.length === 1,
      )
      const web = task.worktree.web ?? ''
      writeFileSync(join(web, 'docs.md'), '# Retry\n')
      git(web, 'add', '-A')
      git(web, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', 'Add the docs')
      lead.open('[lead:slowly]')
      yield* until(
        sql<{ heldAt: string | null }>`SELECT held_at FROM folders WHERE task_id = ${task.taskId} AND held_at IS NOT NULL`,
        (rows) => rows.length === 1,
      )
      // Shipped, its review reads each repository from where the last review left it.
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', {}), taskId: task.taskId })
      const [told] = yield* until(
        sql<{ body: string }>`
          SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'More to review. The person ships%'`,
        (rows) => rows.length === 1,
      )
      assert.include(told?.body, `Review what changed since, \n- api: \`git diff ${heads.api}\`\n- web: \`git diff ${heads.web}\`.`)
    }).pipe(Effect.provide(withQueries({ holds: lead }, github)))
  })

  /**
   * api and web, their steps' commits made and the lead's report given: api's pull request opens, and the host refuses web's.
   * Then a turn of the person's commits a tweak in api and web, and is over: the task, the call, and what api's branch is on.
   */
  const refusedInOne = Effect.fnUntraced(function* (bares: Readonly<Record<string, string>>, folder: string) {
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const task = yield* across('Work on it. [lead:wait]', false, 'draft', folder)
    const [lead] = yield* until(
      sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} AND state = 'active'`,
      (rows) => rows.length === 1,
    )
    const commits = (file: string, message: string) => {
      for (const path of Object.values(task.worktree)) {
        writeFileSync(join(path, file), `${message}\n`)
        git(path, 'add', '.')
        git(path, 'commit', '-q', '-m', message)
      }
    }
    commits('retry.txt', 'Retry')
    const access: ToolAccess = {
      role: 'lead',
      projectId: task.projectId,
      threadId: task.threadId,
      sessionId: lead?.id ?? '',
      taskId: task.taskId,
    }
    yield* callTool(access, 'finish_step', {
      summary: 'Shared the retry.',
      built: 'A shared retry.',
      descriptions: ['api', 'web'].map((repository) => ({ repository, text: 'Shares the retry.' })),
    })
    const [call] = yield* until(
      sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck' AND state = 'open'`,
      (rows) => rows.length === 1,
    )
    yield* sessions.interrupt(task.threadId)
    yield* leadRests(task.threadId)
    yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId }),
      threadId: task.threadId,
      body: 'Log each retry too. [lead:hang]',
    })
    yield* until(
      Effect.map(sessions.running(task.threadId), (one) => Option.exists(one, (its) => its.turnRunning)),
      (running) => running,
    )
    commits('log.txt', 'Log each retry')
    yield* sessions.interrupt(task.threadId)
    yield* leadRests(task.threadId)
    const [branch] = yield* sql<{ branch: string }>`SELECT branch FROM folders WHERE task_id = ${task.taskId} LIMIT 1`
    const on = (name: string) =>
      git(bares[name] ?? '', 'log', '-1', '--format=%s', branch?.branch ?? '')
        .toString()
        .trim()
    const held = sql<{ name: string }>`
      SELECT b.display_name AS name FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
      WHERE w.task_id = ${task.taskId} AND w.held_at IS NOT NULL ORDER BY name`
    return { ...task, access, call: call?.id ?? '', on, held: Effect.map(held, (rows) => rows.map((one) => one.name)) }
  })

  /** api and web on the fake GitHub, which refuses to open web's pull request. */
  const refusesWeb = () => {
    const folder = folderOf('api', 'web')
    const bares: Record<string, string> = {}
    const github = onGitHub(folder, ['api', 'web'], bares)
    const service: FakeService = {
      ...github,
      openChange: (repository, change) =>
        repository.path[1] === 'web'
          ? Effect.fail(new ConnectorFailed({ product: 'github', reason: 'rejected', message: 'The host refused it', status: 422 }))
          : github.openChange(repository, change),
    }
    return { folder, bares, service }
  }

  it.live('holds for Ship, in each, what was committed while its publishing waited on the person, who goes on without it', () => {
    const { folder, bares, service } = refusesWeb()
    return Effect.gen(function* () {
      const task = yield* refusedInOne(bares, folder)
      const changes = yield* Changes
      // While it waits, nothing but the run sends any of it.
      yield* changes.publishLeft(task.taskId)
      assert.strictEqual(task.on('api'), 'Retry')
      yield* (yield* Runs).answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: task.call,
        answer: { kind: 'abandon' },
      })
      assert.deepStrictEqual(yield* runsOf(task.taskId), [{ state: 'succeeded' }])
      assert.deepStrictEqual(yield* task.held, ['api', 'web'])
      yield* changes.publishLeft(task.taskId)
      assert.strictEqual(task.on('api'), 'Retry')
    }).pipe(Effect.provide(withQueries({}, service)))
  })

  it.live('asks the person before its lead pushes what it committed while its publishing waited on them', () => {
    const { folder, bares, service } = refusesWeb()
    return Effect.gen(function* () {
      const task = yield* refusedInOne(bares, folder)
      const push = callTool(task.access, 'push_to_pull_request', {})
      assert.include(yield* push, "It doesn't go up by itself: The task's own publishing isn't done yet.")
      assert.strictEqual(task.on('api'), 'Retry')
      // Stopped too, the run still has it to send.
      yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: task.taskId })
      assert.include(yield* push, 'Already asked the person to push 1 commit')
      assert.strictEqual(task.on('api'), 'Retry')
    }).pipe(Effect.provide(withQueries({}, service)))
  })

  it.live('sends nothing of what was committed since its publishing stopped, once the person stops the task too', () => {
    const { folder, bares, service } = refusesWeb()
    return Effect.gen(function* () {
      const task = yield* refusedInOne(bares, folder)
      yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: task.taskId })
      assert.deepStrictEqual(yield* runsOf(task.taskId), [{ state: 'suspended' }])
      yield* (yield* Changes).publishLeft(task.taskId)
      assert.strictEqual(task.on('api'), 'Retry')
    }).pipe(Effect.provide(withQueries({}, service)))
  })
})
