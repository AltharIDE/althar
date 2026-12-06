import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Models } from '../../../src/agents/models/models'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Reviews } from '../../../src/workflow/reviews/reviews'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, HOST, hosted, notices, repository, runtime, turns, until } from '../../support/support'

/*
 * A lead's and the coordinator's tools where a task can't do what was
 * asked: a review's lead settling it before its draft is posted; a review
 * started whose lead couldn't; and a quick task that can't be done while
 * something on it waits on the person, or what it left running won't stop.
 */

const withQueries = (connectors: Parameters<typeof fakeConnectors>[0]) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors(connectors) })))

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Nine', '-c', 'user.email=nine@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** Someone else's pull request, #1: a commit on main, on the host only as the pull request's head. */
const pullRequest = (at: { readonly working: string; readonly bare: string }, github: FakeService, title = 'Send back') => {
  git(at.working, 'checkout', '-q', '--detach', 'main')
  writeFileSync(join(at.working, 'send.ts'), 'export const sendBack = () => 1\n')
  git(at.working, 'add', '.')
  git(at.working, 'commit', '-q', '-m', 'Send back')
  const head = git(at.working, 'rev-parse', 'HEAD')
  git(at.working, 'checkout', '-q', 'main')
  git(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`)
  return github.addPullRequest({ path: ['meridian', 'api'], title, author: 'ninemate', headSha: head })
}

/** GitHub with someone's pull request #1, connected, and the repository opened as a project: its id and the coordinator's tools. */
const opened = (at: { readonly working: string; readonly bare: string }) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: at.working })
    const projectId = project.projectId as ProjectId
    const coordinator: ToolAccess = {
      role: 'coordinator',
      projectId,
      threadId: yield* (yield* Coordinator).thread(projectId),
      sessionId: 'coordinator-session',
      taskId: null,
    }
    return { projectId, coordinator }
  })

const githubWithPull = (at: { readonly working: string; readonly bare: string }, title?: string) => {
  const github = makeFakeService({ pushUrl: () => at.bare })
  github.addRepository(['meridian', 'api'])
  pullRequest(at, github, title)
  return github
}

describe('a review’s lead', () => {
  it.live('can’t settle it as done while it is at work, before it drafts anything', () => {
    const at = hosted()
    // Its title in its brief holds the fake lead at work until it is stopped.
    const github = githubWithPull(at, 'Send back [lead:wait]')
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at)
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
      })
      const lead: ToolAccess = { role: 'lead', projectId, threadId: started.threadId, sessionId: 'none', taskId: started.taskId }
      yield* until(turns(started.threadId), (rows) => rows.some((row) => row.state === 'delivered'))
      assert.match(
        yield* callTool(lead, 'settle_task', { how: 'done' }),
        /^Nothing changed: .* can’t be marked done yet: it is still at work, or something on it waits on the person\.$/,
      )
      const sql = yield* SqlClient.SqlClient
      assert.deepStrictEqual(yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${started.taskId}`, [{ state: 'open' }])
    }).pipe(Effect.provide(withQueries({ github })))
  })
})

describe('a review whose lead finished with nothing drafted to post', () => {
  it.live('is ready, not stopped, and settles as Done, as where its draft couldn’t be saved (DEV-315)', () => {
    const at = hosted()
    const github = githubWithPull(at)
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at)
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
      })
      // Its lead's turn ends with nothing drafted, as one whose draft_review was refused did.
      yield* until(turns(started.threadId), (rows) => rows.length > 0 && rows.every((row) => row.state === 'completed'))
      const queries = yield* Queries
      const [card] = yield* until(
        Effect.map(queries.board(projectId), (board) => board.tasks),
        (cards) => cards[0]?.phase === 'ready',
      )
      assert.deepInclude(card?.reviewing, { posted: null, waiting: false, drafted: false })
      const lead: ToolAccess = { role: 'lead', projectId, threadId: started.threadId, sessionId: 'none', taskId: started.taskId }
      assert.match(yield* callTool(lead, 'settle_task', { how: 'done' }), /^Marked .* done/)
      const sql = yield* SqlClient.SqlClient
      assert.deepStrictEqual(yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${started.taskId}`, [{ state: 'done' }])
    }).pipe(Effect.provide(withQueries({ github })))
  })
})

describe('the coordinator’s review_pull_request', () => {
  it.live('says the review was made but its lead can’t start, where Althar couldn’t make the copy it reads', () => {
    const at = hosted()
    const github = githubWithPull(at)
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(at)
      // A file where the review's folder in the project's folder of worktrees would go, so its copy can't be made there.
      const other = yield* (yield* Projects).createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Other' })
      const sql = yield* SqlClient.SqlClient
      const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${other.taskId}`
      writeFileSync(join(dirname(dirname(workspace?.path ?? '')), 'review-1-send-back'), '')
      // The person asked for Claude Code's large model, thinking hard.
      const models = yield* Models
      yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      const said = yield* callTool(coordinator, 'review_pull_request', {
        pull_request: '#1',
        lead: { agent: 'claude-code', model: 'large', effort: 'high' },
      })
      assert.match(
        said,
        /^Made review-1-send-back to review ninemate's pull request #1, "Send back", but Althar couldn't make a copy of its code to read: its thread says so\. Tell the person\.$/,
      )
      const [task] = yield* sql<{ threadId: string }>`
        SELECT t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.slug = 'review-1-send-back'`
      assert.include(
        (yield* notices(task?.threadId ?? '')).map((notice) => notice.title),
        'Althar couldn’t make a copy of the pull request #1’s code to read.',
      )
    }).pipe(Effect.provide(withQueries({ github })))
  })
})

describe('a quick task', () => {
  it.live('isn’t marked done while an issue its lead drafted waits on the person', () => {
    const linear = makeFakeService({ product: 'linear' })
    linear.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
    return Effect.gen(function* () {
      const connections = yield* Connections
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      yield* connections.connectToken({ product: 'linear', token: 't', actorId: instance.personId })
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const threadId = yield* (yield* Coordinator).thread(project.projectId)
      const coordinator: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, sessionId: 'none', taskId: null }
      assert.match(
        yield* callTool(coordinator, 'start_task', {
          title: 'Which partners still call v1',
          description: '[lead:finish]',
          lead: { agent: 'codex' },
        }),
        /^Started /,
      )
      const [task] = yield* sql<{ taskId: string; threadId: string }>`
        SELECT k.id AS task_id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.project_id = ${project.projectId}`
      yield* until(
        turns(task?.threadId ?? ''),
        (rows) => rows.length >= 1 && rows.every((row) => !['pending', 'delivered'].includes(row.state)),
      )
      const lead: ToolAccess = {
        role: 'lead',
        projectId: project.projectId,
        threadId: task?.threadId ?? '',
        sessionId: 'none',
        taskId: task?.taskId ?? '',
      }
      assert.match(yield* callTool(lead, 'draft_issue', { title: 'Partners left on v1' }), /^Drafted the issue “Partners left on v1”/)
      assert.match(
        yield* callTool(lead, 'settle_task', { how: 'done' }),
        /^Nothing changed: .* can’t be marked done yet: it is still at work, or something on it waits on the person\.$/,
      )
      assert.deepStrictEqual(yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task?.taskId ?? ''}`, [{ state: 'open' }])
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('is marked done even where what its lead left running won’t stop, and its thread says so', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const threadId = yield* (yield* Coordinator).thread(project.projectId)
      const coordinator: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, sessionId: 'none', taskId: null }
      assert.match(
        yield* callTool(coordinator, 'start_task', {
          title: 'Sketch the settings page',
          description: 'Serve it. [lead:serve] [lead:finish]',
          lead: { agent: 'codex' },
        }),
        /^Started /,
      )
      const [task] = yield* sql<{ taskId: string; threadId: string }>`
        SELECT k.id AS task_id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.project_id = ${project.projectId}`
      // Its page is up, and its agent won't stop it.
      yield* until(
        Effect.map(sessions.running(task?.threadId ?? ''), (session) =>
          Option.match(session, { onNone: () => [], onSome: (one) => one.background.filter((left) => left.ended === null) }),
        ),
        (left) => left.length === 1,
      )
      yield* until(
        turns(task?.threadId ?? ''),
        (rows) => rows.length >= 1 && rows.every((row) => !['pending', 'delivered'].includes(row.state)),
      )
      const lead: ToolAccess = {
        role: 'lead',
        projectId: project.projectId,
        threadId: task?.threadId ?? '',
        sessionId: 'none',
        taskId: task?.taskId ?? '',
      }
      assert.match(
        yield* callTool(lead, 'settle_task', { how: 'done' }),
        /^Marked sketch-the-settings-page done: it is in Settled, and what it left running stops\. Its thread has a line saying so/,
      )
      assert.deepStrictEqual(yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task?.taskId ?? ''}`, [{ state: 'done' }])
      // What wouldn't stop is said in its thread, in one line.
      const said = yield* until(
        Effect.map(notices(task?.threadId ?? ''), (all) => all.filter((one) => one.title?.startsWith('Couldn’t stop'))),
        (lines) => lines.length > 0,
      )
      assert.lengthOf(said, 1)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { refusesStop: () => true }))))),
  )
})
