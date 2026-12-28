import { describe, expect, it } from '@effect/vitest'
import { Effect } from 'effect'
import { vi } from 'vitest'

import { ToolServer, type ToolRole } from '../../../src/agents/tools/toolServer'
import { computerOperations } from '../../../src/kit/bridges/computerBridge'
import type { Tool } from '../../../src/store/tools/toolDefinition'
import { catalogOf, inOneOrder } from '../../support/toolEntries'
import { inEachSession, NO_SESSION } from '../../support/toolSessions'
import { takesOf } from '../../support/toolTakes'

/*
 * Every tool Althar offers an agent, as data: what the Rust (apps/runtime/crates/tools) lists, reads and words them by. It is
 * tools.md's twin: that one is for a person to review, this one for a program to serve, and both come from the same
 * definitions. `bunx vitest run tests/agents/tools/toolCatalog.test.ts -u` writes it again.
 */

/** Where a description names the computer it is read on ("this Mac"), which each computer says for itself. */
const DEVICE = '{thisDevice}'
vi.mock('../../../src/store/words/device', async (original) => ({ ...(await original<object>()), thisDevice: () => DEVICE }))

describe('the tools agents are offered, as data', () => {
  it.live('are as tools.json has them, with what each kind of session is offered', () =>
    Effect.gen(function* () {
      const served = new Map<ToolRole, Array<Tool>>()
      let hears: Array<Tool> = []
      let first = true
      const sessions = yield* inEachSession((who, access) =>
        Effect.gen(function* () {
          const server = yield* ToolServer
          // A guard is given each tool its session may call, in order: added last, it hears those the others leave.
          if (first)
            yield* server.guard(['coordinator', 'lead', 'reviewer'], (tool, { sessionId }) =>
              Effect.sync(() => {
                if (sessionId === NO_SESSION) hears.push(tool)
                return null
              }),
            )
          first = false
          hears = []
          const { server: at, revoke } = yield* server.grant(access)
          if (at.type !== 'http') return yield* Effect.die('Althar’s tools are served over HTTP.')
          const body = { jsonrpc: '2.0', id: 1, method: 'tools/list', params: {} }
          yield* Effect.promise(() =>
            fetch(at.url, {
              method: 'POST',
              headers: { ...at.headers, 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
              body: JSON.stringify(body),
            }).then((answer) => answer.text()),
          )
          yield* revoke
          // The first session of each role is one nothing is refused to: what the role is served.
          if (!served.has(access.role)) served.set(access.role, hears)
          return { who, role: access.role, offered: hears }
        }),
      )
      const tools = inOneOrder([...served.values()])
      const written = catalogOf({
        tools,
        computer: Object.entries(computerOperations).map(([op, [schema, example]]) => ({ op, takes: takesOf(schema.ast), example })),
        sessions,
      })
      expect(() => JSON.parse(written) as unknown).not.toThrow()
      yield* Effect.promise(() => expect(written).toMatchFileSnapshot('../../../tools.json'))
    }),
  )
})
