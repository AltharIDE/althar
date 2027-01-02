import fs from 'node:fs'
import { syncBuiltinESMExports } from 'node:module'
import { homedir, tmpdir } from 'node:os'
import { basename, dirname, join, resolve } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { afterAll, expect } from 'vitest'

import * as contracts from '@althar/contracts'
import * as irreversible from '../../src/policy/rules/irreversible'
import * as reader from '../../src/policy/rules/readerRules'
import * as ruleContext from '../../src/policy/rules/ruleContext'
import * as rulePaths from '../../src/policy/rules/rulePaths'
import * as rules from '../../src/policy/rules/rules'
import * as reach from '../../src/policy/rules/sandboxReach'
import * as shell from '../../src/policy/rules/shellCommands'
import * as toolPlaces from '../../src/policy/rules/toolPlaces'
import * as mcpActs from '../../src/store/tools/mcpActs'
import { wellFormed } from './ruleCorpus'

/*
 * The permission rules, for a test that says what they answer: each function as it is, and every call a test makes of
 * one kept as a vector, with all it answered, in apps/runtime/crates/rules/tests/vectors/<the test's file>.json, which
 * the Rust rules must answer the same (docs/plans/native/runtime.md, 4c). A test takes them from here rather than from
 * where they are written, and changes nothing else.
 *
 * What a call looked up on the disk is kept too, as worlds (what the test made and this repository as they are, of the
 * system's own only a few): each `disk` case says what was where for the calls after it,
 * until something moved. A path nothing asked about isn't in it, and the Rust fails where it asks about one. So the file
 * is the same on every computer, the person's home folder, the temporary folder, this repository's own and the folders
 * tests make in the temporary one are written under names of their own; on macOS and Windows, whose paths are others,
 * nothing is kept or compared.
 */

const HERE = process.platform === 'linux'
/** Where the calls are kept, named whole: a path to the repository's root reads as reading all of it (packages/testing/src/ci/select.ts). */
const VECTORS = join(import.meta.dirname, '../../../../apps/runtime/crates/rules/tests/vectors')
const REPOSITORY = VECTORS.slice(0, -'/apps/runtime/crates/rules/tests/vectors'.length)
const HOME = '/home/ada'
if (HERE) Object.assign(process.env, { HOME, TMPDIR: '/tmp' })

/** What a world holds, by how it was asked. */
interface World {
  /** The home folder, where a test gave the computer another. */
  home?: string
  readonly real: Record<string, string | null>
  readonly task: Record<string, string | null>
  readonly exists: Record<string, boolean>
  readonly isFolder: Record<string, boolean>
  readonly names: Record<string, ReadonlyArray<string>>
  readonly folders: Record<string, ReadonlyArray<string>>
  readonly read: Record<string, string | null>
  readonly stashes: Record<string, ReadonlyArray<string>>
}
const newWorld = (): World => ({ real: {}, task: {}, exists: {}, isFolder: {}, names: {}, folders: {}, read: {}, stashes: {} })
type Asked = Exclude<keyof World, 'home'>
type Fact = readonly [Asked, string, unknown]

/** One call: what it was asked and answered, and what it looked up. */
interface Call {
  readonly name: string
  readonly input: ReadonlyArray<unknown>
  readonly output: unknown
  readonly facts: ReadonlyArray<Fact>
  readonly home: string
}

const calls: Array<Call> = []
const made = new Set<string>()
let facts: Array<Fact> | undefined

/** What of the system's own is there while a call is kept, each where it says it is: a computer's own could be anything. */
const SYSTEM_FOLDERS = ['/', '/dev/fd', '/etc', '/home', '/tmp', '/usr']
const SYSTEM_FILES = ['/dev/null', '/dev/stderr', '/dev/stdin', '/dev/stdout', '/dev/zero', '/etc/hosts']

/** Whether a path is in what the test made, or this repository, so the disk itself says what is there. */
const ownPath = (path: string) => [REPOSITORY, ...made].some((folder) => path === folder || path.startsWith(`${folder}/`))

/**
 * One of Node's functions: as it is, but while a call is kept, when what it said is kept too, `said`'s words for it or
 * `missing` where it failed. `ofSystem` is what it says of a path of the system's own that is there.
 */
const heardFrom =
  <T>(
    what: (rest: ReadonlyArray<unknown>) => Asked,
    ask: (path: never, ...rest: Array<never>) => T,
    ofSystem: (path: string) => T,
    said: (found: T, what: Asked) => unknown,
    missing: unknown,
  ) =>
  (path: string, ...rest: Array<never>): T => {
    const keeping = facts
    if (keeping === undefined) return ask(path as never, ...rest)
    const named = what(rest)
    // What Node asks itself on the way isn't the rules'.
    facts = undefined
    try {
      const full = resolve(path)
      const there = ownPath(full) || SYSTEM_FOLDERS.includes(full) || SYSTEM_FILES.includes(full)
      if (!there) {
        if (named !== 'exists') throw Object.assign(new Error(`ENOENT: no such file or directory, '${path}'`), { code: 'ENOENT' })
        keeping.push([named, path, missing])
        return false as T
      }
      const found = ownPath(full) ? ask(path as never, ...rest) : ofSystem(full)
      keeping.push([named, path, said(found, named)])
      // A folder's entries by what they are say its names too.
      if (named === 'folders') keeping.push(['names', path, (found as ReadonlyArray<fs.Dirent>).map((entry) => entry.name)])
      return found
    } catch (error) {
      keeping.push([named, path, missing])
      throw error
    } finally {
      facts = keeping
    }
  }

/** What a test gives in place of the disk, kept as what the disk said. */
const given = <T>(what: Asked, path: string, ask: () => T, missing: unknown): T => {
  try {
    const found = ask()
    facts?.push([what, path, found])
    return found
  } catch (error) {
    facts?.push([what, path, missing])
    throw error
  }
}

if (HERE) {
  const { realpathSync, existsSync, statSync, readdirSync, readFileSync, mkdtempSync } = fs
  const own = fs as unknown as Record<string, unknown>
  const itself = <T>(found: T) => found
  own.realpathSync = Object.assign(
    heardFrom(() => 'real', realpathSync as never, itself<string>, itself, null),
    {
      native: realpathSync.native,
    },
  )
  own.existsSync = heardFrom(
    () => 'exists',
    existsSync as never,
    () => true,
    itself,
    false,
  )
  own.statSync = heardFrom<Pick<fs.Stats, 'isDirectory' | 'isFile'>>(
    () => 'isFolder',
    statSync as never,
    (path) => ({ isDirectory: () => SYSTEM_FOLDERS.includes(path), isFile: () => SYSTEM_FILES.includes(path) }),
    (found) => found.isDirectory(),
    false,
  )
  own.readdirSync = heardFrom<ReadonlyArray<string | fs.Dirent>>(
    (rest) => (rest.length > 0 ? 'folders' : 'names'),
    readdirSync as never,
    () => [],
    (found) => found.flatMap((entry) => (typeof entry === 'string' ? [entry] : entry.isDirectory() ? [entry.name] : [])),
    [],
  )
  own.readFileSync = heardFrom<unknown>(
    () => 'read',
    readFileSync as never,
    () => '',
    // Git's record of a stash names commits made at another second every run.
    (found) =>
      String(found)
        .replace(/\b[0-9a-f]{40}\b/g, '0'.repeat(40))
        .replace(/(?<=> )\d+ [+-]\d{4}/g, '0 +0000'),
    null,
  )
  own.mkdtempSync = (prefix: string, ...rest: Array<never>) => {
    const folder = mkdtempSync(prefix, ...rest)
    made.add(folder)
    return folder
  }
  syncBuiltinESMExports()
}

/** A value as JSON has it, with a word for what it has none for: a set as a list, a function as true. */
const plain = (value: unknown): unknown => {
  if (typeof value === 'string') return wellFormed(value)
  if (value === undefined) return null
  if (typeof value !== 'object' || value === null) return value
  if (value instanceof Set) return [...value].map(plain)
  if (value instanceof RegExp) return value.source
  if (Array.isArray(value)) return value.map(plain)
  return Object.fromEntries(
    Object.entries(value).flatMap(([key, one]) => (one === undefined ? [] : [[key, typeof one === 'function' ? true : plain(one)]])),
  )
}

/** A context whose own `realPath` and `stashes` say what they answered to the call being kept. */
const heard = (value: unknown): unknown => {
  if (typeof value !== 'object' || value === null) return value
  const context = value as Partial<ruleContext.RuleContext>
  const { realPath, stashes } = context
  if (typeof realPath !== 'function' && typeof stashes !== 'function') return value
  return {
    ...context,
    ...(realPath === undefined
      ? {}
      : {
          realPath: (path: string) => given('task', path, () => realPath(path), null),
        }),
    ...(stashes === undefined ? {} : { stashes: (folder: string) => given('stashes', folder, () => stashes(folder), []) }),
  }
}

/** A function of the rules', each call of it kept, with only the first `takes` of what it was given, where a list's `map` gives more. */
const held = <Asked extends ReadonlyArray<never>, Answer>(name: string, answer: (...asked: Asked) => Answer, takes?: number) =>
  ((...asked: Asked): Answer => {
    if (!HERE || facts !== undefined) return answer(...asked)
    const found: Array<Fact> = []
    facts = found
    try {
      const output = answer(...(asked.map(heard) as unknown as Asked))
      facts = undefined
      calls.push({ name, input: asked.slice(0, takes).map(plain), output: plain(output), facts: found, home: homedir() })
      return output
    } finally {
      facts = undefined
    }
  }) as (...asked: Asked) => Answer

/** What stands for a path in the vectors, so they are the same on every computer. */
const anywhere = () => {
  const folders = [...made].map((folder, index) => [folder, `${tmpdir()}/${basename(folder).slice(0, -6)}${index + 1}`] as const)
  // The longest first, as one may be in another.
  const names = [...folders, [REPOSITORY, '/repo'] as const]
    // As Windows' rules write one too, and as JSON writes that.
    .flatMap(([from, to]) => [
      [from, to] as const,
      ...['\\', '\\\\'].map((slash) => [from.replaceAll('/', slash), to.replaceAll('/', slash)] as const),
    ])
    .sort(([a], [b]) => b.length - a.length)
  return (text: string) => names.reduce((read, [from, to]) => read.replaceAll(from, to), text)
}

/** Whether a path is a folder this repository is in, or its `.git`, and not the home's: where a computer keeps it is its own. */
const aboveRepository = (asked: string) => {
  const path = asked.replace(/^[A-Z]:/, '').replaceAll('\\', '/')
  const folder = basename(path) === '.git' ? dirname(path) : path
  return folder !== '/' && REPOSITORY.startsWith(`${folder}/`) && !HOME.startsWith(`${folder}/`)
}

const REQUEST_KEPT = new Set(['title', 'kind', 'rawInput', 'paths', 'mcp', 'althar'])

/** A call's input without what the rules never read, and each context written once, by its number. */
const written = (input: ReadonlyArray<unknown>, contexts: Array<string>) =>
  input.map((value) => {
    if (typeof value !== 'object' || value === null) return value
    if ('toolCallId' in value) return Object.fromEntries(Object.entries(value).filter(([key]) => REQUEST_KEPT.has(key)))
    if (!('worktree' in value)) return value
    const context = JSON.stringify(value)
    if (!contexts.includes(context)) contexts.push(context)
    return { context: contexts.indexOf(context) }
  })

const keep = () => {
  const file = expect.getState().testPath
  const filtered = (globalThis as { __vitest_worker__?: { config?: { testNamePattern?: unknown } } }).__vitest_worker__?.config
    ?.testNamePattern
  if (!HERE || file === undefined || filtered !== undefined) return
  const name = basename(file).replace(/\.test\.ts$/, '')
  const kept = vectors(join(VECTORS, `${name}.json`))
  const rename = anywhere()
  const read = (value: unknown) => JSON.parse(rename(JSON.stringify(value ?? null))) as unknown
  const contexts: Array<string> = []
  const worlds: Array<{ readonly world: World; readonly calls: Array<{ name: string; input: unknown; output: unknown }> }> = [
    { world: newWorld(), calls: [] },
  ]
  const seen = new Set<string>()
  for (const call of calls) {
    const known = call.facts
      .filter(([, path]) => !aboveRepository(path))
      .map(([what, path, said]) => [what, rename(path), read(said)] as const)
    const differs = known.some(([what, path, said]) => {
      const was = worlds.at(-1)!.world[what][path]
      return was !== undefined && JSON.stringify(was) !== JSON.stringify(said)
    })
    const home: { home?: string } = call.home === HOME ? {} : { home: rename(call.home) }
    if (differs || worlds.at(-1)!.world.home !== home.home) {
      worlds.push({ world: { ...newWorld(), ...home }, calls: [] })
      seen.clear()
    }
    const now = worlds.at(-1)!
    for (const [what, path, said] of known) (now.world[what] as Record<string, unknown>)[path] = said
    const one = { name: call.name, input: read(written(call.input, contexts)), output: read(call.output) }
    const text = JSON.stringify(one)
    if (seen.has(text)) continue
    seen.add(text)
    now.calls.push(one)
  }
  kept.vector(
    'machine',
    { platform: process.platform, home: homedir(), cwd: rename(process.cwd()), temp: tmpdir() },
    contexts.map((context) => JSON.parse(rename(context)) as unknown),
  )
  let count = 0
  for (const [index, { world, calls }] of worlds.entries()) {
    kept.vector(`disk ${index + 1}`, Object.fromEntries(Object.entries(world).filter(([, found]) => Object.keys(found).length > 0)), null)
    for (const call of calls) kept.vector(`${call.name} ${(count += 1)}`, call.input, call.output)
  }
  kept.kept()
}
afterAll(keep)

export const { ALTHAR_TOOL, OFFLINE } = reader
export const { MVP_RULES, RULES } = ruleContext
export const { ALWAYS } = reach
export const { TOOL_PLACES } = toolPlaces

export const decideReader = held('decideReader', reader.decideReader as never) as typeof reader.decideReader
export const sayRules = held('sayRules', ruleContext.sayRules as never) as typeof ruleContext.sayRules
export const sayAllowRule = held('sayAllowRule', ruleContext.sayAllowRule as never) as typeof ruleContext.sayAllowRule
export const irreversibleOf = held('irreversibleOf', irreversible.irreversibleOf as never) as typeof irreversible.irreversibleOf
export const cdTarget = held('cdTarget', rulePaths.cdTarget as never) as typeof rulePaths.cdTarget
export const commandOf = held('commandOf', rulePaths.commandOf as never) as typeof rulePaths.commandOf
export const pathsOf = held('pathsOf', rulePaths.pathsOf as never) as typeof rulePaths.pathsOf

export const alwaysOf = held('alwaysOf', rules.alwaysOf as never) as typeof rules.alwaysOf
export const decide = held('decide', rules.decide as never) as typeof rules.decide
export const decideInside = held('decideInside', rules.decideInside as never) as typeof rules.decideInside
export const gitRunsOf = held('gitRunsOf', rules.gitRunsOf as never) as typeof rules.gitRunsOf
export const holds = held('holds', rules.holds as never) as typeof rules.holds
export const lasting = held('lasting', rules.lasting as never) as typeof rules.lasting
export const lastingKept = held('lastingKept', rules.lastingKept as never) as typeof rules.lastingKept
export const matchesPattern = held('matchesPattern', rules.matchesPattern as never) as typeof rules.matchesPattern
export const refusesHostsUnder = held('refusesHostsUnder', rules.refusesHostsUnder as never) as typeof rules.refusesHostsUnder
export const runsInside = held('runsInside', rules.runsInside as never) as typeof rules.runsInside
export const tallyKindOf = held('tallyKindOf', rules.tallyKindOf as never) as typeof rules.tallyKindOf
export const tearsDown = held('tearsDown', rules.tearsDown as never) as typeof rules.tearsDown

export const commandsIn = held('commandsIn', shell.commandsIn as never) as typeof shell.commandsIn
export const copied = held('copied', shell.copied as never) as typeof shell.copied
export const onlyRedirects = held('onlyRedirects', shell.onlyRedirects as never) as typeof shell.onlyRedirects
export const parseCommandLine = held('parseCommandLine', shell.parseCommandLine as never) as typeof shell.parseCommandLine
export const programOf = held('programOf', shell.programOf as never) as typeof shell.programOf
export const readings = held('readings', shell.readings as never) as typeof shell.readings
export const readsWeb = held('readsWeb', shell.readsWeb as never) as typeof shell.readsWeb
export const shortCommand = held('shortCommand', shell.shortCommand as never) as typeof shell.shortCommand
export const splitCommandLine = held('splitCommandLine', shell.splitCommandLine as never) as typeof shell.splitCommandLine
export const takesScript = held('takesScript', shell.takesScript as never) as typeof shell.takesScript
export const unwrap = held('unwrap', shell.unwrap as never) as typeof shell.unwrap
export const withoutQuotedHeredocs = held(
  'withoutQuotedHeredocs',
  shell.withoutQuotedHeredocs as never,
) as typeof shell.withoutQuotedHeredocs
export const writes = held('writes', shell.writes as never) as typeof shell.writes
export const xargsRuns = held('xargsRuns', shell.xargsRuns as never) as typeof shell.xargsRuns

export const reachedIn = held('reachedIn', reach.commandsIn as never) as typeof reach.commandsIn
export const hostsIn = held('hostsIn', reach.hostsIn as never) as typeof reach.hostsIn
export const writesIn = held('writesIn', reach.writesIn as never) as typeof reach.writesIn
export const hostsOfRemote = held('hostsOfRemote', reach.hostsOfRemote as never) as typeof reach.hostsOfRemote
export const hostsOfTracker = held('hostsOfTracker', reach.hostsOfTracker as never) as typeof reach.hostsOfTracker
export const runCommandsOf = held('runCommandsOf', reach.runCommandsOf as never) as typeof reach.runCommandsOf
export const setupCommandsOf = held('setupCommandsOf', reach.setupCommandsOf as never) as typeof reach.setupCommandsOf
export const withEdits = held('withEdits', reach.withEdits as never) as typeof reach.withEdits
export const cachesOf = held('cachesOf', toolPlaces.cachesOf as never) as typeof toolPlaces.cachesOf

export const mcpActOf = held('mcpActOf', mcpActs.mcpActOf as never) as typeof mcpActs.mcpActOf

export const hostOf = held('hostOf', contracts.hostOf as never, 1) as typeof contracts.hostOf
export const runsOutside = held('runsOutside', contracts.runsOutside as never, 1) as typeof contracts.runsOutside
export const commandStartOf = held('commandStartOf', contracts.commandStartOf as never) as typeof contracts.commandStartOf
