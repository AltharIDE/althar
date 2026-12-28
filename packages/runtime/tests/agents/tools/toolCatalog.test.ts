import { describe, expect, it } from '@effect/vitest'
import { Effect, Schema } from 'effect'
import { vi } from 'vitest'

import { singleTypes } from '../../../src/agents/tools/toolSchemas'
import { ToolServer, type ToolRole } from '../../../src/agents/tools/toolServer'
import { computerOperations } from '../../../src/kit/bridges/computerBridge'
import type { Tool } from '../../../src/store/tools/toolDefinition'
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

/** What an agent is told of an input that isn't read, with `{why}` where the reader's words go. */
const unreadableOf = (tool: Tool) => {
  const { decode, unreadable } = tool.worded
  if (decode === undefined || !Schema.isSchema(decode)) return undefined
  return unreadable?.('{why}') ?? "Althar couldn't read that: {why}"
}

/**
 * How a failure that isn't a refusal is worded, found by asking: with what didn't happen (`did`), the same words whatever it
 * was (`always`), the error's own message (`own`, and `always` where it has none), or the runtime's words after others
 * (`after`) unless they say themselves that nothing was done.
 */
const failedOf = (tool: Tool) => {
  const { failed } = tool.worded
  if (failed === undefined || typeof failed === 'string') return failed === undefined ? undefined : { did: failed }
  const [named, other, nothing] = [failed(new Error('It broke')), failed(new Error('It fell')), failed({})]
  if (named === other && other === nothing) return { always: nothing }
  if (named === 'It broke' && other === 'It fell') return { own: true, always: nothing }
  const after = /^(.*)Althar could not do that: It broke/.exec(named)?.[1]
  // Where the runtime's words start so, they are said alone; the rest, a refusal's words for a code, come after.
  if (after === '') return { after: 'Nothing was done: ' }
  throw new Error(`${tool.name} words its failures in a way not written here: ${named}`)
}

const flags = ['inReview', 'inHelper', 'inChat', 'privateInput', 'cancelWithRequest'] as const

const entryOf = (tool: Tool, twice: boolean) => {
  const { decode } = tool.worded
  return {
    // What tells two tools of one name apart, each its role's own.
    key: twice ? `${tool.name} (${tool.roles[0]})` : tool.name,
    name: tool.name,
    roles: tool.roles,
    ...Object.fromEntries(flags.filter((flag) => tool[flag] === true).map((flag) => [flag, true])),
    ...(tool.kind === 'asked-for' ? { askedFor: true } : {}),
    // Nothing, by a reading of its own, or as said here.
    takes: decode === undefined ? 'nothing' : Schema.isSchema(decode) ? takesOf(decode.ast) : 'its own',
    unreadable: unreadableOf(tool),
    failed: failedOf(tool),
    description: tool.description,
    inputSchema: singleTypes(tool.input),
  }
}

/** The tools of every role in one order that holds each role's own: the order they are served in. */
const inOneOrder = (roles: ReadonlyArray<ReadonlyArray<Tool>>) => {
  const left = roles.map((tools) => [...tools])
  const all: Array<Tool> = []
  while (left.some((tools) => tools.length > 0)) {
    const next = left.map(([first]) => first).find((one) => one !== undefined && left.every((tools) => tools.indexOf(one) <= 0))
    if (next === undefined) throw new Error('Two roles are served the same tools in different orders.')
    all.push(next)
    for (const tools of left) if (tools[0] === next) tools.shift()
  }
  return all
}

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
      const twice = (tool: Tool) => tools.filter((one) => one.name === tool.name).length > 1
      const entries = new Map(tools.map((tool) => [tool, entryOf(tool, twice(tool))]))
      expect(new Set([...entries.values()].map((entry) => entry.key)).size).toBe(tools.length)
      const lines = (all: ReadonlyArray<unknown>) => all.map((one) => `    ${JSON.stringify(one)}`).join(',\n')
      const written = [
        '{',
        '  "tools": [',
        lines([...entries.values()]),
        '  ],',
        '  "computer": [',
        lines(Object.entries(computerOperations).map(([op, [schema, example]]) => ({ op, takes: takesOf(schema.ast), example }))),
        '  ],',
        '  "sessions": [',
        lines(sessions.map(({ who, role, offered }) => ({ who, role, offered: offered.map((tool) => entries.get(tool)?.key) }))),
        '  ]',
        '}\n',
      ].join('\n')
      expect(() => JSON.parse(written) as unknown).not.toThrow()
      yield* Effect.promise(() => expect(written).toMatchFileSnapshot('../../../tools.json'))
    }),
  )
})
