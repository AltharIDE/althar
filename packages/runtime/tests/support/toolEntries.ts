import { Schema } from 'effect'

import { singleTypes } from '../../src/agents/tools/toolSchemas'
import type { ToolRole } from '../../src/agents/tools/toolServer'
import type { Tool } from '../../src/store/tools/toolDefinition'
import { takesOf } from './toolTakes'

/*
 * Tools written as data, as tools.json holds them for the Rust to serve (apps/runtime/crates/tools, `catalog`): Althar's own
 * (tests/agents/tools/toolCatalog.test.ts), and a few made up for the tests of the server.
 */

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

/** A tool as the catalog has it. */
export const entryOf = (tool: Tool, twice: boolean) => {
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
export const inOneOrder = (roles: ReadonlyArray<ReadonlyArray<Tool>>) => {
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

/** A catalog's text: one tool, one operation of the computer's and one session a line, so a change to one shows as that line. */
export const catalogOf = (catalog: {
  readonly tools: ReadonlyArray<Tool>
  readonly computer: ReadonlyArray<unknown>
  readonly sessions: ReadonlyArray<{ readonly who: string; readonly role: ToolRole; readonly offered: ReadonlyArray<Tool> }>
}) => {
  const { tools, computer, sessions } = catalog
  const entries = new Map(tools.map((tool) => [tool, entryOf(tool, tools.filter((one) => one.name === tool.name).length > 1)]))
  if (new Set([...entries.values()].map((entry) => entry.key)).size !== tools.length) throw new Error('Two tools have one key.')
  const lines = (all: ReadonlyArray<unknown>) => all.map((one) => `    ${JSON.stringify(one)}`).join(',\n')
  return [
    '{',
    '  "tools": [',
    lines([...entries.values()]),
    '  ],',
    '  "computer": [',
    lines(computer),
    '  ],',
    '  "sessions": [',
    lines(sessions.map(({ who, role, offered }) => ({ who, role, offered: offered.map((tool) => entries.get(tool)?.key) }))),
    '  ]',
    '}\n',
  ].join('\n')
}
