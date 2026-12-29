import { randomBytes } from 'node:crypto'
import {
  accessSync,
  chmodSync,
  constants,
  copyFileSync,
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

const recordPath = (io: SyncIo) => join(io.folder, 'mcp-sync.json')

export const readRecord = (io: SyncIo): SyncRecord => {
  try {
    const path = recordPath(io)
    return existsSync(path) ? { ...emptyRecord, ...(JSON.parse(readFileSync(path, 'utf8')) as Partial<SyncRecord>) } : emptyRecord
  } catch {
    return emptyRecord
  }
}

export const writeRecord = (io: SyncIo, record: SyncRecord) => {
  mkdirSync(io.folder, { recursive: true })
  writeFileSync(recordPath(io), `${JSON.stringify(record, null, 2)}\n`)
}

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

/** Puts a text in an agent's file whole or not at all: beside it first, then in its place, with the mode the file had. A link is written through. */
const put = (path: string, text: string) => {
  const file = followed(path)
  const there = existsSync(file)
  // One the person can't write is refused here, as it would be written in place.
  if (there) accessSync(file, constants.W_OK)
  const next = join(dirname(file), `.althar-${randomBytes(6).toString('hex')}`)
  try {
    writeFileSync(next, text, { flush: true, ...(there ? { mode: 0o600 } : {}) })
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

/**
 * Writes into an agent's file in place, for one with no command for it (its keeper's `file`, OpenCode's), keeping its
 * comments and the rest as the person wrote it. The file is read again here, as it may have changed since it was looked
 * at: one that isn't what the agent writes, half merged or cut short, is left as it is.
 */
export const editInPlace = (
  path: string,
  keeps: Extract<ServerKeeper['keeps'], { readonly kind: 'file' }>,
  name: string,
  value: Record<string, unknown> | undefined,
) => {
  const was = textIn(path)
  const found = was ?? keeps.fresh
  if (!isJson(found)) throw unreadable(path)
  const at = [keeps.under, name]
  const text = value === undefined ? withoutLastComma(found, at) : found
  const next = applyEdits(text, modify(text, at, value, { formattingOptions: { insertSpaces: true, tabSize: 2 } }))
  if (next === was) return
  mkdirSync(dirname(path), { recursive: true })
  put(path, next)
}

/** Why an agent's command failed, in its own words, short. */
const failed = (agent: SyncedAgent, output: string) =>
  new Error(`${keeperOf(agent).name}: ${output.trim().split('\n').slice(-1)[0] ?? 'it failed'}`)

/** Adds one server to one agent, through its own command, or into its file where it has none for it. */
const write = async (io: SyncIo, agent: SyncedAgent, path: string, spec: ServerSpec) => {
  const { program, keeps } = keeperOf(agent)
  if (keeps.kind === 'file') return editInPlace(path, keeps, spec.name, keeps.entry(spec))
  const { code, output } = await io.run(program, keeps.add(spec))
  if (code !== 0) throw failed(agent, output)
}

/** Takes one server out of one agent, through its own command, or out of its file where it has none for it. */
const unwrite = async (io: SyncIo, agent: SyncedAgent, path: string, name: string) => {
  const { program, keeps } = keeperOf(agent)
  if (keeps.kind === 'file') return editInPlace(path, keeps, name, undefined)
  const { code, output } = await io.run(program, keeps.remove(name))
  if (code !== 0) throw failed(agent, output)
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
  copyFileSync(path, copy)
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

/** Puts one of the person's back through its agent's command, after what was to go in its place couldn't: whole, or as much as the command takes. */
const restore = async (io: SyncIo, agent: SyncedAgent, path: string, before: Before) => {
  const { program, keeps, cant } = keeperOf(agent)
  if (keeps.kind === 'command' && before.entry !== undefined) {
    const { code, output } = await io.run(program, keeps.again(before.spec.name, before.entry))
    if (code !== 0) throw new Error(`${failed(agent, output).message} ${hasACopy(agent, before)}`)
    return
  }
  if (cant?.(before.spec) === undefined) await write(io, agent, path, before.spec).catch(() => undefined)
  throw new Error(hasACopy(agent, before))
}

/**
 * Writes the way the person picked over how an agent runs a server. In a file edited in place that is one write; through the
 * agent's command the old one goes first, and is put `back` where the new one can't be written.
 */
const writeOver = async (io: SyncIo, agent: SyncedAgent, path: string, spec: ServerSpec, back: () => Promise<void>) => {
  if (keeperOf(agent).keeps.kind === 'file') return await write(io, agent, path, spec)
  await unwrite(io, agent, path, spec.name)
  try {
    await write(io, agent, path, spec)
  } catch (error) {
    const lost = await back().then(() => undefined, said)
    throw lost === undefined ? error : new Error(`${said(error)} ${lost}`)
  }
}

const read = (io: SyncIo) => SYNCED_AGENTS.map((agent) => agentServers(agent, io.home))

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
  let record = readRecord(io)
  const agents = read(io)
  if (!record.on) {
    const looked = { ...record, seen: seenNow(agents, record.seen), looked: true }
    writeRecord(io, looked)
    return { record: looked, errors: [] }
  }
  const errors: Array<string> = []
  /** Servers the person added to an agent since Althar last looked, by the agent they added it to. */
  const fresh = new Map<string, SyncedAgent>()
  const keptOut = { ...record.keptOut }
  const since: Array<SinceEntry> = [...record.since]
  let added = [...record.added]
  for (const found of agents) {
    if (found.problem !== undefined) continue
    const now = new Set(found.servers.map((server) => server.name))
    const before = new Set(record.seen[found.agent])
    if (record.looked === true) for (const name of now) if (!before.has(name) && !fresh.has(name)) fresh.set(name, found.agent)
    // What Althar added there and the person took out: it stays out there.
    for (const gone of added.filter((each) => each.agent === found.agent && !now.has(each.spec.name))) {
      keptOut[found.agent] = [...new Set([...keptOut[found.agent], gone.spec.name])]
      added = added.filter((each) => each !== gone)
      since.unshift({
        id: idOf(io, gone.spec.name, found.agent),
        at: io.now(),
        server: gone.spec.name,
        kind: 'tookOut',
        from: found.agent,
        to: [],
      })
    }
    // What the person took out of an agent that was theirs there: kept out too, so it isn't copied back.
    for (const name of before)
      if (!now.has(name) && !record.added.some((each) => each.agent === found.agent && each.spec.name === name)) {
        keptOut[found.agent] = [...new Set([...keptOut[found.agent], name])]
        since.unshift({ id: idOf(io, name, found.agent), at: io.now(), server: name, kind: 'tookOut', from: found.agent, to: [] })
      }
  }
  // One Althar wrote that the person changed since is theirs now: it is no longer Althar's to take back, and a pick that made it
  // so is asked again, under To settle, rather than written over their change.
  const picks = { ...record.picks }
  for (const each of [...added]) {
    const found = agents.find((agent) => agent.agent === each.agent)
    const now = found?.problem === undefined ? found?.servers.find((server) => server.name === each.spec.name) : undefined
    if (now === undefined || asWritten(now, each.spec)) continue
    added = added.filter((one) => one !== each)
    if (picks[each.spec.name] !== undefined && picks[each.spec.name] !== 'apart') delete picks[each.spec.name]
  }
  // One kept out of an agent that Althar couldn't take back yet, still as written there: taken back again now, or said again.
  for (const each of [...added]) {
    if (!keptOut[each.agent].includes(each.spec.name)) continue
    const found = agents.find((agent) => agent.agent === each.agent)
    if (found === undefined || found.problem !== undefined) continue
    try {
      await unwrite(io, each.agent, found.path, each.spec.name)
      added = added.filter((one) => one !== each)
    } catch (error) {
      errors.push(said(error))
    }
  }
  record = { ...record, keptOut, added, since, picks }
  const plan = planSync(record, agents)
  const copiedTo = new Map<string, Array<SyncedAgent>>()
  const at = io.now()
  for (const { agent, spec } of [...plan.replaces, ...plan.adds]) {
    const path = agents.find((each) => each.agent === agent)?.path ?? ''
    try {
      record = backUp(io, record, agent, path, at)
      const over = plan.replaces.find((each) => each.agent === agent && each.spec.name === spec.name)?.before
      const mine = record.added.find((each) => each.agent === agent && each.spec.name === spec.name)
      if (over === undefined) await write(io, agent, path, spec)
      else if (mine !== undefined) await writeOver(io, agent, path, spec, () => write(io, agent, path, mine.spec))
      else {
        const before = keptBefore(io, agent, path, over, at)
        await writeOver(io, agent, path, spec, () => restore(io, agent, path, before))
      }
      record = {
        ...record,
        added: [...record.added.filter((one) => !(one.agent === agent && one.spec.name === spec.name)), { agent, spec, at: io.now() }],
      }
      if (fresh.has(spec.name)) copiedTo.set(spec.name, [...(copiedTo.get(spec.name) ?? []), agent])
    } catch (error) {
      errors.push(said(error))
    }
  }
  // A server the person added to one agent, now copied to the others: said under Since, with Undo.
  for (const [server, to] of copiedTo) {
    const from = fresh.get(server)
    if (from !== undefined)
      record = { ...record, since: [{ id: idOf(io, server, from), at: io.now(), server, kind: 'copied', from, to }, ...record.since] }
  }
  record = { ...record, seen: seenNow(read(io), record.seen), since: record.since.slice(0, 20), looked: true, errors }
  writeRecord(io, record)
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
    const record = readRecord(io)
    const errors: Array<string> = []
    // What it couldn't take back stays its own, to take back again; the rest is the person's now.
    const kept: Array<Added> = []
    if (takeBack) {
      const agents = read(io)
      for (const each of record.added) {
        const found = agents.find((agent) => agent.agent === each.agent)
        const now = found?.servers.find((server) => server.name === each.spec.name)
        // Changed since, or gone: the person's now, and left as it is.
        if (found === undefined || found.problem !== undefined || now === undefined || !asWritten(now, each.spec)) continue
        try {
          await unwrite(io, each.agent, found.path, each.spec.name)
        } catch (error) {
          errors.push(said(error))
          kept.push(each)
        }
      }
    }
    writeRecord(io, { ...record, on: false, added: kept, errors, seen: seenNow(read(io), record.seen) })
    return { errors }
  })

/**
 * Keeps a server out of one agent: taken back out where Althar added it and
 * it is still as Althar wrote it; left as it is where the person changed it
 * since, which makes it theirs; left out of the plan where it isn't there.
 */
const keepOutNow = async (io: SyncIo, agent: SyncedAgent, server: string) => {
  const record = readRecord(io)
  const mine = record.added.find((each) => each.agent === agent && each.spec.name === server)
  const found = agentServers(agent, io.home)
  const now = found.servers.find((each) => each.name === server)
  const errors: Array<string> = []
  let stillMine = false
  if (mine !== undefined && now !== undefined && found.problem === undefined && asWritten(now, mine.spec))
    try {
      await unwrite(io, agent, found.path, server)
    } catch (error) {
      errors.push(said(error))
      stillMine = true
    }
  writeRecord(io, {
    ...record,
    added: stillMine ? record.added : record.added.filter((each) => each !== mine),
    keptOut: { ...record.keptOut, [agent]: [...new Set([...record.keptOut[agent], server])] },
    errors,
    seen: seenNow(read(io), record.seen),
  })
}

export const keepOut = (io: SyncIo, agent: SyncedAgent, server: string) => serialized(io, () => keepOutNow(io, agent, server))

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
    if (entry.kind === 'copied') for (const agent of entry.to) await keepOutNow(io, agent, entry.server)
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

/** How the switch stands, and what turning it on would do: for Settings. */
export const syncState = (io: SyncIo) => {
  const record = readRecord(io)
  const agents = read(io)
  return { record, plan: planSync(record, agents) }
}
