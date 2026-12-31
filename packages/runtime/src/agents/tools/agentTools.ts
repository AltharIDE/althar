import { execFile, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, realpathSync } from 'node:fs'
import { mkdir, mkdtemp } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import { StringDecoder } from 'node:string_decoder'

import type {
  AgentTools,
  SetupPart,
  SyncSettle,
  SyncView,
  ToolFailure,
  ToolHere,
  ToolRole,
  ToolRow,
  ToolSignIn,
  ToolSource,
} from '@althar/contracts'
import { codedError } from '@althar/contracts'
import {
  agents as registry,
  agentServers,
  cleanUp,
  eachSynced,
  type HeldSkill,
  keeperOf,
  type Located,
  type McpServer,
  referenceOf,
  repositoryServers,
  runsOf,
  type ServerSpec,
  setUpOf,
  SYNCED_AGENTS,
  type SyncedAgent,
} from '@althar/provider-adapters'
import { listInstalls, parseFrontmatter, setActive } from '@althar/skills'
import { Effect, Option, Schema } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import { RuntimeConfig, type RuntimeOptions } from '../../store/instance/config'
import { Installs } from '../installs/installs'
import { type HealthRecord, readHealth } from './mcpHealth'
import { mask } from './mcpLines'
import { type Converse, type Part, readSetup, type SetupTalk } from './setupHealth'
import * as mcp from './mcpSync'
import * as skills from './skillSync'
import { describe as describeInstall } from './skills'
import { programOf } from './workerMcp'
import { timestamp } from '../../store/records/records'
import { contentOf } from '../../store/threads/itemContent'
import { addItem, type ItemPlace } from '../../store/threads/threads'

/*
 * The person's own MCP servers and skills (ADR-097), as Settings shows them
 * and every role is given them: each server found in Claude Code's, Codex's
 * or OpenCode's settings, whichever found it, with the roles that get it, for
 * every project or one; each skill in their agents' own folders, Claude
 * Code's plugins, Althar's store and a project's repositories, with the roles
 * that get it and those a session holds back (`heldSkillsFor`); and the two
 * switches that keep their agents the same (`mcpSync.ts`, `skillSync.ts`).
 * Nothing is read or written without the runtime's `agentConfigs`.
 */

const ROLES: ReadonlyArray<ToolRole> = ['lead', 'reviewer', 'coordinator']
const KEY = 'agent_tools'

/** Which roles get each server or skill, where the person changed it: for every project, and for a project of their choosing. */
const Roles = Schema.Struct({
  server: Schema.Record(
    Schema.String,
    Schema.Struct({
      all: Schema.optional(Schema.Array(Schema.String)),
      projects: Schema.optional(Schema.Record(Schema.String, Schema.Array(Schema.String))),
      /** For a repository's own server: its set-up as the person chose its roles (`setUpOf`), which they hold for and no other. */
      runs: Schema.optional(Schema.String),
    }),
  ),
  skill: Schema.Record(
    Schema.String,
    Schema.Struct({
      all: Schema.optional(Schema.Array(Schema.String)),
      projects: Schema.optional(Schema.Record(Schema.String, Schema.Array(Schema.String))),
    }),
  ),
})
type Roles = typeof Roles.Type
const NO_ROLES: Roles = { server: {}, skill: {} }

const readRoles = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [row] = yield* sql<{ value: string }>`SELECT value FROM settings WHERE key = ${KEY}`
  if (row === undefined) return NO_ROLES
  return Schema.decodeUnknownOption(Schema.fromJsonString(Roles))(row.value).pipe((found) =>
    found._tag === 'Some' ? found.value : NO_ROLES,
  )
})

/**
 * Which roles get a server or skill here: a project's own choice, else the one for every project, else `fallback`
 * (every role for the person's own; none for a repository's own). A project pressed out keeps an empty list.
 */
const rolesOf = (
  roles: Roles,
  kind: 'server' | 'skill',
  name: string,
  projectId: string | null,
  fallback: ReadonlyArray<ToolRole> = ROLES,
): ReadonlyArray<ToolRole> => {
  const kept = roles[kind][name]
  const chosen = (projectId === null ? undefined : kept?.projects?.[projectId]) ?? kept?.all
  return chosen === undefined ? fallback : ROLES.filter((role) => chosen.includes(role))
}

/** The projects a server or skill is pressed out in: whose own choice is no role at all. */
const offInOf = (roles: Roles, kind: 'server' | 'skill', name: string): Array<string> =>
  Object.entries(roles[kind][name]?.projects ?? {}).flatMap(([projectId, chosen]) => (chosen.length === 0 ? [projectId] : []))

/** What the roles of a repository's own server are kept by: never the same as a person's server of the same name. */
export const toolKey = (name: string, repository: string | null) => (repository === null ? name : `@${repository}/${name}`)

/** What the workspace keeps the key of its set-ups' marks by (`markOf`). */
const MARK_KEY = 'mcp_set_up_key'

/** The workspace's own key for its set-ups' marks, made as it is first needed. No client is given it. */
const markKey = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const read = sql<{ value: string }>`SELECT value FROM settings WHERE key = ${MARK_KEY}`
  const [kept] = yield* read
  if (kept !== undefined) return kept.value
  const made = { key: MARK_KEY, value: randomBytes(32).toString('hex'), updatedAt: yield* timestamp }
  yield* sql`INSERT INTO settings ${sql.insert(made)} ON CONFLICT (key) DO NOTHING`
  return (yield* read)[0]?.value ?? made.value
})

/** The mark of a repository's own server's set-up, as clients name it and the person's choice is kept with it (`setUpOf`). */
export const markOf = (spec: ServerSpec) => Effect.map(markKey, (key) => setUpOf(spec, key))

const writeRoles = (change: (roles: Roles) => Roles) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const next = change(yield* readRoles)
    const at = yield* timestamp
    yield* sql`
      INSERT INTO settings ${sql.insert({ key: KEY, value: JSON.stringify(next), updatedAt: at })}
      ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
  })

/** The latest choice under way for each server or skill, for every project (`null`) and for one, by its workspace's database. */
const choices = new WeakMap<SqlClient.SqlClient, Map<string, Map<string | null, symbol>>>()

/**
 * Which roles get a server or skill. A repository's own server is chosen as it is set up now: what its `.mcp.json`
 * says it runs is kept with the choice (`runs`), which holds only while it still says so (`repositoryRoles`). `seen` is
 * the set-up the person saw as they chose (a row's `setUp`): turned on as another than the file has now, or as none, it
 * is refused, and so is one the file doesn't have, each leaving what was chosen before as it was. Turning it off is always
 * taken, and reads no file. `write` is how the choice is written, such as in a transaction that says it: the file is read
 * before it, never within. Of two choices for one server, the later stands, whichever's file is read first: turned off for
 * every project, it is off in one whose own choice was still under way.
 */
export const setToolRoles = (
  kind: 'server' | 'skill',
  name: string,
  chosen: ReadonlyArray<ToolRole>,
  projectId: string | null,
  repository: string | null = null,
  seen?: string,
  write: <A, E, R>(choice: Effect.Effect<A, E, R>) => Effect.Effect<A, E | SqlError.SqlError | Schema.SchemaError, R> = (choice) => choice,
) =>
  Effect.gen(function* () {
    const own = kind === 'server' && repository !== null
    const key = toolKey(name, repository)
    const sql = yield* SqlClient.SqlClient
    const underWay = choices.get(sql) ?? new Map<string, Map<string | null, symbol>>()
    choices.set(sql, underWay)
    const at = `${kind} ${key}`
    const latest = underWay.get(at) ?? new Map<string | null, symbol>()
    underWay.set(at, latest)
    const mine = Symbol(at)
    // Off for every project clears each project's own choice, so those under way go too.
    if (own && chosen.length === 0 && projectId === null) latest.clear()
    latest.set(projectId, mine)
    const choose = Effect.gen(function* () {
      let mark: string | undefined
      if (own && chosen.length > 0) {
        const spec = (yield* repositoryServersOf(repository)).find((one) => one.name === name)
        mark = spec === undefined ? undefined : yield* markOf(spec)
        if (mark === undefined || seen !== mark)
          return yield* Effect.fail(codedError({ _tag: 'ServerRefused', why: mark === undefined ? 'not_in_repository' : 'changed', name }))
        // Chosen again, or turned off, while its file was read: that is what the person wants now.
        if (latest.get(projectId) !== mine) return
      }
      yield* write(
        writeRoles((roles) => {
          const { runs, ...before } = (roles[kind][key] ?? {}) as Roles['server'][string]
          // What was chosen for another set-up goes with it: no role of an earlier choice takes this one's, and a project it
          // is off in stays so. Turned off for every project, nothing of it is kept.
          const off = Object.fromEntries(Object.entries(before.projects ?? {}).filter(([, roles]) => roles.length === 0))
          const kept: Roles['server'][string] =
            !own || (chosen.length === 0 ? projectId !== null : runs === mark) ? before : chosen.length === 0 ? {} : { projects: off }
          const held = mark ?? (projectId === null ? undefined : runs)
          return {
            ...roles,
            [kind]: {
              ...roles[kind],
              [key]: {
                ...(projectId === null
                  ? { ...kept, all: [...chosen] }
                  : { ...kept, projects: { ...kept.projects, [projectId]: [...chosen] } }),
                ...(own && held !== undefined ? { runs: held } : {}),
              },
            },
          }
        }),
      )
    })
    yield* choose.pipe(
      Effect.ensuring(
        Effect.sync(() => {
          if (latest.get(projectId) === mine) latest.delete(projectId)
          if (latest.size === 0 && underWay.get(at) === latest) underWay.delete(at)
        }),
      ),
    )
  })

/** One project's mark pressed out (no role gets it there) or back in (its project's choice cleared, so the roles apply again). */
export const setToolInProject = (kind: 'server' | 'skill', name: string, projectId: string, on: boolean) =>
  writeRoles((roles) => {
    const kept = roles[kind][name] ?? {}
    const projects = Object.fromEntries(Object.entries(kept.projects ?? {}).filter(([id]) => id !== projectId))
    return {
      ...roles,
      [kind]: { ...roles[kind], [name]: { ...kept, projects: on ? projects : { ...projects, [projectId]: [] } } },
    }
  })

/** Where the project's repositories are on this computer, whether or not each is there now. */
const rootsKept = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ path: string }>`
      SELECT l.path FROM repository_bindings b
      JOIN projects p ON p.id = b.project_id AND p.archived_at IS NULL
      JOIN repository_locations l ON l.binding_id = b.id
        AND l.device_id = (SELECT id FROM devices ORDER BY created_at, id LIMIT 1)
      WHERE b.project_id = ${projectId} AND b.detached_at IS NULL
      ORDER BY b.created_at, b.rowid`
    return rows.map((row) => row.path)
  })

/** The project's repositories' roots on this computer: the project's own checkouts, never a pull request's. */
export const repositoryRoots = (projectId: string) => Effect.map(rootsKept(projectId), (roots) => roots.filter((path) => existsSync(path)))

/**
 * A repository's own servers, from its `.mcp.json`, the first of a name kept. Each runs a command the person hasn't
 * chosen, so it is in no role until they turn it on: ADR-097 leaves whether to trust it to the agent's own call, and
 * Althar gives it to no agent on its own. Each is started in the checkout its file is in (`cwd`).
 */
export const repositoryServersOf = (projectId: string) =>
  Effect.gen(function* () {
    const roots = yield* rootsKept(projectId)
    const read = yield* Effect.promise(() => Promise.all(roots.map(repositoryServers)))
    const found: Array<ServerSpec> = []
    for (const spec of read.flat()) if (spec.name !== 'althar' && !found.some((one) => one.name === spec.name)) found.push(spec)
    return found
  })

/**
 * The roles a repository's own server is in, in its project: those the person chose, only while it is set up as it was
 * when they chose (`setUpOf`). Their choice is of what it ran then: one whose command, arguments, environment or address
 * changed since is in no role until they turn it on again, and so is one chosen before its set-up was kept.
 */
const repositoryRoles = (
  roles: Roles,
  { name, mark }: { readonly name: string; readonly mark: string },
  project: string,
  projectId: string | null,
): ReadonlyArray<ToolRole> => {
  const key = toolKey(name, project)
  return roles.server[key]?.runs === mark ? rolesOf(roles, 'server', key, projectId, []) : []
}

/**
 * Whether the person has turned a repository's own server on in a project, as `spec` sets it up: it is in no role until
 * they do, so its command is one nobody has chosen to run. What reads it stays passive until then, and asks about the very
 * set-up it would run (`coordinator/tools/mcpAdd.ts`).
 */
export const repositoryServerOn = (spec: ServerSpec, projectId: string) =>
  Effect.map(
    Effect.all([readRoles, markOf(spec)]),
    ([roles, mark]) => repositoryRoles(roles, { name: spec.name, mark }, projectId, projectId).length > 0,
  )

/**
 * A repository's own server the person turned on for a role, which its file no longer sets up as it did then: its name,
 * its set-up's mark and what it runs now; or, where the file no longer has it (`runs` null), the mark it was turned on as.
 */
export interface ChangedServer {
  readonly name: string
  readonly setUp: string
  readonly runs: string | null
}

/**
 * Says the repository's own servers a session started without, as its servers were chosen (`sessionServers`): set up another
 * way since the person turned them on, or no longer in the file. A quiet line for each server's set-up, and for each
 * found gone, once in a thread.
 */
export const sayChangedServers = (
  place: ItemPlace,
  changed: ReadonlyArray<ChangedServer>,
  /** Its agent, as the line names it. */
  agent: string,
) =>
  Effect.gen(function* () {
    if (changed.length === 0) return
    const sql = yield* SqlClient.SqlClient
    const notices = yield* sql<{ content: string }>`
      SELECT content FROM thread_items WHERE thread_id = ${place.threadId} AND kind = 'notice'`
    const said = notices.map(({ content }) => contentOf('notice', content)?.server)
    for (const { name, setUp, runs } of changed) {
      const gone = runs === null
      if (said.some((one) => one?.name === name && one.setUp === setUp && (one.gone === true) === gone)) continue
      const description = gone
        ? 'You turned it on, and Althar no longer finds it in the repository’s .mcp.json. If it has another name there now, turn it on by that name in Settings.'
        : `Its .mcp.json isn’t known to be as it was when you turned it on. It now runs: ${runs}. Turn it on again in Settings to give it as it is now.`
      yield* addItem(place, 'notice', {
        source: 'runtime',
        severity: 'info',
        title: `${agent} started without the repository’s ${name} server.`,
        description,
        server: { name, setUp, ...(gone ? { gone } : {}) },
      })
    }
  })

/** Whether an agent that runs a server is signed in to it, as its own check last said; unknown for one that doesn't run it. */
export const signInOf = (health: HealthRecord, spec: ServerSpec | undefined, agent: SyncedAgent): ToolSignIn => {
  if (spec === undefined) return 'unknown'
  const entry = health.servers[spec.name]?.[agent]
  if (entry?.status === 'needs-auth') return 'no'
  if (entry?.signIn !== undefined) return entry.signIn
  return entry?.status === 'connected' ? (spec.url === undefined ? 'none' : 'yes') : 'unknown'
}

/** The latest failed start among the agents that run a server, in their words. */
const failedOf = (health: HealthRecord, name: string, agents: ReadonlyArray<SyncedAgent>): ToolFailure | null =>
  agents
    .flatMap((agent) => {
      const entry = health.servers[name]?.[agent]
      return entry?.status === 'failed' ? [{ agent, why: entry.why ?? 'It didn’t start.', at: entry.at }] : []
    })
    .reduce<ToolFailure | null>((latest, each) => (latest === null || each.at > latest.at ? each : latest), null)

/** A skill's failure as its tile shows it: one that leaves it out first, then one that loads it without what its frontmatter sets. */
const skillFailureOf = (parts: ReadonlyArray<Part>): Part | undefined => parts.find((part) => !part.loads) ?? parts[0]

/** The same file whichever way it is named. */
const realOf = (path: string) => {
  try {
    return realpathSync(path)
  } catch {
    return path
  }
}

/**
 * Each of the person's own skill tiles with why an agent doesn't load it, and the skills' failures no tile shows. A
 * tile is of the one file it shows (its `home`, in an agent's own folder): a failure of another file of the same name,
 * a copy in Codex's home or one under a tile of Althar's store, keeps its own row in the rest of the setup, as does a
 * second failure of the file beside the one its tile shows.
 */
const withSkillFailures = (
  io: mcp.SyncIo & skills.SkillIo,
  rows: ReadonlyArray<ToolRow>,
  parts: ReadonlyArray<Part>,
): { readonly rows: Array<ToolRow>; readonly unmatched: ReadonlyArray<Part> } => {
  const failing = parts.filter((part) => part.kind === 'skill')
  if (failing.length === 0) return { rows: [...rows], unmatched: [] }
  const folders = skills.skillFolders(io)
  const realFile = new Map(failing.map((part) => [part, realOf(part.file)]))
  const placed = new Set<Part>()
  const marked = rows.map((row) => {
    if (row.repository !== null) return row
    const agent = SYNCED_AGENTS.find((one) => row.home === `${keeperOf(one).skills.named}/${row.name}`)
    if (agent === undefined) return row
    const file = realOf(join(folders[agent], row.name, 'SKILL.md'))
    const shown = skillFailureOf(failing.filter((part) => realFile.get(part) === file))
    if (shown === undefined) return row
    placed.add(shown)
    return { ...row, failed: { agent: shown.by, why: shown.why, at: shown.at, ...(shown.loads ? { loads: true } : {}) } }
  })
  return { rows: marked, unmatched: failing.filter((part) => !placed.has(part)) }
}

const NO_SIGN_IN: ToolRow['signIn'] = eachSynced(() => 'unknown')

/** Where the person's agents' commands are, beside the PATH Althar was started with, which an app opened from the Dock lacks. */
const agentPath = (homeDir: string, path: string | undefined) =>
  [
    path ?? '',
    join(homeDir, '.local', 'bin'),
    join(homeDir, '.opencode', 'bin'),
    join(homeDir, '.bun', 'bin'),
    join(homeDir, '.npm-global', 'bin'),
    '/opt/homebrew/bin',
    '/usr/local/bin',
  ]
    .filter((one) => one !== '')
    .join(delimiter)

/** The variables that move where an agent keeps its settings: a command sync runs sees only those its settings were read by. */
const PLACES = ['CODEX_HOME', 'XDG_CONFIG_HOME', 'CLAUDE_CONFIG_DIR', 'OPENCODE_CONFIG', 'OPENCODE_CONFIG_DIR'] as const

/**
 * The environment an agent's command runs in, as sync writes through it: the
 * same home and the same places its settings were read from (`env`), so a
 * write lands in the file that was read, never one an inherited `CODEX_HOME`
 * or another home names.
 */
export const commandEnv = (
  homeDir: string,
  env: Readonly<Record<string, string | undefined>>,
  inherited: Readonly<Record<string, string | undefined>> = process.env,
): Record<string, string> => {
  const kept = Object.entries(inherited).filter(([key]) => !(PLACES as ReadonlyArray<string>).includes(key) && key !== 'HOME')
  const places = PLACES.flatMap((key) => (env[key] === undefined ? [] : [[key, env[key]] as const]))
  const defined = (entries: ReadonlyArray<readonly [string, string | undefined]>) =>
    entries.flatMap(([key, value]) => (value === undefined ? [] : [[key, value] as const]))
  return {
    ...Object.fromEntries(defined(kept)),
    ...Object.fromEntries(defined(places)),
    HOME: homeDir,
    // Windows' name for it, which is what a program there goes by.
    ...(inherited['USERPROFILE'] === undefined ? {} : { USERPROFILE: homeDir }),
    // Codex's home where its settings were read: the configured one, else the home's own.
    CODEX_HOME: env['CODEX_HOME'] || join(homeDir, '.codex'),
    PATH: agentPath(homeDir, env['PATH'] ?? inherited['PATH']),
  }
}

/** The agent a command writes through, by its program: one that keeps its servers through its own command. */
const writtenBy = (command: string) =>
  SYNCED_AGENTS.map(keeperOf).find((keeper) => keeper.program === command && keeper.keeps.kind === 'command')

/** Where one of the agents' own commands is, as Althar runs that agent; null to run it by its name. */
export type CommandAt = (command: string) => string | null

/**
 * Runs one of the person's agents' own commands, as sync writes through them; one that isn't on this computer says so.
 * `at` says where the agent's program is, as its sessions run it (`commandsAt`): a home has Althar's copy of Claude
 * Code or Codex, which is on no PATH, and its own command must still be the one that writes its settings.
 */
export const runIn =
  (homeDir: string, env: Readonly<Record<string, string | undefined>> = process.env, at: CommandAt = () => null): mcp.Run =>
  (command, args) =>
    new Promise((resolve) => {
      execFile(at(command) ?? command, [...args], { timeout: 60_000, env: commandEnv(homeDir, env) }, (error, stdout, stderr) => {
        if (error !== null && (error as NodeJS.ErrnoException).code === 'ENOENT')
          return resolve({
            code: 127,
            output: `Its \`${command}\` command isn’t on this computer, so ${writtenBy(command)?.name ?? command} wasn’t changed.`,
          })
        resolve({ code: error === null ? 0 : typeof error.code === 'number' ? error.code : 1, output: `${stdout}${stderr}` })
      })
    })

/** Where one of the agents' own commands is, as its sessions find it, out on the device too; null where it is nowhere. */
export type LocatedAt = (command: string) => Located | null

/** The agent whose own command it is, in the registry given: undefined for one that isn't an agent's. */
const definitionOf = (command: string, agents: typeof registry) => {
  const keeper = SYNCED_AGENTS.map(keeperOf).find((one) => one.program === command)
  return keeper === undefined ? undefined : agents[keeper.agent]
}

/** Where each agent's own command is, as its sessions find it (`Installs`): the person's install, else the copy Althar downloaded or ships. */
export const locatedAt =
  (installs: Pick<Installs['Service'], 'locate'>): LocatedAt =>
  (command) => {
    const definition = definitionOf(command, registry)
    return definition === undefined ? null : installs.locate(definition)
  }

/**
 * Where a setup check asks one of the agents' own commands: the copy its sessions run. That is the one found
 * (`locatedAt`), but where it is out on the device and what its sessions drive doesn't run a copy out there
 * (`AgentCli.drivesOutThere`, as `usingLocated` reads it): they run the one beside their adapter, which ships with
 * Althar, and so does the check, where there is one.
 */
export const sessionsCopyAt =
  (installs: Pick<Installs['Service'], 'locate'>, agents: typeof registry = registry): LocatedAt =>
  (command) => {
    const definition = definitionOf(command, agents)
    const found = definition === undefined ? null : installs.locate(definition)
    const cli = definition?.cli
    if (found?.out === undefined || cli?.drivesOutThere === true) return found
    const bundled = cli?.bundled?.() ?? null
    return bundled === null ? found : { command: bundled, whose: 'bundled' }
  }

/**
 * Where each agent's own command is, as sync runs it (`locatedAt`). One found on the PATH is run by its name, as
 * before; one out on a Flatpak's device, or nowhere, by its name too, which says it isn't here.
 */
export const commandsAt = (installs: Pick<Installs['Service'], 'locate'>): CommandAt => {
  const located = locatedAt(installs)
  return (command) => {
    const found = located(command)
    return found === null || found.out !== undefined ? null : found.command
  }
}

/** The most a command a setup check talks to may print, and how long it is given to answer. */
const PRINTED_AT_MOST = 4 * 1024 * 1024
const CONVERSE_FOR = 30_000

/**
 * Talks to one of the person's agents' own commands, as a setup check asks it what it loads (`setupHealth.ts`): where
 * its sessions find it (`located`), out on the device too, in an empty folder of its own under `under` (Althar's own
 * folder, which the device sees at its own path), in the same environment sync runs them in, stopped once it has said
 * enough or its time is up. What it prints is read as text across its pieces, a character split between two never
 * broken. One that isn't on this computer gives undefined.
 */
export const converseIn =
  (
    homeDir: string,
    env: Readonly<Record<string, string | undefined>> = process.env,
    under: string = tmpdir(),
    located: LocatedAt = () => null,
  ): Converse =>
  async (command, args, lines, done, extra = {}) => {
    let cwd: string
    try {
      await mkdir(under, { recursive: true })
      cwd = await mkdtemp(join(under, 'setup-check-'))
    } catch {
      return undefined
    }
    const runs = { ...commandEnv(homeDir, env), ...extra }
    const found = located(command)
    const named = { command: found?.command ?? command, args: [...args] }
    // A copy out on the device (a Flatpak's host) is run there, in the same folder, with what this assembled.
    const launched = found?.out === undefined ? named : found.out(named)({ cwd, env: runs })
    const printed = await new Promise<string | undefined>((resolve) => {
      const decoder = new StringDecoder('utf8')
      let said = ''
      let settled = false
      const child = spawn(launched.command, [...launched.args], { cwd, env: runs, stdio: ['pipe', 'pipe', 'ignore'] })
      const finish = (value: string | undefined) => {
        if (settled) return
        settled = true
        clearTimeout(timer)
        child.kill()
        resolve(value === undefined ? undefined : value + decoder.end())
      }
      // oxlint-disable-next-line althar/one-clock -- a child's time to answer is kept by Node, outside any effect.
      const timer = setTimeout(() => finish(said), CONVERSE_FOR)
      child.on('error', (error: NodeJS.ErrnoException) => finish(error.code === 'ENOENT' ? undefined : said))
      child.on('close', () => finish(said))
      child.stdin.on('error', () => undefined)
      child.stdout.on('data', (chunk: Buffer) => {
        said += decoder.write(chunk)
        if (said.length > PRINTED_AT_MOST || done(said)) finish(said)
      })
      // Its input stays open: Claude Code in print mode stops reading at its end, before it has answered.
      child.stdin.write(
        lines(cwd)
          .map((line) => `${line}\n`)
          .join(''),
      )
    })
    await Effect.runPromise(cleanUp(cwd, 'the empty folder a setup check ran in'))
    return printed
  }

const ioOf = (configs: NonNullable<RuntimeOptions['agentConfigs']>, now: string, at: CommandAt): mcp.SyncIo & skills.SkillIo => ({
  home: { homeDir: configs.homeDir, env: configs.env ?? process.env },
  homeDir: configs.homeDir,
  env: configs.env ?? process.env,
  folder: configs.folder,
  run: configs.run ?? runIn(configs.homeDir, configs.env ?? process.env, at),
  now: () => now,
})

/** Where the agents' own commands are, as this runtime finds the agents; by their names where it finds none. */
const commandsHere = Effect.map(Effect.serviceOption(Installs), (installs): CommandAt =>
  Option.isSome(installs) ? commandsAt(installs.value) : () => null,
)

/**
 * How a setup check talks to the person's agents here (`converseIn`): the copies their sessions run (`sessionsCopyAt`),
 * else their commands by their names; the runtime's own where it was given one.
 */
export const setupConverse = Effect.gen(function* () {
  const configs = (yield* RuntimeConfig).agentConfigs
  if (configs === undefined) return undefined
  if (configs.converse !== undefined) return configs.converse
  const installs = yield* Effect.serviceOption(Installs)
  return converseIn(
    configs.homeDir,
    configs.env ?? process.env,
    configs.folder,
    Option.isSome(installs) ? sessionsCopyAt(installs.value) : () => null,
  )
})

/** The runtime's sync io, where it has one; the time it keeps is the runtime's clock's. */
export const syncIo = Effect.gen(function* () {
  const config = yield* RuntimeConfig
  if (config.agentConfigs === undefined) return undefined
  return ioOf(config.agentConfigs, yield* timestamp, yield* commandsHere)
})

/** What a setup check reads and talks to here, as at the moment it runs (`SetupHealth`); none where this runtime doesn't read the person's agents. */
export const setupTalk: Effect.Effect<SetupTalk | undefined, never, RuntimeConfig> = Effect.gen(function* () {
  const io = yield* syncIo
  const converse = yield* setupConverse
  return io === undefined || converse === undefined ? undefined : { io, converse }
})

const settleOf = (settle: mcp.Settle): SyncSettle =>
  settle.kind === 'differs'
    ? { kind: 'differs', name: settle.server, ways: settle.ways }
    : settle.kind === 'cant'
      ? { kind: 'cant', name: settle.server, agent: settle.agent, why: settle.why }
      : settle.kind === 'signIn'
        ? { kind: 'signIn', name: settle.server, agents: settle.agents }
        : settle

const hereOf = (here: mcp.Here | skills.SkillHere): ToolHere => (here === 'linked' ? 'added' : here)

/** What a skill's `SKILL.md` frontmatter says of it: what it is for, and the name it gives itself. */
const frontOf = (folder: string): { readonly about: string; readonly called: string | undefined } => {
  try {
    const data = parseFrontmatter(readFileSync(join(folder, 'SKILL.md'), 'utf8'))?.data
    const said = (key: string) => (typeof data?.[key] === 'string' ? data[key].trim() : '')
    return { about: said('description'), called: said('name') || undefined }
  } catch {
    return { about: '', called: undefined }
  }
}

/** The skill folders under one folder: each with a `SKILL.md`, a link to one followed. */
const skillFoldersIn = (folder: string): ReadonlyArray<{ readonly name: string; readonly real: string }> => {
  try {
    return readdirSync(folder).flatMap((name) => {
      try {
        const real = realpathSync(join(folder, name))
        return existsSync(join(real, 'SKILL.md')) ? [{ name, real }] : []
      } catch {
        return []
      }
    })
  } catch {
    return []
  }
}

/**
 * The skills of the plugins Claude Code has on (`enabledPlugins` in its `settings.json`), from where each is
 * installed (`plugins/installed_plugins.json`): each `skills/<name>/SKILL.md`, which Claude Code calls
 * `<plugin>:<name>`. A plugin whose manifest puts its skills elsewhere isn't read. Claude Code alone loads them.
 */
const pluginSkills = (homeDir: string): ReadonlyArray<{ readonly plugin: string; readonly name: string; readonly real: string }> => {
  const read = (path: string): unknown => {
    try {
      return JSON.parse(readFileSync(path, 'utf8'))
    } catch {
      return undefined
    }
  }
  const fields = (value: unknown) =>
    typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Readonly<Record<string, unknown>>) : {}
  const claude = join(homeDir, '.claude')
  const enabled = fields(fields(read(join(claude, 'settings.json'))).enabledPlugins)
  const installed = fields(fields(read(join(claude, 'plugins', 'installed_plugins.json'))).plugins)
  return Object.entries(installed).flatMap(([key, entries]) => {
    if (enabled[key] !== true) return []
    const plugin = key.split('@')[0] ?? key
    // One install for each scope it was installed in (version 2), or the one (version 1).
    const at = (Array.isArray(entries) ? entries : [entries])
      .map((entry) => fields(entry).installPath)
      .find((path) => typeof path === 'string')
    return typeof at === 'string' ? skillFoldersIn(join(at, 'skills')).map((one) => ({ plugin, ...one })) : []
  })
}

/** A skill as Settings lists it, and what holding it back needs: the name its `SKILL.md` gives it, and whether only Althar's store has it. */
interface SkillFound {
  readonly row: ToolRow
  readonly called: string | undefined
  readonly storeOnly: boolean
}

const STORE = 'Althar’s store'

/** The same in each of the person's agents. */
const everyAgent = (here: ToolHere): ToolRow['here'] => eachSynced(() => here)

/**
 * The person's skills, as one list (ADR-097, "Skills"): those in their agents' own folders, each as sync sees it;
 * those of Claude Code's plugins; those in Althar's store, added from GitHub or on their own, which Althar gives each
 * session itself; and each project's repositories' own `.claude/skills`. One in the store and in an agent's folder
 * by the same name is one, the store's: that is the one a session is given. Which roles get each is the person's,
 * every role unless they changed it; one in the store is in none while it is off. `about` reads each `SKILL.md`.
 */
export const skillsFound = (io: mcp.SyncIo & skills.SkillIo, roles: Roles, projectId: string | null, store: string | undefined) =>
  Effect.gen(function* () {
    const record = skills.readSkillRecord(io)
    const plan = skills.planSkills(io, record)
    const folders = skills.skillFolders(io)
    const person = (name: string, here: ToolRow['here'], sources: Array<ToolSource>, home: string, folder: string | undefined) => {
      const front = folder === undefined ? { about: '', called: undefined } : frontOf(folder)
      return {
        row: {
          name,
          about: front.about,
          sources,
          roles: [...rolesOf(roles, 'skill', name, projectId)],
          here,
          offIn: offInOf(roles, 'skill', name),
          repository: null,
          way: 'command',
          signIn: NO_SIGN_IN,
          failed: null,
          home,
          from: null,
        },
        called: front.called,
        storeOnly: false,
      } satisfies SkillFound
    }
    const found = new Map<string, SkillFound>()
    for (const name of Object.keys(plan.here)) {
      // Where it is the person's own: not where sync linked it in, which shows as added.
      const where = SYNCED_AGENTS.filter(
        (agent) =>
          existsSync(join(folders[agent], name, 'SKILL.md')) && !record.linked.some((each) => each.agent === agent && each.name === name),
      )
      const first = where[0]
      found.set(
        name,
        person(
          name,
          Object.fromEntries(SYNCED_AGENTS.map((agent) => [agent, hereOf(plan.here[name]![agent])])) as ToolRow['here'],
          where.map((agent): ToolSource => ({ from: agent, where: keeperOf(agent).skills.named })),
          first === undefined ? '' : `${keeperOf(first).skills.named}/${name}`,
          first === undefined ? undefined : realpathSync(join(folders[first], name)),
        ),
      )
    }
    for (const one of pluginSkills(io.homeDir)) {
      const name = `${one.plugin}:${one.name}`
      if (found.has(name)) continue
      // Sync leaves a plugin's skills to the plugin: an agent that takes no plugin's skills can't be given them. Claude Code
      // calls it by its plugin's name, whatever its SKILL.md says.
      const row = person(
        name,
        eachSynced((agent) => (keeperOf(agent).skills.plugins ? 'in' : 'cant')),
        [{ from: 'plugin', where: one.plugin }],
        `the ${one.plugin} plugin`,
        one.real,
      )
      found.set(name, { ...row, called: undefined })
    }
    if (store !== undefined) {
      const listed = yield* listInstalls(store).pipe(Effect.orElseSucceed(() => []))
      for (const one of listed) {
        if (!one.ok) continue
        const { install } = one
        const about = yield* describeInstall(store, install).pipe(
          Effect.map((view) => view.description ?? ''),
          Effect.orElseSucceed(() => ''),
        )
        const theirs = found.get(install.id)
        found.set(install.id, {
          row: {
            name: install.id,
            about: about || (theirs?.row.about ?? ''),
            sources: [{ from: 'althar', where: STORE }, ...(theirs?.row.sources ?? [])],
            // On while any role gets it: off, it is in none.
            roles: install.active ? [...rolesOf(roles, 'skill', install.id, projectId)] : [],
            // Althar gives it to each session itself, whichever agent runs it.
            here: everyAgent('in'),
            offIn: offInOf(roles, 'skill', install.id),
            repository: null,
            way: 'command',
            signIn: NO_SIGN_IN,
            failed: null,
            home: STORE,
            from:
              // A skill's source in the store, where it was added from, and no connection's host.
              // oxlint-disable-next-line althar/no-host-names
              install.source === 'github' && install.repo !== undefined && install.sha !== undefined
                ? { repo: install.repo, subpath: install.subpath ?? '', ref: install.ref ?? install.sha, sha: install.sha }
                : null,
          },
          called: theirs?.called,
          storeOnly: theirs === undefined,
        })
      }
    }
    const rows = [...found.values()].toSorted((a, b) => a.row.name.localeCompare(b.row.name))
    // Each project's repositories' own, which Claude Code and OpenCode load from the checkout; Codex reads only `.agents/skills`.
    for (const project of yield* projectsOf(projectId)) {
      const seen = new Set<string>()
      for (const root of yield* repositoryRoots(project))
        for (const one of skillFoldersIn(join(root, '.claude', 'skills'))) {
          if (seen.has(one.name)) continue
          seen.add(one.name)
          const front = frontOf(one.real)
          rows.push({
            row: {
              name: one.name,
              about: front.about,
              sources: [{ from: 'repository', where: '.claude/skills' }],
              // Every role unless the person changed it: the agent loads it from the checkout whatever Althar says.
              roles: [...rolesOf(roles, 'skill', toolKey(one.name, project), projectId)],
              here: eachSynced((agent) => (keeperOf(agent).skills.repository ? 'in' : 'cant')),
              offIn: [],
              repository: project,
              way: 'command',
              signIn: NO_SIGN_IN,
              failed: null,
              home: `.claude/skills/${one.name}`,
              from: null,
            },
            called: front.called,
            storeOnly: false,
          })
        }
    }
    return rows
  })

/** The projects whose repositories' own are listed: the one Settings is open on, or every one. */
const projectsOf = (projectId: string | null) =>
  Effect.gen(function* () {
    if (projectId !== null) return [projectId]
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{ id: string }>`SELECT id FROM projects WHERE archived_at IS NULL ORDER BY created_at, id`).map((row) => row.id)
  })

/** The person's skills a session of this role in this project isn't given: by name, and as its agent holds each back. */
export interface HeldSkills {
  /** Every one held: Althar's own selection leaves these out. */
  readonly names: ReadonlySet<string>
  /** Those its agent loads from its own folders, its plugins or the repository, to hold back there (`heldSkills.ts`). */
  readonly agent: ReadonlyArray<HeldSkill>
}

const NONE_HELD: HeldSkills = { names: new Set(), agent: [] }

/**
 * The skills a session of this role, in this project, isn't given (ADR-097): each whose roles here leave the role out,
 * a project pressed out included. Nothing where the runtime reads none of the person's agents; one that can't be
 * read holds nothing back, as a session is never kept from starting for it.
 */
export const heldSkillsFor = (role: ToolRole, projectId: string) =>
  Effect.gen(function* () {
    const config = yield* RuntimeConfig
    if (config.agentConfigs === undefined) return NONE_HELD
    const io = ioOf(config.agentConfigs, yield* timestamp, yield* commandsHere)
    const held = (yield* skillsFound(io, yield* readRoles, projectId, config.skills?.root)).filter((one) => !one.row.roles.includes(role))
    return {
      names: new Set(held.map((one) => one.row.name)),
      agent: held.flatMap((one): ReadonlyArray<HeldSkill> =>
        one.storeOnly
          ? []
          : [{ name: one.row.name, ...(one.called === undefined || one.called === one.row.name ? {} : { called: one.called }) }],
      ),
    } satisfies HeldSkills
  }).pipe(Effect.catch(() => Effect.succeed(NONE_HELD)))

/**
 * Which roles get one of the person's skills (`SetToolRoles` for a skill). One in Althar's store is on while any
 * role gets it: the roles chosen for every project turn it on or off there too, refused in words for one never
 * reviewed. Says the store's change, where it made one, for the record of the person's act (`skill.turned_on`,
 * `skill.turned_off`). Any other is only its roles, a repository's own under `@<projectId>/<name>`.
 */
export const setSkillRoles = (
  store: { readonly root: string } | undefined,
  name: string,
  chosen: ReadonlyArray<ToolRole>,
  projectId: string | null,
  repository: string | null,
) =>
  Effect.gen(function* () {
    const listed = repository !== null || store === undefined ? [] : yield* listInstalls(store.root)
    const install = listed.flatMap((one) => (one.ok && one.install.id === name ? [one.install] : []))[0]
    if (store === undefined || install === undefined || projectId !== null) {
      yield* setToolRoles('skill', name, chosen, projectId, repository)
      return undefined
    }
    const active = chosen.length > 0
    const changed = active === install.active ? undefined : yield* setActive(store.root, name, active)
    // Off, it goes back to every role for when it is turned on again; on, with the roles chosen.
    if (active) yield* setToolRoles('skill', name, chosen, null)
    else
      yield* writeRoles((roles) => {
        const { all: _all, ...kept } = roles.skill[name] ?? {}
        return { ...roles, skill: { ...roles.skill, [name]: kept } }
      })
    return changed === undefined ? undefined : { id: changed.id, active: changed.active, treeHash: changed.treeHash }
  })

/** Takes what was kept of a skill's roles out, for one taken out of Althar's store, so no other takes them up by its name. */
export const forgetSkillRoles = (name: string) =>
  writeRoles((roles) => ({ ...roles, skill: Object.fromEntries(Object.entries(roles.skill).filter(([key]) => key !== name)) }))

/**
 * Brings the person's agents in step where a switch is on: as Settings reads
 * them, and as a session starts, which is when an agent reads its settings.
 * What can't be done is kept, and said in Settings.
 */
export const refresh = (io: mcp.SyncIo & skills.SkillIo) =>
  Effect.promise(async () => {
    if (mcp.readRecord(io).on) await mcp.reconcile(io)
    if (skills.readSkillRecord(io).on) await mcp.serialized(io, () => skills.reconcileSkills(io))
  })

/** What Settings shows: the person's servers and skills, with the roles each gets here, and how sync stands. */
export const agentTools = (projectId: string | null) =>
  Effect.gen(function* () {
    const io = yield* syncIo
    const empty: SyncView = { on: false, settle: [], since: [], targets: [], errors: [] }
    if (io === undefined)
      return {
        enabled: false,
        servers: [],
        skills: [],
        serverSync: empty,
        skillSync: empty,
        places: [],
        checkedAt: null,
        setup: [],
      } satisfies AgentTools
    // While a switch is on, what the person changed in their agents since is brought in step as Settings reads them.
    yield* refresh(io)
    const roles = yield* readRoles
    const { record, plan } = mcp.syncState(io)
    const agents = plan.agents
    const health = readHealth(io)
    const servers: Array<ToolRow> = Object.keys(plan.here).map((name) => {
      const found = agents.flatMap((agent) => {
        const spec = agent.servers.find((server) => server.name === name)
        return spec === undefined ? [] : [{ agent: agent.agent, spec }]
      })
      const specIn = (agent: SyncedAgent) => found.find((one) => one.agent === agent)?.spec
      return {
        name,
        about: found[0] === undefined ? '' : runsOf(mask(found[0].spec)),
        sources: found.map(({ agent }): ToolSource => ({ from: agent, where: keeperOf(agent).file })),
        roles: [...rolesOf(roles, 'server', name, projectId)],
        here: Object.fromEntries(SYNCED_AGENTS.map((agent) => [agent, hereOf(plan.here[name]![agent])])) as ToolRow['here'],
        offIn: offInOf(roles, 'server', name),
        repository: null,
        way: found[0]?.spec.url === undefined ? 'command' : 'address',
        signIn: Object.fromEntries(SYNCED_AGENTS.map((agent) => [agent, signInOf(health, specIn(agent), agent)])) as ToolRow['signIn'],
        failed: failedOf(
          health,
          name,
          found.map((one) => one.agent),
        ),
        home: null,
        from: null,
      }
    })
    // Each project's repositories' own servers: in no role until the person turns them on, there only.
    const projectIds =
      projectId === null
        ? (yield* (yield* SqlClient.SqlClient)<{
            id: string
          }>`SELECT id FROM projects WHERE archived_at IS NULL ORDER BY created_at, id`).map((row) => row.id)
        : [projectId]
    for (const project of projectIds)
      for (const spec of yield* repositoryServersOf(project)) {
        const mark = yield* markOf(spec)
        servers.push({
          name: spec.name,
          about: runsOf(mask(spec)),
          sources: [{ from: 'repository', where: '.mcp.json' }],
          roles: [...repositoryRoles(roles, { name: spec.name, mark }, project, projectId)],
          setUp: mark,
          // Sync never carries a repository's own: it is in none of the person's agents' files.
          here: eachSynced(() => 'missing'),
          offIn: [],
          repository: project,
          way: spec.url === undefined ? 'command' : 'address',
          signIn: NO_SIGN_IN,
          failed: null,
          home: null,
          from: null,
        })
      }
    const serverSync: SyncView = {
      on: record.on,
      settle: plan.settle.map(settleOf),
      since: record.since.map((each) => ({
        id: each.id,
        at: each.at,
        name: each.server,
        kind: each.kind,
        from: each.from,
        to: [...each.to],
        undone: each.undone === true,
      })),
      targets: SYNCED_AGENTS.map((agent) => ({
        agent,
        where: agents.find((each) => each.agent === agent)?.file ?? keeperOf(agent).file,
        adds: record.on
          ? record.added.filter((each) => each.agent === agent).map((each) => each.spec.name)
          : plan.adds.filter((each) => each.agent === agent).map((each) => each.spec.name),
        out: [...record.keptOut[agent]],
      })),
      errors: [...(record.errors ?? [])],
    }
    const skillRecord = skills.readSkillRecord(io)
    const skillPlan = skills.planSkills(io, skillRecord)
    // What the last setup check found, as it kept it: nothing is walked or parsed here (`setupHealth.ts`).
    const parts = readSetup(io).parts ?? []
    const { rows: skillRows, unmatched } = withSkillFailures(
      io,
      (yield* skillsFound(io, roles, projectId, (yield* RuntimeConfig).skills?.root)).map((one) => one.row),
      parts,
    )
    const skillSync: SyncView = {
      on: skillRecord.on,
      settle: skillPlan.settle.map((each) => ({
        kind: 'differs',
        name: each.skill,
        ways: each.versions.map((version) => ({ agent: version.agent, runs: version.real.replace(io.homeDir, '~') })),
      })),
      since: [],
      // An agent that reads the others' folders too is never linked into: its skills come through theirs.
      targets: SYNCED_AGENTS.filter((agent) => keeperOf(agent).skills.alsoReads.length === 0).map((agent) => ({
        agent,
        where: keeperOf(agent).skills.named,
        adds: skillRecord.on
          ? skillRecord.linked.filter((each) => each.agent === agent).map((each) => each.name)
          : skillPlan.links.filter((each) => each.agent === agent).map((each) => each.name),
        out: [...skillRecord.keptOut[agent]],
      })),
      errors: [...(skillRecord.errors ?? [])],
    }
    const places = SYNCED_AGENTS.map((agent) => ({
      agent,
      file: agents.find((each) => each.agent === agent)?.file ?? keeperOf(agent).file,
      folder: keeperOf(agent).skills.named,
    }))
    return {
      enabled: true,
      servers,
      skills: skillRows,
      serverSync,
      skillSync,
      places,
      checkedAt: health.checkedAt,
      // A skill's is on its own tile, where the person looks for it; one of a file no tile is of is listed with the rest.
      setup: parts
        .filter((part) => part.kind !== 'skill' || unmatched.includes(part))
        .map(({ at: _at, file: _file, ...part }): SetupPart => part),
    } satisfies AgentTools
  })

/** Expands a reference to a variable from the environment Althar runs in; undefined where it names one that isn't set. */
const expand = (value: string): string | undefined => {
  const bearer = /^Bearer\s+(.*)$/i.exec(value)
  const name = referenceOf(bearer?.[1] ?? value)
  if (name === undefined) return value
  const found = process.env[name]
  return found === undefined ? undefined : bearer === null ? found : `Bearer ${found}`
}

export const expanded = (values: Readonly<Record<string, string>> | undefined) =>
  Object.fromEntries(
    Object.entries(values ?? {}).flatMap(([key, value]) => {
      const found = expand(value)
      return found === undefined ? [] : [[key, found]]
    }),
  )

/** A server as a session takes it; none for one it can't call (an SSE server, which ACP gives no way to). */
const sessionServer = (spec: ServerSpec): McpServer | undefined =>
  spec.transport === 'stdio'
    ? {
        type: 'stdio',
        name: spec.name,
        command: spec.command ?? '',
        args: spec.args ?? [],
        env: expanded(spec.env),
        ...(spec.cwd === undefined ? {} : { cwd: spec.cwd }),
      }
    : spec.transport === 'http'
      ? {
          type: 'http',
          name: spec.name,
          url: spec.url ?? '',
          headers: {
            ...expanded(spec.headers),
            ...(spec.tokenVariable !== undefined && process.env[spec.tokenVariable] !== undefined
              ? { Authorization: `Bearer ${process.env[spec.tokenVariable]}` }
              : {}),
          },
        }
      : undefined

/** A server with the variables its references name filled in from Althar's environment, as Althar's own check starts it. */
export const expandedSpec = (spec: ServerSpec): ServerSpec => {
  const { tokenVariable, env, headers, ...rest } = spec
  const token = tokenVariable === undefined ? undefined : process.env[tokenVariable]
  const filled = { ...expanded(headers), ...(token === undefined ? {} : { Authorization: `Bearer ${token}` }) }
  return {
    ...rest,
    ...(env === undefined ? {} : { env: expanded(env) }),
    ...(Object.keys(filled).length === 0 ? {} : { headers: filled }),
  }
}

/**
 * The person's servers a session of this role, in this project, is given
 * (ADR-097): each found in one of their agents' settings, whichever, on there,
 * and ticked for the role. Codex and OpenCode have their own switched off by
 * name as they start, and Claude Code loads only what it is given, so a
 * session gets exactly these, beside Althar's own, whichever agent it runs.
 * Then the project's repositories' own, those the person turned on for the
 * role as they are set up now (`repositoryRoles`), read from the project's own checkouts; `ownRepository` false gives
 * none of them, for a review of a pull request from outside the project.
 * `changed`, those turned on for the role and left out, for being set up
 * another way since or no longer in the file, from the same read of it.
 */
export const sessionServers = (role: ToolRole, projectId: string, http: boolean, ownRepository = true) =>
  Effect.gen(function* () {
    const config = yield* RuntimeConfig
    if (config.agentConfigs === undefined) return { given: [], changed: [] }
    // A session starting is when its agent reads its settings: the person's agents are brought in step meanwhile, not waited on.
    yield* Effect.forkDetach(refresh(ioOf(config.agentConfigs, yield* timestamp, yield* commandsHere)))
    const ofRepository: Array<{ readonly spec: ServerSpec; readonly mark: string }> = []
    if (ownRepository) for (const spec of yield* repositoryServersOf(projectId)) ofRepository.push({ spec, mark: yield* markOf(spec) })
    // Read once the files are: what the person turned off while one was slow to read isn't given.
    const roles = yield* readRoles
    const home = { homeDir: config.agentConfigs.homeDir, env: config.agentConfigs.env ?? process.env }
    const seen = new Set<string>()
    const given: Array<McpServer> = []
    const changed: Array<ChangedServer> = []
    // The programs of every server this project's sessions get, whatever the role, as they start them: what its workers
    // look for ahead of a start. A repository's own runs in its checkout, which no worker has.
    const programs: Array<string> = []
    const give = (spec: ServerSpec, its: ReadonlyArray<ToolRole>) => {
      if (its.length === 0) return
      const server = sessionServer(spec)
      const program = server?.type === 'stdio' && server.cwd === undefined ? programOf(server.command) : undefined
      if (program !== undefined) programs.push(program)
      if (server !== undefined && its.includes(role) && (server.type === 'stdio' || http)) given.push(server)
    }
    for (const agent of SYNCED_AGENTS)
      for (const spec of agentServers(agent, home).servers) {
        if (seen.has(spec.name) || spec.name === 'althar') continue
        seen.add(spec.name)
        if (spec.off !== true) give(spec, rolesOf(roles, 'server', spec.name, projectId))
      }
    if (ownRepository) {
      for (const { spec, mark } of ofRepository) {
        // One of the person's own of the same name is theirs: a session gets one server by a name.
        if (seen.has(spec.name)) continue
        seen.add(spec.name)
        const its = repositoryRoles(roles, { name: spec.name, mark }, projectId, projectId)
        give(spec, its)
        if (its.length === 0 && rolesOf(roles, 'server', toolKey(spec.name, projectId), projectId, []).includes(role))
          changed.push({ name: spec.name, setUp: mark, runs: runsOf(mask(spec)) })
      }
      // Those turned on that this read of the file no longer has.
      const prefix = toolKey('', projectId)
      for (const [key, kept] of Object.entries(roles.server)) {
        const name = key.slice(prefix.length)
        if (!key.startsWith(prefix) || seen.has(name)) continue
        if (rolesOf(roles, 'server', key, projectId, []).includes(role)) changed.push({ name, setUp: kept.runs ?? '', runs: null })
      }
    }
    config.workers?.wantServerPrograms?.(programs)
    return { given, changed }
  }).pipe(Effect.catch(() => Effect.succeed({ given: [] as ReadonlyArray<McpServer>, changed: [] as ReadonlyArray<ChangedServer> })))

/** The servers alone a session of this role is given (`sessionServers`). */
export const serversFor = (role: ToolRole, projectId: string, http: boolean, ownRepository = true) =>
  Effect.map(sessionServers(role, projectId, http, ownRepository), ({ given }) => given)
