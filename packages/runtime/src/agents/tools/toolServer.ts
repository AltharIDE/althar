import { randomBytes } from 'node:crypto'
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http'
import type { AddressInfo } from 'node:net'

import { Server } from '@modelcontextprotocol/sdk/server/index.js'
import { StreamableHTTPServerTransport } from '@modelcontextprotocol/sdk/server/streamableHttp.js'
import { CallToolRequestSchema, ListToolsRequestSchema } from '@modelcontextprotocol/sdk/types.js'
import type { McpServer } from '@althar/provider-adapters'
import { Context, Effect, Exit, Layer } from 'effect'

import { Errands, type TurnWord } from '../../connections/errands/errands'
import { errandTools } from '../../connections/errands/errandTools'
import type { Tool, ToolNeeds } from '../../store/tools/toolDefinition'
import type { ToolRefused } from '../../kit/errors/toolErrors'
import { refusalWords } from '../../store/tools/toolRefusal'
import { redactCredentials } from '../../store/artifacts/diagnostics'
import { singleTypes } from './toolSchemas'
import { workerMcpMounts, WORKER_MCP_PATH } from './workerMcp'

/*
 * Althar's tools, served to agents over MCP (docs/architecture/04): how the
 * coordinator drafts and plans tasks, and how a lead or a reviewer reports a
 * step's result. Every agent Althar supports takes an MCP server over HTTP
 * (scripts/probeTools.ts), so the runtime serves them itself, on this
 * machine only, with a token for each session that says who is calling. A
 * session sees only its role's tools, and its token stops working when the
 * session ends. Each tool is said once, in its area, with `defineTool`
 * (store/tools/toolDefinition.ts), and served to the roles it says.
 */

/** Who is calling a tool: the session, its role, and what it works on. */
export interface ToolAccess {
  readonly role: ToolRole
  readonly projectId: string
  readonly threadId: string
  /** The provider session's row id. */
  readonly sessionId: string
  /** The task, for a lead or a reviewer. */
  readonly taskId: string | null
  readonly byPerson?: boolean
  readonly origin?: TurnWord['origin']
  readonly turnId?: string | null
  readonly messages?: ReadonlyArray<string>
  readonly socketMessages?: ReadonlyArray<string>
}

/** How long a connection an agent keeps open for its next call stays open: longer than a model thinks between calls. */
export const KEEP_ALIVE_MS = 10 * 60_000

export type ToolRole = 'coordinator' | 'lead' | 'reviewer'

/** A tool's answer with a picture beside its words, as a screenshot's: the picture as base64, and its type. */
export interface ToolPicture {
  readonly text: string
  readonly image: { readonly data: string; readonly mimeType: string }
}

/**
 * Why a session may not call a tool, or null where it may, asked before
 * every call and every listing of its role's tools. The services that know
 * what a session works on add these; one that can't tell refuses.
 */
export type ToolGuard = (tool: Tool, access: ToolAccess) => Effect.Effect<string | null>

/** An Althar tool a session called, with what it was given and, where it failed, why: what a thread's record of the call keeps. */
export interface ToolCalled {
  readonly access: ToolAccess
  readonly tool: string
  readonly input: unknown
  readonly error?: string
}

/** A tool whose call is given what the module that serves it has. */
const given = <R>(tool: Tool<R>, context: Context.Context<R>): Tool =>
  tool.kind === 'asked-for'
    ? { ...tool, action: (input: unknown, access: ToolAccess) => Effect.provideContext(tool.action(input, access), context) }
    : { ...tool, call: (input: unknown, access: ToolAccess) => Effect.provideContext(tool.call(input, access), context) }

/** What a call to a tool its role has none of is told. */
const noTool = (name: string) => `Althar has no tool called ${name}.`

export class ToolServer extends Context.Service<
  ToolServer,
  {
    /** The port it listens on, on this computer only: what no canvas may reach (ADR-104). */
    readonly port: number
    /**
     * The server a session is given, and how to take it back. `offers`: whether its role has a tool by a name there, which a
     * call is shown by. `refusal`: why the session may not call it now, by the guards its listing and its calls ask; null where
     * it may.
     */
    grant(
      access: ToolAccess,
      prepare?: Effect.Effect<void, ToolRefused>,
    ): Effect.Effect<{
      readonly server: McpServer
      readonly offers: (tool: string) => boolean
      readonly refusal: (tool: string) => Effect.Effect<string | null>
      readonly revoke: Effect.Effect<void>
    }>
    mountWorkerServer(
      server: Extract<McpServer, { type: 'http' }>,
      workerPort: number,
    ): Effect.Effect<{ readonly server: McpServer; readonly revoke: Effect.Effect<void> } | null>
    /**
     * Adds tools, each to the roles it is defined for, replacing any of the same name there. Each service that owns tools
     * adds them once it is built, and its calls are given what that service has. Leads and the coordinator share one tool
     * set (ADR-097): a tool is defined once and served to both, and reads `access.role` where the two differ (a lead's own
     * task and folder).
     */
    serve<T extends Tool<unknown>>(tools: ReadonlyArray<T>): Effect.Effect<void, never, ToolNeeds<T>>
    /** Adds a guard to a role's tools: a tool it refuses isn't listed to that session, and is refused if called. */
    guard(role: ToolRole | ReadonlyArray<ToolRole>, check: ToolGuard): Effect.Effect<void>
    /** Hears of every call a session makes, as it ends: failed or not. A hook that fails is ignored; it never changes the call. */
    observe(hook: (called: ToolCalled) => Effect.Effect<void>): Effect.Effect<void>
  }
>()('@althar/runtime/ToolServer') {
  static readonly layer: Layer.Layer<ToolServer, never, Errands> = Layer.effect(
    ToolServer,
    Effect.gen(function* () {
      const errands = yield* Errands
      const grants = new Map<string, { readonly access: ToolAccess; readonly prepare?: Effect.Effect<void, ToolRefused> }>()
      const mounts = workerMcpMounts()
      const roles = new Map<ToolRole, ReadonlyArray<Tool>>()
      const guards = new Map<ToolRole, ReadonlyArray<ToolGuard>>()
      const observers: Array<(called: ToolCalled) => Effect.Effect<void>> = []

      /** Why a session may not call a tool now, by its role's guards; null where it may. */
      const refusalOf = (access: ToolAccess, tool: Tool) =>
        Effect.gen(function* () {
          const current: ToolAccess = { ...access, ...(yield* errands.turn(access)) }
          for (const check of guards.get(access.role) ?? []) {
            const why = yield* check(tool, current)
            if (why !== null) return why
          }
          return null
        })
      const toolOf = (access: ToolAccess, name: string) => (roles.get(access.role) ?? []).find((tool) => tool.name === name)

      const respond = async (req: IncomingMessage, res: ServerResponse) => {
        const token = /^Bearer (\S+)$/.exec(req.headers.authorization ?? '')?.[1]
        if (req.url === WORKER_MCP_PATH) return mounts.serve(token, req, res)
        const grant = token === undefined ? undefined : grants.get(token)
        if (grant === undefined) {
          res.writeHead(401).end()
          return
        }
        const { access, prepare } = grant
        const tools = roles.get(access.role) ?? []
        const server = new Server({ name: 'althar', version: '1.0.0' }, { capabilities: { tools: {} } })
        const refusal = (tool: Tool) => Effect.runPromise(refusalOf(access, tool))
        server.setRequestHandler(ListToolsRequestSchema, async () => {
          const allowed: Array<Tool> = []
          for (const tool of tools) if ((await refusal(tool)) === null) allowed.push(tool)
          return {
            tools: allowed.map((tool) => ({
              name: tool.name,
              description: tool.description,
              inputSchema: singleTypes(tool.input) as { type: 'object' },
            })),
          }
        })
        server.setRequestHandler(CallToolRequestSchema, async (request) => {
          const tool = tools.find((candidate) => candidate.name === request.params.name)
          // Every refusal leaves here with any credential in it taken out, a guard's as a tool's (store/tools/toolRefusal.ts).
          if (tool === undefined)
            return {
              isError: true,
              content: [{ type: 'text' as const, text: redactCredentials(noTool(request.params.name)) }],
            }
          const guarded = await refusal(tool)
          if (guarded !== null) return { isError: true, content: [{ type: 'text' as const, text: redactCredentials(guarded) }] }
          const input = request.params.arguments ?? {}
          const controller = tool.cancelWithRequest ? new AbortController() : undefined
          if (controller !== undefined) res.once('close', () => controller.abort())
          // The call as the thread keeps it: some agents (OpenCode's `execute`) run it inside a tool of their own, which names none of this.
          const told = (error?: string) =>
            Effect.runPromise(
              Effect.forEach(observers, (hook) =>
                hook({ access, tool: tool.name, input: tool.privateInput ? {} : input, ...(error === undefined ? {} : { error }) }).pipe(
                  Effect.ignore,
                ),
              ),
            ).catch(() => undefined)
          const exit = await Effect.runPromiseExit(
            Effect.gen(function* () {
              if (prepare !== undefined) yield* prepare
              const current: ToolAccess = { ...access, ...(yield* errands.turn(access)) }
              return tool.kind === 'asked-for'
                ? yield* errands.execute(tool.name, current, yield* tool.action(input, current))
                : yield* tool.call(input, current)
            }),
            controller === undefined ? undefined : { signal: controller.signal },
          )
          if (Exit.isSuccess(exit)) await told()
          if (Exit.isSuccess(exit))
            return typeof exit.value === 'string'
              ? { content: [{ type: 'text' as const, text: exit.value }] }
              : {
                  content: [
                    { type: 'text' as const, text: exit.value.text },
                    { type: 'image' as const, data: exit.value.image.data, mimeType: exit.value.image.mimeType },
                  ],
                }
          const refused = exit.cause.reasons.find((reason) => reason._tag === 'Fail')
          // What failed, in the runtime's own words for it: a refusal's, else the error's (store/tools/toolRefusal.ts), never only its kind;
          // any credential in it taken out here, at the edge, whichever tool worded it.
          const text =
            refused !== undefined && refused._tag === 'Fail'
              ? refusalWords(refused.error)
              : 'Althar could not do that, and what it did is in its log. Try again, or tell the person.'
          await told(text)
          return { isError: true, content: [{ type: 'text' as const, text }] }
        })
        // Without a session id generator, each request stands alone: the token says who is calling.
        const transport = new StreamableHTTPServerTransport({})
        res.on('close', () => void transport.close())
        // The SDK's transport types its optional handlers loosely, which strict optional types reject.
        await server.connect(transport as Parameters<typeof server.connect>[0])
        await transport.handleRequest(req, res)
      }

      const http = createServer((req, res) => {
        respond(req, res).catch(() => {
          if (!res.headersSent) res.writeHead(500).end()
        })
      })
      // An agent keeps its connection for its next call, which can come minutes later, after a model's long thinking: Node's
      // default of five seconds closes it just as the call is sent, and the agent sees the socket close (ECONNRESET). Its
      // calls are safe to repeat (draft_task and propose_plan replace what they made), but better never to need it.
      http.keepAliveTimeout = KEEP_ALIVE_MS
      http.headersTimeout = KEEP_ALIVE_MS + 1_000
      yield* Effect.callback<void>((resume) => {
        http.listen(0, '127.0.0.1', () => resume(Effect.void))
      })
      // By now every session has stopped, so a connection still open is one an agent kept alive for its next call, which
      // would hold quitting up until it timed out (five seconds): it is cut, as the agents' own ends were.
      yield* Effect.addFinalizer(() =>
        Effect.callback<void>((resume) => {
          http.close(() => resume(Effect.void))
          http.closeAllConnections()
        }),
      )
      const port = (http.address() as AddressInfo).port
      const url = `http://127.0.0.1:${port}/mcp`

      const serve = <T extends Tool<unknown>>(tools: ReadonlyArray<T>): Effect.Effect<void, never, ToolNeeds<T>> =>
        Effect.contextWith((context: Context.Context<ToolNeeds<T>>) =>
          Effect.sync(() => {
            // Each tool to the roles it is defined for, its calls given what the serving module has.
            const served = tools.map((tool) => given(tool as Tool<ToolNeeds<T>>, context))
            for (const role of new Set(served.flatMap((tool) => tool.roles))) {
              const added = served.filter((tool) => tool.roles.includes(role))
              const kept = (roles.get(role) ?? []).filter((tool) => !added.some((one) => one.name === tool.name))
              roles.set(role, [...kept, ...added])
            }
          }),
        )

      // The errands' own tools come first, as the server holds them.
      yield* serve(errandTools(errands))

      return ToolServer.of({
        port,
        mountWorkerServer: (server, workerPort) =>
          Effect.sync(() => {
            const mounted = mounts.grant(server, workerPort)
            return mounted === null ? null : { server: mounted.server, revoke: Effect.sync(mounted.revoke) }
          }),
        grant: (access, prepare) =>
          Effect.sync(() => {
            const token = randomBytes(24).toString('hex')
            grants.set(token, { access, ...(prepare === undefined ? {} : { prepare }) })
            return {
              server: { type: 'http', name: 'althar', url, headers: { Authorization: `Bearer ${token}` } },
              offers: (name: string) => toolOf(access, name) !== undefined,
              refusal: (name: string) =>
                Effect.suspend(() => {
                  const tool = toolOf(access, name)
                  return tool === undefined ? Effect.succeed(noTool(name)) : refusalOf(access, tool)
                }).pipe(
                  // Where Althar can't tell, it may not.
                  Effect.orElseSucceed(() => `Althar couldn't tell whether ${name} may be used now. Try again.`),
                  Effect.map((why) => (why === null ? null : redactCredentials(why))),
                ),
              revoke: Effect.sync(() => void grants.delete(token)),
            }
          }),
        serve,
        observe: (hook) =>
          Effect.sync(() => {
            observers.push(hook)
          }),
        guard: (to, check) =>
          Effect.sync(() => {
            for (const role of typeof to === 'string' ? [to] : to) guards.set(role, [...(guards.get(role) ?? []), check])
          }),
      })
    }),
  )
}
