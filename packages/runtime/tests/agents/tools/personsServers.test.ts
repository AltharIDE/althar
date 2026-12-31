import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { scenarios } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { setToolRoles } from '../../../src/agents/tools/agentTools'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { homeWith } from '../../support/agentHome'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { items, repository, runtime, sessionsAsked, task, turns, until } from '../../support/support'

/*
 * The person's own MCP servers, given to a lead's session beside Althar's
 * own (ADR-097), whichever of their agents' settings they were found in, and
 * not where the person took the role off them; and to no session that only
 * reads, whatever is ticked. The fake agent says how many servers its session
 * was given.
 */

/** A home of the test's own, each time it runs, with one server in Codex's settings. */
const agentConfigs = () => ({
  homeDir: homeWith({ codex: { mcp_servers: { context7: { command: 'npx', args: ['-y', '@upstash/context7-mcp'] } } } }),
  folder: mkdtempSync(join(tmpdir(), 'althar-agent-sync-')),
  env: {},
})

const servers = (role: 'given' | 'taken off') =>
  Effect.gen(function* () {
    if (role === 'taken off') yield* setToolRoles('server', 'context7', ['reviewer', 'coordinator'], null)
    const sessions = yield* Sessions
    const { task: created } = yield* task()
    yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
    yield* until(turns(created.threadId), (rows) => rows.length >= 1 && rows.every((row) => row.state !== 'running'))
    yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId: created.threadId, body: scenarios.settings }),
      threadId: created.threadId,
      body: scenarios.settings,
      disposition: 'after_current',
    })
    const said = yield* until(items(created.threadId), (rows) => rows.some((row) => String(row.content['text'] ?? '').includes('mcp=')))
    return /mcp=(\d+)/.exec(said.map((row) => String(row.content['text'] ?? '')).join(' '))?.[1]
  })

describe('the person’s MCP servers in a lead’s session', () => {
  it.live('are given beside Althar’s own', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* servers('given'), '2')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: agentConfigs() }))),
  )

  it.live('are not given where the person took leads off one', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* servers('taken off'), '1')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: agentConfigs() }))),
  )

  it.live('are given to no reviewer, though ticked for it', () =>
    Effect.gen(function* () {
      const before = sessionsAsked.length
      const projects = yield* Projects
      const plans = yield* Plans
      const { personId: actorId } = yield* Instance
      const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const { taskId } = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Add a retry',
        description: 'Add a retry. [lead:finish] [lead:edit] [review:pass]',
        draft: true,
      })
      yield* setToolRoles('server', 'context7', ['lead', 'reviewer'], null)
      const steps = [
        { key: 'implement' as const, agentId: 'claude-code', model: 'small', skipped: false },
        { key: 'review' as const, agentId: 'codex', model: 'small', skipped: false },
      ]
      const planId = yield* plans.propose({
        projectId: projectId as ProjectId,
        taskId,
        steps,
        reason: null,
        actorId,
        held: true,
        end: 'none',
      })
      yield* plans.start(planId, actorId)
      const asked = yield* until(
        // What an agent is asked for its models is a session too, with no server at all.
        Effect.sync(() => sessionsAsked.slice(before).filter(({ params }) => params.mcpServers.length > 0)),
        (all) => all.some(({ agentId }) => agentId === 'codex'),
      )
      const given = (agentId: string) => asked.find((one) => one.agentId === agentId)?.params.mcpServers.map(({ name }) => name)
      assert.deepStrictEqual(given('claude-code'), ['althar', 'context7'])
      assert.deepStrictEqual(given('codex'), ['althar'])
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: agentConfigs() }))),
  )
})
