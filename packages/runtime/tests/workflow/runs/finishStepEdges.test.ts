import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { RECORDING_GIF } from '../../support/recording'
import { callTool, repository, runtime, until } from '../../support/support'

/*
 * What a lead's finish_step is told back about the descriptions it gives a
 * task that ends in a pull request, where severalRepos.test.ts and
 * packages/runtime/tests/workflow/changes/changes.test.ts don't go: one that names no repository in a task of
 * several, and one with nothing in it; and a summary with nothing in it,
 * which its reviewer isn't told.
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

/**
 * A task in these of the project's repositories, ending in a draft pull
 * request, whose lead works until it is stopped; once its step runs, a
 * commit in each of its worktrees, as its lead would have made, and the
 * lead's access to Althar's tools.
 */
const working = (projectId: string, repositories: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const projects = yield* Projects
    const plans = yield* Plans
    const instance = yield* Instance
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: 'Share the retry',
      description: 'Work on it. [lead:wait]',
      draft: true,
      repositories,
    })
    const planId = yield* plans.propose({
      projectId: projectId as ProjectId,
      taskId: created.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      end: 'draft',
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    const [session] = yield* until(
      sql<{ id: string }>`
        SELECT s.id FROM provider_sessions s JOIN node_attempts a ON a.provider_session_id = s.id
        WHERE s.thread_id = ${created.threadId} AND a.state = 'running'`,
      (rows) => rows.length === 1,
    )
    const worktrees = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${created.taskId}`
    for (const worktree of worktrees) {
      writeFileSync(join(worktree.path, 'retry.ts'), 'export const retry = 1\n')
      git(worktree.path, 'add', 'retry.ts')
      git(worktree.path, 'commit', '-q', '-m', 'Retry once')
    }
    const access: ToolAccess = { role: 'lead', projectId, threadId: created.threadId, sessionId: session?.id ?? '', taskId: created.taskId }
    return { ...created, access }
  })

/** What a task's thread kept of its lead's reports, and the pictures kept with them. */
const keptOf = (made: { readonly taskId: string; readonly threadId: string }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const reports = yield* sql<{ content: string }>`
      SELECT content FROM thread_items WHERE thread_id = ${made.threadId} AND kind = 'step_result' AND json_extract(content, '$.step') = 'implement'`
    const [pictures] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM artifacts WHERE kind = 'screenshot'`
    return { reports: reports.map((one) => JSON.parse(one.content) as Record<string, unknown>), pictures: pictures?.n ?? 0 }
  })

/** The call a task's card has for the person, once it has one. */
const askedOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [asked] = yield* until(
      sql<{ id: string; payload: string }>`SELECT id, payload FROM attention_requests WHERE task_id = ${taskId} AND state = 'open'`,
      (rows) => rows.length === 1,
    )
    return { id: asked?.id ?? '', ...(JSON.parse(asked?.payload ?? '{}') as { step?: string; why?: string }) }
  })

describe('the descriptions a lead gives as it finishes a task that ends in a pull request', () => {
  it.live('are refused where one names no repository in a task of several, and asked for again where one says nothing', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folderOf('api', 'web') })
      const both = yield* working(opened.projectId, ['api', 'web'])
      assert.strictEqual(
        yield* callTool(both.access, 'finish_step', {
          summary: 'Shared the retry.',
          built: 'Both retry once.',
          descriptions: [{ text: 'Both retry once.' }],
        }),
        'Say which repository each description is for: api, web.',
      )

      // In a task of one repository, a description needn't name it; one with nothing in it is no description.
      const one = yield* working(opened.projectId, ['api'])
      const asked = yield* callTool(one.access, 'finish_step', {
        summary: 'Shared the retry.',
        built: 'The API retries once.',
        descriptions: [{ text: '   ' }],
      })
      assert.match(asked, /^Write the description of the task's pull request/)
      const sql = yield* SqlClient.SqlClient
      const [step] = yield* sql<{ state: string }>`
        SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
        JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${one.taskId}`
      assert.strictEqual(step?.state, 'running')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('are asked for once its own pull request merged, though another task last saw that one open', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: folderOf('api') })
      const mine = yield* working(opened.projectId, ['api'])
      const other = yield* working(opened.projectId, ['api'])
      // One pull request held by two tasks, as where two projects have its repository: mine merged, the other's not read since.
      const url = 'https://github.test/meridian/api/pull/1'
      const at = new Date().toISOString()
      const hex = (n: number) => n.toString(16).padStart(32, '0')
      const links = [
        [mine.taskId, 'merged'],
        [other.taskId, 'open'],
      ] as const
      for (const [n, [taskId, state]] of links.entries())
        yield* sql`INSERT INTO external_links ${sql.insert({
          id: `xlink_${hex(n + 1)}`,
          projectId: opened.projectId,
          taskId,
          product: 'github',
          kind: 'change',
          externalId: '1',
          ref: 'meridian/api#1',
          key: '#1',
          url,
          ...snapshotColumns({ state }),
          createdAt: at,
          updatedAt: at,
        })}`
      // Its change stands alone here, with no set it is in.
      yield* sql`PRAGMA foreign_keys = OFF`
      yield* sql`INSERT INTO repository_changes (id, project_id, change_set_id, binding_id, folder_id, branch, pull_request_url, created_at, updated_at)
        SELECT ${`rchg_${hex(1)}`}, project_id, ${`cset_${hex(1)}`}, binding_id, id, coalesce(branch, 'retry'), ${url}, ${at}, ${at}
        FROM folders WHERE task_id = ${mine.taskId}`
      const asked = yield* callTool(mine.access, 'finish_step', { summary: 'Shared the retry.', built: 'The API retries once.' })
      assert.match(asked, /^Write the description of the task's pull request/)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a lead that finishes with nothing in its summary', () => {
  it.live('has its review start all the same, its reviewer told nothing of what the lead says', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const projects = yield* Projects
      const plans = yield* Plans
      const instance = yield* Instance
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: opened.projectId,
        title: 'Retry the checkout',
        description: 'Work on it. [lead:wait]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: opened.projectId as ProjectId,
        taskId: created.taskId,
        steps: [
          { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
          { key: 'review', agentId: 'codex', model: null, skipped: false },
        ],
        reason: null,
        actorId: instance.personId,
        end: null,
        held: true,
      })
      yield* plans.start(planId, instance.personId)
      const [session] = yield* until(
        sql<{ id: string }>`
          SELECT s.id FROM provider_sessions s JOIN node_attempts a ON a.provider_session_id = s.id
          WHERE s.thread_id = ${created.threadId} AND a.state = 'running'`,
        (rows) => rows.length === 1,
      )
      const access: ToolAccess = {
        role: 'lead',
        projectId: opened.projectId,
        threadId: created.threadId,
        sessionId: session?.id ?? '',
        taskId: created.taskId,
      }
      // The lead's work, committed as it would be: a review is for what it built.
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${created.taskId}`
      writeFileSync(join(worktree?.path ?? '', 'retry.ts'), 'export const retry = 1\n')
      git(worktree?.path ?? '', 'add', 'retry.ts')
      git(worktree?.path ?? '', 'commit', '-q', '-m', 'Retry once')
      assert.strictEqual(
        yield* callTool(access, 'finish_step', { summary: '', built: 'Checkout retries once.' }),
        'Althar has your summary. A review starts now; wait for its findings.',
      )
      const [briefed] = yield* until(
        sql<{ prompt: string }>`
          SELECT d.prompt FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
          WHERE t.task_id = ${created.taskId} AND t.kind = 'step' ORDER BY d.requested_at LIMIT 1`,
        (rows) => rows.length === 1,
      )
      assert.include(briefed?.prompt, "You are reviewing another agent's change")
      assert.notInclude(briefed?.prompt, 'The lead says:')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a lead’s report that its step is done', () => {
  it.live('keeps none of its pictures where one can’t be shown, and remembers the descriptions given before it', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folderOf('api', 'web') })
      const both = yield* working(opened.projectId, ['api', 'web'])
      const sql = yield* SqlClient.SqlClient
      const [api] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${both.taskId} ORDER BY path LIMIT 1`
      writeFileSync(join(api?.path ?? '', 'panel.gif'), RECORDING_GIF)
      git(api?.path ?? '', 'add', 'panel.gif')
      git(api?.path ?? '', 'commit', '-q', '-m', 'Show the panel')
      const shot = (caption: string) => ({ kind: 'screenshot', caption, path: join(api?.path ?? '', 'panel.gif') })
      const report = { summary: 'Shared the retry.', built: 'Both retry once.' }
      const asked = yield* callTool(both.access, 'finish_step', {
        ...report,
        descriptions: [{ repository: 'api', text: 'The API retries.' }],
      })
      assert.match(asked, /web/)
      const web = [{ repository: 'web', text: 'The web app retries.' }]
      const twice = yield* callTool(both.access, 'finish_step', {
        ...report,
        descriptions: web,
        evidence: [shot('A1 · One'), shot('A1 · Two')],
      })
      assert.match(twice, /^Two images name the same view/)
      const unknown = yield* callTool(both.access, 'finish_step', {
        ...report,
        descriptions: web,
        evidence: [shot('A1 · One')],
        gallery: { mode: 'patch', remove: ['B1'] },
      })
      assert.match(unknown, /read_gallery/)
      assert.deepStrictEqual(yield* keptOf(both), { reports: [], pictures: 0 })

      yield* callTool(both.access, 'finish_step', { ...report, descriptions: web })
      const kept = yield* keptOf(both)
      assert.deepStrictEqual(
        kept.reports.map((one) => one.descriptions),
        [{ api: 'The API retries.', web: 'The web app retries.' }],
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('given again by the turn that gave it, is told what the first was and kept once', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folderOf('api') })
      const one = yield* working(opened.projectId, ['api'])
      const report = {
        summary: 'The retry is in.',
        built: 'The API retries once.',
        descriptions: [{ text: 'Retries once before it says the payment failed.' }],
      }
      // Its client gave up waiting and says it again as the first is under way, and once more after.
      const said = yield* Effect.all([callTool(one.access, 'finish_step', report), callTool(one.access, 'finish_step', report)], {
        concurrency: 2,
      })
      assert.match(said[0], /^Althar has your summary/)
      assert.deepStrictEqual([said[1], yield* callTool(one.access, 'finish_step', report)], [said[0], said[0]])
      assert.lengthOf((yield* keptOf(one)).reports, 1)
      // Another report is one of its own, with no step waiting on it.
      assert.match(yield* callTool(one.access, 'finish_step', { ...report, summary: 'And it is tested.' }), /^No step is waiting on you/)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('taken, whose run’s end then can’t be kept, asks the person rather than reading as under way', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folderOf('api') })
      const one = yield* working(opened.projectId, ['api'])
      const sql = yield* SqlClient.SqlClient
      yield* sql`CREATE TRIGGER no_publish BEFORE INSERT ON node_attempts
        WHEN (SELECT node_key FROM nodes WHERE id = NEW.node_id) = 'publish' BEGIN SELECT RAISE(ABORT, 'refused'); END`
      const said = yield* callTool(one.access, 'finish_step', {
        summary: 'The retry is in.',
        built: 'The API retries once.',
        descriptions: [{ text: 'Retries once before it says the payment failed.' }],
      })
      assert.match(said, /^Althar has your summary/)
      const asked = yield* askedOf(one.taskId)
      assert.deepStrictEqual([asked.step, asked.why], ['publish', 'failed_to_start'])
      yield* sql`DROP TRIGGER no_publish`
    }).pipe(Effect.provide(runtime())),
  )
})
