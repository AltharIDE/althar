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
  pairsSaid,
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

/** Every name `_meta` has given a call, each in the field it came in, whichever bridge's that is, as it was last said. */
interface Names {
  readonly tool: string | undefined
  readonly server: Served | undefined
  readonly own: McpCall | undefined
  readonly envelope: McpCall | undefined
  /** Whether an input has been marked as the call itself, as Codex's bridge marks one. */
  readonly marked: boolean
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
  /** What tells one contradiction from another, where the call read from them is the same. */
  readonly names?: Names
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

/** The server a call is said to be served by now: said again without where it came from, it came from where it was said to. */
const servedNow = (known: Served | undefined, served: Served | undefined): Served | undefined =>
  served === undefined || (served.source === undefined && served.name === known?.name) ? known : served

const marksInput = (meta: unknown): boolean => isRecord(meta) && meta['is_mcp_tool_call'] === true

const namesNow = (known: Names | undefined, meta: unknown): Names => {
  const { own, envelope } = pairsSaid(meta)
  return {
    tool: toolNameIn(meta) ?? known?.tool,
    server: servedNow(known?.server, servedIn(meta)),
    own: own ?? known?.own,
    envelope: envelope ?? known?.envelope,
    marked: known?.marked === true || marksInput(meta),
  }
}

/** The same server and the same tool, each by itself, for a title that says where one ends and the other begins. */
const apart = (one: McpCall, other: McpCall) => written(one.server) === written(other.server) && one.tool === other.tool

/**
 * Whether a title is one an agent gives a call to this tool. `name` is the tool's whole name, where Claude Code's bridge says
 * it: the bridge titles a call by it as `server: tool`, parted at its first `__` even where that is in the server's own name.
 */
const titles = (title: string, call: McpCall, name?: string) => {
  if (title === `${call.server}: ${call.tool}` || title === `${call.server}_${call.tool}`) return true
  const parted = name === undefined ? undefined : fromTitle(name)
  if (parted !== undefined && title === `${parted.server}: ${parted.tool}`) return true
  const read = fromTitle(title)
  // A whole name says no more of where its server ends than the call's own does; `mcp.server.tool` does.
  return read !== undefined && (title.startsWith('mcp__') ? like(read, call) : apart(read, call))
}

/** Whether a title, in a form agents title an MCP call by, names another than this one. Any other words only describe it. */
const titlesAnother = (title: string, call: McpCall, name: string | undefined) => {
  if (titles(title, call, name)) return false
  const [, server, tool] = /^([\w.-]+): ([\w.-]+)$/.exec(title) ?? []
  return fromTitle(title) !== undefined || (server !== undefined && tool !== undefined && !apart({ server, tool }, call))
}

/**
 * Whether a message names another call than this one in a field that is another bridge's to fill. Each is read by itself, as
 * one of them agreeing, or the input, says nothing of the rest.
 */
const namedElsewhere = (meta: unknown, call: McpCall, names: ToolNames | undefined): boolean => {
  const { own, envelope } = pairsSaid(meta)
  if (names !== 'own' && own !== undefined && !apart(own, call)) return true
  if (names !== 'envelope' && envelope !== undefined && !apart(envelope, call)) return true
  if (names === 'meta') return false
  const served = servedIn(meta)
  if (served !== undefined && written(served.name) !== written(call.server)) return true
  const name = toolNameIn(meta)
  if (name === undefined || name === call.tool) return false
  const named = fromTitle(name)
  return named === undefined || !like(named, call)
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
  if (namedElsewhere(own.meta, call, names)) return 'call'
  // An input marked as the call itself is one more name for it, whichever of the mark and the input came first.
  const markedAs =
    marksInput(own.meta) || known.names?.marked === true ? mcpCallInInput(own.input === undefined ? known.rawInput : own.input) : undefined
  if (markedAs !== undefined && !apart(markedAs, call)) return 'call'
  // Beside the tool's name from a bridge that doesn't shape the input, the input is the tool's own arguments, whatever they are.
  const restated = bridge?.call !== undefined && names !== 'input'
  const title = own.title?.trim() ?? ''
  const served = names === 'meta' ? servedIn(own.meta) : undefined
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
  // The server said with it says where the name parts, for the title it began with too.
  const toServer = served === undefined ? call : servedAs(call, { claudeCode: { mcpServer: served } })
  const name = tool ?? known.tool
  if (names === 'meta' && (restated || title === '')) {
    if (titlesAnother(title === '' ? said : title, toServer, name)) return title === '' ? 'server' : 'call'
  } else if (title !== '' && title !== said && !titles(title, toServer, name)) {
    // As it opens, a title may be only words beside a call named elsewhere, but not on a bridge that titles each by its tool.
    const strict = names === 'input' || names === 'envelope'
    if (known.call !== undefined || strict || titlesAnother(title, toServer, name)) return 'call'
  }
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
  const server = servedNow(kept.server, served)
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
  const streamed = !asks && kept.asked === true && streams(names)
  const late = streamed && rawInput !== undefined && !replacesArguments(rawInput, own.input, true)
  const latePaths = streamed && locations !== undefined && !replacesPaths(pathsIn(locations), own.locations, true)
  return {
    ...(own.title ? { title: own.title } : title === undefined ? {} : { title }),
    ...(own.kind != null ? { kind: own.kind } : kind === undefined ? {} : { kind }),
    ...(own.input != null && !late ? { rawInput: own.input } : rawInput === undefined ? {} : { rawInput }),
    ...(own.locations != null && !latePaths ? { locations: own.locations } : locations === undefined ? {} : { locations }),
    ...(call === undefined ? {} : { call: server === undefined ? call : servedAs(call, { claudeCode: { mcpServer: server } }) }),
    ...(byBridge ? { named: true } : {}),
    ...(byInput ? { byInput: true } : {}),
    ...(tool === undefined ? {} : { tool }),
    ...(server === undefined ? {} : { server }),
    names: namesNow(known.names, own.meta),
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
  const does = (said: CallSaid) =>
    JSON.stringify([said.title, said.kind, said.rawInput, said.locations, said.call, said.server, said.names])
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
  if (!streamed && Object.keys(asked).some((key) => !Object.hasOwn(now, key))) return true
  return Object.entries(now).some(([key, value]) => !Object.hasOwn(asked, key) || !isDeepStrictEqual(asked[key], value))
}

const pathsIn = (locations: CallSaid['locations'] | null): ReadonlyArray<string> => (locations ?? []).map(({ path }) => path)

/** As `replacesArguments`, of the paths a request being decided showed: one it didn't show, or one left out but as a part streamed late. */
export const replacesPaths = (shown: ReadonlyArray<string>, now: Said['locations'], streamed: boolean): boolean => {
  if (now === undefined || now === null) return false
  const paths = pathsIn(now)
  return paths.some((path) => !shown.includes(path)) || (!streamed && shown.some((path) => !paths.includes(path)))
}

/** The call to one of the person's servers a call is, for the rules and the thread: none where it only reads as one of Althar's. */
export const personsCallOf = ({ call, named }: CallSaid): McpCall | undefined =>
  call === undefined || (named !== true && call.server.toLowerCase() === ALTHAR) ? undefined : call
