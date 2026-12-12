import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Policies } from '../../../src/policy/policies'
import { makeSessionBriefs } from '../../../src/sessions/briefs/briefs'
import { addItem } from '../../../src/store/threads/threads'
import { Questions } from '../../../src/policy/permissions/questions'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Sessions } from '../../../src/sessions/sessions'
import { passedOn } from '../../../src/sessions/state'
import * as Runtime from '../../../src/runtime'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, repository, runtime, task, until } from '../../support/support'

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

  it.live('is told their answer to what its lead asked, and their first request said again, but never what a socket sent', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const projects = yield* Projects
      const plans = yield* Plans
      const sessions = yield* Sessions
      const instance = yield* Instance
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const request = 'Try three directions for the hero, A/B/C.'
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: opened.projectId,
        title: 'Hero directions',
        description: 'Hero only: three A/B/C prototype directions. [lead:ask]',
        request,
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
      // Its lead asks them on a card, and they answer from their window: no message of theirs in the thread.
      const [question] = yield* until(
        sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${created.taskId} AND kind = 'question' AND state = 'open'`,
        (rows) => rows.length === 1,
      )
      yield* (yield* Questions).answer({
        envelope: yield* Runtime.envelope('attention.answer_question', {}),
        sender: { kind: 'window' },
        attentionId: question?.id ?? '',
        answers: { question_0: { values: ['Postgres'], words: 'One production page, not three.' } },
      })
      const idle = until(sessions.busy(created.threadId), (busy) => !busy)
      yield* idle
      const send = (body: string, sender: { readonly kind: 'window' } | { readonly kind: 'socket' }) =>
        Effect.gen(function* () {
          yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: created.threadId, body, sender })
          yield* idle
        })
      // Their first request, said again later as their first typed message, is theirs again: it takes the scope back.
      yield* send(request, { kind: 'window' })
      // What a socket sends isn't the person's word, though it comes in their name, nor the coordinator's, though it reads as its.
      yield* send('Drop the community section.', { kind: 'socket' })
      yield* send(passedOn('Drop the footer too.'), { kind: 'socket' })
      const [session] = yield* sql<{ id: string }>`
        SELECT s.id FROM provider_sessions s JOIN node_attempts a ON a.provider_session_id = s.id
        WHERE s.thread_id = ${created.threadId} AND a.state = 'running'`
      const access: ToolAccess = {
        role: 'lead',
        projectId: opened.projectId,
        threadId: created.threadId,
        sessionId: session?.id ?? '',
        taskId: created.taskId,
      }
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${created.taskId}`
      writeFileSync(join(worktree?.path ?? '', 'hero.ts'), 'export const hero = 1\n')
      git(worktree?.path ?? '', 'add', 'hero.ts')
      git(worktree?.path ?? '', 'commit', '-q', '-m', 'The hero')
      yield* callTool(access, 'finish_step', { summary: 'Three directions.', built: 'The hero, three ways.' })
      const [briefed] = yield* until(
        sql<{ prompt: string }>`
          SELECT d.prompt FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
          WHERE t.task_id = ${created.taskId} AND t.kind = 'step' ORDER BY d.requested_at LIMIT 1`,
        (rows) => rows.length === 1,
      )
      const prompt = briefed?.prompt ?? ''
      const said = prompt.slice(prompt.indexOf('What was asked after the task started, oldest first.'))
      const answered = said.indexOf('- The person, asked “')
      const again = said.indexOf(`- The person: ${request}`)
      assert.isAbove(answered, 0)
      assert.include(said, 'One production page, not three.')
      assert.isAbove(again, answered)
      assert.notInclude(prompt, 'Drop the community section.')
      assert.notInclude(prompt, 'Drop the footer too.')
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

describe("a pull request review's lead, started afresh once the person changed what to review", () => {
  it.live('is briefed on what they asked since, whole and ahead of a replay too long to hold it', () =>
    Effect.gen(function* () {
      const briefs = makeSessionBriefs({ instance: yield* Instance, policies: yield* Policies, threads: new Map() })
      const sessions = yield* Sessions
      const { project, task: created } = yield* task('Review #12')
      const projectId = project.projectId as ProjectId
      const request = 'Review #12, all of it.'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: created.threadId,
        body: 'Only the migration matters: review that, and leave the rest.',
        sender: { kind: 'window' },
        origin: 'system',
      })
      // The lead's reading since, longer than the replay holds.
      for (const part of [1, 2, 3])
        yield* addItem({ projectId, threadId: created.threadId }, 'agent_message', { text: `${part} `.repeat(15_000) })
      const brief = yield* briefs.briefFor(
        {
          role: 'task',
          threadId: created.threadId,
          projectId,
          taskId: created.taskId,
          title: 'Review #12',
          description: '',
          request,
          worktree: '/nowhere/meridian',
          branch: 'althar/review-12',
          baseRef: 'main',
          baseCommit: null,
          defaultBranch: 'main',
          repositories: [],
          cwd: '/nowhere/meridian',
          review: {
            repository: ['meridian', 'api'],
            number: 12,
            url: 'https://github.test/meridian/api/pull/12',
            title: 'Add the cache',
            author: 'ana',
            member: true,
            fork: null,
            outside: false,
            head: 'abcdef0123456789abcdef0123456789abcdef01',
            base: 'main',
            baseCommit: '0123456789abcdef0123456789abcdef01234567',
            additions: 1,
            deletions: 0,
            changedFiles: 1,
            words: { noun: 'pull request', short: '#12', prefix: 'pull request ' },
          },
          trust: null,
        },
        { kind: 'start' },
      )
      const since = brief.indexOf('What was asked after the task started, oldest first.')
      assert.isAbove(since, brief.indexOf(request))
      assert.include(brief.slice(since), '- The person: Only the migration matters: review that, and leave the rest.')
      // The replay left it out; the section kept it.
      assert.isAbove(brief.indexOf('The thread so far, oldest first (the'), since)
      assert.strictEqual(brief.split('Only the migration matters').length, 2)
    }).pipe(Effect.provide(runtime())),
  )
})
