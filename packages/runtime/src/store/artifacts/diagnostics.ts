/*
 * What a failed command printed, kept short on its item with its status
 * (docs/architecture/07), so an agent that takes the task over after a
 * restart or a switch reads in its brief what failed, not only that it did.
 * It is what the tool reported, not why it failed. The whole output is the
 * item's artifact; this is a bounded excerpt, with what looks like a
 * credential taken out first.
 */

export interface Diagnostic {
  readonly text: string
  /** Its middle was left out, to keep it within DIAGNOSTIC_KEPT. */
  readonly truncated: boolean
  /** Something that looked like a credential was taken out. */
  readonly redacted: boolean
}

/** How much of what a failed command printed is kept: its start and its end, where the failure usually is. */
export const DIAGNOSTIC_KEPT = 4_000
const HEAD = 1_000
const LEFT_OUT = '\n[…]\n'

const recordIn = (value: unknown): Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Readonly<Record<string, unknown>>) : {}

/** The output fields of what came back, by name: never a whole object, which may hold a file's contents. */
export const printedFields = (rawOutput: unknown): ReadonlyArray<string> => {
  if (typeof rawOutput === 'string') return [rawOutput]
  const fields = recordIn(rawOutput)
  return ['stdout', 'stderr', 'output', 'error', 'message'].flatMap((key) => {
    const value = fields[key]
    return typeof value === 'string' ? [value] : []
  })
}

const exitFields = (rawOutput: unknown): number | null => {
  const fields = recordIn(rawOutput)
  const exit = fields.exitCode ?? fields.exit_code
  return typeof exit === 'number' ? exit : null
}

/**
 * A command that reads files or the environment: what it prints is what it
 * read, not a failure's output. At the start of a command, or after `;`,
 * `&&`, `||` or `xargs`; one a pipe feeds reads what came before it, as
 * `bun test | tail -50` does, and is kept. `env` reads the environment only
 * on its own: `env CI=1 bun test` runs a command.
 */
const READS =
  /(?:^|[;&(`]|\|\||\bxargs)\s*(?:sudo\s+)?(?:(?:cat|head|tail|less|more|sed|awk|grep|rg|base64|xxd|od|strings|printenv)(?:\s|$)|env\s*(?:$|[|;&>]))|\.env\b|PRIVATE KEY/i

/**
 * A name and its value, `API_KEY=…` or `"token": "…"`: the name read whole
 * from where it starts, once (`(?=(…))\1` takes no part of it back), so a long
 * run of letters costs its length, not its square.
 */
const NAMED = /(?<![\w.-])(?=([\w.-]+))\1(\s*["']?\s*[:=]\s*)(?:"[^"\n]*"|'[^'\n]*'|[^\s,;]+)/g
const SECRET_NAME = /api[_-]?key|token|secret|passw(?:or)?d|credential|^authorization$/i

/** A credential in a URL's query, as Google's carry a key (`?key=AIza…`): read before `NAMED`, which takes a whole URL as one value. */
const QUERY_SECRET = /([?&](?:key|api[_-]?key|access[_-]?token|token|secret|sig|signature)=)([^&\s#"']+)/gi

/**
 * What looks like a credential, taken out: from a failed command's output, and
 * from the line of an agent's own an error shows (store/words/words.ts). Best-effort: a
 * credential it doesn't recognise stays.
 */
export const redact = (text: string) =>
  redactCredentials(text).replace(NAMED, (pair, name: string, between: string) =>
    SECRET_NAME.test(name) ? `${name}${between}[REDACTED]` : pair,
  )

/**
 * Only what has a credential's own shape, taken out: a private key, `Bearer …`, a provider's token, a URL's key or user
 * and password. For words Althar wrote itself, which name files and lines (`passwd:1`) as `redact`'s `name: value` would
 * misread, and which carry a credential only where they quote a service or a name the agent gave (store/tools/toolRefusal.ts).
 */
export const redactCredentials = (text: string) => withoutShaped(text, () => true)

/**
 * The same of words people read as they were written, as a pull request's title and description: `basic checks`, `?token=…`
 * and a class named `sk-loading` stay. Only what follows them that is long and has a digit, as a credential is, is taken out;
 * after `basic` and `bearer`, words that may come before any others, only one a header holds, or that names no file.
 */
export const redactInProse = (text: string) => withoutShaped(text, isSecret, bears)

const isSecret = (value: string) => value.length >= 16 && /\d/.test(value)

/** What reads as a word, a sentence's last too: small letters, by themselves or joined (`your-token`), all capitals, or a capital first. */
const WORD = /^(?:[a-z]+(?:-[a-z]+)*|[A-Z]+|[A-Z][a-z]+)\.?$/

/** Whether what follows `Basic` or `Bearer` is a credential, by what stands before them (`HEADED`) and what it looks like. */
const bears = (value: string, before: string) => {
  // By a header's name, all but a short word, as `Authorization: Bearer token` says how it is sent.
  if (/[:=]/.test(before)) return value.length >= 16 || !WORD.test(value)
  return isSecret(value) && (before !== '' || !namesFile(value))
}

/** What shows a value names a file: a folder before it, or what its kind of file ends in. A dash or a dot alone joins what is made at random. */
const FILED =
  /[\w-]\/[\w.-]|\.(?:[cm]?[jt]sx?|json|ya?ml|toml|mdx?|txt|html?|s?css|vue|svelte|py|rb|rs|go|java|kts?|swift|mm?|[ch](?:pp|c|h)?|cs|php|sh|sql|xml|proto|graphql|csv|lock|env)\.?$/i

/**
 * Whether a value reads as a file's path or name (`tests/e2e/login.spec.ts`): as one does, and mostly letters, in parts, which
 * go on as they began. What is encoded or made at random goes from small letters to capitals and digits all along.
 */
const namesFile = (value: string) => {
  const parts = value.split(/[/._-]/).filter((part) => part !== '')
  const letters = value.replace(/[^A-Za-z]/g, '').length
  const turns = value.match(/[a-z](?=[A-Z0-9])|[A-Z](?=\d)|\d(?=[A-Za-z])/g)?.length ?? 0
  return FILED.test(value) && !/[+=]/.test(value) && parts.length > 1 && letters * 2 > value.length && turns * 4 < value.length
}

/** What a header's value starts after: the header's name, or a quote. */
const HEADED = /((?:authorization|[-_](?:auth|token))\\?["'`]?\s*[:=]\s*\\?["'`]?|["'`])?\b(Bearer|Basic)\s+([A-Za-z0-9+/_.=-]+)/gi

/** `text` without what has a credential's shape; where that alone doesn't say so, only a value `isOne` takes for one. */
const withoutShaped = (text: string, isOne: (value: string) => boolean, isBorne: (value: string, before: string) => boolean = isOne) =>
  text
    .replace(/-----BEGIN [^-]*PRIVATE KEY-----[\s\S]*?(?:-----END [^-]*PRIVATE KEY-----|$)/g, '[REDACTED PRIVATE KEY]')
    .replace(HEADED, (all, before: string | undefined, how: string, value: string) =>
      isBorne(value, before ?? '') ? `${before ?? ''}${how} [REDACTED]` : all,
    )
    .replace(/\bsk-[A-Za-z0-9_-]{8,}/g, (key) => (isOne(key) ? '[REDACTED]' : key))
    .replace(/\b(?:gh[pousr]_[A-Za-z0-9_]{12,}|github_pat_[A-Za-z0-9_]{20,}|AKIA[A-Z0-9]{16}\b|AIza[0-9A-Za-z_-]{35})/g, '[REDACTED]')
    .replace(QUERY_SECRET, (all, name: string, value: string) => (isOne(value) ? `${name}[REDACTED]` : all))
    .replace(/(https?:\/\/)[^\s/:]+:[^\s/]+@/gi, '$1[REDACTED]@')

/** How much of a long output is read for credentials: far more than is kept, from its start and its end. */
const READ_HEAD = 16 * 1024
const READ_TAIL = 48 * 1024

/**
 * A failed command's diagnostic: what it printed (or, where the agent sent
 * none of it as output, the output fields of what came back), what the tool
 * said of the failure, and its exit code. None for a command that reads
 * files, or one that said nothing.
 */
export const diagnosticOf = (failed: {
  readonly command: string | undefined
  /** What it printed, as the terminal or the tool's own words gave it. */
  readonly printed: string
  /** What the tool said of how it failed, beside its output. */
  readonly error: string | null
  readonly exit: number | null
  readonly rawOutput: unknown
}): Diagnostic | undefined => {
  if (failed.command !== undefined && READS.test(failed.command)) return undefined
  const said = [...(failed.printed === '' ? printedFields(failed.rawOutput) : [failed.printed]), failed.error ?? '']
    // Terminal styling isn't text.
    // eslint-disable-next-line no-control-regex
    .map((part) => part.replace(/\u001b\[[0-9;?]*[A-Za-z]/g, '').trim())
    .filter((part) => part !== '')
  // What one part says again of another is said once.
  const parts = said.filter((part, at) => !said.some((other, by) => by !== at && other.includes(part) && (other !== part || by < at)))
  const exit = failed.exit ?? exitFields(failed.rawOutput)
  const whole = [...parts, ...(exit === null ? [] : [`exit code: ${exit}`])].join('\n')
  if (whole === '') return undefined
  // Credentials are taken out before it is cut to size, so none is left half there at a cut.
  const read = whole.length > READ_HEAD + READ_TAIL ? `${whole.slice(0, READ_HEAD)}${LEFT_OUT}${whole.slice(-READ_TAIL)}` : whole
  const text = redact(read)
  const truncated = read !== whole || text.length > DIAGNOSTIC_KEPT
  return {
    text: text.length > DIAGNOSTIC_KEPT ? `${text.slice(0, HEAD)}${LEFT_OUT}${text.slice(-(DIAGNOSTIC_KEPT - HEAD))}` : text,
    truncated,
    redacted: text !== read,
  }
}

/** A diagnostic as an item keeps it, or null where it keeps none. */
export const diagnosticIn = (value: unknown): Diagnostic | null => {
  const kept = recordIn(value)
  return typeof kept.text === 'string' && kept.text !== ''
    ? { text: kept.text, truncated: kept.truncated === true, redacted: kept.redacted === true }
    : null
}
