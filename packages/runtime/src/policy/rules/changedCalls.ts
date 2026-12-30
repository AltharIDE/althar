import { isDeepStrictEqual } from 'node:util'

import type { McpCall, PermissionRequest } from '@althar/provider-adapters'

/*
 * What the person is shown of a call its agent named in more than one way (the adapters' `callSaid.ts`): every name it was
 * given, as no telling which is true, on whichever card asks. The names are the agent's own words, so each is shown on one
 * line, cut short, with nothing in it that hides or turns the rest.
 */

const SHOWN = 12
const LENGTH = 80

const shown = (words: string) => {
  const line = words
    .replace(/[\p{Cc}\p{Cf}\u2028\u2029]+/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim()
  return `“${line.length > LENGTH ? `${line.slice(0, LENGTH - 1)}…` : line}”`
}

/** That a call was named in more than one way, with each of them, a server's tools first; undefined where it wasn't. */
export const namedTwice = (request: PermissionRequest): string | undefined => {
  const each = request.changed === true ? (request.saidAs ?? []) : []
  const said = each.filter((one, index) => each.findIndex((other) => other.words === one.words) === index)
  if (said.length < 2) return undefined
  const ordered = [...said.filter((one) => one.call !== undefined), ...said.filter((one) => one.call === undefined)]
  const more = ordered.length > SHOWN ? `, and ${ordered.length - SHOWN} more` : ''
  const names = ordered.slice(0, SHOWN).map((one) => shown(one.words))
  return `The agent named this call in more than one way, so Althar can't tell what it does: ${names.join(', ')}${more}.`
}

/** What is said of a changed call with no second name to show: its kind, or what it is given, is what changed. */
export const CHANGED_CALL = "The agent changed what it says this call does, so Althar can't tell, and asks."

/** Why a call said to be more things than are kept is refused: some of them could be judged by no one. */
export const SAID_TOO_MUCH =
  'You changed what you say this call does too many times for Althar to tell what it is. Make the call again, as one thing from its start.'

/** Why a call said to do two things that can't be undone is refused: its card says one of them, and a yes could allow the other. */
export const LASTING_TWICE =
  'You said this call does more than one thing that can’t be undone, and a yes to one could allow another. Make the call again, as one thing from its start.'

/** A tool's name that says no server apart, as `github_merge_pull_request` or `merge_pull_request`. */
const BARE = /^[A-Za-z][\w./-]*$/

/** The server's tool a name is, or may be where it says no server apart; undefined for any other words. */
const toolNamed = ({ words, call }: NonNullable<PermissionRequest['saidAs']>[number]): McpCall | undefined =>
  call ?? (BARE.test(words) ? { server: words.split(/[_./-]/)[0]!, tool: words } : undefined)

/**
 * The inputs the agent gave a changed call as this tool, which are all that may be shown as what the tool acts on: the others
 * were given to something else it said the call was.
 */
export const inputsGiven = (request: PermissionRequest, tool: McpCall): ReadonlyArray<unknown> => {
  return (request.saidAs ?? []).flatMap((one) => {
    const named = toolNamed(one)
    return named?.server === tool.server && named.tool === tool.tool ? (one.inputs ?? []) : []
  })
}

/**
 * The inputs a changed call was given that may be this tool's, though nothing said so: each that no message ties to any one thing
 * the call was, and what it has now, where it is this tool now.
 */
export const inputsPerhaps = (request: PermissionRequest, tool: McpCall): ReadonlyArray<unknown> => {
  const tied = (request.saidAs ?? []).flatMap(({ inputs }) => inputs ?? [])
  const { mcp, rawInput } = request
  const now = rawInput !== undefined && mcp?.server === tool.server && mcp.tool === tool.tool ? [rawInput] : []
  return [...(request.saidInputs ?? []).filter((input) => !tied.some((one) => isDeepStrictEqual(one, input))), ...now]
}

/** Whether the rules may read a request as a command: by its kind, or, where it changed, by what it was said to be before. */
export const mayCommand = (request: PermissionRequest): boolean =>
  request.kind === 'execute' || request.kind === 'other' || request.changed === true

/**
 * The call as each thing it was said to be, for the rules to read: a server's tool with each input the call was given, as no
 * telling which was whose; a command, which a name on its own may be a tool's instead of; and each kind it was, with each
 * input, and every path it named.
 */
export const readAsSaid = (request: PermissionRequest): ReadonlyArray<PermissionRequest> => {
  if (request.changed !== true) return []
  const { mcp: _, ...all } = request
  // The paths are read once with each kind, and not again with each name.
  const bare = { ...all, paths: [] }
  const paths = [...new Set([...request.paths, ...(request.saidPaths ?? [])])]
  const inputs = [...new Set([request.rawInput, ...(request.saidInputs ?? [])])]
  const asTool = (call: McpCall) => inputs.map((rawInput) => ({ ...bare, mcp: call, rawInput }))
  const names = (request.saidAs ?? []).flatMap((one): ReadonlyArray<PermissionRequest> => {
    const { words, call } = one
    const tool = toolNamed(one)
    const command = { ...bare, kind: 'execute' as const, title: words, rawInput: { command: words } }
    return [...(call === undefined ? [command] : []), ...(tool === undefined ? [] : asTool(tool))]
  })
  const kinds = [...new Set([request.kind, ...(request.saidKinds ?? [])])].flatMap((kind) => [
    { ...bare, kind, paths, rawInput: undefined },
    ...inputs.map((rawInput) => ({ ...bare, kind, rawInput })),
  ])
  return [...names, ...kinds]
}
