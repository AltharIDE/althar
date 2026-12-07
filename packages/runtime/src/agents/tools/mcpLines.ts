import { isReference, type ServerSpec } from '@althar/provider-adapters'

import { redact } from '../../store/artifacts/diagnostics'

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

/**
 * A name that says its value is a secret, a flag's or a query's: one with `api-key`, `access-key`, `token`, `secret`,
 * `password` or `credential` in it (`--client-secret`, `apiKey`, `access_token`), or a part between dashes, underscores or
 * dots that is `key`, `pat`, `auth`, `pwd` or `sig` (`--key`, `--pat`, `--auth`, `x-auth-key`), not `--path` or `--author`.
 */
const SECRET_NAME =
  /api[-_]?key|access[-_]?key|token|secret|passw(?:or)?d|credential|(?:^|[-_.])(?:key|pat|auth|pwd|sig|signature)(?:$|[-_.])/i
const namesSecret = (name: string) => SECRET_NAME.test(name.replace(/^-+/, ''))

/** What `redact` takes out of a value, masked as the rest is. */
const masking = (value: string) => redact(value).replace(/\[REDACTED(?: PRIVATE KEY)?\]/g, MASK)

/** A query's value as it reads, or as written where it doesn't decode. */
const decoded = (value: string) => {
  try {
    return decodeURIComponent(value)
  } catch {
    return value
  }
}

/**
 * Text with the user and password masked of any address in it, `https://` or a database's (`postgresql://admin:pw@db`),
 * but a password that names a variable; its query's secrets, by their names; and what looks like a credential, as
 * `redact` reads it. A value that names a variable stays.
 */
const maskText = (text: string) => {
  const at = text.search(/[?#]/)
  const base = at < 0 ? text : text.slice(0, at)
  const rest = at < 0 ? '' : text.slice(at)
  const users = base.replace(/([a-z][\w+.-]*:\/\/)([^\s/?#@]+)@/gi, (_, scheme: string, user: string) => {
    const colon = user.indexOf(':')
    return colon >= 0 && isReference(decoded(user.slice(colon + 1))) ? `${scheme}${user}@` : `${scheme}${MASK}@`
  })
  return (
    masking(users) +
    rest.replace(/([?&])([^=&#\s]+)=([^&#\s]*)/g, (pair, before: string, name: string, value: string) =>
      isReference(decoded(value)) ? pair : namesSecret(name) ? `${before}${name}=${MASK}` : `${before}${name}=${masking(value)}`,
    )
  )
}

/** Its arguments: a value given to a flag that names a secret, as `--flag value` or `--flag=value`, masked, and secrets in the rest. */
const maskArgs = (args: ReadonlyArray<string>) =>
  args.map((arg, at) => {
    if (isReference(arg)) return arg
    const given = /^(--?[\w.-]+)=(.*)$/s.exec(arg)
    if (given !== null && namesSecret(given[1]!)) return isReference(given[2]!) ? arg : `${given[1]}=${MASK}`
    const flag = args[at - 1]
    if (flag !== undefined && /^--?[\w.-]+$/.test(flag) && namesSecret(flag) && !arg.startsWith('-')) return MASK
    return maskText(arg)
  })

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
    ...(spec.url === undefined ? {} : { url: maskText(spec.url) }),
  }
}
