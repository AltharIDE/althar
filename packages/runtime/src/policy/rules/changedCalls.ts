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

/** A tool's name that says no server apart, as `github_merge_pull_request` or `merge_pull_request`. */
const BARE = /^[A-Za-z][\w./-]*$/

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
  const names = (request.saidAs ?? []).flatMap(({ words, call }): ReadonlyArray<PermissionRequest> => {
    if (call !== undefined) return asTool(call)
    const command = { ...bare, kind: 'execute' as const, title: words, rawInput: { command: words } }
    return BARE.test(words) ? [command, ...asTool({ server: words.split(/[_./-]/)[0]!, tool: words })] : [command]
  })
  const kinds = [...new Set([request.kind, ...(request.saidKinds ?? [])])].flatMap((kind) => [
    { ...bare, kind, paths, rawInput: undefined },
    ...inputs.map((rawInput) => ({ ...bare, kind, rawInput })),
  ])
  return [...names, ...kinds]
}
