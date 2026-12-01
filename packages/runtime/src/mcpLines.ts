import { isReference, type ServerSpec } from '@althar/provider-adapters'

/*
 * A server as Settings shows it in each of the person's agents' own files (its
 * keeper's `lines`: Claude Code's JSON, Codex's TOML table, OpenCode's JSON),
 * drawn in the shape that agent writes, which is also what sync would write
 * there. A value of its environment or headers that isn't a reference to a
 * variable is masked first (`mask`), so a token written out in a file never shows.
 */

export const MASK = '••••'

/** A value that names a variable stays; one written out is masked, its `Bearer ` kept. */
const masked = (value: string) => {
  const bearer = /^(Bearer\s+)(.*)$/i.exec(value)
  if (bearer !== null) return isReference(bearer[2]!) ? value : `${bearer[1]}${MASK}`
  return isReference(value) ? value : MASK
}

const maskAll = (values: Readonly<Record<string, string>> | undefined) =>
  values === undefined ? undefined : Object.fromEntries(Object.entries(values).map(([key, value]) => [key, masked(value)]))

/** A server with the values of its environment and headers masked, where they aren't references. */
export const mask = (spec: ServerSpec): ServerSpec => {
  const env = maskAll(spec.env)
  const headers = maskAll(spec.headers)
  return { ...spec, ...(env === undefined ? {} : { env }), ...(headers === undefined ? {} : { headers }) }
}
