import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Sessions } from '../../../src/sessions/sessions'
import { passedOn } from '../../../src/sessions/state'
import * as Runtime from '../../../src/runtime'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, repository, runtime, until } from '../../support/support'

/*
 * A reviewer reads the work against the task as it is now (sessions/briefs/askedSince.ts): what the person asked in the
 * task's thread after it started, what the coordinator passed on for them, and a preset changed on it, ahead of the
 * description it began with; never the lead's own words.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })

describe("a task's reviewer, once the person changed its scope in its thread", () => {
  it.live('is briefed on the new scope, ahead of the description, and on nothing the lead said', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const projects = yield* Projects
      const plans = yield* Plans
      const sessions = yield* Sessions
      const instance = yield* Instance
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: opened.projectId,
        title: 'Hero directions',
        description: 'Hero only: three A/B/C prototype directions. [lead:wait]',
        request: 'Try three directions for the hero, A/B/C.',
        draft: true,
      })
      // A prototype: no review, ending with its branch.
      const planId = yield* plans.propose({
        projectId: opened.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: 'none',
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
      const send = (body: string, sender?: { readonly kind: 'window' }) =>
        Effect.gen(function* () {
          yield* sessions.send({
            envelope: yield* Runtime.envelope('thread.send', {}),
            threadId: created.threadId,
            body,
            ...(sender === undefined ? { quiet: true } : { sender, origin: 'system' as const }),
          })
        })
      // The person changes the scope; the coordinator passes on more for them; another task's lead says something too.
      yield* send('Make this the production home page, not a prototype: the whole page, one direction.', { kind: 'window' })
      yield* send(passedOn('They want the community section kept as it is.'))
      yield* send(passedOn('My task renames the nav links.', 'Rename the nav'))
      // And its lead makes it a change on their word.
      assert.include(
        yield* callTool(access, 'change_part', { part: 'preset', preset: 'Change', why: 'the person asked' }),
        'made it a Change',
      )
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${created.taskId}`
      writeFileSync(join(worktree?.path ?? '', 'home.ts'), 'export const home = 1\n')
      git(worktree?.path ?? '', 'add', 'home.ts')
      git(worktree?.path ?? '', 'commit', '-q', '-m', 'The home page')
      yield* callTool(access, 'finish_step', { summary: 'Built the home page in one direction, as asked.', built: 'The home page.' })
      const [briefed] = yield* until(
        sql<{ prompt: string }>`
          SELECT d.prompt FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
          WHERE t.task_id = ${created.taskId} AND t.kind = 'step' ORDER BY d.requested_at LIMIT 1`,
        (rows) => rows.length === 1,
      )
      const prompt = briefed?.prompt ?? ''
      assert.include(prompt, "You are reviewing another agent's change")
      assert.include(prompt, 'Hero only: three A/B/C prototype directions.')
      const since = prompt.indexOf('What was asked after the task started, oldest first.')
      assert.isAbove(since, prompt.indexOf('Hero only: three A/B/C prototype directions.'))
      assert.include(prompt, 'it takes precedence')
      const said = prompt.slice(since)
      const person = said.indexOf('- The person: Make this the production home page, not a prototype: the whole page, one direction.')
      const coordinator = said.indexOf('- The coordinator, for the person: They want the community section kept as it is.')
      const preset = said.indexOf('- Its lead made it a Change.')
      assert.isAbove(person, 0)
      assert.isAbove(coordinator, person)
      assert.isAbove(preset, coordinator)
      // What was asked first is said once, as it was; another task's lead's words aren't the person's.
      assert.notInclude(said.slice(0, said.indexOf('\n\n')), 'Try three directions for the hero')
      assert.notInclude(prompt, 'My task renames the nav links.')
      // The reviewer starts from what the task asks, and tries to break the rest.
      assert.include(prompt, 'Start from what the task asks')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is told nothing of it where nobody said anything since the task started', () =>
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
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${created.taskId}`
      writeFileSync(join(worktree?.path ?? '', 'retry.ts'), 'export const retry = 1\n')
      git(worktree?.path ?? '', 'add', 'retry.ts')
      git(worktree?.path ?? '', 'commit', '-q', '-m', 'Retry once')
      yield* callTool(access, 'finish_step', { summary: 'Retries once.', built: 'Checkout retries once.' })
      const [briefed] = yield* until(
        sql<{ prompt: string }>`
          SELECT d.prompt FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
          WHERE t.task_id = ${created.taskId} AND t.kind = 'step' ORDER BY d.requested_at LIMIT 1`,
        (rows) => rows.length === 1,
      )
      assert.notInclude(briefed?.prompt, 'What was asked after the task started')
    }).pipe(Effect.provide(runtime())),
  )
})
