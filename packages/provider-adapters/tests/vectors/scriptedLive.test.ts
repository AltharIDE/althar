import { mkdtempSync, rmSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Server } from '@modelcontextprotocol/sdk/server/index.js'
import { StreamableHTTPServerTransport } from '@modelcontextprotocol/sdk/server/streamableHttp.js'
import { CallToolRequestSchema, ListToolsRequestSchema } from '@modelcontextprotocol/sdk/types.js'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { fakeAgentMain } from '../../src/testing'
import { played, type Script, script } from '../../src/testing/script'
import { FAKE_SCRIPT, scriptSocket, serveScript } from '../../src/testing/socketScript'
import { type HeardCase, heardOf } from './heardCases'
import { heardByRust, plain, program } from './rustClient'

/*
 * The two clients with an agent that plays a script a test serves over a socket (socketScript.ts), as every test of the
 * runtime's has it: a lead, by the tools it is offered, that speaks, uses a tool, asks for leave, calls Althar's, stops
 * and fails. One that crashes is among heardCases.ts': a script's `gone` closes the fake's connection and leaves its process.
 */

/** Althar's tools as a lead is offered them: one, which says it took what it was given. */
const tools = Effect.acquireRelease(
  Effect.callback<{ readonly url: string; readonly close: () => void }>((resume) => {
    const http = createServer((request, response) => {
      const server = new Server({ name: 'althar', version: '1' }, { capabilities: { tools: {} } })
      server.setRequestHandler(ListToolsRequestSchema, () => ({
        tools: [{ name: 'finish_step', description: 'Finishes a step.', inputSchema: { type: 'object', properties: {} } }],
      }))
      server.setRequestHandler(CallToolRequestSchema, ({ params }) => ({
        content: [{ type: 'text', text: `Took ${JSON.stringify(params.arguments)}.` }],
      }))
      const channel = new StreamableHTTPServerTransport({})
      response.on('close', () => void server.close())
      void server.connect(channel as Parameters<typeof server.connect>[0]).then(() => channel.handleRequest(request, response))
    })
    http.listen(0, '127.0.0.1', () =>
      resume(
        Effect.succeed({
          url: `http://127.0.0.1:${(http.address() as AddressInfo).port}/mcp`,
          close: () => {
            http.close()
            http.closeAllConnections()
          },
        }),
      ),
    )
  }),
  ({ close }) => Effect.sync(close),
)

/** The turns of a lead, each prompted in its order. */
const LEAD: Script['lead'] = [
  [{ say: 'On it.' }, { uses: 'Read notes.md' }, { run: 'printf scripted' }, { say: 'Done.' }],
  [
    { call: 'finish_step', input: { summary: 'Notes added' } },
    { call: 'finish_step', input: { summary: 'Again' }, asks: 'codex' },
  ],
  [{ writes: 'A few letters at a time.', every: 1 }, { end: 'max_tokens' }],
  [{ say: 'Stopping.' }, { end: 'cancelled' }],
  [{ blank: true }],
  [{ fail: 'usage-limit' }],
  [{ fail: 'signed-out' }],
  [{ fail: 'service' }],
]

describe.skipIf(program === undefined)('the Rust client and the TypeScript one, with a scripted agent', () => {
  it.live('hear the same turns', () =>
    Effect.gen(function* () {
      const { url } = yield* tools
      const heard = (hears: (one: HeardCase) => Effect.Effect<unknown>) =>
        Effect.scoped(
          Effect.gen(function* () {
            const folder = yield* Effect.acquireRelease(
              Effect.sync(() => mkdtempSync(join(tmpdir(), 'althar-heard-'))),
              (dir) => Effect.sync(() => rmSync(dir, { recursive: true, force: true })),
            )
            const turns = script({ lead: LEAD })
            const path = scriptSocket(folder)
            yield* Effect.acquireRelease(
              Effect.promise(() => serveScript(turns, path)),
              (served) => Effect.promise(() => served.close()),
            )
            const said = yield* hears({
              name: 'a script',
              agent: {},
              started: { command: 'bun', args: [fakeAgentMain], env: { [FAKE_SCRIPT]: path } },
              session: { cwd: folder, mode: 'ask', mcpServers: [{ type: 'http', name: 'althar', url, headers: {} }] },
              decide: { decision: 'allow' },
              steps: LEAD.map((_, at) => ({ do: 'prompt', text: `Turn ${at}` })),
            })
            played(turns)
            return { said, given: turns.given, answered: turns.answered }
          }),
        )
      const typescript = yield* heard(heardOf)
      // The command it ran and its two calls of Althar's.
      assert.lengthOf(typescript.answered, 3)
      assert.strictEqual(plain(yield* heard(heardByRust)), plain(typescript))
    }),
  )
})
