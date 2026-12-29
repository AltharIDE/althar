import { isDeepStrictEqual } from 'node:util'

import type * as acp from '@agentclientprotocol/sdk'

import {
  ALTHAR,
  anyMcpCallOf,
  fromAlthar,
  fromTitle,
  type McpCall,
  mcpCallInInput,
  namedCall,
  type SaidInPart,
  servedAs,
  serverSaid,
  stated,
  type ToolNames,
} from './mcpCalls'

/*
 * What an agent has said of one tool call while it runs, over its opening, its updates and its requests, and the one rule
 * that holds them together: a call that was, or becomes, an MCP call may be told in more detail, never as something else.
 * Once anything said of it disagrees with what was said before, on any bridge, the call is `changed` until it ends. It is
 * then none of Althar's own, whatever is said after, and its request waits for the person (the runtime's `decide`): no
 * telling which of the two is true, and none is worked out.
 *
 * A call that never was an MCP call is not held to it: agents say those anew as they go. Codex titles a command by the files
 * it reads, then asks about it as the command, and Claude Code says a command as its input arrives. Each is judged by what
 * its request says.
 */

/** A message's own words of a call, an opening's, an update's or a request's alike: none filled in from the call. */
export type Said = SaidInPart & { readonly locations?: ReadonlyArray<acp.ToolCallLocation> | null | undefined }

/** The server Claude Code's bridge says serves a call, and where its definition came from. */
interface Served {
  readonly name: string
  readonly source?: unknown
}

export interface CallSaid {
  readonly title?: string
  readonly kind?: string
  readonly rawInput?: unknown
  readonly locations?: ReadonlyArray<acp.ToolCallLocation>
  /** The MCP call it is, to any server: as its bridge names it, or else as its input or its title reads. */
  readonly call?: McpCall
  /** Whether the bridge named `call` itself, without which it is never Althar's. */
  readonly named?: true
  /** Whether its input is the call itself, as Codex's bridge shapes one, so an input that isn't says something else. */
  readonly byInput?: true
  /** The tool's name as Claude Code's bridge says it, an MCP tool's or not. */
  readonly tool?: string
  readonly server?: Served
  readonly changed?: true
  /** Whether it has been asked about, as Claude Code's bridge does with the whole input, whatever parts of it come after. */
  readonly asked?: true
}

const isRecord = (value: unknown): value is Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

/** Whether an input gives a command to run, by either name the runtime reads one by (`commandIn`). */
const givesCommand = (input: unknown): boolean => isRecord(input) && ('command' in input || 'cmd' in input)

const exactly = (one: McpCall, other: McpCall) => one.server === other.server && one.tool === other.tool

/**
 * A server's name as Claude Code writes it in a tool's whole name: each character it can't hold as an underscore, and for a
 * server of the person's claude.ai account, runs of them as one, with none at either end.
 */
const written = (server: string) => {
  const name = server.replace(/[^A-Za-z0-9_-]/g, '_')
  return server.startsWith('claude.ai ') ? name.replace(/_+/g, '_').replace(/^_|_$/g, '') : name
}
/** A call as a tool's whole name writes it (`server__tool`): where the server ends is part of it, as `a_b` of `c` is not `a` of `b_c`. */
const whole = ({ server, tool }: McpCall) => `${written(server)}__${tool}`
const like = (one: McpCall, other: McpCall) => whole(one) === whole(other)

const toolNameIn = (meta: unknown): string | undefined => {
  const claude = isRecord(meta) ? meta['claudeCode'] : undefined
  const name = isRecord(claude) ? claude['toolName'] : undefined
  return typeof name === 'string' ? name : undefined
}

const servedIn = (meta: unknown): Served | undefined => {
  const server = serverSaid(meta)
  const name = server?.['name']
  return typeof name === 'string' && name !== '' ? { name, source: server?.['source'] } : undefined
}

/** Whether a title is one an agent gives a call to this tool. */
const titles = (title: string, call: McpCall) => {
  const read = fromTitle(title)
  return title === `${call.server}: ${call.tool}` || title === `${call.server}_${call.tool}` || (read !== undefined && like(read, call))
}

/** Whether a title, in a form agents title an MCP call by, names another than this one. Any other words only describe it. */
const titlesAnother = (title: string, call: McpCall) => {
  const [, server, tool] = /^([\w.-]+): ([\w.-]+)$/.exec(title) ?? []
  const named = fromTitle(title) ?? (server === undefined || tool === undefined ? undefined : { server, tool })
  return named !== undefined && !titles(title, call) && !like(named, call)
}

/** Whether the server Claude Code says serves a call is another than the one it had, or than the one its tool's name says. */
const servedElsewhere = (known: Served | undefined, served: Served, call: McpCall): boolean => {
  if (call.server === ALTHAR && served.name === ALTHAR && served.source !== undefined && !fromAlthar(served.source)) return true
  if (known !== undefined)
    return known.name !== served.name || (known.source !== undefined && served.source !== undefined && known.source !== served.source)
  if (call.server === ALTHAR && served.name === ALTHAR) return false
  if (served.name === ALTHAR) return true
  return !whole(call).startsWith(`${written(served.name)}__`)
}

/** What a message says of a call that disagrees with what is known of it, or with the rest of the message; undefined where it all agrees. */
const disagreement = (known: CallSaid, own: Said, names: ToolNames | undefined): 'server' | 'call' | undefined => {
  const bridge = stated(own, names)
  const tool = names === 'meta' ? toolNameIn(own.meta) : undefined
  if (tool !== undefined && known.tool !== undefined && tool !== known.tool) return 'call'
  // Where the bridge has said what tool it is, only the bridge says it is another: a command may be titled as anything.
  const reads = bridge === undefined && known.tool === undefined ? anyMcpCallOf({ ...own, title: own.title ?? '' }, undefined) : undefined
  const now = bridge === undefined ? reads : bridge.call
  const said = known.title?.trim() ?? ''
  if (known.call === undefined) {
    // Something else before, by a tool's name, a command or a title, and an MCP call now.
    const other = known.tool !== undefined || givesCommand(known.rawInput) || said !== ''
    if (now !== undefined && other && !titles(said, now)) return 'call'
  } else if (bridge !== undefined) {
    const same = names === 'meta' ? like : exactly
    if (bridge.call === undefined || !same(bridge.call, known.call)) return 'call'
  } else if (names !== 'meta' && reads !== undefined && !exactly(reads, known.call)) {
    // Said where only another agent's bridge would say it: no name of its own, and still another call.
    return 'call'
  }
  const call = known.call ?? now
  if (call === undefined) return undefined
  // Beside the tool's name from a bridge that doesn't shape the input, the input is the tool's own arguments, whatever they are.
  const restated = bridge?.call !== undefined && names !== 'input'
  const title = own.title?.trim() ?? ''
  if (own.input !== undefined && own.input !== null && !restated) {
    const shaped = mcpCallInInput(own.input)
    if (shaped === undefined ? known.byInput === true : !exactly(shaped, call)) return 'call'
    // A command, where nothing beside it says it is the tool's own argument: for a bridge Althar doesn't know, its title does.
    if (givesCommand(own.input) && !(names === undefined && titles(title, call))) return 'call'
  }
  if (own.kind !== undefined && own.kind !== null) {
    if (known.kind !== undefined && own.kind !== known.kind) return 'call'
    if (names === 'envelope' && own.kind !== 'other') return 'call'
  }
  // Beside the tool's own name, a title may be any words but another call's name.
  if (names === 'meta' && restated) {
    if (titlesAnother(title, call)) return 'call'
  } else if (title !== '' && title !== said && !titles(title, call)) {
    // As it opens, a title may be only words beside a call named elsewhere, but not on a bridge that titles each by its tool.
    const strict = names === 'input' || names === 'envelope'
    if (known.call !== undefined || strict || fromTitle(title) !== undefined) return 'call'
  }
  const served = names === 'meta' ? servedIn(own.meta) : undefined
  return served !== undefined && servedElsewhere(known.server, served, call) ? 'server' : undefined
}

/**
 * What is known of a call once a message has said its part, an update's or a request's alike: a request that says only the
 * call's id then asks about all that was said. Where the message disagrees, what the call does is read from that message
 * alone, never by what was said before it. `asks` is whether the message is a request.
 */
export const heardOf = (known: CallSaid, own: Said, names: ToolNames | undefined, asks = false): CallSaid => {
  const disagrees = disagreement(known, own, names)
  const kept: CallSaid = disagrees === 'call' ? (known.title === undefined ? {} : { title: known.title }) : known
  const bridge = stated(own, names)
  const named = namedCall({ ...own, title: own.title ?? '' }, names)
  const tool = (names === 'meta' ? toolNameIn(own.meta) : undefined) ?? kept.tool
  const served = names === 'meta' ? servedIn(own.meta) : undefined
  // Said again without where it came from, it came from where it was said to.
  const server =
    served !== undefined && served.source === undefined && served.name === kept.server?.name ? kept.server : (served ?? kept.server)
  const reads =
    bridge === undefined && tool === undefined && !(disagrees === 'call' && givesCommand(own.input))
      ? anyMcpCallOf({ ...own, title: own.title ?? '' }, undefined)
      : undefined
  const call = kept.call ?? named ?? reads
  const byBridge = kept.call === undefined ? named !== undefined : kept.named === true || named !== undefined
  const byInput =
    kept.byInput === true ||
    (kept.call === undefined && (named === undefined || names === 'input') && mcpCallInInput(own.input) !== undefined)
  const { title, kind, rawInput, locations } = kept
  // A part of the input it was asked about with, sent late, takes nothing from it.
  const late = !asks && kept.asked === true && rawInput !== undefined && streams(names) && !replacesArguments(rawInput, own.input, true)
  return {
    ...(own.title ? { title: own.title } : title === undefined ? {} : { title }),
    ...(own.kind != null ? { kind: own.kind } : kind === undefined ? {} : { kind }),
    ...(own.input != null && !late ? { rawInput: own.input } : rawInput === undefined ? {} : { rawInput }),
    ...(own.locations != null ? { locations: own.locations } : locations === undefined ? {} : { locations }),
    ...(call === undefined ? {} : { call: server === undefined ? call : servedAs(call, { claudeCode: { mcpServer: server } }) }),
    ...(byBridge ? { named: true } : {}),
    ...(byInput ? { byInput: true } : {}),
    ...(tool === undefined ? {} : { tool }),
    ...(server === undefined ? {} : { server }),
    ...(disagrees !== undefined || known.changed === true ? { changed: true } : {}),
    ...(asks || kept.asked === true ? { asked: true } : {}),
  }
}

/**
 * Whether a message left a call something else than a request made before it asked about: it changed there, or, changed
 * already, is said to be another thing again. What was asked then no longer stands, whoever is deciding it.
 */
export const overtakes = (before: CallSaid, heard: CallSaid): boolean => {
  if (heard.changed !== true) return false
  const does = ({ title, kind, rawInput, locations, call, server }: CallSaid) =>
    JSON.stringify([title, kind, rawInput, locations, call, server])
  return before.changed !== true || does(before) !== does(heard)
}

/**
 * Whether a bridge's updates may bring parts of an input after the request that asked with the whole of it, each of them some
 * of its fields whole: Claude Code's asks before it has sent on what streamed in.
 */
export const streams = (names: ToolNames | undefined): boolean => names === 'meta'

/**
 * Whether a message gives a call other arguments than the request being decided showed: one of another value, or one it
 * didn't show. One left out counts too, but in an update of a bridge that streams an input (`streams`).
 */
export const replacesArguments = (shown: unknown, now: unknown, streamed: boolean): boolean => {
  if (now === undefined || now === null) return false
  const asked = shown ?? {}
  if (!isRecord(asked) || !isRecord(now)) return !isDeepStrictEqual(asked, now)
  if (!streamed && Object.keys(asked).some((key) => !(key in now))) return true
  return Object.entries(now).some(([key, value]) => !(key in asked) || !isDeepStrictEqual(asked[key], value))
}

/** The call to one of the person's servers a call is, for the rules and the thread: none where it only reads as one of Althar's. */
export const personsCallOf = ({ call, named }: CallSaid): McpCall | undefined =>
  call === undefined || (named !== true && call.server.toLowerCase() === ALTHAR) ? undefined : call
