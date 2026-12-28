import { mkdirSync, mkdtempSync, realpathSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, sep } from 'node:path'

import { vi } from 'vitest'

import type { AgentDefinition, LaunchSpec, Switcher } from '../../src/registry/registry'

/*
 * The registry as data, which the runtime's Rust reads its agents from (apps/runtime/crates/agents/src/registry/
 * registry.json): each entry walked, never typed again. What an entry says stands as it is. Of what it works out:
 *
 * - a command it runs is asked for, with `<node>` for the Node it is given, and `<package>/` for where a bundled
 *   adapter's package is;
 * - a folder it reads from the environment is asked for with the variable set, set to nothing and not set (`Placed`);
 * - what it shares of its usual folder is the names it looks for, or those it leaves out;
 * - an answer it gives whatever it is asked is that answer (`always`);
 * - any other is a way of working things out, which the Rust has by the same name: the function's own, or, where it is
 *   written in the entry, the agent's whose way it is.
 *
 * A field of an entry that is none of these fails here, so nothing is left out quietly.
 */

/** Where the registry is asked: a system, in a Flatpak or not. */
export interface Place {
  readonly name: string
  readonly platform: NodeJS.Platform
  readonly flatpak?: string
}

export const PLACES: ReadonlyArray<Place> = [
  { name: 'darwin', platform: 'darwin' },
  { name: 'linux', platform: 'linux' },
  { name: 'flatpak', platform: 'linux', flatpak: 'org.althar.Althar' },
  { name: 'win32', platform: 'win32' },
]

/** Runs `make` as if on this system, with the sources read afresh there, so what they work out as they load is that system's. */
export const at = async <A>(place: Pick<Place, 'platform' | 'flatpak'>, make: () => Promise<A>): Promise<A> => {
  const platform = Object.getOwnPropertyDescriptor(process, 'platform')
  const flatpak = process.env.FLATPAK_ID
  Object.defineProperty(process, 'platform', { ...platform, value: place.platform })
  if (place.flatpak === undefined) delete process.env.FLATPAK_ID
  else process.env.FLATPAK_ID = place.flatpak
  vi.resetModules()
  try {
    return await make()
  } finally {
    if (platform !== undefined) Object.defineProperty(process, 'platform', platform)
    if (flatpak === undefined) delete process.env.FLATPAK_ID
    else process.env.FLATPAK_ID = flatpak
    vi.resetModules()
  }
}

const HOME = '/<home>'

/** Where a bundled adapter's package is, as the data says it. */
const adaptersOf = (text: string) => {
  const found = /^.*node_modules[\\/](@agentclientprotocol[\\/][^\\/]+)[\\/](.*)$/.exec(text)
  return found === null ? text : `<${found[1]?.replaceAll('\\', '/')}>/${found[2]?.replaceAll('\\', '/')}`
}

/** A command as the data says it; null for an agent with none, which Althar runs itself. */
const specOf = (make: (node: string) => LaunchSpec): unknown => {
  let spec: LaunchSpec
  try {
    spec = make('<node>')
  } catch {
    return null
  }
  if (spec.onDevice !== undefined) throw new Error('A command out on the device is no data.')
  return { ...spec, args: spec.args.map(adaptersOf) }
}

/** A path as the data says it, from the home folder where it is under it. */
const fromHome = (path: string) => path.replaceAll(sep, '/').replace(`${HOME}/`, '~/').replace(HOME, '~')

/**
 * What is worked out from the environment and the home folder: `else`, with no variable set; and where it reads one,
 * `variable`, `then`, with `<value>` where that is, and `empty`, whether one set to nothing counts as set.
 */
export const placed = (make: (env: Readonly<Record<string, string | undefined>>, home: string) => string): unknown => {
  const read = new Set<string>()
  const none = make(new Proxy({}, { get: (_, name) => void read.add(String(name)) }), HOME)
  // A list is worked out whole, so what another of its places reads is read here too.
  const [variable, ...others] = [...read].filter((name) => make({ [name]: '<value>' }, HOME) !== none)
  if (others.length > 0) throw new Error(`One variable at most, not ${[...read].join(' and ')}.`)
  if (variable === undefined) return { else: fromHome(none) }
  return {
    variable,
    then: fromHome(make({ [variable]: '<value>' }, HOME)),
    empty: make({ [variable]: '' }, HOME) !== none,
    else: fromHome(none),
  }
}

/** The names an entry shares of its usual folder, by what it asks its own list; or, where it has none, what it leaves out. */
const sharedOf = (shared: AgentDefinition['home']['shared'], left: ReadonlyArray<string>): unknown => {
  const asked: Array<ReadonlyArray<string>> = []
  const includes = Array.prototype.includes
  // The list is the entry's own, reached by nothing but its question of it.
  Array.prototype.includes = function (this: ReadonlyArray<string>, ...what: Parameters<typeof includes>) {
    asked.push(this)
    return includes.apply(this, what)
  }
  let kept: ReadonlyArray<string>
  try {
    kept = shared(['<any>'])
  } finally {
    Array.prototype.includes = includes
  }
  if (asked[0] !== undefined) return { only: [...asked[0]] }
  return kept.length === 0 ? { only: [] } : { allBut: left.filter((name) => shared([name]).length === 0) }
}

const switchersOf = (make: (env: Readonly<Record<string, string | undefined>>, home: string) => ReadonlyArray<Switcher>): unknown =>
  make({}, HOME).map((one, index) => ({ ...one, within: placed((env, home) => make(env, home)[index]?.within ?? '') }))

/** Whether a function takes nothing and says one thing, and what. */
const alwaysOf = (make: (...args: ReadonlyArray<never>) => unknown): { readonly always: unknown } | undefined =>
  /^\(\)\s*=>/.test(String(make)) ? { always: make() ?? null } : undefined

const COMMANDS = [
  'launch',
  'version',
  'usageLimits',
  'usage.run',
  'signIn.status',
  'signIn.statusFallback',
  'signIn.credentials',
  'signIn.inApp.run',
  'signIn.logout.run',
]
/** What is worked out each time, which the Rust has a way for; those that may say one thing whatever they are asked said so. */
const WAYS = [
  'signIn.statusRejected',
  'signIn.read',
  'signIn.paidBy',
  'signIn.endsAt',
  'signIn.providers.read',
  'signIn.providers.of',
  'signIn.providers.name',
  'notStarted',
  'cli.bundled',
  'cli.fits',
  'sessionMeta',
  'contains',
  'skills.via.env',
  'holds',
  'ready',
  'program',
  'shellFolder',
  'reviewing.env',
  'withoutOwnTools',
  'skillFolders',
  'skillsKeptIn',
  'sessionEnv',
  'strategy.sessionLog',
]
const SAY_ONE_THING = ['signIn.read', 'signIn.paidBy', 'sessionMeta']

const lowerFirst = (name: string) => `${name.slice(0, 1).toLowerCase()}${name.slice(1)}`
/** An agent's id as a way's name: `claude-code` is `claudeCode`. */
const wayOf = (id: string) => id.replaceAll(/-(\w)/g, (_, letter: string) => letter.toUpperCase())

/** An agent's entry as data. */
export const dataOf = (agent: AgentDefinition): Readonly<Record<string, unknown>> => {
  const walk = (value: unknown, path: string): unknown => {
    if (typeof value === 'function') {
      const make = value as (...args: ReadonlyArray<unknown>) => unknown
      if (COMMANDS.includes(path)) return specOf(make as (node: string) => LaunchSpec)
      if (path === 'home.usual') return placed(make as AgentDefinition['home']['usual'])
      if (path === 'home.shared') return sharedOf(make as AgentDefinition['home']['shared'], [agent.id])
      if (path === 'strategy.switchers') return switchersOf(make as never)
      if (!WAYS.includes(path)) throw new Error(`${agent.id}'s ${path} is worked out, and the data has no way to say how.`)
      const always = SAY_ONE_THING.includes(path) ? alwaysOf(make as never) : undefined
      if (always !== undefined) return always
      const own = path.split('.').at(-1)
      return make.name === '' || make.name === own ? wayOf(agent.id) : lowerFirst(make.name)
    }
    if (value instanceof RegExp) return { source: value.source, flags: value.flags }
    if (Array.isArray(value)) return value.map((one, index) => walk(one, `${path}.${index}`))
    if (typeof value === 'object' && value !== null)
      return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, walk(one, path === '' ? key : `${path}.${key}`)]))
    return value
  }
  return walk(agent, '') as Readonly<Record<string, unknown>>
}

/** A folder of the test's own, by its real path, as a repository two folders deep: the folder a session starts in, and those up to its root. */
export const repository = () => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-registry-')))
  mkdirSync(join(root, 'repo', '.git'), { recursive: true })
  mkdirSync(join(root, 'repo', 'packages', 'ui'), { recursive: true })
  return { root, cwd: join(root, 'repo', 'packages', 'ui') }
}
