import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { describe, expect, it } from '@effect/vitest'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { computerDescription } from '../../../src/coordinator/tools/computerTools'
import { thisDevice } from '../../../src/store/words/device'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Reviews } from '../../../src/workflow/reviews/reviews'
import * as Runtime from '../../../src/runtime'
import { ToolServer, type ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, HOST, hosted, runtime, until } from '../../support/support'

/*
 * Every tool Althar offers an agent, as the agent reads it: what each kind of session is offered, in order, and each tool's
 * name, description and input. It is the wire to the agents, as api.schema.json is the wire to the clients: a change here
 * changes what every agent reads. tools.md keeps it; `bunx vitest run tests/agents/tools/toolListing.test.ts -u` writes it again, and
 * its diff is the change to review.
 */

interface Listed {
  readonly name: string
  readonly description: string
  readonly inputSchema: unknown
}

/**
 * A description as a computer with Linux reads it: a few name the computer they run on (`thisDevice`), this Mac or this PC
 * elsewhere, and tools.md is the same on every computer that checks it.
 */
const asOnLinux = (description: string) =>
  description.replaceAll(computerDescription(process.platform), computerDescription('linux')).replaceAll(thisDevice(), thisDevice('linux'))

/** Each tool a session is offered, in the order it is offered them. */
const offered = (access: ToolAccess) =>
  Effect.gen(function* () {
    const granted = yield* (yield* ToolServer).grant(access)
    const server = granted.server
    if (server.type !== 'http') return []
    return yield* Effect.promise(async () => {
      const client = new Client({ name: 'test', version: '1.0.0' })
      const transport = new StreamableHTTPClientTransport(new URL(server.url), { requestInit: { headers: server.headers } })
      await client.connect(transport as Parameters<typeof client.connect>[0])
      try {
        return (await client.listTools()).tools.map((tool): Listed => ({
          name: tool.name,
          description: asOnLinux(tool.description ?? ''),
          inputSchema: tool.inputSchema,
        }))
      } finally {
        await client.close()
      }
    })
  })

/** The listing as tools.md keeps it: who is offered what, then each tool once, or once for each different way it is served. */
const written = (sessions: ReadonlyArray<readonly [string, ReadonlyArray<Listed>]>) => {
  const tools = new Map<string, Listed>()
  const keyOf = (tool: Listed) => {
    const same = [...tools].find(([, one]) => one.name === tool.name && JSON.stringify(one) === JSON.stringify(tool))
    if (same !== undefined) return same[0]
    const ways = [...tools.values()].filter((one) => one.name === tool.name).length
    const key = ways === 0 ? tool.name : `${tool.name} (${ways + 1})`
    tools.set(key, tool)
    return key
  }
  const offers = sessions.map(([who, listed]) => `## ${who}\n\n${listed.map((tool) => `- ${keyOf(tool)}`).join('\n')}\n`)
  const each = [...tools.entries()]
    .toSorted(([a], [b]) => a.localeCompare(b))
    .map(([key, tool]) => `### ${key}\n\n${tool.description}\n\n\`\`\`json\n${JSON.stringify(tool.inputSchema, null, 2)}\n\`\`\`\n`)
  return [
    '# Althar’s tools, as agents are offered them\n',
    'Written by `tests/agents/tools/toolListing.test.ts`; `bunx vitest run tests/agents/tools/toolListing.test.ts -u` writes it again. What changes here changes what every agent reads.\n',
    ...offers,
    '## Each tool\n',
    ...each,
  ].join('\n')
}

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

describe('the tools agents are offered', () => {
  it.live('are as tools.md has them, for the coordinator, a lead, a review’s lead, a reviewer, a helper and a chat with no project', () => {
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
      const coordinator: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, sessionId: 'none', taskId: null }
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
      const sessions: Array<readonly [string, ReadonlyArray<Listed>]> = []
      for (const [who, access] of [
        ['The coordinator', coordinator],
        ['A task’s lead', lead],
        ['A lead reviewing a pull request from outside the team', reviewLead],
        ['A reviewer', reviewer],
      ] as const)
        sessions.push([who, yield* offered(access)])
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
      sessions.push(['A lead’s helper', yield* offered({ ...lead, threadId: 'helper-thread' })])
      // A chat with no project, in this computer's place for them: only Althar's tools about no project.
      const [place] = yield* sql<{ id: string }>`SELECT id FROM projects WHERE kind = 'computer'`
      const chat = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: place?.id ?? '',
        title: 'Hi',
        plain: true,
        shelf: 'scratch',
      })
      sessions.push([
        'A chat with no project, on the person’s own computer',
        yield* offered({ ...lead, projectId: place?.id ?? '', threadId: chat.threadId, taskId: chat.taskId }),
      ])
      yield* Effect.promise(() => expect(written(sessions)).toMatchFileSnapshot('../../../tools.md'))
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
  })
})
