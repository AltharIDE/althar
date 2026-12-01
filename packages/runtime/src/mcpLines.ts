import { isReference, type ServerSpec } from '@althar/provider-adapters'

import { redact } from './diagnostics'

/*
 * A server as Settings shows it in each of the person's agents' own files (its
 * keeper's `lines`: Claude Code's JSON, Codex's TOML table, OpenCode's JSON),
 * drawn in the shape that agent writes, which is also what sync would write
 * there. A value of its environment or headers that isn't a reference to a
 * variable is masked first (`mask`), and so is a secret in what it runs or
 * calls: a value given to a flag that names one, what looks like a
 * credential, and a URL's user and password and its query's secrets. So a
 * token written out in a file never shows, in this computer's window or on
 * a socket's.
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

/** A flag that names a secret: `--api-key`, `--token`, `--client-secret`, `--password`. */
const SECRET_FLAG = /^--?[\w-]*(?:api[_-]?key|access[_-]?key|token|secret|passw(?:or)?d|credential)[\w-]*$/i

/** What `redact` takes out of a value, masked as the rest is. */
const masking = (value: string) => redact(value).replace(/\[REDACTED(?: PRIVATE KEY)?\]/g, MASK)

/** Its arguments, each value a flag that names a secret is given masked, and what looks like a credential anywhere. */
const maskArgs = (args: ReadonlyArray<string>) =>
  args.map((arg, at) => {
    if (isReference(arg)) return arg
    const given = /^(--?[\w-]+)=(.*)$/s.exec(arg)
    if (given !== null && SECRET_FLAG.test(given[1]!)) return isReference(given[2]!) ? arg : `${given[1]}=${MASK}`
    const flag = args[at - 1]
    if (flag !== undefined && SECRET_FLAG.test(flag) && !arg.startsWith('-')) return MASK
    return masking(arg)
  })

/** A query's value as it reads, or as written where it doesn't decode. */
const decoded = (value: string) => {
  try {
    return decodeURIComponent(value)
  } catch {
    return value
  }
}

/**
 * An address with its user and password masked, and its query's secrets: a value whose name says it is one, and what looks
 * like a credential, as `redact` reads it. A value that names a variable stays.
 */
const maskUrl = (url: string) => {
  const at = url.search(/[?#]/)
  const base = at < 0 ? url : url.slice(0, at)
  const rest = at < 0 ? '' : url.slice(at)
  return (
    masking(base.replace(/^([a-z][\w+.-]*:\/\/)[^/?#@\s]+@/i, `$1${MASK}@`)) +
    rest.replace(/([?&])([^=&#\s]+)=([^&#\s]*)/g, (pair, before: string, name: string, value: string) =>
      isReference(decoded(value))
        ? pair
        : SECRET_FLAG.test(`--${name}`) || /^(?:key|sig|signature)$/i.test(name)
          ? `${before}${name}=${MASK}`
          : `${before}${name}=${masking(value)}`,
    )
  )
}

/**
 * A server with the values of its environment and headers masked, where they aren't references, and the secrets in
 * its arguments and its address.
 */
export const mask = (spec: ServerSpec): ServerSpec => {
  const env = maskAll(spec.env)
  const headers = maskAll(spec.headers)
  return {
    ...spec,
    ...(env === undefined ? {} : { env }),
    ...(headers === undefined ? {} : { headers }),
    ...(spec.args === undefined ? {} : { args: maskArgs(spec.args) }),
    ...(spec.url === undefined ? {} : { url: maskUrl(spec.url) }),
  }
}
