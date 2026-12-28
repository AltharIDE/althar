import { describe, expect, it } from '@effect/vitest'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'
import { Effect } from 'effect'

import { thisDevice } from '../../../src/store/words/device'
import { ToolServer, type ToolAccess } from '../../../src/agents/tools/toolServer'
import { inEachSession } from '../../support/toolSessions'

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
const asOnLinux = (description: string) => description.replaceAll(thisDevice(), thisDevice('linux'))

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

describe('the tools agents are offered', () => {
  it.live('are as tools.md has them, for the coordinator, a lead, a review’s lead, a reviewer, a helper and a chat with no project', () =>
    Effect.gen(function* () {
      const sessions = yield* inEachSession((who, access) => Effect.map(offered(access), (listed) => [who, listed] as const))
      yield* Effect.promise(() => expect(written(sessions)).toMatchFileSnapshot('../../../tools.md'))
    }),
  )
})
