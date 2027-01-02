import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js'
import { StreamableHTTPServerTransport } from '@modelcontextprotocol/sdk/server/streamableHttp.js'
import { Effect, Fiber, Stream } from 'effect'

import type { AgentConnection } from '../../src/connection/agentConnection'
import { fakeAgent, fileScript, type Script, script } from '../../src/testing'
import { agents } from '../../src/registry/registry'
import { text, withConnection } from '../contract'

/** A server of one tool that is no role's own, so the session it is given to is a helper's (`roleOf`). */
const tools = Effect.acquireRelease(
  Effect.promise(async () => {
    const http = createServer((request, response) => {
      const server = new McpServer({ name: 'tools', version: '1.0.0' })
      server.registerTool('look', {}, () => ({ content: [] }))
      const transport = new StreamableHTTPServerTransport({})
      void server.connect(transport as Parameters<typeof server.connect>[0]).then(() => transport.handleRequest(request, response))
    })
    await new Promise<void>((done) => http.listen(0, '127.0.0.1', done))
    return http
  }),
  (http) =>
    Effect.sync(() => {
      http.closeAllConnections()
      http.close()
    }),
)

const using = (turns: Script) => ({
  name: 'scripted agent',
  transport: () => ({ _tag: 'InProcess' as const, agent: fakeAgent({ script: turns }) }),
  cwd: '/tmp',
  modes: { ask: 'ask', readOnly: 'read-only' },
  permissions: agents.codex.permissions,
  model: { optionId: 'model', switchTo: 'large' },
  prompts: { short: '', long: '', command: '', question: '' },
  asks: 'form' as const,
})

const WORDS = 'It **can** be tried again: — “yes” 👍.\n\n| A | B |\n'

/** A session of the scripted agent's, a helper's by what it is offered. */
const helper = (connection: AgentConnection) =>
  Effect.gen(function* () {
    const { port } = (yield* tools).address() as AddressInfo
    return yield* connection.newSession({
      cwd: '/tmp',
      mode: 'ask',
      mcpServers: [{ type: 'http', name: 'althar', url: `http://127.0.0.1:${port}/mcp`, headers: {} }],
    })
  })

describe('an answer written as a model writes it', () => {
  it.live('comes a few letters at a time, and whole', () =>
    withConnection(using(script({ helper: [[{ writes: WORDS, every: 1 }]] })), (connection) =>
      Effect.gen(function* () {
        const session = yield* helper(connection)
        const events = yield* Stream.runCollect(session.prompt('Go on'))
        assert.strictEqual(text(events), WORDS)
        const last = events.at(-1)
        assert.strictEqual(last?._tag === 'TurnEnded' ? last.stopReason : undefined, 'end_turn')
      }),
    ),
  )

  it.live('ends where it is stopped', () =>
    withConnection(using(script({ helper: [[{ writes: WORDS.repeat(200), every: 5 }]] })), (connection) =>
      Effect.gen(function* () {
        const session = yield* helper(connection)
        const turn = yield* Effect.forkChild(Stream.runCollect(session.prompt('Go on')))
        yield* Effect.sleep('100 millis')
        yield* session.cancel
        const events = yield* Fiber.join(turn)
        const last = events.at(-1)
        assert.strictEqual(last?._tag === 'TurnEnded' ? last.stopReason : undefined, 'cancelled')
        assert.isBelow(text(events).length, WORDS.length * 200)
      }),
    ),
  )
})

describe('a script another process writes', () => {
  it('takes the turns its file gives as a prompt comes, once, whichever process its agent is', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-turns-'))
    try {
      const file = join(dir, 'turns.json')
      // Two agents, each reading the same file, as two processes do.
      const [one, other] = [fileScript(file), fileScript(file)]
      assert.isUndefined(await one.take('lead', ''))
      writeFileSync(file, JSON.stringify({ lead: [[{ say: 'One' }], [{ say: 'Two' }]] }))
      assert.deepStrictEqual(await one.take('lead', ''), [{ say: 'One' }])
      assert.isFalse(existsSync(file))
      writeFileSync(file, JSON.stringify({ lead: [[{ say: 'Three' }]], helper: [[{ say: 'Four' }]] }))
      // Read for whichever role is prompted first, each role's kept for it.
      assert.deepStrictEqual(await other.take('helper', ''), [{ say: 'Four' }])
      const taken = await Promise.all([one.take('lead', ''), other.take('lead', '')])
      assert.sameDeepMembers(taken, [[{ say: 'Two' }], [{ say: 'Three' }]])
      assert.isUndefined(await one.take('lead', ''))
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  })
})
