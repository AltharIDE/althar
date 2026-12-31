import { isDeepStrictEqual } from 'node:util'

import type * as acp from '@agentclientprotocol/sdk'

import { commandLineOf } from './commandLine'
import {
  ALTHAR,
  anyMcpCallOf,
  fromAlthar,
  fromTitle,
  inTitle,
  mcpArgumentsOf,
  type McpCall,
  mcpCallInInput,
  namedCall,
  pairIn,
  pairsSaid,
  type SaidInPart,
  servedAs,
  serverSaid,
  stated,
  type ToolNames,
  unwrapped,
} from './mcpCalls'

/*
 * What an agent has said of one tool call while it runs, over its opening, its updates and its requests, and the one rule
 * that holds them together: a call that was, or becomes, an MCP call may be told in more detail, never as something else.
 * Once anything said of it disagrees with what was said before, on any bridge, the call is `changed` until it ends. It is
 * then none of Althar's own, whatever is said after, and its request waits for the person (the runtime's `decide`): no
 * telling which of the two is true, and none is worked out. Other arguments in place of those it had are such a change too
 * (`givenAnew`).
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
  /** Whether an input has been marked as the call itself, as Codex's bridge marks one, and the server and tool that one names. */
  readonly marked: boolean
  readonly input: McpCall | undefined
}

/** One thing an agent said a call is, in words for whoever decides it: a server's tool, or a title or a command. */
export interface SaidAs {
  readonly words: string
  readonly call?: McpCall
  /** Where that server's definition came from, as Claude Code's bridge says it (`user`, `project`): two may share a name. */
  readonly from?: string
  /** The title it was read from, the agent's own free words, or null for one no longer known; absent for what its bridge or its input says. */
  readonly titled?: string | null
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
  /** Whether its server is known only as Claude Code wrote it in the tool's name (`writtenIn`). */
  readonly wrote?: true
  /** Whether its input is the call itself, as Codex's bridge shapes one, so an input that isn't says something else. */
  readonly byInput?: true
  /** The tool's name as Claude Code's bridge says it, an MCP tool's or not. */
  readonly tool?: string
  readonly server?: Served
  /** What tells one contradiction from another, where the call read from them is the same. */
  readonly names?: Names
  /** Everything it was said to be, each once: the servers' tools, the titles and the commands. Judged only once it changed, as any may be true. */
  readonly saidAs?: ReadonlyArray<SaidAs>
  /** Every input it was given, from its start: once it changed, any may be the input of any name. */
  readonly saidInputs?: ReadonlyArray<unknown>
  /** Whether one of those, which gives its tool nothing, was given in place of another (`givenNothing`), and not only before it. */
  readonly saidEmpty?: true
  /** The servers' tools it was said to be while it was given something, each by its whole name. */
  readonly givenTo?: ReadonlyArray<string>
  /** The kinds it was said to be, and the paths it was said to touch, in the same way. */
  readonly saidKinds?: ReadonlyArray<string>
  readonly saidPaths?: ReadonlyArray<string>
  /** Whether it was said to be, or given, more than is kept: what was left out can't be judged. */
  readonly saidMore?: true
  readonly changed?: true
  /** Whether it has been asked about, as Claude Code's bridge does with the whole input, whatever parts of it come after. */
  readonly asked?: true
  /** Whether any title it was given is an MCP tool's whole name (`mcp__server__tool`, `mcp.server.tool`), which nothing else is titled by. */
  readonly wholeName?: true
  /** Whether any request has asked about it, whatever it was said to be then: `asked` is only of what it is now. */
  readonly askedOnce?: true
  /** Whether a request asked about it with an input that gives nothing, whatever tool it was then: that was all of its input. */
  readonly askedEmpty?: true
}

const isRecord = (value: unknown): value is Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

/** Whether an input gives a command to run, by either name the runtime reads one by (`commandIn`). */
const givesCommand = (input: unknown): boolean => isRecord(input) && ('command' in input || 'cmd' in input)

/** Whether a message says as such that its call is a server's tool, but by its title or in Claude Code's own fields. */
const saysServers = ({ meta, input }: Said): boolean => {
  const { own, envelope } = pairsSaid(meta)
  return marksInput(meta) || [own, envelope, mcpCallInInput(input)].some((one) => one !== undefined)
}

/** Whether a message's title is the very command its call runs, as Claude Code titles one. */
const titledByCommand = (known: CallSaid, own: Said): boolean => {
  const input = own.input ?? known.rawInput
  const command = isRecord(input) ? (input.command ?? input.cmd) : undefined
  return (own.kind ?? known.kind) === 'execute' && typeof command === 'string' && command.trim() === own.title?.trim()
}

/** The fields of an input that name a file it reads. */
const READ_PATHS = ['file_path', 'filePath', 'path', 'notebook_path']

/** The names of the files a call and a message of it say it touches, by its input or its locations. */
const filesOf = (known: CallSaid, own: Said): ReadonlyArray<string | undefined> => {
  const named = [known.rawInput, own.input].flatMap((input) =>
    isRecord(input) ? READ_PATHS.map((key) => input[key]).filter((path) => typeof path === 'string') : [],
  )
  return [...pathsIn(known.locations), ...pathsIn(own.locations), ...named].map((path) => path.split(/[\\/]/).at(-1))
}

/**
 * Whether a call to a tool of the agent's own, `its`, is titled as a server's tool is. A whole name is no title of the agent's
 * but for a command that is that very text. `server: tool` may also be the tool's own name before the file it touches, as
 * `Read: notes.md`, or the words a command or a helper was described by.
 */
const titledElsewhere = (known: CallSaid, own: Said, its: string): boolean => {
  const title = own.title?.trim() || (known.title?.trim() ?? '')
  const call = inTitle(title)
  if (call === undefined || titledByCommand(known, { ...own, title })) return false
  if (fromTitle(title) !== undefined) return true
  if (call.server === its) return filesOf(known, own).some((file) => file !== call.tool)
  const input = own.input ?? known.rawInput
  const described = isRecord(input) && typeof input['description'] === 'string' && input['description'].trim() === title
  return !described || !['execute', 'think'].includes(own.kind ?? known.kind ?? '')
}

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

/**
 * The call an input marked as the call itself names, whichever of the mark and the input came first; only where a message says
 * either. Antigravity's bridge marks its calls too, but names each in a field of its own: there an input is only the tool's.
 */
const markedNow = (known: CallSaid, own: Said, names: ToolNames | undefined): McpCall | undefined => {
  if (names === 'envelope') return undefined
  const says = marksInput(own.meta) || (own.input !== undefined && own.input !== null)
  return says && (marksInput(own.meta) || known.names?.marked === true) ? pairIn(own.input ?? known.rawInput) : undefined
}

const allNames = (before: CallSaid, said: Said, names: ToolNames | undefined): Names => {
  const { names: known } = before
  const { meta } = said
  const { own, envelope } = pairsSaid(meta)
  return {
    tool: toolNameIn(meta) ?? known?.tool,
    server: servedNow(known?.server, servedIn(meta)),
    own: own ?? known?.own,
    envelope: envelope ?? known?.envelope,
    marked: known?.marked === true || marksInput(meta),
    input: markedNow(before, said, names) ?? known?.input,
  }
}

/**
 * Whether a call's server is known only as Claude Code wrote it in the tool's whole name, which more than one server's name
 * may be written as: until a message says the server itself.
 */
const writtenIn = (own: Said, names: ToolNames | undefined): boolean => {
  const name = toolNameIn(own.meta)
  // What its bridge states is the written name, whatever server is said beside it.
  if (names === 'meta' && name !== undefined) return true
  if (servedIn(own.meta) !== undefined || stated(own, names) !== undefined || mcpCallInInput(own.input) !== undefined) return false
  return (name !== undefined && fromTitle(name) !== undefined) || own.title?.trim().startsWith('mcp__') === true
}

/** Whether a server's name said as such is this call's: the same, or, where the call's is only as Claude Code wrote it, written so. */
const serves = (server: string, call: McpCall, wrote: boolean) => server === call.server || (wrote && written(server) === call.server)

/** How a call's own name and its title are written: `wrote`, as `writtenIn`; `titled`, whether its bridge titles it by the written name. */
interface Writing {
  readonly wrote: boolean
  readonly titled: boolean
}

/** Whether a title that says where the server ends and the tool begins names this call, each by itself. */
const apart = (read: McpCall, call: McpCall, { wrote, titled }: Writing) =>
  read.tool === call.tool && (serves(read.server, call, wrote) || (titled && read.server === written(call.server)))

/**
 * Whether a title is one an agent gives a call to this tool. `name` is the tool's whole name, where Claude Code's bridge says
 * it: the bridge titles a call by it as `server: tool`, parted at its first `__` even where that is in the server's own name.
 */
const titles = (title: string, call: McpCall, writing: Writing, name?: string) => {
  if (title === `${call.server}: ${call.tool}` || title === `${call.server}_${call.tool}`) return true
  const parted = name === undefined ? undefined : fromTitle(name)
  if (parted !== undefined && title === `${parted.server}: ${parted.tool}`) return true
  const read = fromTitle(title)
  // A whole name says no more of where its server ends than the call's own does; `mcp.server.tool` does.
  return read !== undefined && (title.startsWith('mcp__') ? like(read, call) : apart(read, call, writing))
}

/** Whether a title, in a form agents title an MCP call by, names another than this one. Any other words only describe it. */
const titlesAnother = (title: string, call: McpCall, writing: Writing, name: string | undefined) => {
  if (titles(title, call, writing, name)) return false
  const named = inTitle(title)
  return named !== undefined && (fromTitle(title) !== undefined || !apart(named, call, writing))
}

/** The calls said so far as a server and tool as such, each by the very name of its server. */
const pairsBefore = ({ names }: CallSaid): ReadonlyArray<McpCall> =>
  [names?.own, names?.envelope, names?.input].filter((one) => one !== undefined)

/**
 * Whether a message names another call than this one in a field of its own: a server and tool said as such, or what another
 * bridge would fill. Each is read by itself, as one of them agreeing, or the input, says nothing of the rest; and those that
 * say a server as such are held to each other by its very name, whatever Claude Code would write it as.
 */
const namedElsewhere = (known: CallSaid, own: Said, call: McpCall, wrote: boolean, names: ToolNames | undefined): boolean => {
  const pairs = pairsSaid(own.meta)
  const said = [pairs.own, pairs.envelope, markedNow(known, own, names)].filter((one) => one !== undefined)
  const before = pairsBefore(known)
  if (said.some((one) => one.tool !== call.tool || !serves(one.server, call, wrote))) return true
  if (said.some((one) => [...said, ...before].some((other) => !exactly(one, other)))) return true
  const served = servedIn(own.meta)
  const server = served ?? known.names?.server
  if (server !== undefined && said.some((one) => one.server !== server.name)) return true
  if (names === 'meta') return false
  if (served !== undefined && before.some((one) => one.server !== served.name)) return true
  if (served !== undefined && !serves(served.name, call, wrote)) return true
  const name = toolNameIn(own.meta)
  if (name === undefined || name === call.tool) return false
  const named = fromTitle(name)
  return named === undefined || !like(named, call)
}

/** Whether the server Claude Code says serves a call is another than the one it had, or than the one its tool's name says. */
const servedElsewhere = (known: Served | undefined, served: Served, call: McpCall, wrote: boolean): boolean => {
  if (call.server === ALTHAR && served.name === ALTHAR && served.source !== undefined && !fromAlthar(served.source)) return true
  if (known !== undefined)
    return known.name !== served.name || (known.source !== undefined && served.source !== undefined && known.source !== served.source)
  if (call.server === ALTHAR && served.name === ALTHAR) return false
  if (served.name === ALTHAR) return true
  return wrote ? !whole(call).startsWith(`${written(served.name)}__`) : served.name !== call.server
}

/**
 * Whether an input says again, or goes on from, one its call had: beside a call named by a bridge that doesn't shape the input,
 * the arguments of its tool still, though they are shaped as a call, as a gateway's are. One from nowhere is another call.
 */
const repeats = (had: unknown, now: unknown): boolean => isRecord(had) && Object.keys(had).length > 0 && begins(had, now)

/** What a message says of a call that disagrees with what is known of it, or with the rest of the message; undefined where it all agrees. */
const disagreement = (known: CallSaid, own: Said, names: ToolNames | undefined): 'server' | 'call' | undefined => {
  const bridge = stated(own, names)
  const tool = names === 'meta' ? toolNameIn(own.meta) : undefined
  if (tool !== undefined && known.tool !== undefined && tool !== known.tool) return 'call'
  // A server said to serve what its bridge names as a tool of the agent's own, in one message or two.
  const claimed = names === 'meta' ? servedIn(own.meta) : undefined
  const its = tool ?? known.tool
  if ((tool ?? claimed) !== undefined && its !== undefined && fromTitle(its) === undefined && (claimed ?? known.server) !== undefined)
    return 'call'
  // A tool of the agent's own, titled as a server's.
  const local = its !== undefined && fromTitle(its) === undefined
  if (local && titledElsewhere(known, own, its)) return 'call'
  // Or said to be a server's in another bridge's field, by its mark, or by an input shaped as such a call.
  if (local && saysServers(own)) return 'call'
  const cached = names !== 'input' && known.named === true && repeats(known.rawInput, own.input)
  // By any other title, only the bridge says a tool it named is another: a command may be titled as anything.
  const reads =
    bridge === undefined && known.tool === undefined
      ? anyMcpCallOf({ ...own, title: own.title ?? '', ...(cached ? { input: undefined } : {}) }, undefined)
      : undefined
  const now = bridge === undefined ? reads : bridge.call
  const said = known.title?.trim() ?? ''
  const wrote = known.call === undefined ? writtenIn(own, names) : known.wrote === true
  const writing = { wrote, titled: names === 'meta' }
  if (known.call === undefined) {
    // Something else before, by a tool's name, a command or a title, and an MCP call now.
    const other = known.tool !== undefined || givesCommand(known.rawInput) || said !== ''
    if (now !== undefined && other && !titles(said, now, writing)) return 'call'
  } else if (bridge !== undefined) {
    const same = names === 'meta' ? like : exactly
    if (bridge.call === undefined || !same(bridge.call, known.call)) return 'call'
  } else if (names !== 'meta' && reads !== undefined && !exactly(reads, known.call)) {
    // Said where only another agent's bridge would say it: no name of its own, and still another call.
    return 'call'
  }
  const call = known.call ?? now
  if (call === undefined) return undefined
  // The server said with it says where the name parts, for the title it began with too.
  const served = names === 'meta' ? servedIn(own.meta) : undefined
  const toServer = served === undefined ? call : servedAs(call, { claudeCode: { mcpServer: served } })
  const toWriting = { ...writing, wrote: wrote && served === undefined }
  if (namedElsewhere(known, own, toServer, toWriting.wrote, names)) return 'call'
  // Beside the tool's name from a bridge that doesn't shape the input, the input is the tool's own arguments, whatever they are.
  const restated = bridge?.call !== undefined && names !== 'input'
  const title = own.title?.trim() ?? ''
  if (own.input !== undefined && own.input !== null && !restated) {
    const shaped = mcpCallInInput(own.input)
    if (!cached && (shaped === undefined ? known.byInput === true : !exactly(shaped, call))) return 'call'
    // A command, where nothing beside it says it is the tool's own argument: for a bridge Althar doesn't know, its title does.
    if (givesCommand(own.input) && !(names === undefined && titles(title, call, writing))) return 'call'
  }
  if (own.kind !== undefined && own.kind !== null) {
    if (known.kind !== undefined && own.kind !== known.kind) return 'call'
    if (names === 'envelope' && own.kind !== 'other') return 'call'
  }
  // Beside the tool's own name, a title may be any words but another call's name.
  const name = tool ?? known.tool
  if (names === 'meta' && (restated || title === '')) {
    if (titlesAnother(title === '' ? said : title, toServer, toWriting, name)) return title === '' ? 'server' : 'call'
  } else if (title !== '' && title !== said && !titles(title, toServer, toWriting, name)) {
    // As it opens, a title may be only words beside a call named elsewhere, but not on a bridge that titles each by its tool.
    const strict = names === 'input' || names === 'envelope'
    if (known.call !== undefined || strict || titlesAnother(title, toServer, toWriting, name)) return 'call'
  }
  if (served === undefined) return undefined
  const another = pairsBefore(known).some((one) => one.server !== served.name)
  return another || servedElsewhere(known.server, served, call, wrote) ? 'server' : undefined
}

/** How many names, and how many inputs, a call may be given before it is only refused. */
const SAID_KEPT = 20
/** And how many paths, which one edit alone may name many of. */
const PATHS_KEPT = 200

const toolSaid = (call: McpCall, source?: unknown): SaidAs => {
  const words = `${call.server}: ${call.tool}`
  return typeof source === 'string' && source !== '' ? { words: `${words} (${source})`, call, from: source } : { words, call }
}

/** Everything a call was said to be, once a message left it as `heard`: every server's tool named, and every title and command. */
const saidOf = (known: CallSaid, own: Said, names: ToolNames | undefined, heard: CallSaid): ReadonlyArray<SaidAs> => {
  const { call, server, tool: name = toolNameIn(own.meta) } = heard
  const pairs = pairsSaid(own.meta)
  const read = name === undefined ? undefined : fromTitle(name)
  // Claude Code's says the server of a tool it names whole, or of one that is none's.
  const served = names === 'meta' && (read ?? call) !== undefined ? undefined : servedIn(own.meta)
  const shaped = markedNow(known, own, names) ?? (names === undefined || names === 'input' ? mcpCallInInput(own.input) : undefined)
  const title = heard.title?.trim() ?? ''
  const before = known.saidAs ?? []
  const now: Array<SaidAs> = []
  if (call !== undefined) {
    const one = toolSaid(call, server?.source)
    const said = heard.named === true || [shaped, pairs.own, pairs.envelope, read].some((by) => by !== undefined && exactly(by, call))
    const titled = inTitle(title)
    if (said) now.push(one)
    // Read from a title, now or in a message before, which said so then.
    else if (!before.some(({ words }) => words === one.words))
      now.push({ ...one, titled: titled !== undefined && exactly(titled, call) ? title : null })
  }
  for (const one of [shaped, pairs.own, pairs.envelope])
    if (one !== undefined && (call === undefined || !exactly(one, call))) now.push(toolSaid(one))
  if (read !== undefined && (call === undefined || !like(read, call))) now.push(toolSaid(read))
  if (name !== undefined && read === undefined) now.push({ words: name })
  if (served !== undefined) now.push(toolSaid({ server: served.name, tool: read?.tool ?? call?.tool ?? name ?? '' }, served.source))
  const writing = { wrote: heard.wrote === true, titled: names === 'meta' }
  // A title that is only the name of a tool listed already says nothing more.
  const listed = [...before, ...now].flatMap((one) => one.call ?? [])
  if (title !== '' && !listed.some((one) => title === one.tool || titles(title, one, writing, one === call ? name : undefined))) {
    const titled = inTitle(title)
    now.push({ ...(titled === undefined ? { words: title } : toolSaid(titled)), titled: title })
  }
  const input = heard.rawInput
  const command = isRecord(input) ? (input['command'] ?? input['cmd']) : undefined
  // Read again as a shell would, so each word it is given by stays whole.
  const line = commandLineOf(Array.isArray(command) ? command.map(String) : command)
  if (line !== undefined) now.push({ words: line })
  // Told apart by the tool too, as a command may be written as a title that names one, and by the title it was read from.
  const keyOf = (one: SaidAs) => JSON.stringify([one.words, one.call?.server, one.call?.tool, one.from, one.titled])
  const each = new Map(before.map((one) => [keyOf(one), one]))
  for (const one of now) if (!each.has(keyOf(one))) each.set(keyOf(one), one)
  return [...each.values()]
}

/** Whether an input is some of another's fields, each as the other has it. */
const begins = (part: unknown, whole: unknown): boolean =>
  isRecord(part) &&
  isRecord(whole) &&
  Object.entries(part).every(([key, value]) => Object.hasOwn(whole, key) && isDeepStrictEqual(whole[key], value))

/**
 * Whether the input a call had was only a part of this one. Before it asks, a bridge that streams an input sends it as it is
 * written: one that goes on from the last takes its place. Once anything was asked, though the call was said to be another
 * since, none does, nor one that comes with another tool: a request may have shown the last, and one shown is whole. Nor is nothing a part, given in place of something.
 */
const wasPart = (known: CallSaid, now: unknown, names: ToolNames | undefined): boolean =>
  streams(names) &&
  known.askedOnce !== true &&
  !(known.saidEmpty === true && givesNothing(known.rawInput)) &&
  begins(known.rawInput, now) &&
  !isDeepStrictEqual(known.rawInput, now)

/** Whether an input gives a server's tool nothing: none, or an empty one, by itself or as the arguments of the call it is. */
const givesNothing = (input: unknown): boolean => {
  const held = mcpArgumentsOf(input)
  return held === undefined || held === null || (isRecord(held) && Object.keys(held).length === 0)
}

/** Whether an input shaped as a call, with no arguments, is followed by one of another: a gateway's tool passes on a call to that one instead. */
const turnsElsewhere = (had: unknown, now: unknown): boolean => {
  const [before, after] = [mcpCallInInput(had), mcpCallInInput(now)]
  return before !== undefined && (after === undefined || !exactly(before, after))
}

/**
 * Whether a message gives a server's tool other arguments than it had, asked about or not: what the call was given before may be
 * what it does. An input that goes on from the last as it streams in is the same, as is a part of the one it asked with, sent
 * late, but not a second request; and one is filled in where there was none. Only a server's tool: an agent says a call of its
 * own anew as it goes.
 */
const givenAnew = (known: CallSaid, now: unknown, names: ToolNames | undefined, asks: boolean): boolean => {
  const { rawInput: had } = known
  if (now === undefined || now === null) return false
  // Asked about with nothing, it was whole as that: an update that gives it something says another thing, as a request does.
  if (givesNothing(had) && !turnsElsewhere(had, now)) return known.asked === true && had !== undefined && !givesNothing(now)
  if (!streams(names)) return !isDeepStrictEqual(had, now)
  return known.asked === true ? replacesArguments(had, now, !asks) : !begins(had, now) && !isDeepStrictEqual(had, now)
}

/**
 * Whether a server's tool that was given something is given nothing by a message, said as such, or was asked about so before it
 * was given something: a tool may fill in the rest, so that is an input of its own. What another tool was given says nothing of it.
 */
const givenNothing = (known: CallSaid, now: unknown, heard: CallSaid, anew: boolean): boolean => {
  if (now === undefined || now === null) return false
  if (!givesNothing(now)) return anew && known.rawInput !== undefined && givesNothing(known.rawInput)
  const { call, tool } = heard
  const its = call === undefined ? tool === undefined : known.givenTo?.includes(whole(call)) === true
  return (anew || its) && (known.saidInputs ?? []).some((input) => !givesNothing(input))
}

/** As `givenAnew`, of the places it was said to touch: one taken back, as a request that names the rest would hide it. */
const placedAnew = (known: CallSaid, now: Said['locations'], names: ToolNames | undefined, asks: boolean): boolean => {
  if (now === undefined || now === null) return false
  const [had, paths] = [pathsIn(known.locations), pathsIn(now)]
  const late = streams(names) && known.asked === true && !asks && paths.every((path) => had.includes(path))
  return !late && had.some((path) => !paths.includes(path))
}

/** Whether a call's bridge marks it as a server's, or names it as one's by a name Althar can't read, whatever tool that is. */
export const marksServers = (names: Names | undefined): boolean => names?.marked === true || names?.tool?.startsWith('mcp__') === true

/**
 * The inputs given so far with one more, each once. One past those that are kept tells that there were more, and is no more
 * than that: the rest aren't kept, as a call that then changes is refused for it.
 */
const withInput = (before: ReadonlyArray<unknown>, now: unknown): ReadonlyArray<unknown> =>
  now === undefined || before.length > SAID_KEPT || before.some((one) => isDeepStrictEqual(one, now)) ? before : [...before, now]

/** As `withInput`, of its kinds or its paths. */
const withAll = (before: ReadonlyArray<string> | undefined, now: ReadonlyArray<string>): ReadonlyArray<string> => [
  ...new Set([...(before ?? []), ...now]),
]

/**
 * Whether nothing but a title such as `Edit: notes.md` says a call is a server's: no field of any bridge's, no input shaped as
 * such a call, and no title that is an MCP tool's whole name.
 */
const onlyTitled = ({ names, byInput, wholeName, server, tool }: CallSaid): boolean =>
  byInput !== true &&
  wholeName !== true &&
  names?.marked !== true &&
  [names?.own, names?.envelope, names?.input, names?.server, names?.tool, server, tool].every((one) => one === undefined)

/**
 * A call and a message of it, where they only read a file they title it by, as `Read: notes.md`: titled `Read notes.md`, so it
 * reads as no server's tool, whatever else it is titled before or after. Only where nothing else says it is one, its kind is a
 * read, the server would be called as agents title a read, and the tool by the one file all of it says it reads. Or where
 * Claude Code's bridge then names the tool of its own that title begins with, which settles it, whatever that tool does.
 */
const asFileRead = (known: CallSaid, own: Said, names: ToolNames | undefined): readonly [CallSaid, Said] => {
  const { call: _, wrote: __, ...rest } = known
  const tool = names === 'meta' ? toolNameIn(own.meta) : undefined
  if (tool !== undefined && known.call !== undefined && known.changed !== true && onlyTitled(known) && heldAlone(own, tool)) {
    const titled = inTitle(known.title ?? '')
    return titled?.server === tool ? [{ ...rest, title: `${titled.server} ${titled.tool}` }, own] : [known, own]
  }
  const alone = heldAlone(own)
  const reads = (own.kind ?? known.kind) === 'read' && (known.kind ?? 'read') === 'read'
  if (known.changed === true || !alone || !reads || !onlyTitled(known)) return [known, own]
  const files = filesOf(known, own)
  const plain = (title: string | null | undefined): string | undefined => {
    const call = inTitle(title ?? '')
    const its = call !== undefined && files.length > 0 && files.every((file) => file === call.tool)
    return its && ['Read', 'View', 'Open'].includes(call.server) ? `${call.server} ${call.tool}` : undefined
  }
  const [before, now] = [plain(known.title), plain(own.title)]
  if (known.call !== undefined && before === undefined) return [known, own]
  return [before === undefined ? known : { ...rest, title: before }, now === undefined ? own : { ...own, title: now }]
}

/**
 * Whether a message says nothing of a call being a server's but by its title, and that not as a tool's whole name. `local` is
 * the tool of the agent's own its bridge names it.
 */
const heldAlone = (own: Said, local?: string): boolean => {
  const { own: althar, envelope } = pairsSaid(own.meta)
  const tool = toolNameIn(own.meta)
  const said = [
    althar,
    envelope,
    tool === local ? undefined : tool,
    servedIn(own.meta),
    mcpCallInInput(own.input),
    fromTitle(own.title ?? ''),
  ]
  return !marksInput(own.meta) && said.every((one) => one === undefined)
}

/**
 * What is known of a call once a message has said its part, an update's or a request's alike: a request that says only the
 * call's id then asks about all that was said. Where the message disagrees, what the call does is read from that message
 * alone, never by what was said before it. `asks` is whether the message is a request.
 */
export const heardOf = (was: CallSaid, says: Said, names: ToolNames | undefined, asks = false): CallSaid => {
  const { input: given, also } = unwrapped(says.input, names)
  const [known, own] = asFileRead(was, { ...says, input: given }, names)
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
  // What its bridge says it is, over however many messages, though only one that says it all makes it verified (`named`).
  const call = kept.call ?? named ?? bridge?.call ?? reads
  const wrote = server === undefined && (kept.call === undefined ? writtenIn(own, names) : kept.wrote === true)
  const byBridge = kept.call === undefined ? named !== undefined : kept.named === true || named !== undefined
  const byInput =
    kept.byInput === true ||
    (kept.call === undefined && (named === undefined || names === 'input') && mcpCallInInput(own.input) !== undefined)
  const said = allNames(known, own, names)
  const marked = call === undefined && marksServers(said)
  const anew =
    ((call !== undefined || marked) && (givenAnew(kept, own.input, names, asks) || placedAnew(kept, own.locations, names, asks))) ||
    // One whose tool is named is held to its kind by what it is (`disagreement`).
    (marked && own.kind != null && kept.kind !== undefined && own.kind !== kept.kind)
  const { title, kind, rawInput, locations } = kept
  // A part of the input it was asked about with, sent late, takes nothing from it.
  const streamed = !asks && kept.asked === true && streams(names)
  const late = streamed && rawInput !== undefined && !replacesArguments(rawInput, own.input, true)
  const latePaths = streamed && locations !== undefined && !replacesPaths(pathsIn(locations), own.locations, true)
  const heard: CallSaid = {
    ...(own.title ? { title: own.title } : title === undefined ? {} : { title }),
    ...(own.kind != null ? { kind: own.kind } : kind === undefined ? {} : { kind }),
    ...(own.input != null && !late ? { rawInput: own.input } : rawInput === undefined ? {} : { rawInput }),
    ...(own.locations != null && !latePaths ? { locations: own.locations } : locations === undefined ? {} : { locations }),
    ...(call === undefined ? {} : { call: server === undefined ? call : servedAs(call, { claudeCode: { mcpServer: server } }) }),
    ...(byBridge ? { named: true } : {}),
    ...(wrote ? { wrote: true } : {}),
    ...(byInput ? { byInput: true } : {}),
    ...(tool === undefined ? {} : { tool }),
    ...(server === undefined ? {} : { server }),
    names: said,
    ...(disagrees !== undefined || anew || also !== undefined || known.changed === true ? { changed: true } : {}),
    ...(asks || kept.asked === true ? { asked: true } : {}),
    ...(known.wholeName === true || fromTitle(own.title ?? '') !== undefined ? { wholeName: true } : {}),
    ...(asks || known.askedOnce === true ? { askedOnce: true } : {}),
  }
  // What a request showed stays an input of the call once it is given something, though it is said to be another tool by then.
  const filled = known.askedEmpty === true && own.input != null && !givesNothing(own.input)
  const showsNothing = asks && heard.rawInput !== undefined && givesNothing(heard.rawInput)
  // All of it from the call's start, though it is judged only once it changed: what it was before that may be what it does.
  const saidAs = saidOf(known, own, names, heard)
  // A part of its input sent late, which `heard` didn't take, is no other input, nor is a part it streamed, once the rest came.
  const part = disagrees === undefined && wasPart(known, heard.rawInput, names)
  const before = (known.saidInputs ?? []).filter((input) => !part || !isDeepStrictEqual(input, known.rawInput))
  const saidInputs = withInput(withInput(before, also), heard.rawInput)
  const gives = call !== undefined && !givesNothing(heard.rawInput)
  const givenTo = withAll(known.givenTo, gives ? [whole(call)] : []).slice(0, SAID_KEPT)
  const saidKinds = withAll(known.saidKinds, heard.kind === undefined ? [] : [heard.kind])
  const saidPaths = withAll(known.saidPaths, pathsIn(heard.locations))
  const more =
    known.saidMore === true || [saidAs, saidInputs, saidKinds].some((said) => said.length > SAID_KEPT) || saidPaths.length > PATHS_KEPT
  return {
    ...heard,
    saidAs: saidAs.slice(0, SAID_KEPT),
    saidInputs: saidInputs.slice(0, SAID_KEPT),
    saidKinds: saidKinds.slice(0, SAID_KEPT),
    saidPaths: saidPaths.slice(0, PATHS_KEPT),
    givenTo,
    ...(more ? { saidMore: true } : {}),
    ...(known.askedEmpty === true || showsNothing ? { askedEmpty: true } : {}),
    ...(known.saidEmpty === true || filled || (!late && givenNothing(known, own.input, heard, anew)) ? { saidEmpty: true } : {}),
  }
}

/**
 * Whether a message left a call something else than a request made before it asked about: it changed there, or, changed
 * already, is said to be another thing again. What was asked then no longer stands, whoever is deciding it.
 */
export const overtakes = (before: CallSaid, heard: CallSaid): boolean => {
  if (heard.changed !== true) return false
  // What it is now, and everything a request about it is judged by besides.
  const does = (said: CallSaid) => {
    const now = [said.title, said.kind, said.rawInput, said.locations, said.call, said.server, said.names]
    return JSON.stringify([...now, said.saidAs, said.saidInputs, said.saidKinds, said.saidPaths, said.saidMore, said.saidEmpty])
  }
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

/** The call to one of the person's servers a call is, for the thread: none where it only reads as one of Althar's. */
export const personsCallOf = ({ call, named }: CallSaid): McpCall | undefined =>
  call === undefined || (named !== true && call.server.toLowerCase() === ALTHAR) ? undefined : call
