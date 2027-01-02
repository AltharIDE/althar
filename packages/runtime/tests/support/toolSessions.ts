import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess, ToolServer } from '../../src/agents/tools/toolServer'
import { Connections } from '../../src/connections/connections'
import { Coordinator } from '../../src/coordinator/coordinator'
import { Queries } from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import { Instance } from '../../src/store/instance/instance'
import { Reviews } from '../../src/workflow/reviews/reviews'
import { Projects } from '../../src/workspace/projects/projects'
import { callTool, fakeConnectors, HOST, hosted, runtime, until } from './support'

/*
 * One session of each kind Althar gives its tools to, for the tests of what each is offered (tests/agents/tools): the
 * coordinator, a task's lead, the lead of a review from outside the team, a reviewer, a lead's helper and a chat with no
 * project.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Nine', '-c', 'user.email=nine@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** A pull request from outside the team, #1: a commit on main, on the host only as the pull request's head. */
const pullRequest = (at: { readonly working: string; readonly bare: string }, github: ReturnType<typeof makeFakeService>) => {
  git(at.working, 'checkout', '-q', '--detach', 'main')
  writeFileSync(join(at.working, 'send.ts'), 'export const sendBack = () => 1\n')
  git(at.working, 'add', '.')
  git(at.working, 'commit', '-q', '-m', 'Send back')
  const head = git(at.working, 'rev-parse', 'HEAD')
  git(at.working, 'checkout', '-q', 'main')
  git(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`)
  github.addPullRequest({ path: ['meridian', 'api'], title: 'Send back', author: 'ninemate', headSha: head, member: false })
}

/** The provider session of each: none's, so what the runtime's own agents ask of the server meanwhile is told apart. */
export const NO_SESSION = 'none'

/**
 * Asks something of a session of each kind, one after another, in a runtime that serves every tool there is, and answers
 * with what each said. The lead is asked before it has a helper: with one at work it isn't offered finish_step.
 */
export const inEachSession = <A>(session: (who: string, access: ToolAccess) => Effect.Effect<A, never, ToolServer>) => {
  const at = hosted()
  const github = makeFakeService({ pushUrl: () => at.bare })
  github.addRepository(['meridian', 'api'])
  pullRequest(at, github)
  return Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: at.working })
    const threadId = yield* (yield* Coordinator).thread(project.projectId)
    const coordinator: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, sessionId: NO_SESSION, taskId: null }
    // A quick task, whose lead is offered everything a lead is, making it a change too.
    yield* callTool(coordinator, 'start_task', {
      title: 'Sketch the settings',
      description: 'Sketch it. [lead:commit] [lead:finish] [review:pass]',
      lead: { agent: 'claude-code' },
    })
    const [task] = yield* until(
      sql<{ id: string; threadId: string }>`
        SELECT k.id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.title = 'Sketch the settings'`,
      (rows) => rows.length > 0,
    )
    yield* until(
      Effect.map((yield* Queries).card(task?.id ?? ''), (card) => [card]),
      ([card]) => card?.phase === 'ready' && card.kind === 'plain',
    )
    const lead: ToolAccess = { ...coordinator, role: 'lead', threadId: task?.threadId ?? '', taskId: task?.id ?? null }
    // A review of someone else's pull request: its lead is offered only what reads and drafts it.
    const review = yield* (yield* Reviews).start({
      envelope: yield* Runtime.envelope('review.start', {}),
      projectId: project.projectId as ProjectId,
      pullRequest: '#1',
      lead: { agentId: 'claude-code', model: null },
    })
    const reviewLead: ToolAccess = { ...coordinator, role: 'lead', threadId: review.threadId, taskId: review.taskId }
    const reviewer: ToolAccess = { ...lead, role: 'reviewer' }
    const each: Array<A> = []
    for (const [who, access] of [
      ['The coordinator', coordinator],
      ['A task’s lead', lead],
      ['A lead reviewing a pull request from outside the team', reviewLead],
      ['A reviewer', reviewer],
    ] as const)
      each.push(yield* session(who, access))
    // A helper of the task's lead, in a thread of its own; once it is at work, its lead isn't offered finish_step.
    yield* sql`INSERT INTO helpers ${sql.insert({
      id: 'helper-1',
      taskId: task?.id ?? '',
      projectId: project.projectId,
      threadId: 'helper-thread',
      name: 'Sketcher',
      brief: 'Sketch the panel.',
      agentId: 'codex',
      state: 'working',
      startedAt: '2026-01-01T00:00:00.000Z',
    })}`
    each.push(yield* session('A lead’s helper', { ...lead, threadId: 'helper-thread' }))
    // A chat with no project, in this computer's place for them: only Althar's tools about no project.
    const [place] = yield* sql<{ id: string }>`SELECT id FROM projects WHERE kind = 'computer'`
    const chat = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: place?.id ?? '',
      title: 'Hi',
      plain: true,
      shelf: 'scratch',
    })
    each.push(
      yield* session('A chat with no project, on the person’s own computer', {
        ...lead,
        projectId: place?.id ?? '',
        threadId: chat.threadId,
        taskId: chat.taskId,
      }),
    )
    return each
  }).pipe(
    Effect.provide(
      Queries.layer.pipe(
        Layer.provideMerge(
          runtime(
            undefined,
            {},
            {
              connectors: fakeConnectors({ github }),
              // With this computer's apps to use, so the computer tool is served too.
              computer: () => Effect.succeed({ text: 'Done.' }),
              // The person's own, so it keeps a place for their chats with no project.
              ownComputer: { name: 'Studio' },
            },
          ),
        ),
      ),
    ),
  )
}
