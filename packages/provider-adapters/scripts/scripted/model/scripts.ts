/*
 * The scripts the probes give the stand-in model. Each decides by the request alone, so the answer to a request is the
 * same however the agent orders what it sends beside the turn (a title, a summary). A tool is found among those the
 * agent offered, by what its input takes, and called with the arguments its own schema asks for: names and shapes
 * differ by harness, and none is written here.
 */
import type { ModelRequest, OfferedTool, Reply } from './protocol'
import type { Script } from './server'

/** What the model says to a request that is beside the turn: one that offers no tool the script calls. */
export const BESIDE = 'Scripted.'

const isRecord = (value: unknown): value is Readonly<Record<string, unknown>> => typeof value === 'object' && value !== null

const propertiesOf = (tool: OfferedTool): Readonly<Record<string, unknown>> =>
  isRecord(tool.parameters.properties) ? tool.parameters.properties : {}
const requiredOf = (tool: OfferedTool): ReadonlyArray<string> =>
  Array.isArray(tool.parameters.required) ? tool.parameters.required.filter((name) => typeof name === 'string') : []

/** A property's types, where its schema says: `string`, or each of `["string", "null"]`. */
const typesOf = (schema: unknown): ReadonlyArray<string> => {
  if (!isRecord(schema)) return []
  if (typeof schema.type === 'string') return [schema.type]
  if (Array.isArray(schema.type)) return schema.type.filter((type) => typeof type === 'string')
  // A union: the types of each of its branches.
  const branches = Array.isArray(schema.anyOf) ? schema.anyOf : Array.isArray(schema.oneOf) ? schema.oneOf : []
  return branches.flatMap(typesOf)
}

/** The property of a tool that takes text and whose name is one of these, whatever its case or its underscores. */
const named = (tool: OfferedTool, names: ReadonlyArray<string>): string | undefined =>
  Object.entries(propertiesOf(tool)).find(
    ([name, schema]) => names.includes(name.toLowerCase().replaceAll('_', '')) && typesOf(schema).includes('string'),
  )?.[0]

/** What a tool's input calls the part a script fills: a command to run, a file's path, a file's whole text. */
const COMMAND = ['command', 'cmd']
const PATH = ['filepath', 'path', 'absolutepath', 'file', 'filename']
const CONTENT = ['content', 'contents', 'filetext', 'text']
/** What an edit of part of a file takes, which a tool that writes a whole file doesn't. */
const PART = ['oldstring', 'oldstr', 'oldtext', 'search', 'patch', 'diff']

/** A value a required property takes, from its schema alone: its default, its first allowed value, or the plainest of its type. */
const plain = (schema: unknown): unknown => {
  if (!isRecord(schema)) return ''
  if ('default' in schema) return schema.default
  if (Array.isArray(schema.enum) && schema.enum.length > 0) return schema.enum[0]
  const [type] = typesOf(schema).filter((one) => one !== 'null')
  if (type === 'boolean') return false
  if (type === 'number' || type === 'integer') return typeof schema.minimum === 'number' ? schema.minimum : 1
  if (type === 'array') return []
  if (type === 'object') return {}
  return 'A scripted probe.'
}

/** A call's arguments: what the script fills, by the names the tool's schema gives them, and every other property it requires. */
const argumentsFor = (tool: OfferedTool, filled: Readonly<Record<string, unknown>>): Readonly<Record<string, unknown>> => ({
  ...Object.fromEntries(
    requiredOf(tool)
      .filter((name) => !(name in filled))
      .map((name) => [name, plain(propertiesOf(tool)[name])]),
  ),
  ...filled,
})

/** A tool a script calls: how it is found among those offered, and what it is called with. */
export interface Wanted {
  /** What it is, for the record: "a shell command". */
  readonly what: string
  readonly find: (
    tools: ReadonlyArray<OfferedTool>,
  ) => { readonly tool: OfferedTool; readonly arguments: Readonly<Record<string, unknown>> } | undefined
}

/**
 * The tool that runs a shell command: the one whose input has a command to run. Where several have one (a tool that
 * writes to a running command's input takes text too), the one that requires nothing a script can't fill plainly, by
 * the fewest required properties.
 */
export const shell = (command: string): Wanted => ({
  what: 'a shell command',
  find: (tools) => {
    const found = tools
      .flatMap((tool) => {
        const property = named(tool, COMMAND)
        return property === undefined ? [] : [{ tool, property }]
      })
      .toSorted((a, b) => requiredOf(a.tool).length - requiredOf(b.tool).length)[0]
    return found === undefined ? undefined : { tool: found.tool, arguments: argumentsFor(found.tool, { [found.property]: command }) }
  },
})

/** The tool that writes a whole file: the one whose input has a path and the file's text, and nothing of an edit to part of one. */
export const write = (path: string, content: string): Wanted => ({
  what: 'a file write',
  find: (tools) => {
    const found = tools.flatMap((tool) => {
      const at = named(tool, PATH)
      const text = named(tool, CONTENT)
      return at === undefined || text === undefined || named(tool, PART) !== undefined ? [] : [{ tool, at, text }]
    })[0]
    return found === undefined
      ? undefined
      : { tool: found.tool, arguments: argumentsFor(found.tool, { [found.at]: path, [found.text]: content }) }
  },
})

/** A tool of an MCP server's, as the agent names it to its model: the server's name and the tool's are both in it, the tool's last. */
export const served = (server: string, tool: string, input: Readonly<Record<string, unknown>>): Wanted => ({
  what: `${server}'s ${tool}`,
  find: (tools) => {
    const found = tools.find(
      (one) => one.name.toLowerCase().endsWith(tool.toLowerCase()) && one.name.toLowerCase().includes(server.toLowerCase()),
    )
    return found === undefined ? undefined : { tool: found, arguments: argumentsFor(found, input) }
  },
})

/** The first of these the agent offers. */
export const either = (...wanted: ReadonlyArray<Wanted>): Wanted => ({
  what: wanted.map((one) => one.what).join(', or '),
  find: (tools) => wanted.map((one) => one.find(tools)).find((found) => found !== undefined),
})

/** Whether the conversation a request carries already has the model calling a tool. */
const called = (request: ModelRequest) =>
  request.messages.some((message) => message.role === 'assistant' && (message.calls?.length ?? 0) > 0)

/** Says this, to everything. */
export const say =
  (text: string): Script =>
  () => ({ kind: 'text', text })

/**
 * Calls one tool, once, then says `then`. A request that doesn't offer the tool is beside the turn and is answered in
 * a word; one whose conversation already has the call is answered with `then`, whatever came back: its result, a
 * refusal, or the words Althar carries a stopped turn on with. So the model asks once, and never again.
 */
export const callThenSay =
  (wanted: Wanted, then: string): Script =>
  (request): Reply => {
    const found = wanted.find(request.tools)
    if (found === undefined) return { kind: 'text', text: BESIDE }
    if (called(request)) return { kind: 'text', text: then }
    return { kind: 'tools', calls: [{ id: 'call_scripted_1', name: found.tool.name, arguments: found.arguments }] }
  }

const callsIn = (request: ModelRequest) =>
  request.messages.flatMap((message) => (message.role === 'assistant' ? (message.calls ?? []) : []))

/** A way to a tool the agent doesn't offer its model by name: a tool to look it up with, and one to call what was found. */
interface Indirect {
  /** The call that looks the server's tool up. */
  readonly search: (server: string, tool: string) => { readonly tool: OfferedTool; readonly arguments: Readonly<Record<string, unknown>> }
  /** The call of the tool, from what the search gave back; undefined where it gave back none. */
  readonly call: (
    found: string,
    server: string,
    tool: string,
    input: Readonly<Record<string, unknown>>,
  ) => { readonly tool: OfferedTool; readonly arguments: Readonly<Record<string, unknown>> } | undefined
}

/** The ways an agent offers a server's tools other than each by its name, by the shape of what its request offers. */
const indirect = (request: ModelRequest, server: string): Indirect | undefined => {
  /*
   * OpenCode 2's Code Mode: a tool that runs JavaScript (`execute`), and the server a namespace in the catalog its
   * system's words carry. The catalog tells a model to search a namespace first and call the path that gives back.
   */
  const runs = request.tools.find((one) => one.name === 'execute' && named(one, ['code']) !== undefined)
  const catalog = request.messages.some((message) => message.role === 'system' && new RegExp(`^- ${server}\\s*$`, 'm').test(message.text))
  if (runs !== undefined && catalog) {
    const code = named(runs, ['code']) ?? 'code'
    const run = (text: string) => ({ tool: runs, arguments: argumentsFor(runs, { [code]: text }) })
    return {
      search: () => run(`return await search({ namespace: ${JSON.stringify(server)} })`),
      call: (found, _server, tool, input) => {
        const path = found.match(new RegExp(`tools\\.[\\w.$\\[\\]"'-]*${tool}(?:["']\\])?`))?.[0]
        return path === undefined ? undefined : run(`return await ${path}(${JSON.stringify(input)})`)
      },
    }
  }
  /*
   * Tools held back until looked up (Qwen Code's `tool_search` and `tool_call`): one that takes a query, and one that
   * takes the name the search gave back and the arguments for it.
   */
  const searches = request.tools.find((one) => /search/i.test(one.name) && /tool/i.test(one.name) && named(one, ['query']) !== undefined)
  const calls = request.tools.find((one) => named(one, ['name']) !== undefined && 'arguments' in propertiesOf(one))
  if (searches !== undefined && calls !== undefined)
    return {
      search: (_server, tool) => ({ tool: searches, arguments: argumentsFor(searches, { [named(searches, ['query']) ?? 'query']: tool }) }),
      call: (found, name, tool, input) => {
        const exact = found.match(new RegExp(`[\\w.-]*${name}[\\w.-]*${tool}\\b`, 'i'))?.[0]
        return exact === undefined
          ? undefined
          : { tool: calls, arguments: argumentsFor(calls, { [named(calls, ['name']) ?? 'name']: exact, arguments: input }) }
      },
    }
  return undefined
}

/**
 * Calls one tool of an MCP server's, once, then says `then`. Where the agent offers the tool itself, it is called as
 * any other. Where it offers it only behind a lookup (`indirect`), the script does what the agent tells a model to: it
 * looks the tool up first, and calls what the lookup gave back, never a name it made up.
 */
export const callServedThenSay =
  (server: string, tool: string, input: Readonly<Record<string, unknown>>, then: string): Script =>
  (request, before): Reply => {
    const direct = served(server, tool, input)
    if (direct.find(request.tools) !== undefined) return callThenSay(direct, then)(request, before)
    const way = indirect(request, server)
    if (way === undefined) return { kind: 'text', text: request.tools.length === 0 ? BESIDE : then }
    const made = callsIn(request)
    const reply = (id: string, call: { readonly tool: OfferedTool; readonly arguments: Readonly<Record<string, unknown>> }): Reply => ({
      kind: 'tools',
      calls: [{ id, name: call.tool.name, arguments: call.arguments }],
    })
    if (made.length === 0) return reply(SEARCH, way.search(server, tool))
    if (made.length > 1) return { kind: 'text', text: then }
    const found = request.messages.flatMap((message) => (message.role === 'tool' ? [message.text.replaceAll('\\"', '"')] : [])).join('\n')
    const call = way.call(found, server, tool, input)
    return call === undefined ? { kind: 'text', text: then } : reply('call_scripted_1', call)
  }

/** The id of a call that only looks a tool up: never the call a probe counts. */
const SEARCH = 'call_scripted_search'

/** Words that never end, to a request of the turn's (one that offers tools); a word to what is beside it. */
export const stall =
  (text: string): Script =>
  (request) =>
    request.tools.length === 0 ? { kind: 'text', text: BESIDE } : { kind: 'stall', text }

/**
 * Refuses as OpenAI's API does once an account's quota is spent: 429, `insufficient_quota`, in its own words. The
 * stand-in speaks OpenAI's protocol, so this is the limit a provider of the person's own answers with.
 */
export const outOfQuota: Script = () => ({
  kind: 'error',
  status: 429,
  body: {
    error: {
      message:
        'You exceeded your current quota, please check your plan and billing details. For more information on this error, read the docs: https://platform.openai.com/docs/guides/error-codes/api-errors.',
      type: 'insufficient_quota',
      param: null,
      code: 'insufficient_quota',
    },
  },
})

/** The tools a script called, by name, across what the server recorded: what a probe says it asked for. */
export const asked = (replies: ReadonlyArray<Reply>): ReadonlyArray<string> =>
  replies.flatMap((reply) => (reply.kind === 'tools' ? reply.calls.filter((call) => call.id !== SEARCH).map((call) => call.name) : []))
