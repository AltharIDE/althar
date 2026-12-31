import { isDeepStrictEqual } from 'node:util'

/*
 * Which MCP server a tool call goes to, and which of its tools (ADR-097, "MCP
 * calls and the irreversible list"), read two ways for two uses:
 *
 * - Whose it is (`namedCall`), only from what the agent's bridge itself says
 *   of the call, where its entry in the registry says it does
 *   (`permissions.names`). Only this makes a call one of Althar's own tools,
 *   which a role that only reads may call.
 * - What it does (`mcpCallOf`), from that, or else from how the call reads, its
 *   title and input among it: what the rules hold a call to one of the
 *   person's servers by, and what a thread shows. It never makes a call
 *   Althar's own.
 */

/** The server of a call its bridge marks as a server's without saying whose or which tool: its `tool` is then only its title. */
export const UNKNOWN_SERVER = 'unknown'

/** A call to an MCP server: the server by the name its config gives it, and the tool. */
export interface McpCall {
  readonly server: string
  readonly tool: string
}

/** The name Althar gives its own server in every session: exactly, as one a letter's case apart is someone else's. */
export const ALTHAR = 'althar'

const NAME = /^[A-Za-z0-9_-]+$/
const TOOL = /^[A-Za-z0-9_.-]+$/

/**
 * A name of one of Althar's own tools: lower-case words joined by one underscore each (`report_review`). A server whose
 * name only starts as Althar's (`althar__notes`) reads as Althar's in a tool's whole name, with a tool no name of
 * Althar's could be (`notes__add`).
 */
const OWN_TOOL = /^[a-z][a-z0-9]*(?:_[a-z0-9]+)*$/

/**
 * Where an agent's bridge says whose tool a call is, as its entry in the registry says (`permissions.names`):
 * - `meta`, Claude Code's bridge: the tool's name as its harness has it, `mcp__<server>__<tool>`, in a call's
 *   `_meta.claudeCode.toolName`; and on a request, the server that serves it and where its definition came from
 *   (`_meta.claudeCode.mcpServer`), which says whether it is Althar's (`ownToolAsked`).
 * - `input`, Codex's bridge: it marks a call to an MCP tool (`_meta.is_mcp_tool_call`) and shapes that call's input
 *   itself, `{ server, tool, arguments }`.
 * - `own`, Althar's own agent: the server and tool of the tool it resolved, in `_meta.althar.mcp` (`native/agent.ts`),
 *   and nothing for a name that is none of its tools.
 * - `envelope`, Antigravity's: the server and tool in `_meta.mcp`, on a call titled by the same two,
 *   `<server>_<tool>`. The two must agree, or no call is named (`agy_acp_server` 1.3.0).
 *
 * OpenCode's says neither: an ask is titled with a permission's key.
 */
export type ToolNames = 'meta' | 'input' | 'own' | 'envelope'

/** What a bridge says of a tool call, as it arrives. */
export interface SaidOfCall {
  readonly title: string
  readonly kind?: string | null | undefined
  readonly meta?: unknown
  readonly input?: unknown
}

/** A tool's whole name as Claude Code's harness has it: `mcp__server__tool`, read without a pattern that backtracks. */
const fromName = (name: string): McpCall | undefined => {
  if (!name.startsWith('mcp__')) return undefined
  const rest = name.slice('mcp__'.length)
  const at = rest.indexOf('__')
  if (at <= 0) return undefined
  const server = rest.slice(0, at)
  const tool = rest.slice(at + 2)
  return NAME.test(server) && TOOL.test(tool) ? { server, tool } : undefined
}

const record = (value: unknown): Readonly<Record<string, unknown>> | undefined =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : undefined

/**
 * The MCP call an input is, where it is the call itself: `{ server, tool, arguments }`, as Codex's bridge shapes one
 * (codex-acp 2.18.0), never a command's, which it gives as `command`. It is the
 * shape alone: whose call it is, `namedCall` reads only where the bridge marks the call.
 */
export const mcpCallInInput = (input: unknown): McpCall | undefined => {
  const fields = record(input)
  const server = fields?.['server']
  const tool = fields?.['tool']
  if (fields === undefined || 'command' in fields || typeof server !== 'string' || typeof tool !== 'string') return undefined
  return NAME.test(server) && TOOL.test(tool) ? { server, tool } : undefined
}

/**
 * What an MCP call is called with: its input, or, where the input is the call itself, as Codex's bridge gives it, its `arguments`.
 * What is beside those is read too, and before them: Codex's says nothing there, so on another's it is the tool's own input, only
 * shaped as a call. Where the two give a field two values, `unwrapped` says the other reading.
 */
export const mcpArgumentsOf = (input: unknown): unknown => {
  if (mcpCallInInput(input) === undefined) return input
  const { server: _, tool: __, arguments: held, ...beside } = record(input)!
  if (Object.keys(beside).length === 0) return held
  return { ...(record(held) ?? (held === undefined ? {} : { arguments: held })), ...beside }
}

/**
 * What an MCP call is given, to tell it from another: `mcpArgumentsOf`, but only where its bridge itself shapes the input as the
 * call (`shapes`, a request's `inputIsCall`). On any other a `server` and a `tool` are the tool's own arguments, as a gateway's
 * that passes a call on, and say what it acts on.
 */
export const mcpGiven = (input: unknown, shapes: boolean): unknown => (shapes ? mcpArgumentsOf(input) : input)

/** Whether `arguments` give a field another value than it has beside them. */
const givesTwo = (beside: Readonly<Record<string, unknown>>, given: Readonly<Record<string, unknown>>): boolean =>
  Object.entries(given).some(([key, value]) => Object.hasOwn(beside, key) && !isDeepStrictEqual(beside[key], value))

/**
 * The other way to read an input shaped as a call, whose `arguments` give a field another value than it has beside them; or those
 * of a call it passes on, as a gateway's tool is given. Its `server` and `tool` say where it goes: arguments of those names are
 * the tool's own, and no second word on it.
 */
const readOtherwise = (input: unknown): unknown => {
  const { server, tool, arguments: held, ...beside } = record(input) ?? {}
  const given = record(held)
  if (given === undefined || mcpCallInInput(input) === undefined) return undefined
  if (givesTwo(beside, given)) return { server, tool, arguments: { ...beside, ...given } }
  const passed = readOtherwise(given)
  return passed === undefined ? undefined : { ...record(input), arguments: passed }
}

/**
 * An input as its tool is given it. Antigravity's bridge wraps it, `{ arguments }`, and says its fields again beside that. `also`
 * is the other way to read one that gives a field two values, there or beside the `arguments` of an input shaped as a call: no
 * telling which of them its tool takes, so the call is held to both.
 */
export const unwrapped = (input: unknown, names: ToolNames | undefined): { readonly input: unknown; readonly also?: unknown } => {
  const { arguments: held, ...beside } = record(input) ?? {}
  const given = record(held)
  const shaped = mcpCallInInput(input) !== undefined
  // One shaped as a call stays as it is, read by `mcpArgumentsOf` with what is beside its arguments first.
  const read = given === undefined || names !== 'envelope' || shaped ? input : { ...beside, ...given }
  // Antigravity's says every field again, a server and a tool too.
  const two = given !== undefined && names === 'envelope' && givesTwo(beside, given)
  const also = two ? (shaped ? { ...beside, ...given } : { ...given, ...beside }) : readOtherwise(read)
  return also === undefined ? { input: read } : { input: read, also }
}

/** A server and tool said as such, `{ server, tool }`: the server by any name, as its configuration gives it. */
export const pairIn = (value: unknown): McpCall | undefined => {
  const { server, tool } = record(value) ?? {}
  return typeof server === 'string' && typeof tool === 'string' && server !== '' && TOOL.test(tool) ? { server, tool } : undefined
}

/** The server Claude Code's bridge says serves a call, where it says one (`_meta.claudeCode.mcpServer`). */
export const serverSaid = (meta: unknown): Readonly<Record<string, unknown>> | undefined =>
  record(record(record(meta)?.['claudeCode'])?.['mcpServer'])

/**
 * A call named by its tool's whole name (`mcp__server__tool`), to the server its bridge says serves it, where it says one:
 * the server's name as its configuration gives it, which the tool's name writes with an underscore for what it can't hold.
 * Where the two say different servers the bridge's stands, for showing it and the rules, except Althar's name: a tool
 * whose own name says another server is that server's.
 */
export const servedAs = (call: McpCall, meta: unknown): McpCall => {
  const server = serverSaid(meta)?.['name']
  if (typeof server !== 'string' || server === '') return call
  const whole = `${call.server}__${call.tool}`
  const prefix = `${server.replace(/[^A-Za-z0-9_-]/g, '_')}__`
  if (whole.startsWith(prefix) && whole.length > prefix.length) return { server, tool: whole.slice(prefix.length) }
  return server.toLowerCase() === ALTHAR ? call : { server, tool: call.tool }
}

/**
 * The MCP call a tool call is, to any server, Althar's own too, by what the agent's bridge says of it where `names`
 * says it speaks; undefined for anything else, and for every call of an agent whose bridge names its tools nowhere
 * Althar knows.
 */
export const namedCall = (said: SaidOfCall, names: ToolNames | undefined): McpCall | undefined => {
  const meta = record(said.meta)
  switch (names) {
    case 'meta': {
      const toolName = record(meta?.['claudeCode'])?.['toolName']
      const call = typeof toolName === 'string' ? fromName(toolName) : undefined
      return call === undefined ? undefined : servedAs(call, said.meta)
    }
    case 'input':
      return meta?.['is_mcp_tool_call'] === true ? mcpCallInInput(said.input) : undefined
    case 'own':
      return pairIn(record(meta?.['althar'])?.['mcp'])
    case 'envelope': {
      const call = meta?.['is_mcp_tool_call'] === true && said.kind === 'other' ? pairIn(meta['mcp']) : undefined
      return call !== undefined && said.title === `${call.server}_${call.tool}` ? call : undefined
    }
    default:
      return undefined
  }
}

/** What a message's own words say of a tool call, none filled in from the call: an update may leave any of it out. */
export type SaidInPart = Partial<Omit<SaidOfCall, 'title'>> & { readonly title?: string | null | undefined }

/** The call a bridge's own field for it says, whatever else the message says: undefined in it where what it says is no MCP call. */
export const stated = (said: SaidInPart, names: ToolNames | undefined): { readonly call: McpCall | undefined } | undefined => {
  const meta = record(said.meta)
  const mark = meta?.['is_mcp_tool_call']
  switch (names) {
    case 'meta': {
      const toolName = record(meta?.['claudeCode'])?.['toolName']
      return toolName === undefined ? undefined : { call: typeof toolName === 'string' ? fromName(toolName) : undefined }
    }
    case 'input':
      if (mark === undefined) return undefined
      if (mark !== true) return { call: undefined }
      return said.input === undefined || said.input === null ? undefined : { call: mcpCallInInput(said.input) }
    case 'own': {
      const own = record(meta?.['althar'])?.['mcp']
      return own === undefined ? undefined : { call: pairIn(own) }
    }
    case 'envelope':
      if (mark !== undefined && mark !== true) return { call: undefined }
      return meta?.['mcp'] === undefined ? undefined : { call: pairIn(meta['mcp']) }
    default:
      return undefined
  }
}

/** The name forms agents title an MCP call with: `mcp__server__tool`, then Codex's older `mcp.server.tool`. */
export const fromTitle = (title: string): McpCall | undefined => {
  const trimmed = title.trim()
  if (!trimmed.startsWith('mcp.')) return fromName(trimmed)
  const [, server = '', ...tool] = trimmed.split('.')
  const joined = tool.join('.')
  return NAME.test(server) && joined !== '' && TOOL.test(joined) ? { server, tool: joined } : undefined
}

/** The call a title names, in any form that says where its server ends: those of `fromTitle`, and `server: tool`. */
export const inTitle = (title: string): McpCall | undefined => {
  const [, server, tool] = /^([\w.-]+): ([\w.-]+)$/.exec(title.trim()) ?? []
  return fromTitle(title) ?? (server !== undefined && tool !== undefined ? { server, tool } : undefined)
}

/** The server and tool Althar's own agent and Antigravity's bridge each name in a field of its own, whichever bridge sends them. */
export const pairsSaid = (meta: unknown): { readonly own: McpCall | undefined; readonly envelope: McpCall | undefined } => ({
  own: pairIn(record(record(meta)?.['althar'])?.['mcp']),
  envelope: pairIn(record(meta)?.['mcp']),
})

/** The MCP call a tool call reads as, by its input, its `_meta` and its title: what it does, never whose it is. */
const readsAs = (said: SaidOfCall): McpCall | undefined => {
  const called = mcpCallInInput(said.input)
  if (called !== undefined) return called
  const claude = record(record(said.meta)?.['claudeCode'])
  const toolName = typeof claude?.['toolName'] === 'string' ? claude['toolName'] : undefined
  const server = serverSaid(said.meta)?.['name']
  // Beside a tool's own name from Claude Code's bridge, words such as `Read: notes.md` are only its title.
  const named = toolName === undefined ? inTitle(said.title) : (fromName(toolName) ?? fromTitle(said.title))
  const { own, envelope } = pairsSaid(said.meta)
  const pair = own ?? envelope
  return typeof server === 'string' && server !== ''
    ? { server, tool: named?.tool ?? toolName ?? pair?.tool ?? said.title }
    : (named ?? pair)
}

/** The MCP call a tool call is or reads as, to any server, Althar's own too: a call that is never anything else, as a web call. */
export const anyMcpCallOf = (said: SaidOfCall, names: ToolNames | undefined): McpCall | undefined => namedCall(said, names) ?? readsAs(said)

/** The tool of Althar's own server a call is, by its name there (draft_task, propose_plan); undefined for any other call. */
const ownToolOf = (call: McpCall | undefined): string | undefined =>
  call !== undefined && call.server === ALTHAR && OWN_TOOL.test(call.tool) ? call.tool : undefined

/**
 * The tool of Althar's own server a tool call is as it begins, by its name there, as the agent's bridge names it and
 * where Althar offered the session one of that name; undefined for any other call. Althar shows some of its own tools as
 * they are written (`drafts.ts` in the runtime), before the agent asks for them: a request that then says otherwise takes
 * it back (`ToolCallUpdate.althar`, `connection/events.ts`). What a role may call is `ownToolAsked`'s to say, never this.
 */
export const altharToolOf = (said: SaidOfCall, names: ToolNames | undefined, offered: (tool: string) => boolean): string | undefined => {
  const tool = ownToolOf(namedCall(said, names))
  return tool !== undefined && offered(tool) ? tool : undefined
}

/**
 * The call to one of the person's MCP servers a tool call is or reads as; undefined for anything else, and for Althar's
 * own server, however its name is cased where the call only reads as one.
 */
export const mcpCallOf = (said: SaidOfCall, names: ToolNames | undefined): McpCall | undefined => {
  const named = namedCall(said, names)
  if (named !== undefined) return named.server === ALTHAR ? undefined : named
  const read = readsAs(said)
  return read === undefined || read.server.toLowerCase() === ALTHAR ? undefined : read
}

/** Where Claude Code says a server came from that its host, Althar's adapter, gave it. */
const FROM_ALTHAR: ReadonlyArray<string> = ['sdk', 'dynamic']
export const fromAlthar = (source: unknown): boolean => typeof source === 'string' && FROM_ALTHAR.includes(source)

/**
 * The tool a permission request asks Althar's own server for, whether the server has one of that name for the session or not:
 * only where everything the bridge can say agrees. `call` is the call the request is about, as the bridge named it
 * (`namedCall`, on the request or on the tool call it follows); `meta`, the `_meta` of the request's own tool call.
 *
 * Claude Code's request says the server that serves the tool, by its name as written and by where its definition came
 * from (`mcpServer`, Agent SDK 0.3.274): Althar's is the one of its name that the session was started with. A request
 * that doesn't say is none of Althar's.
 */
export const askedOfAlthar = (call: McpCall | undefined, meta: unknown, names: ToolNames | undefined): string | undefined => {
  if (names === undefined || call?.server !== ALTHAR) return undefined
  if (names !== 'meta') return call.tool
  const server = serverSaid(meta)
  return server?.['name'] === ALTHAR && fromAlthar(server['source']) ? call.tool : undefined
}

/**
 * The tool of Althar's own a permission request asks for, by its name there, which a role that only reads may call: one asked
 * of Althar's server (`askedOfAlthar`), where Althar offered the session a tool of that name (`offered`).
 */
export const ownToolAsked = (
  call: McpCall | undefined,
  meta: unknown,
  names: ToolNames | undefined,
  offered: (tool: string) => boolean,
): string | undefined => {
  const tool = askedOfAlthar(call, meta, names)
  return tool !== undefined && OWN_TOOL.test(tool) && offered(tool) ? tool : undefined
}
