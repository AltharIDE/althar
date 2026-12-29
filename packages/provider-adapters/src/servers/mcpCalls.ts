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

/** A call to an MCP server: the server by the name its config gives it, and the tool. */
export interface McpCall {
  readonly server: string
  readonly tool: string
}

/** The name Althar gives its own server in every session: exactly, as one a letter's case apart is someone else's. */
const ALTHAR = 'althar'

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

/** What an MCP call is called with: its input, or, where the input is the call itself, as Codex's bridge gives it, its `arguments`. */
export const mcpArgumentsOf = (input: unknown): unknown => (mcpCallInInput(input) === undefined ? input : record(input)?.['arguments'])

/** A server and tool said as such, `{ server, tool }`. */
const pairIn = (value: unknown): McpCall | undefined => {
  const { server, tool } = record(value) ?? {}
  return typeof server === 'string' && typeof tool === 'string' && server !== '' && TOOL.test(tool) ? { server, tool } : undefined
}

/** The server Claude Code's bridge says serves a call, where it says one (`_meta.claudeCode.mcpServer`). */
const serverSaid = (meta: unknown): Readonly<Record<string, unknown>> | undefined =>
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

/**
 * Whether what a request, or an update, itself says of whose tool a call is for disagrees with the call it follows, `known`:
 * one that says nothing of it is about that call, and one that says another thing leaves it none. `said` is the message's own
 * words, none filled in from the call.
 */
export const disagrees = (said: SaidInPart, known: McpCall, names: ToolNames | undefined): boolean => {
  const meta = record(said.meta)
  const other = (call: McpCall | undefined) => call === undefined || call.server !== known.server || call.tool !== known.tool
  const unmarked = meta?.['is_mcp_tool_call'] !== undefined && meta['is_mcp_tool_call'] !== true
  switch (names) {
    case 'meta': {
      const toolName = record(meta?.['claudeCode'])?.['toolName']
      return toolName !== undefined && other(typeof toolName === 'string' ? fromName(toolName) : undefined)
    }
    case 'input':
      return unmarked || (said.input !== undefined && said.input !== null && other(mcpCallInInput(said.input)))
    case 'own': {
      const own = record(meta?.['althar'])?.['mcp']
      return own !== undefined && other(pairIn(own))
    }
    case 'envelope':
      return (
        unmarked ||
        (meta?.['mcp'] !== undefined && other(pairIn(meta['mcp']))) ||
        (said.kind !== undefined && said.kind !== null && said.kind !== 'other') ||
        (said.title !== undefined && said.title !== null && said.title !== '' && said.title !== `${known.server}_${known.tool}`)
      )
    default:
      return false
  }
}

/** What a message's own words say of a tool call, none filled in from the call: an update may leave any of it out. */
export type SaidInPart = Partial<Omit<SaidOfCall, 'title'>> & { readonly title?: string | null | undefined }

/** The call a bridge's own field for it says, whatever else the message says: undefined in it where what it says is no MCP call. */
const stated = (said: SaidInPart, names: ToolNames | undefined): { readonly call: McpCall | undefined } | undefined => {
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

/**
 * Whether what a message says of whose tool a call is for conflicts with what was said of it before (`before`), or with
 * itself: a call it is true of once is none of Althar's for as long as it runs, whatever is said of it after
 * (`connection/agentConnection.ts`). A message that says nothing of it conflicts with nothing.
 */
export const conflicts = (said: SaidInPart, before: McpCall | undefined, names: ToolNames | undefined): boolean => {
  const own = stated(said, names)
  const call = before ?? own?.call
  if (call === undefined) return own !== undefined
  const named = namedCall({ ...said, title: said.title ?? '' }, names)
  if (disagrees(said, call, names) || (named !== undefined && (named.server !== call.server || named.tool !== call.tool))) return true
  // Claude Code's request says the server beside the tool's name: one that isn't Althar's own, for a call named as Althar's.
  const server = names === 'meta' && call.server === ALTHAR ? serverSaid(said.meta) : undefined
  const source = server?.['source']
  return server !== undefined && (server['name'] !== ALTHAR || (source !== undefined && !fromAlthar(source)))
}

/** The name forms agents title an MCP call with: `mcp__server__tool`, then Codex's older `mcp.server.tool`. */
const fromTitle = (title: string): McpCall | undefined => {
  const trimmed = title.trim()
  if (!trimmed.startsWith('mcp.')) return fromName(trimmed)
  const [, server = '', ...tool] = trimmed.split('.')
  const joined = tool.join('.')
  return NAME.test(server) && joined !== '' && TOOL.test(joined) ? { server, tool: joined } : undefined
}

/**
 * Whether a message says the call it follows, named or read as `call`, does something else now: by a kind of its own that the
 * call didn't have, by an input that is another call where the call was read by its input alone, or by a title that is neither what it was titled nor a name of that tool, as a command said by its title alone
 * is. Claude Code's bridge may title a call as it likes where the same message names the tool again. No kind of its own
 * tells a command from Codex's calls: its bridge gives those `execute` too.
 */
export const actsOtherwise = (
  said: SaidInPart,
  known: { readonly title?: string; readonly kind?: string; readonly rawInput?: unknown; readonly called?: McpCall },
  call: McpCall,
  names: ToolNames | undefined,
): boolean => {
  const same = (other: McpCall | undefined) => other !== undefined && other.server === call.server && other.tool === call.tool
  if (said.kind != null && said.kind !== 'other' && known.kind !== undefined && said.kind !== known.kind) return true
  const byInput = known.called === undefined && mcpCallInInput(known.rawInput) !== undefined
  if (byInput && said.input != null && !same(mcpCallInInput(said.input))) return true
  const title = said.title?.trim() ?? ''
  if (title === '' || title === known.title?.trim()) return false
  if (names === 'meta' && same(namedCall({ ...said, title }, names))) return false
  return title !== `${call.server}: ${call.tool}` && title !== `${call.server}_${call.tool}` && !same(fromTitle(title))
}

/** The MCP call a tool call reads as, by its input, its `_meta` and its title: what it does, never whose it is. */
const readsAs = (said: SaidOfCall): McpCall | undefined => {
  const called = mcpCallInInput(said.input)
  if (called !== undefined) return called
  const claude = record(record(said.meta)?.['claudeCode'])
  const toolName = typeof claude?.['toolName'] === 'string' ? claude['toolName'] : undefined
  const server = serverSaid(said.meta)?.['name']
  const named = (toolName === undefined ? undefined : fromName(toolName)) ?? fromTitle(said.title)
  return typeof server === 'string' && server !== '' ? { server, tool: named?.tool ?? toolName ?? said.title } : named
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
const fromAlthar = (source: unknown): boolean => typeof source === 'string' && FROM_ALTHAR.includes(source)

/**
 * The tool of Althar's own server a permission request asks for, by its name there, which a role that only
 * reads may call: only where everything the bridge can say agrees. `call` is the call the request is about, as
 * the bridge named it (`namedCall`, on the request or on the tool call it follows); `meta`, the `_meta` of the
 * request's own tool call; `offered`, whether Althar offered the session a tool of that name, without which it is none.
 *
 * Claude Code's request says the server that serves the tool, by its name as written and by where its definition came
 * from (`mcpServer`, Agent SDK 0.3.274): Althar's is the one of its name that the session was started with. A request
 * that doesn't say is none of Althar's.
 */
export const ownToolAsked = (
  call: McpCall | undefined,
  meta: unknown,
  names: ToolNames | undefined,
  offered: (tool: string) => boolean,
): string | undefined => {
  const tool = ownToolOf(call)
  if (tool === undefined || names === undefined || !offered(tool)) return undefined
  if (names !== 'meta') return tool
  const server = serverSaid(meta)
  return server?.['name'] === ALTHAR && fromAlthar(server['source']) ? tool : undefined
}
