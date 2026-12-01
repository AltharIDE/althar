import { randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import {
  type HeardStatus,
  type Heard,
  heardOf,
  keeperOf,
  SYNCED_AGENTS,
  type ServerStatus,
  type SyncedAgent,
} from '@althar/provider-adapters'

import type { SyncIo } from './mcpSync'

/*
 * How each of the person's MCP servers stands in each of their agents, as the agents' own commands say it
 * (`claude mcp list`, `codex mcp list --json`, `opencode mcp list`), kept in Althar's own folder beside the sync record
 * (`mcp-health.json`) so the tiles can say Failed to start and Not signed in without asking every agent each time. What
 * a session says of a server as it works (`serverStatus.ts`) is kept there too, so a failure Althar saw shows without a
 * check. Each agent's words are read defensively: what isn't recognised is unknown, never guessed; an agent that couldn't
 * be asked keeps what it last said, for a day.
 */

/** What one agent's list said of one server (its keeper's words, read as `Heard`), kept with when it was read. */
export interface HealthEntry extends Heard {
  /** When it was read. */
  readonly at: string
}

export interface HealthRecord {
  /** When the agents were last asked; null before the first time. */
  readonly checkedAt: string | null
  /** By server name, then agent. */
  readonly servers: Readonly<Record<string, Partial<Record<SyncedAgent, HealthEntry>>>>
}

export const emptyHealth: HealthRecord = { checkedAt: null, servers: {} }

/** How long what an agent last said is kept while it can't be asked. */
const KEPT_FOR = 24 * 60 * 60 * 1000

const STATUSES: ReadonlyArray<string> = ['connected', 'needs-auth', 'failed', 'unknown']

const healthPath = (io: Pick<SyncIo, 'folder'>) => join(io.folder, 'mcp-health.json')

const entryOf = (value: unknown): HealthEntry | undefined => {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return undefined
  const entry = value as Readonly<Record<string, unknown>>
  if (typeof entry['status'] !== 'string' || !STATUSES.includes(entry['status']) || typeof entry['at'] !== 'string') return undefined
  return {
    status: entry['status'] as HeardStatus,
    at: entry['at'],
    ...(typeof entry['why'] === 'string' ? { why: entry['why'] } : {}),
    ...(entry['signIn'] === 'yes' || entry['signIn'] === 'none' ? { signIn: entry['signIn'] } : {}),
  }
}

/** What was last kept; empty where nothing was, or where the file is damaged. Never runs a command. */
export const readHealth = (io: Pick<SyncIo, 'folder'>): HealthRecord => {
  try {
    const path = healthPath(io)
    if (!existsSync(path)) return emptyHealth
    const parsed = JSON.parse(readFileSync(path, 'utf8')) as unknown
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) return emptyHealth
    const { checkedAt, servers } = parsed as Readonly<Record<string, unknown>>
    const kept: Record<string, Partial<Record<SyncedAgent, HealthEntry>>> = {}
    if (typeof servers === 'object' && servers !== null && !Array.isArray(servers))
      for (const [name, agents] of Object.entries(servers)) {
        if (typeof agents !== 'object' || agents === null) continue
        const row: Partial<Record<SyncedAgent, HealthEntry>> = {}
        for (const agent of SYNCED_AGENTS) {
          const entry = entryOf((agents as Readonly<Record<string, unknown>>)[agent])
          if (entry !== undefined) row[agent] = entry
        }
        if (Object.keys(row).length > 0) kept[name] = row
      }
    return { checkedAt: typeof checkedAt === 'string' ? checkedAt : null, servers: kept }
  } catch {
    return emptyHealth
  }
}

/** Writes the record whole or not at all: to a file beside it, then moved over it. */
const writeHealth = (io: Pick<SyncIo, 'folder'>, record: HealthRecord) => {
  mkdirSync(io.folder, { recursive: true })
  const path = healthPath(io)
  const next = `${path}.${randomBytes(6).toString('hex')}.tmp`
  try {
    writeFileSync(next, `${JSON.stringify(record, null, 2)}\n`)
    renameSync(next, path)
  } catch (error) {
    try {
      unlinkSync(next)
    } catch {
      // Never written, or gone already.
    }
    throw error
  }
}

/** Whether what was kept at `at` is still young enough to keep, at `now`. */
const fresh = (at: string, now: string) => {
  const then = Date.parse(at)
  const current = Date.parse(now)
  return Number.isFinite(then) && Number.isFinite(current) && current - then < KEPT_FOR
}

/**
 * What was kept, with what the agents asked now said: an agent asked has its entries replaced by what it said, one
 * that couldn't be asked keeps its own while they are younger than a day.
 */
export const mergeHealth = (
  before: HealthRecord,
  asked: Partial<Record<SyncedAgent, ReadonlyMap<string, Heard>>>,
  now: string,
): HealthRecord => {
  const servers: Record<string, Partial<Record<SyncedAgent, HealthEntry>>> = {}
  const put = (name: string, agent: SyncedAgent, entry: HealthEntry) => {
    servers[name] = { ...servers[name], [agent]: entry }
  }
  for (const [name, agents] of Object.entries(before.servers))
    for (const agent of SYNCED_AGENTS) {
      const entry = agents[agent]
      if (entry !== undefined && asked[agent] === undefined && fresh(entry.at, now)) put(name, agent, entry)
    }
  for (const agent of SYNCED_AGENTS) for (const [name, entry] of asked[agent] ?? []) put(name, agent, { ...entry, at: now })
  return { checkedAt: now, servers }
}

/**
 * Asks one agent through its own command, as its keeper says (`list`): each ask in turn, the next only where an older
 * version refused the one before; undefined where it couldn't be asked or said nothing readable.
 */
const ask = async (io: SyncIo, agent: SyncedAgent): Promise<ReadonlyMap<string, Heard> | undefined> => {
  try {
    const { program, list } = keeperOf(agent)
    for (const [at, one] of list.asks.entries()) {
      const { code, output } = await io.run(program, one.args)
      if (code === 0) return one.read(output)
      if (at === list.asks.length - 1 || list.older?.test(output) !== true) return undefined
    }
    return undefined
  } catch {
    return undefined
  }
}

/** One check a folder at a time: a second asked while one runs gets the first one's answer. */
const running = new Map<string, Promise<HealthRecord>>()

const checkNow = async (io: SyncIo): Promise<HealthRecord> => {
  try {
    const answers = await Promise.all(SYNCED_AGENTS.map(async (agent) => [agent, await ask(io, agent)] as const))
    const asked = Object.fromEntries(answers.filter(([, found]) => found !== undefined)) as Partial<
      Record<SyncedAgent, ReadonlyMap<string, Heard>>
    >
    // Read again only now, so what a session said meanwhile is kept with it.
    const record = mergeHealth(readHealth(io), asked, io.now())
    writeHealth(io, record)
    return record
  } catch {
    return readHealth(io)
  }
}

/**
 * Asks each agent that is on this computer, through its own command (each at once, each within the 60 seconds its
 * command is given), how its servers stand; keeps the answer and returns it. Never throws: what couldn't be asked is
 * left as it was.
 */
export const checkHealth = (io: SyncIo): Promise<HealthRecord> => {
  const before = running.get(io.folder)
  if (before !== undefined) return before
  const next = checkNow(io).finally(() => running.delete(io.folder))
  running.set(io.folder, next)
  return next
}

/**
 * Keeps what a session said of a server as it worked: one that failed to start, with the notice's words, one that
 * needs a sign-in, or one that connected. One still starting or turned off says nothing new, and isn't kept. Never throws.
 */
export const noteServerStatus = (io: SyncIo, agent: SyncedAgent, server: string, status: ServerStatus | HeardStatus, why?: string) => {
  try {
    if (status === 'pending' || status === 'disabled' || server.trim() === '') return
    const before = readHealth(io)
    const entry: HealthEntry = { ...heardOf(status, status === 'failed' ? why : undefined), at: io.now() }
    writeHealth(io, { ...before, servers: { ...before.servers, [server]: { ...before.servers[server], [agent]: entry } } })
  } catch {
    // What a session said is kept where it can be; a folder that can't be written to loses only this.
  }
}
