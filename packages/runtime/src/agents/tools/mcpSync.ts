import { randomBytes } from 'node:crypto'
import {
  accessSync,
  chmodSync,
  constants,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  renameSync,
  statSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs'
import { dirname, join, resolve } from 'node:path'

import {
  agentServers,
  type AgentServers,
  eachSynced,
  isReference,
  keeperOf,
  asWritten,
  parseJsonc,
  quoted,
  sameServer,
  type ServerCant,
  type ServerHome,
  type ServerKeeper,
  type ServerSpec,
  SYNCED_AGENTS,
  type SyncedAgent,
} from '@althar/provider-adapters'
import { applyEdits, createScanner, findNodeAtLocation, modify, parse, type ParseError, parseTree } from 'jsonc-parser'

import { mask } from './mcpLines'
import { readKept, writeKept } from './records'

/*
 * One switch that keeps the person's agents' MCP servers the same
 * (docs/decisions/097, "MCP servers and skills"): what one of Claude Code,
 * Codex and OpenCode has, the others get, written into each agent's own
 * settings so each has them when the person uses it on its own.
 *
 * It writes into files that are the person's, so it keeps to a few rules:
 * - Writes go through each agent's own command (`claude mcp add-json
 *   --scope user`, `codex mcp add`), never into `~/.claude.json` by hand,
 *   which Claude Code rewrites all the time. OpenCode has no command for it,
 *   so its JSON is edited in place, comments kept.
 * - A copy of each file is kept before Althar first writes to it, and a
 *   record of each server it added, so taking them back out removes only what
 *   Althar added, and only while it is still as Althar wrote it.
 * - The person's decisions hold: a server already in an agent is left as they
 *   set it, on or off; one they take out of an agent is kept out there; one set
 *   up two ways waits for them to pick; nothing is removed on its own.
 * - A secret written out in a file isn't copied: a token goes across as the
 *   name of its variable, never its value, or not at all.
 *
 * Everything it does goes through `SyncIo`, so tests run it against a
 * temporary home and a fake of each agent's command.
 */

/** Running an agent's own command: its exit code and what it said. */
export type Run = (command: string, args: ReadonlyArray<string>) => Promise<{ readonly code: number; readonly output: string }>

export interface SyncIo {
  readonly home: ServerHome
  /** Where Althar keeps its record and the copies of the files it changed. */
  readonly folder: string
  readonly run: Run
  /** The time now, as the record keeps it. */
  readonly now: () => string
}

/** Something the person took out of an agent, a server Althar copied since, or one it added: a line under Since. */
export interface SinceEntry {
  readonly id: string
  readonly at: string
  readonly server: string
  /** The person added it to `from`, and Althar copied it to `to`. */
  readonly kind: 'copied' | 'tookOut'
  readonly from: SyncedAgent
  readonly to: ReadonlyArray<SyncedAgent>
  /** Undone since: what it copied taken back out, or what was taken out put back. */
  readonly undone?: boolean
}

/** One of the person's own that the way they picked was written over: what putting it back needs. */
export interface Before {
  readonly spec: ServerSpec
  /** Its entry as it stood in the agent's file; absent where the agent's own command can't write all of it back. */
  readonly entry?: string
  /** The copy of the file it stands in. */
  readonly copy: string
}

/** What Althar wrote, so it can take exactly that back out. */
export interface Added {
  readonly agent: SyncedAgent
  readonly spec: ServerSpec
  readonly at: string
  /** What it was written over, given back when it is taken out. */
  readonly before?: Before | null
}

/** A write begun, kept before it is: found there still, Althar stopped part-way through it. */
export interface Began {
  readonly agent: SyncedAgent
  /** What Althar was writing there, or taking back. */
  readonly spec: ServerSpec
  readonly at: string
  /** What of the person's stood there first. */
  readonly before?: Before | null
  /** What of Althar's own stood there. */
  readonly was?: Added | null
}

/** What was kept of one file of an agent's, while the agent keeps its servers in another. */
export interface Elsewhere {
  readonly seen: ReadonlyArray<string>
  readonly added: ReadonlyArray<Added>
  readonly began: ReadonlyArray<Began>
}

/** The record of the switch, kept in Althar's own folder. */
export interface SyncRecord {
  readonly on: boolean
  readonly added: ReadonlyArray<Added>
  /** Servers kept out of an agent: taken back, left out before it started, or taken out of the agent by the person. */
  readonly keptOut: Readonly<Record<SyncedAgent, ReadonlyArray<string>>>
  /** For a server set up two ways: whose way it runs everywhere, or left out of syncing. */
  readonly picks: Readonly<Record<string, SyncedAgent | 'apart'>>
  /** Each agent's servers by name, as last seen: what tells the person's own changes since. */
  readonly seen: Readonly<Record<SyncedAgent, ReadonlyArray<string>>>
  /** The file each agent's servers were seen in: another one, as `CODEX_HOME` names, says nothing of what was in this one. */
  readonly files?: Readonly<Partial<Record<SyncedAgent, string>>>
  /** What was kept of the files the agents don't read now, by their path. */
  readonly others?: Readonly<Record<string, Elsewhere>>
  /** The writes begun and not known to be over. */
  readonly began?: ReadonlyArray<Began>
  /** The person's own that were written over by what they have taken out since: said until one is back. */
  readonly replaced?: ReadonlyArray<{ readonly agent: SyncedAgent; readonly before: Before }>
  readonly since: ReadonlyArray<SinceEntry>
  /** The copy of each file kept before Althar first wrote to it. */
  readonly backups: Readonly<Partial<Record<SyncedAgent, string>>>
  /** Sign-ins the person started, by server and agent: off To settle once started. */
  readonly signedIn: ReadonlyArray<string>
  /** Whether `seen` was read once already, so a server not in it is one the person added since. */
  readonly looked?: boolean
  /** What its last writes couldn't do, in each agent's own words: said in Settings until a write goes through. */
  readonly errors?: ReadonlyArray<string>
}

const NONE: Readonly<Record<SyncedAgent, ReadonlyArray<string>>> = eachSynced(() => [])

export const emptyRecord: SyncRecord = { on: false, added: [], keptOut: NONE, picks: {}, seen: NONE, since: [], backups: {}, signedIn: [] }

const FILE = 'mcp-sync.json'

/** The record: an empty one where there is none yet. One that can't be read is an error, and nothing is written over it. */
export const readRecord = (io: SyncIo): SyncRecord => ({
  ...emptyRecord,
  ...(readKept(io.folder, FILE) as Partial<SyncRecord> | undefined),
})

export const writeRecord = (io: SyncIo, record: SyncRecord) => writeKept(io.folder, FILE, record)

/** Why a server can't go to an agent as it is set up: it wouldn't run there, or it holds a secret in plain words. */
export type Cant = 'secret' | ServerCant

/** Something sync can't do alone: a file it can't read, a server set up two ways, a server it can't carry, a sign-in. */
export type Settle =
  | { readonly kind: 'unreadable'; readonly agent: SyncedAgent; readonly file: string; readonly problem: string }
  | {
      readonly kind: 'differs'
      readonly server: string
      readonly ways: ReadonlyArray<{ readonly agent: SyncedAgent; readonly runs: string }>
    }
  | { readonly kind: 'cant'; readonly server: string; readonly agent: SyncedAgent; readonly why: Cant }
  | { readonly kind: 'signIn'; readonly server: string; readonly agents: ReadonlyArray<SyncedAgent> }

/** How a server stands in one agent. */
export type Here = 'in' | 'added' | 'missing' | 'out' | 'differs' | 'cant'

/** What sync would do, or has: what it adds to each agent, what it can't, and how each server stands in each. */
export interface SyncPlan {
  readonly agents: ReadonlyArray<AgentServers>
  readonly adds: ReadonlyArray<{ readonly agent: SyncedAgent; readonly spec: ServerSpec }>
  /** A server whose picked way replaces how another agent ran it. */
  readonly replaces: ReadonlyArray<{ readonly agent: SyncedAgent; readonly spec: ServerSpec; readonly before: ServerSpec }>
  readonly settle: ReadonlyArray<Settle>
  readonly here: Readonly<Record<string, Readonly<Record<SyncedAgent, Here>>>>
}

const SECRET_KEY = /token|secret|password|passwd|api[_-]?key|auth|credential|private/i

/** A value written out in a file that looks like a secret: under a key that says so, and not a reference to a variable. */
const holdsSecret = (spec: ServerSpec): boolean =>
  [...Object.entries(spec.env ?? {}), ...Object.entries(spec.headers ?? {})].some(
    ([key, value]) => SECRET_KEY.test(key) && !isReference(value) && !isReference(value.replace(/^Bearer\s+/i, '')),
  )

/** Why a server can't go to an agent as it is, if it can't. */
export const cantGo = (spec: ServerSpec, agent: SyncedAgent): Cant | undefined =>
  holdsSecret(spec) ? 'secret' : keeperOf(agent).cant?.(spec)

/** Plans what the switch would do now, from each agent's servers and what the person decided. */
export const planSync = (record: SyncRecord, agents: ReadonlyArray<AgentServers>): SyncPlan => {
  const readable = agents.filter((each) => each.problem === undefined)
  const settle: Array<Settle> = agents.flatMap((each) =>
    each.problem === undefined ? [] : [{ kind: 'unreadable' as const, agent: each.agent, file: each.file, problem: each.problem }],
  )
  const names = [...new Set(readable.flatMap((each) => each.servers.map((server) => server.name)))].sort()
  const adds: Array<SyncPlan['adds'][number]> = []
  const replaces: Array<SyncPlan['replaces'][number]> = []
  const here: Record<string, Record<SyncedAgent, Here>> = {}
  for (const name of names) {
    const having = readable.flatMap((each) => {
      const spec = each.servers.find((server) => server.name === name)
      return spec === undefined ? [] : [{ agent: each.agent, spec }]
    })
    const ways = having.filter((one, index) => having.findIndex((other) => sameServer(one.spec, other.spec)) === index)
    const pick = record.picks[name]
    const row = eachSynced((): Here => 'missing')
    for (const { agent } of having)
      row[agent] = record.added.some((each) => each.agent === agent && each.spec.name === name) ? 'added' : 'in'
    for (const agent of SYNCED_AGENTS) if (row[agent] === 'missing' && record.keptOut[agent].includes(name)) row[agent] = 'out'
    here[name] = row
    if (pick === 'apart') continue
    let source = ways[0]?.spec
    if (ways.length > 1) {
      const picked = pick === undefined ? undefined : having.find((one) => one.agent === pick)
      if (picked === undefined) {
        settle.push({ kind: 'differs', server: name, ways: ways.map((one) => ({ agent: one.agent, runs: runsLine(one.spec) })) })
        for (const { agent } of having) row[agent] = 'differs'
        continue
      }
      source = picked.spec
      // Each other agent's way is replaced by the one picked, where it can go there as it is: a secret written out, or a way the
      // agent doesn't take, stays under To settle, and its own way is left. One the person turned off there stays as they left it.
      for (const one of having) {
        if (sameServer(one.spec, picked.spec) || record.keptOut[one.agent].includes(name) || one.spec.off === true) continue
        const cant = cantGo(picked.spec, one.agent)
        if (cant !== undefined) {
          settle.push({ kind: 'cant', server: name, agent: one.agent, why: cant })
          continue
        }
        const { off: _, ...spec } = picked.spec
        replaces.push({ agent: one.agent, spec, before: one.spec })
      }
    }
    if (source === undefined) continue
    for (const agent of SYNCED_AGENTS) {
      if (row[agent] !== 'missing' || !readable.some((each) => each.agent === agent)) continue
      const cant = cantGo(source, agent)
      if (cant !== undefined) {
        settle.push({ kind: 'cant', server: name, agent, why: cant })
        row[agent] = 'cant'
        continue
      }
      const { off: _, ...spec } = source
      adds.push({ agent, spec })
    }
  }
  // A remote server signs in on its own in each agent: one Althar copied waits on a sign-in there, until the person starts it.
  const remote = new Map<string, Array<SyncedAgent>>()
  for (const each of record.added)
    if (each.spec.transport !== 'stdio' && each.spec.headers === undefined && each.spec.tokenVariable === undefined)
      if (!record.signedIn.includes(`${each.spec.name}:${each.agent}`))
        remote.set(each.spec.name, [...(remote.get(each.spec.name) ?? []), each.agent])
  for (const [server, waiting] of remote) settle.push({ kind: 'signIn', server, agents: waiting })
  return { agents, adds, replaces, settle, here }
}

/** What a server runs or calls, in a line, as the person is shown it: its secrets masked (`mask`). */
const runsLine = (spec: ServerSpec) => {
  const shown = mask(spec)
  return shown.url ?? [shown.command ?? '', ...(shown.args ?? [])].join(' ').trim()
}

/** The file a path names once its links are followed, though it isn't there yet. */
const followed = (path: string, links = 40): string => {
  let to
  try {
    to = readlinkSync(path)
  } catch {
    return path
  }
  if (links === 0) throw new Error(`${path} is a link that goes round.`)
  return followed(resolve(dirname(path), to), links - 1)
}

/** An agent's file as it is now, undefined where there is none: what isn't text can't be written back as it was. */
const textIn = (path: string): string | undefined => {
  if (!existsSync(path)) return undefined
  if (!statSync(path).isFile()) throw new Error(`${path} isn’t a file.`)
  try {
    return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(readFileSync(path))
  } catch (error) {
    if (error instanceof TypeError) throw unreadable(path)
    throw error
  }
}

const unreadable = (path: string) => new Error(`${path} isn’t JSON Althar can read, so it was left as it is.`)

/** Whether a text is JSON, with comments or without, both as Althar reads the file and as it is edited. */
const isJson = (text: string) => {
  const errors: Array<ParseError> = []
  parse(text, errors, { allowTrailingComma: true })
  try {
    parseJsonc(text)
    return errors.length === 0
  } catch {
    return false
  }
}

/**
 * Puts a text in an agent's file whole or not at all: beside it first, then in its place, with the mode the file had; a new one
 * only the person reads, as it may hold what they wrote out in another. A link is written through.
 */
const put = (path: string, text: string) => {
  const file = followed(path)
  const there = existsSync(file)
  // One the person can't write is refused here, as it would be written in place.
  if (there) accessSync(file, constants.W_OK)
  const next = join(dirname(file), `.althar-${randomBytes(6).toString('hex')}`)
  try {
    writeFileSync(next, text, { flush: true, mode: 0o600 })
    if (there) chmodSync(next, statSync(file).mode & 0o7777)
    renameSync(next, file)
  } catch (error) {
    try {
      unlinkSync(next)
    } catch {
      // Never written, or gone already.
    }
    throw error
  }
}

/** A text's part that is the value at a path in it, as it is written there. */
const entryIn = (text: string, at: ReadonlyArray<string>): string | undefined => {
  const found = findNodeAtLocation(parseTree(text, [], { allowTrailingComma: true })!, [...at])
  return found === undefined ? undefined : text.slice(found.offset, found.offset + found.length)
}

/**
 * A text without the comma after an entry that is the only one under its key: taken out alone, the entry would leave the comma
 * behind (`{ , }`), and a file its agent can't read any more.
 */
const withoutLastComma = (text: string, at: ReadonlyArray<string>): string => {
  const entry = findNodeAtLocation(parseTree(text, [], { allowTrailingComma: true })!, [...at])?.parent
  if (entry?.parent?.children?.length !== 1) return text
  const end = entry.offset + entry.length
  const scanner = createScanner(text, true)
  scanner.setPosition(end)
  scanner.scan()
  return text[scanner.getTokenOffset()] === ',' ? `${text.slice(0, end)}${text.slice(scanner.getPosition())}` : text
}

/** An agent's file with a change made in its text, whole. It is read again here, as it may have changed since it was looked at. */
const edited = (path: string, fresh: string, change: (text: string) => string) => {
  const was = textIn(path)
  const found = was ?? fresh
  if (!isJson(found)) throw unreadable(path)
  const next = change(found)
  if (next === was) return
  mkdirSync(dirname(path), { recursive: true })
  put(path, next)
}

type InPlace = Extract<ServerKeeper['keeps'], { readonly kind: 'file' }>

/**
 * Writes into an agent's file in place, for one with no command for it (its keeper's `file`, OpenCode's), keeping its
 * comments and the rest as the person wrote it. One that isn't what the agent writes, half merged or cut short, is left as it is.
 */
export const editInPlace = (path: string, keeps: InPlace, name: string, value: Record<string, unknown> | undefined) =>
  edited(path, keeps.fresh, (found) => {
    const at = [keeps.under, name]
    const text = value === undefined ? withoutLastComma(found, at) : found
    return applyEdits(text, modify(text, at, value, { formattingOptions: { insertSpaces: true, tabSize: 2 } }))
  })

/** Puts an entry back as it was written in the file, over the one in its place where there is one. */
const putEntryBack = (path: string, keeps: InPlace, name: string, entry: string) =>
  edited(path, keeps.fresh, (text) => {
    const at = [keeps.under, name]
    const there = findNodeAtLocation(parseTree(text, [], { allowTrailingComma: true })!, at)
    const made =
      there === undefined ? applyEdits(text, modify(text, at, null, { formattingOptions: { insertSpaces: true, tabSize: 2 } })) : text
    const over = there ?? findNodeAtLocation(parseTree(made, [], { allowTrailingComma: true })!, at)!
    return `${made.slice(0, over.offset)}${entry}${made.slice(over.offset + over.length)}`
  })

/** What is written out in the environment and headers of a server's entry, as Claude Code's command takes it. */
const valuesIn = (entry: string): ReadonlyArray<string> => {
  try {
    const { env, headers } = JSON.parse(entry) as Readonly<Record<'env' | 'headers', object | undefined>>
    return [...Object.values(env ?? {}), ...Object.values(headers ?? {})].filter((value) => typeof value === 'string')
  } catch {
    // An argument of the server's own that only begins as an entry does.
    return []
  }
}

/**
 * The last line an agent's command said as it failed, without the values it was given for a server's environment (Codex's
 * `--env`) and headers: it goes into an error, which is kept, and shown. One of three letters says nothing, and stands in many
 * words.
 */
export const lastSaid = (output: string, args: ReadonlyArray<string>): string => {
  const given = args.flatMap((arg, at) =>
    args[at - 1] === '--env' ? [arg.slice(arg.indexOf('=') + 1)] : arg.startsWith('{') ? valuesIn(arg) : [],
  )
  return given
    .flatMap((value) => [value, value.slice(value.lastIndexOf(' ') + 1)])
    .filter((value) => value.length > 3 && !isReference(value))
    .toSorted((one, other) => other.length - one.length)
    .reduce((left, secret) => left.replaceAll(secret, '••••'), output)
    .trim()
    .split('\n')
    .at(-1)!
}

/** Why an agent's command failed, in its own words, short. */
const failed = (agent: SyncedAgent, output: string, args: ReadonlyArray<string>) =>
  new Error(`${keeperOf(agent).name}: ${lastSaid(output, args)}`)

/** Adds one server to one agent, through its own command, or into its file where it has none for it. */
const write = async (io: SyncIo, agent: SyncedAgent, path: string, spec: ServerSpec) => {
  const { program, keeps } = keeperOf(agent)
  if (keeps.kind === 'file') return editInPlace(path, keeps, spec.name, keeps.entry(spec))
  const args = keeps.add(spec)
  const { code, output } = await io.run(program, args)
  if (code !== 0) throw failed(agent, output, args)
}

/** Takes one server out of one agent, through its own command, or out of its file where it has none for it. */
const unwrite = async (io: SyncIo, agent: SyncedAgent, path: string, name: string) => {
  const { program, keeps } = keeperOf(agent)
  if (keeps.kind === 'file') return editInPlace(path, keeps, name, undefined)
  const args = keeps.remove(name)
  const { code, output } = await io.run(program, args)
  if (code !== 0) throw failed(agent, output, args)
}

/** A copy of an agent's file, named by when it is made, or one there already that holds the same: undefined where there is no file. */
const copied = (io: SyncIo, agent: SyncedAgent, path: string, at: string): string | undefined => {
  if (!existsSync(path)) return undefined
  const copies = join(io.folder, 'backups')
  const copy = join(copies, `${agent}-${at.replace(/[:.]/g, '-')}${path.slice(path.lastIndexOf('.'))}`)
  mkdirSync(copies, { recursive: true })
  // Made in this step already, before anything was written.
  if (existsSync(copy)) return copy
  const now = readFileSync(path)
  const same = readdirSync(copies)
    .filter((name) => name.startsWith(`${agent}-`))
    .toSorted()
    .find((name) => readFileSync(join(copies, name)).equals(now))
  if (same !== undefined) return join(copies, same)
  // What they wrote out in it is read by no one else.
  writeFileSync(copy, now, { mode: 0o600 })
  return copy
}

/** Keeps a copy of an agent's file before Althar first writes to it. */
export const backUp = (io: SyncIo, record: SyncRecord, agent: SyncedAgent, path: string, at = io.now()): SyncRecord => {
  if (record.backups[agent] !== undefined) return record
  const copy = copied(io, agent, path, at)
  return copy === undefined ? record : { ...record, backups: { ...record.backups, [agent]: copy } }
}

/** One of the person's own, kept before the way they picked is written over it. */
const keptBefore = (io: SyncIo, agent: SyncedAgent, path: string, spec: ServerSpec, at: string): Before => {
  const copy = copied(io, agent, path, at) ?? ''
  const { keeps } = keeperOf(agent)
  const text = textIn(path) ?? ''
  const entry = keeps.kind === 'command' ? keeps.entryIn(text, spec.name) : entryIn(text, [keeps.under, spec.name])
  return { spec, copy, ...(entry === undefined ? {} : { entry }) }
}

/** What is said where one of the person's own can't be written back whole: where the copy is that has it. */
const hasACopy = (agent: SyncedAgent, { spec, copy }: Before) =>
  `${keeperOf(agent).name}: Althar can’t write your own ${spec.name} back as it was. It is in the copy it kept of your settings, ${copy}.`

/** Writes an entry back as it stood: verbatim in a file edited in place, else through the agent's command. */
const writeEntry = async (io: SyncIo, agent: SyncedAgent, path: string, name: string, entry: string) => {
  const { program, keeps } = keeperOf(agent)
  if (keeps.kind === 'file') return putEntryBack(path, keeps, name, entry)
  const args = keeps.again(name, entry)
  const { code, output } = await io.run(program, args)
  if (code !== 0) throw failed(agent, output, args)
}

/** A failure to give one of the person's back, after which nothing of it stands there: tried again at the next look. */
class NotBack extends Error {}

/** Puts one of the person's back where nothing stands: whole, or as much as the agent's command takes. */
const restore = async (io: SyncIo, agent: SyncedAgent, path: string, before: Before) => {
  if (typeof before.entry === 'string')
    try {
      return await writeEntry(io, agent, path, before.spec.name, before.entry)
    } catch (error) {
      throw new NotBack(`${said(error)} ${hasACopy(agent, before)}`)
    }
  if (keeperOf(agent).cant?.(before.spec) === undefined)
    await write(io, agent, path, before.spec).catch((error) => {
      throw new NotBack(`${said(error)} ${hasACopy(agent, before)}`)
    })
  throw new Error(hasACopy(agent, before))
}

const read = (io: SyncIo) => SYNCED_AGENTS.map((agent) => agentServers(agent, io.home))

const isOf = (agent: SyncedAgent, server: string) => (each: { readonly agent: SyncedAgent; readonly spec: ServerSpec }) =>
  each.agent === agent && each.spec.name === server
const isNotOf = (agent: SyncedAgent, server: string) => (each: { readonly agent: SyncedAgent; readonly spec: ServerSpec }) =>
  !isOf(agent, server)(each)

/** The record as it is once an agent keeps its servers in another file: what was kept of the one before stays with that one. */
const movedTo = (record: SyncRecord, was: string, found: AgentServers): SyncRecord => {
  const { agent, path, servers } = found
  const { [path]: back, ...others } = record.others ?? {}
  const its = <A extends { readonly agent: SyncedAgent }>(all: ReadonlyArray<A> | undefined, own: boolean) =>
    (all ?? []).filter((each) => (each.agent === agent) === own)
  // A file that has gone was renamed, and what Althar wrote there is still its own where the new one has it.
  const carried = back === undefined && !existsSync(was)
  const written = (each: Added) => {
    const now = servers.find((server) => server.name === each.spec.name)
    return carried && now !== undefined && asWritten(now, each.spec)
  }
  const added = its(record.added, true)
  const left: Elsewhere = { seen: record.seen[agent], added: added.filter((each) => !written(each)), began: its(record.began, true) }
  const names = servers.map((server) => server.name)
  const empty = left.seen.length + left.added.length + left.began.length === 0
  return {
    ...record,
    seen: { ...record.seen, [agent]: back?.seen ?? names.filter((name) => !carried || record.seen[agent].includes(name)) },
    added: [...its(record.added, false), ...(back?.added ?? added.filter(written))],
    began: [...its(record.began, false), ...(back?.began ?? [])],
    files: { ...record.files, [agent]: path },
    others: empty ? others : { ...others, [was]: left },
  }
}

const GONE = 'it’s gone, or empty, and it had servers when Althar last looked'

/**
 * The record and each agent's servers, as they are now. A file that isn't there, or has nothing in it, says nothing of the
 * servers that were seen there: it is one that can't be read, until one that can says what is in it.
 */
const lookedAt = (kept: SyncRecord, found: ReadonlyArray<AgentServers>) => {
  let record = kept
  for (const each of found) {
    const was = record.files?.[each.agent]
    if (was !== undefined && was !== each.path) record = movedTo(record, was, each)
  }
  record = { ...record, files: Object.fromEntries(found.map(({ agent, path }) => [agent, path])) }
  const had = (agent: SyncedAgent) =>
    record.seen[agent].length > 0 || [...record.added, ...(record.began ?? [])].some((each) => each.agent === agent)
  return { record, agents: found.map((each) => (each.nothing === true && had(each.agent) ? { ...each, problem: GONE } : each)) }
}

export const looked = (io: SyncIo): { readonly record: SyncRecord; readonly agents: ReadonlyArray<AgentServers> } =>
  lookedAt(readRecord(io), read(io))

/** Keeps the record with each agent's servers as last seen now. */
export const keepSeen = (io: SyncIo, kept: SyncRecord): SyncRecord => {
  const { record, agents } = lookedAt(kept, read(io))
  const next = { ...record, seen: seenNow(agents, record.seen) }
  writeRecord(io, next)
  return next
}

/** What an agent's file has of a server; undefined where it can't be read, too. */
const serverIn = (agents: ReadonlyArray<AgentServers>, agent: SyncedAgent, name: string) => {
  const found = agents.find((each) => each.agent === agent)
  return found?.problem === undefined ? found?.servers.find((server) => server.name === name) : undefined
}

const pathOf = (agents: ReadonlyArray<AgentServers>, agent: SyncedAgent) => agents.find((each) => each.agent === agent)?.path ?? ''

/** Why an agent's file couldn't be read, so what Althar wrote there stays its own until it can. */
const unread = (agents: ReadonlyArray<AgentServers>, agent: SyncedAgent): string | undefined => {
  const found = agents.find((each) => each.agent === agent)
  return found?.problem === undefined ? undefined : `${keeperOf(agent).name}: ${found.file}: ${found.problem}.`
}

/** What is said where the person took out what was written over one of their own: where their own is. */
const takenOver = (agent: SyncedAgent, { spec, copy }: Before) =>
  `${keeperOf(agent).name}: ${spec.name}, which you took out, was written over your own as you picked. Your own is in the copy Althar kept of your settings, ${copy}.`

/** Keeps the record with a write about to begin. */
const beginning = (io: SyncIo, record: SyncRecord, began: Began): SyncRecord => {
  const next = { ...record, began: [...(record.began ?? []), began] }
  writeRecord(io, next)
  return next
}

/** The record once a write of it is over, whatever came of it. */
const over = (record: SyncRecord, agent: SyncedAgent, name: string): SyncRecord => ({
  ...record,
  began: (record.began ?? []).filter(isNotOf(agent, name)),
})

/**
 * Writes a server into an agent, over another way of it where `instead` is the one there, and keeps that it did. In a file
 * edited in place that is one write; through the agent's command the old one goes first, and is put back where the new one
 * can't be written. Gives the record, and what went wrong.
 */
const written = async (
  io: SyncIo,
  found: SyncRecord,
  agent: SyncedAgent,
  path: string,
  spec: ServerSpec,
  instead: ServerSpec | undefined,
): Promise<{ readonly record: SyncRecord; readonly error?: string }> => {
  const at = io.now()
  let record = found
  const mine = record.added.find(isOf(agent, spec.name))
  let before: Before | null | undefined
  try {
    record = backUp(io, record, agent, path, at)
    before =
      mine !== undefined
        ? mine.before
        : instead !== undefined
          ? keptBefore(io, agent, path, instead, at)
          : record.replaced?.find((each) => each.agent === agent && each.before.spec.name === spec.name)?.before
  } catch (error) {
    return { record, error: said(error) }
  }
  const kept = before === undefined || before === null ? {} : { before }
  record = beginning(io, record, { agent, spec, at, ...kept, ...(mine === undefined ? {} : { was: mine }) })
  const first = instead !== undefined && keeperOf(agent).keeps.kind === 'command'
  try {
    if (first) await unwrite(io, agent, path, spec.name)
  } catch (error) {
    return { record: over(record, agent, spec.name), error: said(error) }
  }
  try {
    await write(io, agent, path, spec)
  } catch (error) {
    if (!first) return { record: over(record, agent, spec.name), error: said(error) }
    try {
      if (mine !== undefined)
        await write(io, agent, path, mine.spec).catch((again) => {
          throw new NotBack(said(again))
        })
      else if (before !== undefined && before !== null) await restore(io, agent, path, before)
    } catch (lost) {
      const why = `${said(error)} ${said(lost)}`
      return { record: lost instanceof NotBack ? record : over(record, agent, spec.name), error: why }
    }
    return { record: over(record, agent, spec.name), error: said(error) }
  }
  return {
    record: {
      ...over(record, agent, spec.name),
      added: [...record.added.filter(isNotOf(agent, spec.name)), { agent, spec, at, ...kept }],
      seen: { ...record.seen, [agent]: [...new Set([...record.seen[agent], spec.name])] },
      replaced: (record.replaced ?? []).filter((each) => !(each.agent === agent && each.before.spec.name === spec.name)),
    },
  }
}

/**
 * Takes what Althar wrote back out of an agent, and gives back what it was written over. One that can't be given back stays as
 * Althar wrote it, and where the person's is, is said.
 */
const tookBack = async (
  io: SyncIo,
  found: SyncRecord,
  added: Added,
  path: string,
): Promise<{ readonly record: SyncRecord; readonly error?: string }> => {
  const { agent, spec, before } = added
  const { name } = spec
  const out = (record: SyncRecord): SyncRecord => ({
    ...over(record, agent, name),
    added: record.added.filter(isNotOf(agent, name)),
    seen:
      before === undefined || before === null ? { ...record.seen, [agent]: record.seen[agent].filter((one) => one !== name) } : record.seen,
  })
  if (before === undefined || before === null)
    try {
      await unwrite(io, agent, path, name)
      return { record: out(found) }
    } catch (error) {
      return { record: found, error: said(error) }
    }
  const { entry } = before
  if (typeof entry !== 'string') return { record: found, error: hasACopy(agent, before) }
  const record = beginning(io, found, { agent, spec, at: io.now(), before })
  try {
    if (keeperOf(agent).keeps.kind === 'command') await unwrite(io, agent, path, name)
  } catch (error) {
    return { record: over(record, agent, name), error: said(error) }
  }
  try {
    await writeEntry(io, agent, path, name, entry)
    return { record: out(record) }
  } catch (error) {
    if (keeperOf(agent).keeps.kind === 'file') return { record: over(record, agent, name), error: said(error) }
    try {
      await write(io, agent, path, spec)
      return { record: over(record, agent, name), error: said(error) }
    } catch {
      return { record, error: `${said(error)} ${hasACopy(agent, before)}` }
    }
  }
}

/**
 * The record and the agents' servers, once what a stop left part-way is over: what was written is Althar's; and where it had
 * taken a server out and written nothing in its place, that one is given back, and never taken for one the person took out.
 */
export const settled = async (io: SyncIo) => {
  let { record, agents } = looked(io)
  const errors: Array<string> = []
  if ((record.began ?? []).length === 0) return { record, agents, errors }
  for (const each of record.began ?? []) {
    const { agent, spec, before, was } = each
    if (unread(agents, agent) !== undefined) continue
    const now = serverIn(agents, agent, spec.name)
    const others = record.added.filter(isNotOf(agent, spec.name))
    const done = (added: ReadonlyArray<Added>) => {
      // Seen there: what Althar gives back is none the person added.
      const seen = { ...record.seen, [agent]: [...new Set([...record.seen[agent], spec.name])] }
      record = { ...over(record, agent, spec.name), added: [...others, ...added], seen }
    }
    if (now !== undefined) {
      const mine: Added = { agent, spec, at: each.at, ...(before === undefined || before === null ? {} : { before }) }
      done(asWritten(now, spec) ? [mine] : was !== undefined && was !== null && asWritten(now, was.spec) ? [was] : [])
      continue
    }
    const path = pathOf(agents, agent)
    try {
      if (was !== undefined && was !== null) await write(io, agent, path, was.spec)
      else if (before !== undefined && before !== null) await restore(io, agent, path, before)
      done(was === undefined || was === null ? [] : [was])
    } catch (error) {
      errors.push(said(error))
      if (!(error instanceof NotBack) && (was === undefined || was === null)) done([])
    }
  }
  writeRecord(io, record)
  ;({ record, agents } = looked(io))
  return { record, agents, errors }
}

export const seenNow = (agents: ReadonlyArray<AgentServers>, before: SyncRecord['seen']): SyncRecord['seen'] =>
  Object.fromEntries(
    SYNCED_AGENTS.map((agent) => {
      const found = agents.find((each) => each.agent === agent)
      // A file it can't read says nothing of what is in it now: what was seen stays.
      return [agent, found === undefined || found.problem !== undefined ? before[agent] : found.servers.map((server) => server.name)]
    }),
  ) as SyncRecord['seen']

/** A failure, in its own words. */
const said = (error: unknown) => (error instanceof Error ? error.message : String(error))

/** Sync's steps on one record, one at a time: a read of Settings that brings the agents in step, and a press, never at once. */
const queues = new Map<string, Promise<unknown>>()
export const serialized = <A>(io: { readonly folder: string }, step: () => Promise<A> | A): Promise<A> => {
  const before = queues.get(io.folder) ?? Promise.resolve()
  const next = before.then(step, step)
  queues.set(
    io.folder,
    next.then(
      () => undefined,
      () => undefined,
    ),
  )
  return next
}

const idOf = (io: SyncIo, server: string, agent: SyncedAgent) => `${io.now()}:${server}:${agent}`

/**
 * Brings the agents in step, while the switch is on: what the person took
 * out of an agent since is kept out there; what they added to one is copied
 * to the others; and what the plan adds is written, each through its agent's
 * own command. A write that fails is said, and the rest goes on.
 */
const reconcileNow = async (io: SyncIo): Promise<{ readonly record: SyncRecord; readonly errors: ReadonlyArray<string> }> => {
  let { record, agents, errors } = await settled(io)
  if (!record.on) {
    record = { ...record, seen: seenNow(agents, record.seen), looked: true, ...(errors.length === 0 ? {} : { errors }) }
    writeRecord(io, record)
    return { record, errors }
  }
  /** Servers the person added to an agent since Althar last looked, by the agent they added it to. */
  const fresh = new Map<string, SyncedAgent>()
  const keptOut = { ...record.keptOut }
  const since: Array<SinceEntry> = [...record.since]
  let replaced = [...(record.replaced ?? [])]
  let added = [...record.added]
  /** Taken out by Althar itself, and not given back yet. */
  const underWay = (agent: SyncedAgent, name: string) => (record.began ?? []).some(isOf(agent, name))
  const tookOut = (agent: SyncedAgent, name: string) => {
    keptOut[agent] = [...new Set([...keptOut[agent], name])]
    since.unshift({ id: idOf(io, name, agent), at: io.now(), server: name, kind: 'tookOut', from: agent, to: [] })
  }
  for (const found of agents) {
    if (found.problem !== undefined) continue
    const { agent } = found
    const now = new Set(found.servers.map((server) => server.name))
    const before = new Set(record.seen[agent])
    if (record.looked === true) for (const name of now) if (!before.has(name) && !fresh.has(name)) fresh.set(name, agent)
    // What Althar added there and the person took out: it stays out there. What it was written over is kept, and said.
    for (const gone of added.filter((each) => each.agent === agent && !now.has(each.spec.name) && !underWay(agent, each.spec.name))) {
      tookOut(agent, gone.spec.name)
      added = added.filter((each) => each !== gone)
      if (gone.before !== undefined && gone.before !== null) replaced.push({ agent, before: gone.before })
    }
    // What the person took out of an agent that was theirs there: kept out too, so it isn't copied back.
    for (const name of before) if (!now.has(name) && !record.added.some(isOf(agent, name)) && !underWay(agent, name)) tookOut(agent, name)
    replaced = replaced.filter((each) => each.agent !== agent || !now.has(each.before.spec.name))
  }
  // One Althar wrote that the person changed since is theirs now: it is no longer Althar's to take back, and a pick that made it
  // so is asked again, under To settle, rather than written over their change.
  const picks = { ...record.picks }
  added = added.filter((each) => {
    const now = serverIn(agents, each.agent, each.spec.name)
    if (now === undefined || asWritten(now, each.spec)) return true
    if (picks[each.spec.name] !== undefined && picks[each.spec.name] !== 'apart') delete picks[each.spec.name]
    return false
  })
  record = { ...record, keptOut, added, since, picks, replaced }
  // Nothing is written where what is written couldn't be kept.
  writeRecord(io, record)
  // One kept out of an agent that Althar couldn't take back yet, still as written there: taken back again now, or said again.
  for (const each of added) {
    if (!keptOut[each.agent].includes(each.spec.name) || serverIn(agents, each.agent, each.spec.name) === undefined) continue
    const back = await tookBack(io, record, each, pathOf(agents, each.agent))
    record = back.record
    if (back.error !== undefined) errors.push(back.error)
  }
  const plan = planSync(record, agents)
  const copiedTo = new Map<string, Array<SyncedAgent>>()
  const writes = [...plan.replaces, ...plan.adds.map((each) => ({ ...each, before: undefined }))]
  for (const { agent, spec, before } of writes) {
    if (underWay(agent, spec.name)) continue
    const done = await written(io, record, agent, pathOf(agents, agent), spec, before)
    record = done.record
    writeRecord(io, record)
    if (done.error !== undefined) errors.push(done.error)
    else if (fresh.has(spec.name)) copiedTo.set(spec.name, [...(copiedTo.get(spec.name) ?? []), agent])
  }
  // A server the person added to one agent, now copied to the others: said under Since, with Undo.
  for (const [server, to] of copiedTo) {
    const from = fresh.get(server)
    if (from !== undefined)
      record = { ...record, since: [{ id: idOf(io, server, from), at: io.now(), server, kind: 'copied', from, to }, ...record.since] }
  }
  errors = [...new Set([...errors, ...(record.replaced ?? []).map((each) => takenOver(each.agent, each.before))])]
  record = keepSeen(io, { ...record, since: record.since.slice(0, 20), looked: true, errors })
  return { record, errors }
}

/** Brings the agents in step, one step of sync at a time. */
export const reconcile = (io: SyncIo) => serialized(io, () => reconcileNow(io))

/** Turns the switch on, and brings the agents in step. */
export const turnOn = (io: SyncIo) =>
  serialized(io, () => {
    writeRecord(io, { ...readRecord(io), on: true })
    return reconcileNow(io)
  })

/**
 * Turns the switch off: what it added stays in each agent, the person's now,
 * or comes back out of each, where it is still as Althar wrote it. What the
 * person changed since stays as they left it.
 */
export const turnOff = (io: SyncIo, takeBack: boolean): Promise<{ readonly errors: ReadonlyArray<string> }> =>
  serialized(io, async () => {
    const { agents, ...found } = await settled(io)
    let errors = found.errors
    // Off first: Althar stopping part-way leaves the rest its own, and never writes back what was taken out.
    let record: SyncRecord = { ...found.record, on: false }
    if (takeBack) {
      writeRecord(io, record)
      errors.push(...(record.replaced ?? []).map((each) => takenOver(each.agent, each.before)))
      record = { ...record, replaced: [] }
      for (const each of record.added) {
        const back = await goneBack(io, record, agents, each)
        record = back.record
        writeRecord(io, record)
        if (back.error !== undefined) errors.push(back.error)
      }
    } else record = { ...record, added: [] }
    // A file that can't be read is said once, whatever Althar has in it.
    errors = [...new Set(errors)]
    keepSeen(io, { ...record, errors })
    return { errors }
  })

/**
 * Takes one Althar wrote back where it is still as it wrote it. One changed since, or gone, is the person's now and left as it
 * is, with what it was written over said where it is gone; one in a file that can't be read stays Althar's.
 */
const goneBack = async (io: SyncIo, record: SyncRecord, agents: ReadonlyArray<AgentServers>, each: Added) => {
  const { agent, spec, before } = each
  const problem = unread(agents, agent)
  if (problem !== undefined) return { record, error: problem }
  const now = serverIn(agents, agent, spec.name)
  if (now !== undefined && asWritten(now, spec)) return await tookBack(io, record, each, pathOf(agents, agent))
  // Taken out by Althar itself, and not given back yet: said as that was tried.
  if ((record.began ?? []).some(isOf(agent, spec.name))) return { record }
  const theirs = { ...record, added: record.added.filter((one) => one !== each) }
  return now === undefined && before !== undefined && before !== null
    ? { record: theirs, error: takenOver(agent, before) }
    : { record: theirs }
}

/**
 * Keeps a server out of one agent: taken back out where Althar added it and
 * it is still as Althar wrote it; left as it is where the person changed it
 * since, which makes it theirs; left out of the plan where it isn't there.
 */
const keepOutNow = async (io: SyncIo, among: ReadonlyArray<SyncedAgent>, server: string) => {
  const { agents, errors, ...found } = await settled(io)
  let record = found.record
  for (const agent of among)
    record = { ...record, keptOut: { ...record.keptOut, [agent]: [...new Set([...record.keptOut[agent], server])] } }
  writeRecord(io, record)
  for (const agent of among) {
    const mine = record.added.find(isOf(agent, server))
    if (mine === undefined) continue
    const back = await goneBack(io, record, agents, mine)
    record = back.record
    if (back.error !== undefined) errors.push(back.error)
  }
  keepSeen(io, { ...record, errors })
}

export const keepOut = (io: SyncIo, agent: SyncedAgent, server: string) => serialized(io, () => keepOutNow(io, [agent], server))

const putBackNow = (io: SyncIo, agent: SyncedAgent, server: string) => {
  const record = readRecord(io)
  writeRecord(io, { ...record, keptOut: { ...record.keptOut, [agent]: record.keptOut[agent].filter((name) => name !== server) } })
  return reconcileNow(io)
}

/** Puts a server kept out of an agent back in the plan, and, while the switch is on, back in the agent. */
export const putBack = (io: SyncIo, agent: SyncedAgent, server: string) => serialized(io, () => putBackNow(io, agent, server))

/** Picks whose way a server set up two ways runs everywhere, or leaves it out of syncing. */
export const pickWay = (io: SyncIo, server: string, way: SyncedAgent | 'apart') =>
  serialized(io, () => {
    const record = readRecord(io)
    writeRecord(io, { ...record, picks: { ...record.picks, [server]: way } })
    return reconcileNow(io)
  })

/** Undoes a line under Since: what it copied taken back out of each agent and kept out; what was taken out put back. */
export const undoSince = (io: SyncIo, id: string) =>
  serialized(io, async () => {
    const record = readRecord(io)
    const entry = record.since.find((each) => each.id === id)
    if (entry === undefined || entry.undone === true) return
    writeRecord(io, { ...record, since: record.since.map((each) => (each.id === id ? { ...each, undone: true } : each)) })
    if (entry.kind === 'copied') await keepOutNow(io, entry.to, entry.server)
    else await putBackNow(io, entry.from, entry.server)
  })

/**
 * A server's sign-in in one agent, as the line the person runs in a terminal:
 * each agent keeps its own, so each signs in on its own. It goes off To settle
 * once started. OpenCode's is started from OpenCode itself. Each word is one to the shell, whatever the server is called.
 */
export const signIn = (io: SyncIo, agent: SyncedAgent, server: string): string | undefined => {
  const record = readRecord(io)
  writeRecord(io, { ...record, signedIn: [...new Set([...record.signedIn, `${server}:${agent}`])] })
  const { program, keeps } = keeperOf(agent)
  return keeps.kind === 'command' ? [program, ...keeps.login(server).map((word) => quoted(word))].join(' ') : undefined
}

/** How the switch stands, and what turning it on would do: for Settings, which says a record that can't be read. */
export const syncState = (io: SyncIo) => {
  try {
    const { record, agents } = looked(io)
    return { record, plan: planSync(record, agents) }
  } catch (error) {
    return { record: { ...emptyRecord, errors: [said(error)] }, plan: planSync(emptyRecord, read(io)) }
  }
}
