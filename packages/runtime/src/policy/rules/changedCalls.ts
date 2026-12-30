import type { PermissionRequest } from '@althar/provider-adapters'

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
  const said = request.changed === true ? (request.saidAs ?? []) : []
  if (said.length < 2) return undefined
  const ordered = [...said.filter((one) => one.call !== undefined), ...said.filter((one) => one.call === undefined)]
  const more = ordered.length > SHOWN ? `, and ${ordered.length - SHOWN} more` : ''
  const names = ordered.slice(0, SHOWN).map((one) => shown(one.words))
  return `The agent named this call in more than one way, so Althar can't tell what it does: ${names.join(', ')}${more}.`
}

/** The call as each thing it was said to be, for the rules to read: a server's tool with the input it has, or a command. */
export const readAsSaid = (request: PermissionRequest): ReadonlyArray<PermissionRequest> => {
  if (request.changed !== true) return []
  const { mcp: _, ...bare } = request
  return (request.saidAs ?? []).map(({ words, call }) =>
    call === undefined ? { ...bare, kind: 'execute', title: words, rawInput: { command: words } } : { ...bare, mcp: call },
  )
}
