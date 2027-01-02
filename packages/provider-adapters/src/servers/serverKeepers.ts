import { join } from 'node:path'

import { parse as parseToml } from 'smol-toml'

import { codexServersIn, isReference, referenceOf, type ServerSpec, SYNCED_AGENTS, type SyncedAgent } from './agentServers'
import type { AgentId } from '../registry/registry'

/*
 * How each of the person's agents keeps its MCP servers and skills (ADR-097), as the runtime's sync, its detail and its
 * health check ask it (docs/plans/refactor.md, 3.3): its keeper. Claude Code and Codex add, take out and sign in a server
 * through their own commands; OpenCode has none, so its file is edited in place. Each writes a server its own way, shows
 * it in its file its own way, and says how its servers stand in its own words. The runtime asks the keeper, never the
 * agent's name.
 */

/** Why a server can't go to an agent in the way it is set up, whoever writes it: SSE, headers or a variable it doesn't take. */
export type ServerCant = 'sse' | 'headers' | 'reference'

/** What an agent says of one server: connected, needs the person to sign in, failed to start (with its reason), or nothing readable. */
export type HeardStatus = 'connected' | 'needs-auth' | 'failed' | 'unknown'

/** What one agent's list says of one server. */
export interface Heard {
  readonly status: HeardStatus
  /** The agent's own words for why, where it gave any: for a failed start. */
  readonly why?: string
  /**
   * Where the agent says how it signs in, apart from whether the server started: signed in (`yes`), or the server needs
   * no sign-in (`none`). Codex says so without starting a server; absent where the agent didn't say.
   */
  readonly signIn?: 'yes' | 'none'
}

/** How one of the person's agents keeps its servers, and the skills it reads. */
export interface ServerKeeper {
  /** Its name, as the person knows it. */
  readonly name: string
  /** Its own command, which lists its servers, and adds, takes out and signs one in where it keeps them itself. */
  readonly program: string
  /** The agent whose command that is, in the registry: where its sessions find it, its own command is run from. */
  readonly agent: AgentId
  /** Its file of servers, as the person names it where it is in its usual place. */
  readonly file: string
  /**
   * How a server is written: through its own command (`command`), what adds one, takes one out by its name and signs one
   * in; or into its file in place (`file`), as an entry under a key of its own, in a file made from `fresh` where there is none.
   */
  readonly keeps:
    | {
        readonly kind: 'command'
        readonly add: (spec: ServerSpec) => ReadonlyArray<string>
        readonly remove: (name: string) => ReadonlyArray<string>
        readonly login: (server: string) => ReadonlyArray<string>
        /**
         * A server's entry as its file has it, as JSON, to be put back as it was (`again`): undefined where it isn't there, or
         * says more than the command can write.
         */
        readonly entryIn: (text: string, name: string) => string | undefined
        readonly again: (name: string, entry: string) => ReadonlyArray<string>
      }
    | {
        readonly kind: 'file'
        readonly under: string
        readonly entry: (spec: ServerSpec) => Record<string, unknown>
        readonly fresh: string
      }
  /** Why a server can't go to it in the way it is set up, where it refuses some ways (Codex's). */
  readonly cant?: (spec: ServerSpec) => ServerCant | undefined
  /** What its own command leaves in its file of a server it is given, where that differs from the server (Codex's). */
  readonly writes?: (spec: ServerSpec) => ServerSpec
  /** A server's entry in its file, a line at a time, as Settings shows it beside the file's name. */
  readonly lines: (spec: ServerSpec) => ReadonlyArray<string>
  /**
   * How its servers stand, by what its command says: each ask in order, its arguments and how its answer reads; the next
   * only where the one before was refused in words `older` knows, as an older version's.
   */
  readonly list: {
    readonly asks: ReadonlyArray<{
      readonly args: ReadonlyArray<string>
      readonly read: (output: string) => ReadonlyMap<string, Heard> | undefined
    }>
    readonly older?: RegExp
  }
  /** Its folder of the person's skills. */
  readonly skills: {
    /** As the person names it. */
    readonly named: string
    /** Where it is on this computer. */
    readonly at: (homeDir: string, env: Readonly<Record<string, string | undefined>> | undefined) => string
    /** The other agents' folders it reads too (OpenCode reads Claude Code's and Codex's): it is never linked into for them. */
    readonly alsoReads: ReadonlyArray<SyncedAgent>
    /** Whether it takes a plugin's skills, as Claude Code its own plugins'. */
    readonly plugins: boolean
    /** Whether it reads a repository's own `.claude/skills`. */
    readonly repository: boolean
  }
}

/** The most of a reason kept, in characters. */
const WHY_LENGTH = 300

// oxlint-disable-next-line no-control-regex -- the escape sequences a terminal colours text with, taken out.
const ANSI = /\u001b\[[0-?]*[ -/]*[@-~]|\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)|\u001b[@-_]/g

const plain = (output: string) => output.replace(ANSI, '').replace(/\r/g, '')

/** A reason as kept: trimmed, on one line, at most 300 characters. */
const reason = (words: string): string | undefined => {
  const one = words.replace(/\s+/g, ' ').trim()
  if (one === '') return undefined
  return one.length > WHY_LENGTH ? `${one.slice(0, WHY_LENGTH - 1).trimEnd()}…` : one
}

/** What an agent said of a server, its reason kept as a reason is. */
export const heardOf = (status: HeardStatus, why?: string, signIn?: Heard['signIn']): Heard => {
  const words = why === undefined ? undefined : reason(why)
  return { status, ...(words === undefined ? {} : { why: words }), ...(signIn === undefined ? {} : { signIn }) }
}

/** A server's name as the person keeps it: a plugin's (`plugin:github:github`) by its own last part. */
const nameOf = (raw: string): { readonly name: string; readonly plugin: boolean } => {
  const name = raw.trim()
  if (!name.startsWith('plugin:')) return { name, plugin: false }
  const last = name.slice(name.lastIndexOf(':') + 1)
  return { name: last === '' ? name : last, plugin: true }
}

/** Keeps one server's line, where a plugin's of the same name gives way to the person's own. */
const keep = (found: Map<string, Heard>, plugins: Set<string>, raw: string, entry: Heard) => {
  const { name, plugin } = nameOf(raw)
  if (name === '') return undefined
  if (plugin && found.has(name) && !plugins.has(name)) return undefined
  if (plugin) plugins.add(name)
  else plugins.delete(name)
  found.set(name, entry)
  return name
}

/** What Claude Code's status words say, after the mark before them (✓, ✗, ⚠): undefined where they aren't a status. */
const claudeStatus = (text: string): Heard | undefined => {
  const words = text.replace(/^[^\p{L}]+/u, '')
  const [status = '', ...rest] = words.split(/\s+[—–]\s+/)
  const why = rest.join(' — ')
  if (/^connected\b/i.test(status)) return heardOf('connected')
  if (/^needs auth/i.test(status)) return heardOf('needs-auth')
  if (/^failed\b/i.test(status)) return heardOf('failed', why)
  if (/^(pending|disabled|connecting|checking)\b/i.test(status)) return heardOf('unknown')
  return undefined
}

/**
 * `claude mcp list`: after `Checking MCP server health…`, a line a server, `name: what it runs - ✓ Connected`, or
 * `- ✗ Failed to connect — why`. What it runs may have ` - ` in it, so the status is the last ` - ` its words follow.
 * Undefined where nothing in it reads as that list.
 */
export const parseClaudeList = (output: string): Map<string, Heard> | undefined => {
  const found = new Map<string, Heard>()
  const plugins = new Set<string>()
  let last: string | undefined
  let recognised = false
  for (const line of plain(output).split('\n')) {
    if (line.trim() === '') continue
    if (/^checking mcp server health/i.test(line.trim())) continue
    if (/^no mcp servers configured/i.test(line.trim())) {
      recognised = true
      continue
    }
    // A reason that went on to another line, indented under its server's.
    if (/^\s/.test(line)) {
      const before = last === undefined ? undefined : found.get(last)
      if (before?.status === 'failed') found.set(last!, heardOf('failed', `${before.why ?? ''} ${line}`))
      continue
    }
    last = undefined
    const colon = line.indexOf(': ')
    if (colon <= 0) continue
    const rest = line.slice(colon + 2)
    let status: Heard | undefined
    for (let at = rest.lastIndexOf(' - '); at >= 0 && status === undefined; at = at === 0 ? -1 : rest.lastIndexOf(' - ', at - 1))
      status = claudeStatus(rest.slice(at + 3))
    // A line of a server whose status isn't one Claude Code is known to say: unknown, not guessed.
    if (status === undefined && rest.includes(' - ')) status = heardOf('unknown')
    if (status === undefined) continue
    recognised = true
    last = keep(found, plugins, line.slice(0, colon), status)
  }
  return recognised ? found : undefined
}

/** Codex's sign-in, in its JSON's words or its table's: whether it needs one, has one, or takes none. */
const codexAuth = (auth: string): Heard => {
  const words = auth
    .trim()
    .toLowerCase()
    .replace(/[\s-]+/g, '_')
  // `codex mcp list` doesn't start servers: it says nothing of a failure, so a server without a sign-in problem is unknown.
  if (words === 'not_logged_in') return heardOf('needs-auth')
  if (words === 'o_auth' || words === 'oauth' || words === 'bearer_token') return heardOf('unknown', undefined, 'yes')
  if (words === 'unsupported') return heardOf('unknown', undefined, 'none')
  return heardOf('unknown')
}

/** `codex mcp list --json`: an array of servers, each with its name and `auth_status`. Undefined where it isn't that. */
export const parseCodexJson = (output: string): Map<string, Heard> | undefined => {
  let parsed: unknown
  try {
    parsed = JSON.parse(plain(output).trim())
  } catch {
    return undefined
  }
  if (!Array.isArray(parsed)) return undefined
  const found = new Map<string, Heard>()
  for (const each of parsed) {
    if (typeof each !== 'object' || each === null) continue
    const server = each as Readonly<Record<string, unknown>>
    if (typeof server['name'] !== 'string' || server['name'].trim() === '') continue
    found.set(server['name'].trim(), typeof server['auth_status'] === 'string' ? codexAuth(server['auth_status']) : heardOf('unknown'))
  }
  return found
}

/**
 * `codex mcp list`, as an older Codex without `--json` prints it: a table of its command servers and one of its
 * address servers, each under a header line whose last column is `Auth` where it says one.
 */
export const parseCodexTable = (output: string): Map<string, Heard> | undefined => {
  const found = new Map<string, Heard>()
  let recognised = false
  let columns: { readonly next: number; readonly auth: number | undefined } | undefined
  for (const line of plain(output).split('\n')) {
    if (line.trim() === '') {
      columns = undefined
      continue
    }
    if (/^no mcp servers configured/i.test(line.trim())) {
      recognised = true
      continue
    }
    if (/^Name\s{2,}\S/.test(line)) {
      // Columns are two spaces apart or more; a title may have one inside it (`Bearer Token Env Var`).
      const starts = [...line.matchAll(/(?:^|\s{2,})(?=\S)/g)].map((match) => match.index + match[0].length)
      const titles = starts.map((start, at) => line.slice(start, starts[at + 1] ?? line.length).trim())
      const auth = titles.findIndex((title) => /^auth$/i.test(title))
      columns = { next: starts[1] ?? line.length, auth: auth < 0 ? undefined : starts[auth] }
      recognised = true
      continue
    }
    if (columns === undefined) continue
    const name = line.slice(0, columns.next).trim().split(/\s+/)[0] ?? ''
    if (name === '') continue
    found.set(name, columns.auth === undefined ? heardOf('unknown') : codexAuth(line.slice(columns.auth)))
  }
  return recognised ? found : undefined
}

/** The frame OpenCode's lists are drawn in, taken off a line's start; its marks (✓, ✗, ⚠, ○) kept. */
const FRAME = /^[\s│┃┆┊|●◆◈■□▪]+/
/** The frame's corners and the line under it (`└  3 server(s)`): not a server, nor a failure's words. */
const CORNER = /^[┌└├╭╰◇]/
const OPENCODE_LINE = /^([✓✔✗✘⚠○])\s+(\S+)\s+(.*)$/

const openCodeStatus = (text: string): Heard => {
  const words = text.trim()
  if (/^connected\b/i.test(words)) return heardOf('connected')
  if (/^needs[ _]auth/i.test(words)) return heardOf('needs-auth')
  const failed = /^failed\b:?\s*(.*)$/i.exec(words)
  if (failed !== null) return heardOf('failed', failed[1])
  return heardOf('unknown')
}

/**
 * `opencode mcp list`: a line a server, `✓ github  connected`, `⚠ linear  needs authentication`, or
 * `✗ notion  failed: why`; an older OpenCode draws it in a frame (`●  ✓ github connected`) with a failure's words on
 * the lines under it (`│      why`). Undefined where nothing in it reads as that list.
 */
export const parseOpenCodeList = (output: string): Map<string, Heard> | undefined => {
  const found = new Map<string, Heard>()
  let last: string | undefined
  let recognised = false
  for (const raw of plain(output).split('\n')) {
    const trimmed = raw.trim()
    if (trimmed === '') continue
    if (/^\W*no mcp servers/i.test(trimmed)) recognised = true
    if (CORNER.test(trimmed) || /^\W*no mcp servers/i.test(trimmed)) {
      last = undefined
      continue
    }
    const line = raw.replace(FRAME, '').trimEnd()
    const server = OPENCODE_LINE.exec(line)
    if (server !== null) {
      recognised = true
      last = server[2]!
      found.set(last, openCodeStatus(server[3]!))
      continue
    }
    // A failure's words that went on to the lines under it.
    const before = last === undefined ? undefined : found.get(last)
    if (before?.status === 'failed' && line !== '') found.set(last!, heardOf('failed', `${before.why ?? ''} ${line}`))
    else last = undefined
  }
  return recognised ? found : undefined
}

/** A reference as Claude Code writes one, from any agent's way. */
const claudeValue = (value: string) => {
  const name = referenceOf(value)
  return name === undefined ? value : `\${${name}}`
}

/** A reference as OpenCode writes one. */
const openCodeValue = (value: string) => {
  const bearer = /^Bearer\s+(.*)$/i.exec(value)
  const name = referenceOf(bearer?.[1] ?? value)
  return name === undefined ? value : bearer === null ? `{env:${name}}` : `Bearer {env:${name}}`
}

const mapValues = (values: Readonly<Record<string, string>> | undefined, as: (value: string) => string) =>
  values === undefined ? undefined : Object.fromEntries(Object.entries(values).map(([key, value]) => [key, as(value)]))

/** A server as Claude Code's `add-json` takes it. */
export const claudeJson = (spec: ServerSpec): Record<string, unknown> =>
  spec.transport === 'stdio'
    ? {
        type: 'stdio',
        command: spec.command,
        args: spec.args ?? [],
        ...(spec.env === undefined ? {} : { env: mapValues(spec.env, claudeValue) }),
      }
    : {
        type: spec.transport,
        url: spec.url,
        ...(spec.headers === undefined && spec.tokenVariable === undefined
          ? {}
          : {
              headers: {
                ...mapValues(spec.headers, (value) =>
                  value.replace(/(Bearer\s+)?(.*)/i, (_, bearer = '', rest: string) => `${bearer}${claudeValue(rest)}`),
                ),
                ...(spec.tokenVariable === undefined ? {} : { Authorization: `Bearer \${${spec.tokenVariable}}` }),
              },
            }),
      }

/** A server as `codex mcp add` takes it. */
export const codexArgs = (spec: ServerSpec): ReadonlyArray<string> => {
  if (spec.transport !== 'stdio') {
    const bearer =
      spec.tokenVariable ??
      referenceOf((spec.headers?.['Authorization'] ?? spec.headers?.['authorization'] ?? '').replace(/^Bearer\s+/i, ''))
    return ['mcp', 'add', spec.name, '--url', spec.url ?? '', ...(bearer === undefined ? [] : ['--bearer-token-env-var', bearer])]
  }
  return [
    'mcp',
    'add',
    spec.name,
    ...Object.entries(spec.env ?? {}).flatMap(([key, value]) => ['--env', `${key}=${value}`]),
    '--',
    spec.command ?? '',
    ...(spec.args ?? []),
  ]
}

/** A server as OpenCode's `mcp` keeps it. */
export const openCodeEntry = (spec: ServerSpec): Record<string, unknown> =>
  spec.transport === 'stdio'
    ? {
        type: 'local',
        command: [spec.command ?? '', ...(spec.args ?? [])],
        ...(spec.env === undefined ? {} : { environment: mapValues(spec.env, openCodeValue) }),
      }
    : {
        type: 'remote',
        url: spec.url,
        ...(spec.headers === undefined && spec.tokenVariable === undefined
          ? {}
          : {
              headers: {
                ...mapValues(spec.headers, openCodeValue),
                ...(spec.tokenVariable === undefined ? {} : { Authorization: `Bearer {env:${spec.tokenVariable}}` }),
              },
            }),
      }

/** Why a server can't go to Codex in the way it is set up, whoever writes it. */
const codexCant = (spec: ServerSpec): ServerCant | undefined => {
  // Codex takes streamable HTTP, not SSE; a bearer token by its variable, not other headers; values, not names, for a command.
  if (spec.transport === 'sse') return 'sse'
  const headers = Object.entries(spec.headers ?? {})
  if (headers.some(([key, value]) => key.toLowerCase() !== 'authorization' || referenceOf(value.replace(/^Bearer\s+/i, '')) === undefined))
    return 'headers'
  if (Object.values(spec.env ?? {}).some(isReference)) return 'reference'
  return undefined
}

/** `"name": {…}`, pretty-printed as the agents' JSON files have it. */
const jsonEntry = (name: string, value: Record<string, unknown>) => `${JSON.stringify(name)}: ${JSON.stringify(value, null, 2)}`.split('\n')

/** Claude Code's entry under `mcpServers`. */
export const claudeLines = (spec: ServerSpec): ReadonlyArray<string> => jsonEntry(spec.name, claudeJson(spec))

/** OpenCode's entry under `mcp`. */
export const openCodeLines = (spec: ServerSpec): ReadonlyArray<string> =>
  jsonEntry(spec.name, { ...openCodeEntry(spec), ...(spec.off === true ? { enabled: false } : {}) })

/** A TOML key: bare where it can be, quoted otherwise. */
const tomlKey = (key: string) => (/^[A-Za-z0-9_-]+$/.test(key) ? key : JSON.stringify(key))

const tomlValue = (value: string | boolean | ReadonlyArray<string>): string =>
  typeof value === 'boolean'
    ? String(value)
    : typeof value === 'string'
      ? JSON.stringify(value)
      : `[${value.map((one) => JSON.stringify(one)).join(', ')}]`

/** A server as `codex mcp add` would leave it in Codex's file (`codexArgs`): an address with its bearer token by its variable, or a command. */
export const asCodexWrites = (spec: ServerSpec): ServerSpec => {
  if (spec.transport === 'stdio')
    return {
      name: spec.name,
      transport: 'stdio',
      command: spec.command ?? '',
      ...(spec.args === undefined ? {} : { args: spec.args }),
      ...(spec.env === undefined ? {} : { env: spec.env }),
    }
  const bearer =
    spec.tokenVariable ?? referenceOf((spec.headers?.['Authorization'] ?? spec.headers?.['authorization'] ?? '').replace(/^Bearer\s+/i, ''))
  return { name: spec.name, transport: 'http', url: spec.url ?? '', ...(bearer === undefined ? {} : { tokenVariable: bearer }) }
}

const fieldsOf = (value: unknown): Readonly<Record<string, unknown>> | undefined =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Readonly<Record<string, unknown>>) : undefined

/** Claude Code's entry of a server, on a line: what its `add-json` takes. */
const claudeEntryIn = (text: string, name: string): string | undefined => {
  try {
    const entry = fieldsOf(fieldsOf(fieldsOf(JSON.parse(text))?.['mcpServers'])?.[name])
    return entry === undefined ? undefined : JSON.stringify(entry)
  } catch {
    return undefined
  }
}

/** Codex's entry of a server: undefined where it says more than `codex mcp add` can write, as one turned off or its tools chosen one by one. */
const codexEntryIn = (text: string, name: string): string | undefined => {
  let entry
  try {
    entry = fieldsOf(fieldsOf(parseToml(text)['mcp_servers'])?.[name])
  } catch {
    return undefined
  }
  if (entry === undefined) return undefined
  const isText = (value: unknown) => typeof value === 'string'
  const command = entry['command'] !== undefined
  const written = Object.entries(entry).every(([field, value]) => {
    if (field === 'command') return isText(value) && entry['url'] === undefined
    if (field === 'url' || field === 'bearer_token_env_var') return isText(value) && !command
    if (field === 'args') return command && Array.isArray(value) && value.every(isText)
    if (field === 'env') return command && Object.values(fieldsOf(value) ?? { none: null }).every(isText)
    return false
  })
  return written ? JSON.stringify(entry) : undefined
}

/** Codex's `[mcp_servers.<name>]` table, with its environment and headers as tables of their own. */
export const codexLines = (spec: ServerSpec): ReadonlyArray<string> => {
  const table = `mcp_servers.${tomlKey(spec.name)}`
  const plain: Array<[string, string | boolean | ReadonlyArray<string>]> =
    spec.transport === 'stdio'
      ? [
          ['command', spec.command ?? ''],
          ['args', spec.args ?? []],
        ]
      : [['url', spec.url ?? '']]
  if (spec.tokenVariable !== undefined) plain.push(['bearer_token_env_var', spec.tokenVariable])
  if (spec.off === true) plain.push(['enabled', false])
  const lines = [`[${table}]`, ...plain.map(([key, value]) => `${key} = ${tomlValue(value)}`)]
  const sub = (name: string, values: Readonly<Record<string, string>> | undefined) =>
    values === undefined || Object.keys(values).length === 0
      ? []
      : ['', `[${table}.${name}]`, ...Object.entries(values).map(([key, value]) => `${tomlKey(key)} = ${tomlValue(value)}`)]
  return [...lines, ...sub('env', spec.env), ...sub('http_headers', spec.headers)]
}

/** Each of the person's agents' keeper. */
export const SERVER_KEEPERS: Readonly<Record<SyncedAgent, ServerKeeper>> = {
  claude: {
    name: 'Claude Code',
    program: 'claude',
    agent: 'claude-code',
    file: '~/.claude.json',
    // Never into `~/.claude.json` by hand, which Claude Code rewrites all the time: its user scope, through its command.
    keeps: {
      kind: 'command',
      add: (spec) => ['mcp', 'add-json', '--scope', 'user', spec.name, JSON.stringify(claudeJson(spec))],
      remove: (name) => ['mcp', 'remove', '--scope', 'user', name],
      login: (server) => ['mcp', 'login', server],
      entryIn: claudeEntryIn,
      again: (name, entry) => ['mcp', 'add-json', '--scope', 'user', name, entry],
    },
    lines: claudeLines,
    list: { asks: [{ args: ['mcp', 'list'], read: parseClaudeList }] },
    skills: {
      named: '~/.claude/skills',
      at: (homeDir) => join(homeDir, '.claude', 'skills'),
      alsoReads: [],
      plugins: true,
      repository: true,
    },
  },
  codex: {
    name: 'Codex',
    program: 'codex',
    agent: 'codex',
    file: '~/.codex/config.toml',
    keeps: {
      kind: 'command',
      add: codexArgs,
      remove: (name) => ['mcp', 'remove', name],
      login: (server) => ['mcp', 'login', server],
      entryIn: codexEntryIn,
      again: (name, entry) => codexServersIn({ mcp_servers: { [name]: JSON.parse(entry) } }).flatMap(codexArgs),
    },
    cant: codexCant,
    writes: asCodexWrites,
    lines: codexLines,
    list: {
      asks: [
        { args: ['mcp', 'list', '--json'], read: (output) => parseCodexJson(output) ?? parseCodexTable(output) },
        // An older Codex refuses `--json`: its table says the sign-ins too.
        { args: ['mcp', 'list'], read: parseCodexTable },
      ],
      older: /--json|unexpected argument|unrecognized|unknown (option|argument|flag)/i,
    },
    skills: {
      named: '~/.agents/skills',
      at: (homeDir) => join(homeDir, '.agents', 'skills'),
      alsoReads: [],
      plugins: false,
      repository: false,
    },
  },
  opencode: {
    name: 'OpenCode',
    program: 'opencode',
    agent: 'opencode',
    file: '~/.config/opencode/opencode.json',
    // No command for it: its JSON is edited in place, comments kept.
    keeps: { kind: 'file', under: 'mcp', entry: openCodeEntry, fresh: '{\n  "$schema": "https://opencode.ai/config.json"\n}\n' },
    lines: openCodeLines,
    list: { asks: [{ args: ['mcp', 'list'], read: parseOpenCodeList }] },
    skills: {
      named: '~/.config/opencode/skills',
      at: (homeDir, env) => join(env?.['XDG_CONFIG_HOME'] || join(homeDir, '.config'), 'opencode', 'skills'),
      alsoReads: ['claude', 'codex'],
      plugins: false,
      repository: true,
    },
  },
}

/** How one of the person's agents keeps its servers. */
export const keeperOf = (agent: SyncedAgent): ServerKeeper => SERVER_KEEPERS[agent]

/** A value for each of the person's agents, by agent. */
export const eachSynced = <T>(value: (agent: SyncedAgent) => T): Record<SyncedAgent, T> =>
  Object.fromEntries(SYNCED_AGENTS.map((agent) => [agent, value(agent)])) as Record<SyncedAgent, T>
