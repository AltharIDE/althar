import { createHash } from 'node:crypto'
import { createReadStream } from 'node:fs'
import { readdir, readFile, stat } from 'node:fs/promises'
import { dirname, isAbsolute, join, normalize, relative, sep } from 'node:path'

import { parse as parseToml } from 'smol-toml'

import { jsonc } from '../servers/ownTools'

/*
 * A repository's own agent settings that run something on the computer (DEV-280, "Trusting a repository's agent
 * settings" in docs/decisions/what-agents-may-do.md): Claude Code's hooks, helpers, status line, plugins and the
 * `.mcp.json` servers its settings start, in `.claude/settings.json` and `.claude/settings.local.json`; Codex's hooks,
 * `notify` and MCP servers in `.codex/`; and OpenCode's plugins, formatters, language servers and MCP servers in
 * `opencode.json`, and the plugins and tools it loads as code in `.opencode/`. Each file is read as the agent reads
 * it, at the repository's root and each folder down to where its agent starts, and kept by a hash of the whole of what
 * in it runs, and of the scripts in the repository its commands name, with the repository's files a JavaScript or
 * TypeScript one imports, so a branch that changes one is seen; a change elsewhere in the file (a permission, a model)
 * changes nothing. A file there that can't be read, or that names a script or an import Althar can't follow, is never
 * trusted. What they run isn't judged: the person reads it.
 */

/** The agents whose repository settings Althar reads. */
export type SettingsAgent = 'claude-code' | 'codex' | 'opencode'

/** One thing a repository's settings run: where it is declared, by which agent, when, and the command itself. */
export interface RepositoryRun {
  readonly agent: SettingsAgent
  /** The file, from the repository's root, with `/` between folders. */
  readonly file: string
  /** Where in the file: `hooks.PreToolUse[0].hooks[1]`, `apiKeyHelper`, `plugin[0]`. */
  readonly key: string
  /** When the agent runs it, as the event it is declared for says it. */
  readonly when: string
  /** The command, a hook's address, or the plugin, as written. */
  readonly command: string
}

/** One of a repository's agent settings files that runs something, and the hash it is trusted by. */
export interface RepositorySettingsFile {
  readonly agent: SettingsAgent
  readonly file: string
  readonly hash: string
  readonly runs: ReadonlyArray<RepositoryRun>
  /** There, but not read as its agent would read it, and why: never trusted, since it may run anything. */
  readonly unread?: string
}

/** What a Claude Code or Codex hook event means, said as when it runs. */
const EVENTS: Readonly<Record<string, string>> = {
  PreToolUse: 'Before a tool',
  PostToolUse: 'After a tool',
  PostToolUseFailure: 'After a tool fails',
  PermissionRequest: 'When it asks for permission',
  PermissionDenied: 'When a permission is denied',
  UserPromptSubmit: 'When a message is sent',
  SessionStart: 'At session start',
  SessionEnd: 'At session end',
  Stop: 'When it finishes a turn',
  StopFailure: 'When a turn fails',
  SubagentStart: 'When a subagent starts',
  SubagentStop: 'When a subagent finishes',
  PreCompact: 'Before it compacts',
  PostCompact: 'After it compacts',
  Notification: 'When it notifies',
  InstructionsLoaded: 'When instructions load',
  ConfigChange: 'When settings change',
  CwdChanged: 'When its folder changes',
  FileChanged: 'When a file changes',
  WorktreeCreate: 'When a worktree is made',
  WorktreeRemove: 'When a worktree is removed',
  TaskCreated: 'When a task is made',
  TaskCompleted: 'When a task is done',
  TeammateIdle: 'When a teammate is idle',
  Elicitation: 'When a server asks',
  ElicitationResult: 'After a server is answered',
}

/** Claude Code's settings that run a command of their own, besides hooks, and when. */
const CLAUDE_HELPERS: ReadonlyArray<readonly [string, string]> = [
  ['apiKeyHelper', 'When it needs an API key'],
  ['awsAuthRefresh', 'When it signs in to AWS'],
  ['awsCredentialExport', 'When it signs in to AWS'],
  ['otelHeadersHelper', 'When it sends telemetry'],
]

/** Claude Code's settings that run a command given as `{ type: 'command', command }`, and when. */
const CLAUDE_COMMANDS: ReadonlyArray<readonly [string, string]> = [
  ['statusLine', 'As it draws its status line'],
  ['fileSuggestion', 'As it suggests files'],
]

interface Found {
  readonly key: string
  readonly when: string
  /** What the person reads: the command, a hook's address, or the plugin, as written. */
  readonly command: string
  /**
   * The words the agent runs, where its settings keep them apart (`command` and `args`, or a command as a list): each
   * is one word, whatever spaces it holds. Where it is one line, the agent's shell splits it, and so does Althar.
   */
  readonly argv?: ReadonlyArray<string>
  /**
   * What the agent is given, whole: a hook with its event, matcher, headers and options, a plugin with its options, a
   * server with its arguments and environment. The hash reads this, in a canonical form, never what is shown.
   */
  readonly definition: unknown
}

const isObject = (value: unknown): value is Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const words = (value: unknown): string | null =>
  typeof value === 'string'
    ? value
    : Array.isArray(value) && value.length > 0 && value.every((word) => typeof word === 'string')
      ? value.join(' ')
      : null

/** A command and its arguments as one line to read, where they are kept apart (`command` and `args`). */
const commandLine = (command: unknown, args: unknown): string | null => {
  const head = words(command)
  if (head === null) return null
  const rest = Array.isArray(args) ? args.filter((arg): arg is string => typeof arg === 'string') : []
  return [head, ...rest].join(' ')
}

/** The words of a command its settings keep apart: a list, or a program and its arguments. Undefined for a line a shell splits. */
const argvOf = (command: unknown, args?: unknown): ReadonlyArray<string> | undefined => {
  const rest = Array.isArray(args) ? args.filter((arg): arg is string => typeof arg === 'string') : []
  if (Array.isArray(command)) return [...command.filter((word): word is string => typeof word === 'string'), ...rest]
  return typeof command === 'string' && args !== undefined ? [command, ...rest] : undefined
}

/** `{ argv }` where the command's words are kept apart, else nothing. */
const apart = (argv: ReadonlyArray<string> | undefined) => (argv === undefined ? {} : { argv })

/** A file's text as JSON with comments and trailing commas, as Claude Code, Codex and OpenCode take it; undefined where it isn't. */
const parsed = (text: string): { readonly value: unknown } | undefined => {
  const value = jsonc(text)
  // `jsonc` answers null for what it can't read, and for a file that is `null`, which runs nothing either way.
  return value === null && text.trim() !== 'null' ? undefined : { value }
}

/**
 * The hooks in Claude Code's shape, which Codex's `hooks.json` and its config's `[hooks]` share: each event's groups,
 * by matcher, each with hooks that run a command or post to an address. A prompt or agent hook asks the model and
 * runs nothing itself, so it isn't listed.
 */
const hooksIn = (hooks: unknown, at: string): ReadonlyArray<Found> => {
  if (!isObject(hooks)) return []
  return Object.entries(hooks).flatMap(([event, groups]) =>
    (Array.isArray(groups) ? groups : []).flatMap((group: unknown, index) => {
      if (!isObject(group)) return []
      const matcher = typeof group.matcher === 'string' && group.matcher !== '' && group.matcher !== '*' ? group.matcher : null
      const when = `${EVENTS[event] ?? event}${matcher === null ? '' : ` (${matcher})`}`
      return (Array.isArray(group.hooks) ? group.hooks : []).flatMap((hook: unknown, place): ReadonlyArray<Found> => {
        if (!isObject(hook)) return []
        const key = `${at}.${event}[${index}].hooks[${place}]`
        const definition = { event, matcher: group.matcher ?? null, hook }
        const command = words(hook.command)
        if (command !== null && (hook.type === undefined || hook.type === 'command'))
          return [{ key, when, command, definition, ...apart(argvOf(hook.command)) }]
        if (hook.type === 'http' && typeof hook.url === 'string') return [{ key, when, command: `POST ${hook.url}`, definition }]
        return []
      })
    }),
  )
}

/** MCP servers that start a command (`command` and `args`), by name: Claude Code's `.mcp.json`, Codex's `mcp_servers`. */
const serversIn = (servers: unknown, at: string, when: string, only?: (name: string) => boolean): ReadonlyArray<Found> =>
  isObject(servers)
    ? Object.entries(servers).flatMap(([name, server]): ReadonlyArray<Found> => {
        if (!isObject(server) || (only !== undefined && !only(name))) return []
        const command = commandLine(server.command, server.args)
        return command === null
          ? []
          : [{ key: `${at}.${name}`, when, command, definition: server, argv: argvOf(server.command, server.args ?? []) ?? [] }]
      })
    : []

/**
 * What a level of the repository holds beside a settings file, which some settings bring in: Claude Code's `.mcp.json`,
 * as read (its value), not there, or there but not read, and why.
 */
interface Beside {
  readonly mcp: { readonly value: unknown } | { readonly absent: true } | { readonly unread: string }
}

/** What a file runs, or why what it runs can't be known: never trusted then. */
type Runs = ReadonlyArray<Found> | { readonly unread: string }

const claudeSettings = (settings: unknown, beside: Beside): Runs => {
  if (!isObject(settings)) return []
  const enabled = Array.isArray(settings.enabledMcpjsonServers) ? settings.enabledMcpjsonServers : []
  const plugins = isObject(settings.enabledPlugins) ? settings.enabledPlugins : {}
  const startsServers = settings.enableAllProjectMcpServers === true || enabled.length > 0
  // The servers they start are in a file Althar couldn't read: what they would run isn't known, so they aren't trusted.
  if (startsServers && 'unread' in beside.mcp)
    return { unread: `They start servers from .mcp.json, which couldn’t be read: ${lower(beside.mcp.unread)}` }
  return [
    ...hooksIn(settings.hooks, 'hooks'),
    ...CLAUDE_HELPERS.flatMap(([key, when]) => {
      const command = words(settings[key])
      return command === null ? [] : [{ key, when, command, definition: settings[key] }]
    }),
    ...CLAUDE_COMMANDS.flatMap(([key, when]) => {
      const setting = settings[key]
      const command = isObject(setting) && (setting.type === undefined || setting.type === 'command') ? words(setting.command) : null
      return command === null ? [] : [{ key, when, command, definition: setting }]
    }),
    // A plugin brings hooks, servers and commands of its own; from a marketplace the repository may name too.
    ...Object.entries(plugins).flatMap(([name, on]) =>
      on === true
        ? [
            {
              key: `enabledPlugins["${name}"]`,
              when: 'As it starts',
              command: `Plugin ${name}`,
              definition: { name, marketplaces: settings.extraKnownMarketplaces ?? null },
            },
          ]
        : [],
    ),
    // The repository's `.mcp.json` servers, where these settings start them without asking.
    ...(startsServers
      ? serversIn(
          'value' in beside.mcp && isObject(beside.mcp.value) ? beside.mcp.value.mcpServers : undefined,
          '.mcp.json mcpServers',
          'As it starts (MCP server)',
          settings.enableAllProjectMcpServers === true ? undefined : (name) => enabled.includes(name),
        )
      : []),
  ]
}

const codexHooks = (file: unknown): ReadonlyArray<Found> => (isObject(file) ? hooksIn(file.hooks, 'hooks') : [])

const codexConfig = (config: unknown): ReadonlyArray<Found> => {
  if (!isObject(config)) return []
  const notify = words(config.notify)
  return [
    ...hooksIn(config.hooks, 'hooks'),
    ...(notify === null
      ? []
      : [{ key: 'notify', when: 'When it finishes a turn', command: notify, definition: config.notify, ...apart(argvOf(config.notify)) }]),
    ...serversIn(config.mcp_servers, 'mcp_servers', 'As it starts (MCP server)'),
  ]
}

/** OpenCode's `formatter` and `lsp`: each named one that runs a command of the repository's, unless turned off. */
const openCodeCommands = (section: unknown, at: string, when: (name: string, entry: Readonly<Record<string, unknown>>) => string) =>
  isObject(section)
    ? Object.entries(section).flatMap(([name, entry]): ReadonlyArray<Found> => {
        if (!isObject(entry) || entry.disabled === true) return []
        const command = words(entry.command)
        return command === null
          ? []
          : [{ key: `${at}.${name}`, when: when(name, entry), command, definition: entry, ...apart(argvOf(entry.command)) }]
      })
    : []

const extensions = (entry: Readonly<Record<string, unknown>>) =>
  Array.isArray(entry.extensions) && entry.extensions.length > 0 ? ` (${entry.extensions.join(', ')})` : ''

/**
 * OpenCode's config, as 1.18 takes it: the plugins it loads as it starts, the formatters it runs after an edit, the
 * language servers it starts as it reads a file, its local MCP servers, and the commands of its older `experimental.hook`.
 */
const openCodeConfig = (config: unknown): ReadonlyArray<Found> => {
  if (!isObject(config)) return []
  const plugins = (Array.isArray(config.plugin) ? config.plugin : []).flatMap((plugin: unknown, index): ReadonlyArray<Found> => {
    const name = typeof plugin === 'string' ? plugin : Array.isArray(plugin) && typeof plugin[0] === 'string' ? plugin[0] : null
    return name === null ? [] : [{ key: `plugin[${index}]`, when: 'As it starts', command: name, definition: plugin, argv: [name] }]
  })
  const servers = isObject(config.mcp)
    ? Object.entries(config.mcp).flatMap(([name, server]): ReadonlyArray<Found> => {
        if (!isObject(server) || server.type !== 'local' || server.enabled === false) return []
        const command = words(server.command)
        return command === null
          ? []
          : [{ key: `mcp.${name}`, when: 'As it starts (MCP server)', command, definition: server, ...apart(argvOf(server.command)) }]
      })
    : []
  const experimental = isObject(config.experimental) && isObject(config.experimental.hook) ? config.experimental.hook : {}
  const edited = isObject(experimental.file_edited)
    ? Object.entries(experimental.file_edited).flatMap(([pattern, hooks]) =>
        (Array.isArray(hooks) ? hooks : []).flatMap((hook: unknown, index): ReadonlyArray<Found> => {
          const command = isObject(hook) ? words(hook.command) : null
          return command === null
            ? []
            : [
                {
                  key: `experimental.hook.file_edited["${pattern}"][${index}]`,
                  when: `After an edit (${pattern})`,
                  command,
                  definition: { pattern, hook },
                },
              ]
        }),
      )
    : []
  const completed = (Array.isArray(experimental.session_completed) ? experimental.session_completed : []).flatMap(
    (hook: unknown, index): ReadonlyArray<Found> => {
      const command = isObject(hook) ? words(hook.command) : null
      return command === null
        ? []
        : [{ key: `experimental.hook.session_completed[${index}]`, when: 'When it finishes a turn', command, definition: hook }]
    },
  )
  return [
    ...plugins,
    ...openCodeCommands(config.formatter, 'formatter', (_, entry) => `After an edit${extensions(entry)}`),
    ...openCodeCommands(config.lsp, 'lsp', (_, entry) => `As it reads a file${extensions(entry)}`),
    ...servers,
    ...edited,
    ...completed,
  ]
}

/** The files each agent reads, from a folder it starts in or above it, how each is parsed, and how what runs is read from it. */
const FILES: ReadonlyArray<{
  readonly agent: SettingsAgent
  readonly file: string
  readonly parse: (text: string) => { readonly value: unknown } | undefined
  readonly read: (value: unknown, beside: Beside) => Runs
}> = [
  { agent: 'claude-code', file: '.claude/settings.json', parse: parsed, read: claudeSettings },
  { agent: 'claude-code', file: '.claude/settings.local.json', parse: parsed, read: claudeSettings },
  { agent: 'codex', file: '.codex/hooks.json', parse: parsed, read: codexHooks },
  { agent: 'codex', file: '.codex/config.toml', parse: toml, read: codexConfig },
  { agent: 'opencode', file: 'opencode.json', parse: parsed, read: openCodeConfig },
  { agent: 'opencode', file: 'opencode.jsonc', parse: parsed, read: openCodeConfig },
  { agent: 'opencode', file: '.opencode/opencode.json', parse: parsed, read: openCodeConfig },
  { agent: 'opencode', file: '.opencode/opencode.jsonc', parse: parsed, read: openCodeConfig },
]

function toml(text: string): { readonly value: unknown } | undefined {
  try {
    return { value: parseToml(text) }
  } catch {
    return undefined
  }
}

/** OpenCode's folders each of whose files it loads as code as it starts: its plugins, and its own tools. */
const CODE_FOLDERS: ReadonlyArray<readonly [string, string]> = [
  ['.opencode/plugin', 'As it starts'],
  ['.opencode/plugins', 'As it starts'],
  ['.opencode/tool', 'As it starts (a tool of its own)'],
  ['.opencode/tools', 'As it starts (a tool of its own)'],
]
const CODE_FILE = /\.(?:[cm]?[jt]s|tsx|jsx)$/

/** Larger than a settings file or a hook's script would be: read no further. */
const MOST = 1_000_000

/** A file as read: not there, its text, or there but not read, and why. */
type Read = { readonly absent: true } | { readonly text: string } | { readonly unread: string }

const ABSENT = new Set(['ENOENT', 'ENOTDIR'])
const codeOf = (error: unknown) => (isObject(error) && typeof error.code === 'string' ? error.code : undefined)

const readText = async (path: string): Promise<Read> => {
  try {
    const found = await stat(path)
    if (!found.isFile()) return { unread: 'It isn’t a file' }
    if (found.size > MOST) return { unread: 'Larger than Althar reads (1 MB)' }
    return { text: await readFile(path, 'utf8') }
  } catch (error) {
    return ABSENT.has(codeOf(error) ?? '') ? { absent: true } : { unread: `It couldn’t be read (${codeOf(error) ?? 'unknown'})` }
  }
}

const sha = (content: string) => createHash('sha256').update(content).digest('hex')

/**
 * A script's content hash, read through whatever its size, so a large one that changes still counts as changed: not
 * there, its hash, or there but not read, and why.
 */
const hashOfFile = async (path: string): Promise<{ readonly absent: true } | { readonly hash: string } | { readonly unread: string }> => {
  try {
    const found = await stat(path)
    if (!found.isFile()) return { unread: 'It isn’t a file' }
    const hash = createHash('sha256')
    for await (const chunk of createReadStream(path)) hash.update(chunk as Buffer)
    return { hash: hash.digest('hex') }
  } catch (error) {
    return ABSENT.has(codeOf(error) ?? '') ? { absent: true } : { unread: `It couldn’t be read (${codeOf(error) ?? 'unknown'})` }
  }
}

/** `value` as JSON with each object's keys in order, so the same definition always hashes the same. */
const canonical = (value: unknown): string =>
  Array.isArray(value)
    ? `[${value.map(canonical).join(',')}]`
    : isObject(value)
      ? `{${Object.keys(value)
          .toSorted()
          .map((key) => `${JSON.stringify(key)}:${canonical(value[key])}`)
          .join(',')}}`
      : (JSON.stringify(value) ?? 'null')

/** Within the repository: a path from its root, with `/` between folders, or nothing where it leads outside. */
const within = (folder: string, path: string): string | null => {
  const inside = relative(folder, path)
  return inside === '' || inside.startsWith('..') || isAbsolute(inside) ? null : inside.split(sep).join('/')
}

/**
 * A command line split into words as a POSIX shell splits it, quotes and backslashes taken out, at spaces and at what
 * ends a command (`;`, `&`, `|`, `(`, `)`, `<`, `>`, a backtick): `node "scripts/my hook.js"` is `node` and
 * `scripts/my hook.js`. Null where a quote never closes, which no shell would run as it is.
 */
export const shellWords = (line: string): ReadonlyArray<string> | null => {
  const out: Array<string> = []
  let word = ''
  let inWord = false
  let quote: "'" | '"' | null = null
  for (let at = 0; at < line.length; at += 1) {
    const char = line[at] ?? ''
    if (quote === "'") {
      if (char === "'") quote = null
      else word += char
    } else if (quote === '"') {
      if (char === '"') quote = null
      else if (char === '\\' && '"\\$`'.includes(line[at + 1] ?? '.')) word += line[++at]
      else word += char
    } else if (char === "'" || char === '"') {
      quote = char
      inWord = true
    } else if (char === '\\') {
      if (at + 1 < line.length) word += line[++at]
      inWord = true
    } else if (/[\s;&|()<>`]/.test(char)) {
      if (inWord) out.push(word)
      word = ''
      inWord = false
    } else {
      word += char
      inWord = true
    }
  }
  if (quote !== null) return null
  if (inWord) out.push(word)
  return out
}

/** What a command's words could name as a file: each word, and what follows `=` in one (`--config=hooks/x.json`). */
const pathsIn = (level: string, word: string): ReadonlyArray<string> =>
  [word, ...(word.includes('=') ? [word.slice(word.indexOf('=') + 1)] : [])]
    .map((one) => one.replace(/^file:\/\//, '').replace(/\$\{?(?:CLAUDE_PROJECT_DIR|CODEX_PROJECT_DIR|PWD)\}?/g, level))
    .filter((one) => one !== '' && (one.includes('/') || /\.[a-z0-9]+$/i.test(one)) && !one.includes('://'))

/** What a script names that Althar follows, or why it can't: what in it runs stays unknown then, and isn't trusted. */
type Scripts = { readonly scripts: ReadonlyArray<readonly [string, string]> } | { readonly unread: string }

/** The most files a script and what it imports are followed through: past it, what runs isn't known. */
const MOST_IMPORTS = 500

/** The extensions a JavaScript or TypeScript import of the repository's resolves by, as Bun and Node do. */
const RESOLVES = ['', '.ts', '.tsx', '.mts', '.cts', '.js', '.jsx', '.mjs', '.cjs', '.json']

/**
 * What a JavaScript or TypeScript file imports: each module named in an `import`, `export … from`, `import()` or
 * `require()`, or why that can't be known, an `import()` or `require()` of anything but a written string. Read from
 * its text as a whole, its comments too, so an import that looks like one is followed.
 */
const importsOf = (text: string): { readonly specifiers: ReadonlyArray<string> } | { readonly unread: string } => {
  const specifiers: Array<string> = []
  for (const match of text.matchAll(/\b(?:import|export)\s+(?:type\s+)?(?:[^'"`;]*?\sfrom\s*)?['"]([^'"\n]+)['"]/g))
    if (match[1] !== undefined) specifiers.push(match[1])
  for (const match of text.matchAll(/(?<![.\w$])(?:import|require)\s*\(\s*([^)]*?)\s*[,)]/g)) {
    const argument = match[1] ?? ''
    const literal = /^(['"])([^'"\n]*)\1$/.exec(argument) ?? /^`([^`$]*)`$/.exec(argument)
    const named = literal?.[2] ?? literal?.[1]
    if (named === undefined) return { unread: `It loads code it names as it runs (${match[0].trim()})` }
    specifiers.push(named)
  }
  return { specifiers }
}

/** The file a relative import from `from` loads, as Bun and Node find it, or null. */
const resolveImport = async (from: string, specifier: string): Promise<string | null> => {
  const base = isAbsolute(specifier) ? specifier : join(dirname(from), specifier)
  const candidates = [
    ...RESOLVES.map((extension) => base + extension),
    // TypeScript's ESM imports name the `.js` it builds to.
    ...(/\.[cm]?js$/.test(base) ? [base.replace(/js$/, 'ts'), base.replace(/\.js$/, '.tsx')] : []),
    ...RESOLVES.slice(1).map((extension) => join(base, `index${extension}`)),
  ]
  for (const candidate of candidates) {
    try {
      if ((await stat(candidate)).isFile()) return candidate
    } catch {
      // Not this one.
    }
  }
  return null
}

/**
 * The repository's files `paths` are, each by its hash, with all a JavaScript or TypeScript one imports from the
 * repository, as its agent loads them: a branch that changes a module a hook's script or a plugin imports changes the
 * hash. A package it imports is the project's to install, its manifest counted where its agent installs them; an import
 * Althar can't follow, through an alias or a name worked out as it runs, or one that doesn't resolve, leaves what runs
 * unknown.
 */
const scriptsFrom = async (root: string, paths: ReadonlyArray<string>): Promise<Scripts> => {
  const seen = new Map<string, string>()
  const queue = [...paths]
  while (queue.length > 0) {
    const path = queue.shift() ?? ''
    const inside = within(root, path)
    if (inside === null || seen.has(inside)) continue
    if (seen.size >= MOST_IMPORTS) return { unread: `It loads more than ${MOST_IMPORTS} of the repository’s files` }
    const read = await hashOfFile(path)
    if ('absent' in read) continue
    if ('unread' in read) return { unread: `${inside}: ${lower(read.unread)}` }
    seen.set(inside, read.hash)
    if (!CODE_FILE.test(path)) continue
    const text = await readText(path)
    if (!('text' in text)) return { unread: `${inside}: ${'unread' in text ? lower(text.unread) : 'it couldn’t be read'}` }
    const imports = importsOf(text.text)
    if ('unread' in imports) return { unread: `${inside}: ${lower(imports.unread)}` }
    for (const specifier of imports.specifiers) {
      if (specifier.startsWith('.') || isAbsolute(specifier)) {
        const found = await resolveImport(path, specifier)
        if (found === null) return { unread: `${inside}: its import ${specifier} isn’t a file Althar finds` }
        queue.push(found)
      } else if (/^(?:[~#]|@\/)/.test(specifier))
        // An alias the project's own settings resolve: where it leads isn't read.
        return { unread: `${inside}: its import ${specifier} goes through an alias Althar doesn’t follow` }
    }
  }
  return { scripts: [...seen] }
}

/**
 * The repository's files a command names, such as `"$CLAUDE_PROJECT_DIR"/.claude/hooks/check.sh` or
 * `node scripts/hook.js`, from the folder it runs in, with what a JavaScript or TypeScript one imports: their content
 * counts with the command, so a branch that changes a hook's script, or a module it imports, asks again. Words its
 * settings keep apart are each one word; a line is split as its agent's shell splits it. One there but not read, or a
 * line no shell would split, leaves what runs unknown.
 */
const namedScripts = async (root: string, level: string, found: Found): Promise<Scripts> => {
  const words =
    found.argv === undefined
      ? shellWords(found.command)
      : // Each word as it is given, and a word that is itself a line, such as `sh -c`'s, as its shell splits it.
        found.argv.flatMap((word) => [word, ...(/\s/.test(word) ? (shellWords(word) ?? []) : [])])
  if (words === null) return { unread: 'Its command’s quotes don’t close' }
  const paths = [...new Set(words.flatMap((word) => pathsIn(level, word)))].map((token) =>
    normalize(isAbsolute(token) ? token : join(level, token)),
  )
  return scriptsFrom(root, paths)
}

/**
 * What else counts with a file's own: where OpenCode loads code, the manifest and lock it installs that code's packages
 * by, beside it in `.opencode/`.
 */
const MANIFESTS = ['.opencode/package.json', '.opencode/bun.lock', '.opencode/bun.lockb', '.opencode/package-lock.json']

/** A file's entry: what in it runs, and the hash of each whole definition and of each script it names, or held back where one can't be followed. */
const entryOf = async (
  root: string,
  level: string,
  agent: SettingsAgent,
  file: string,
  found: ReadonlyArray<Found>,
  also: ReadonlyArray<string> = [],
): Promise<RepositorySettingsFile | null> => {
  if (found.length === 0) return null
  const named = await Promise.all([
    ...found.map((one) => namedScripts(root, level, one)),
    scriptsFrom(
      root,
      also.map((path) => join(level, ...path.split('/'))),
    ),
  ])
  const runs = found.map(({ key, when, command }) => ({ agent, file, key, when, command }))
  const unread = named.find((one) => 'unread' in one)
  if (unread !== undefined && 'unread' in unread) return heldEntry(agent, file, unread.unread, runs)
  const scripts = named.flatMap((one) => ('scripts' in one ? one.scripts : []))
  const hash = sha(
    canonical({
      runs: found.map(({ key, definition }) => [key, definition]),
      scripts: [...new Map(scripts)].toSorted(([a], [b]) => a.localeCompare(b)),
    }),
  )
  return { agent, file, hash, runs }
}

/**
 * A file that is there but couldn't be read as its agent would: it may run anything, so it is never trusted, and the
 * person sees why. Its hash says so, and never matches one that was read.
 */
const unreadEntry = (agent: SettingsAgent, file: string, why: string): RepositorySettingsFile => heldEntry(agent, file, why, [])

/** A file whose runs were read, but not all they run: they are listed, with why the rest couldn't be, and never trusted. */
const heldEntry = (agent: SettingsAgent, file: string, why: string, runs: ReadonlyArray<RepositoryRun>): RepositorySettingsFile => ({
  agent,
  file,
  hash: `unread:${sha(`${file}\0${why}`)}`,
  runs: [...runs, { agent, file, key: '', when: 'Not read', command: why }],
  unread: why,
})

/** `text` with its first letter small, to follow a colon. */
const lower = (text: string) => text.charAt(0).toLowerCase() + text.slice(1)

/** The folders from the repository's root to `within` in it, each a level its agents read settings at, root first. */
const levelsOf = (root: string, inside: string | null | undefined): ReadonlyArray<readonly [string, string]> => {
  const parts = (inside ?? '').split(/[\\/]+/).filter((part) => part !== '' && part !== '.')
  return [
    ['', root] as const,
    ...parts.map((_, index) => [`${parts.slice(0, index + 1).join('/')}/`, join(root, ...parts.slice(0, index + 1))] as const),
  ]
}

const levelSettings = async (root: string, prefix: string, level: string): Promise<ReadonlyArray<RepositorySettingsFile | null>> => {
  const mcp = await readText(join(level, '.mcp.json'))
  const beside: Beside = {
    mcp:
      'text' in mcp
        ? (parsed(mcp.text) ?? { unread: 'It couldn’t be read as JSON' })
        : 'unread' in mcp
          ? { unread: mcp.unread }
          : { absent: true },
  }
  const files = await Promise.all(
    FILES.map(async ({ agent, file, parse, read }) => {
      const at = `${prefix}${file}`
      const content = await readText(join(level, ...file.split('/')))
      if ('absent' in content) return null
      if ('unread' in content) return unreadEntry(agent, at, content.unread)
      const value = parse(content.text)
      if (value === undefined) return unreadEntry(agent, at, `It couldn’t be read as ${file.endsWith('.toml') ? 'TOML' : 'JSON'}`)
      const found = read(value.value, beside)
      if ('unread' in found) return unreadEntry(agent, at, found.unread)
      // What the settings start of `.mcp.json` counts with them: a change there asks again.
      return entryOf(root, level, agent, at, found, agent === 'opencode' ? MANIFESTS : [])
    }),
  )
  const code = await Promise.all(
    CODE_FOLDERS.map(async ([folder, when]) => {
      const at = `${prefix}${folder}`
      let names: ReadonlyArray<string>
      try {
        names = await readdir(join(level, ...folder.split('/')))
      } catch (error) {
        return ABSENT.has(codeOf(error) ?? '')
          ? []
          : [unreadEntry('opencode', at, `Its files couldn’t be listed (${codeOf(error) ?? 'unknown'})`)]
      }
      return Promise.all(
        names
          .filter((name) => CODE_FILE.test(name))
          .toSorted()
          .map(async (name) => {
            const file = `${at}/${name}`
            const content = await readText(join(level, ...folder.split('/'), name))
            if ('absent' in content) return null
            if ('unread' in content) return unreadEntry('opencode', file, content.unread)
            // Loaded as code, with what it imports of the repository and the packages its manifest installs.
            const path = `${folder}/${name}`
            return entryOf(root, level, 'opencode', file, [{ key: 'file', when, command: file, definition: file, argv: [path] }], MANIFESTS)
          }),
      )
    }),
  )
  return [...files, ...code.flat()]
}

/**
 * What a repository's agent settings run, file by file, as they stand in `root` (its checkout, or a task's worktree of
 * it), at its root and at each folder down to `inside`, where a project of a folder in it starts its agents: each agent
 * reads them up from where it starts. Only the files that run something, and those there that couldn't be read, which
 * are never trusted. Reads off the thread.
 */
export const readRepositorySettings = async (root: string, inside?: string | null): Promise<ReadonlyArray<RepositorySettingsFile>> => {
  const levels = await Promise.all(levelsOf(root, inside).map(([prefix, level]) => levelSettings(root, prefix, level)))
  return levels.flat().filter((entry) => entry !== null)
}

/**
 * Which of `files` aren't trusted: those whose hash `trusted` doesn't hold for their file, never seen or changed since,
 * and any that couldn't be read.
 */
export const untrustedOf = (
  files: ReadonlyArray<RepositorySettingsFile>,
  trusted: ReadonlyArray<{ readonly file: string; readonly hash: string }>,
): ReadonlyArray<RepositorySettingsFile> =>
  files.filter((entry) => entry.unread !== undefined || !trusted.some((one) => one.file === entry.file && one.hash === entry.hash))
