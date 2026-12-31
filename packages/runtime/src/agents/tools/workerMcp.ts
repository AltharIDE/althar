import { randomBytes } from 'node:crypto'
import type { IncomingMessage, ServerResponse } from 'node:http'
import { win32 } from 'node:path'
import { Readable } from 'node:stream'
import type { ReadableStream as NodeReadableStream } from 'node:stream/web'
import { pipeline } from 'node:stream/promises'
import type { McpServer } from '@althar/provider-adapters'
import { isServerProgram, type WorkerLocalMcpCommand, type WorkerServerProgram } from '@althar/worker-protocol/agent-runs'

type HttpServer = Extract<McpServer, { type: 'http' }>
type StdioServer = Extract<McpServer, { type: 'stdio' }>

/**
 * The program a worker looks for to start a server's command: the command itself, a name on its PATH or an absolute path
 * (one of the person's computer's that isn't there is looked for by its name, and a package runner installed; the
 * worker's check, apps/host's `checkPrograms`), and a Windows computer's path by its name (`npx` for `C:\…\npx.cmd`). None
 * for a path within the repository (`./scripts/mcp.sh`), which the task's folder there has as here, nor for no command.
 */
export const programOf = (command: string): string | undefined => {
  if (/^[A-Za-z]:[\\/]/u.test(command)) return win32.basename(command).replace(/\.(?:cmd|exe|bat)$/iu, '') || undefined
  return command === '' || (command.includes('/') && !command.startsWith('/')) ? undefined : command
}

/** Why a server of the person's isn't given to an agent on a worker, and the program it starts where that is why. */
export type LeftOut =
  /** The worker's release is older than the person's servers running there. */
  | { readonly name: string; readonly why: 'update' }
  /** Its program isn't on the worker, and isn't one the worker installs (or couldn't). */
  | { readonly name: string; readonly why: 'missing'; readonly program: string }
  /** The worker hasn't looked for its program yet: it was asked for it just now. */
  | { readonly name: string; readonly why: 'checking'; readonly program: string }
  /** An address the workspace couldn't pass on to the worker. */
  | { readonly name: string; readonly why: 'unreachable' }
  /** A repository's own, started in the project's checkout on the workspace's computer, which the worker hasn't. */
  | { readonly name: string; readonly why: 'checkout' }

/**
 * A server of the person's that starts as a command, as an agent on a worker is given it: with its arguments and
 * environment, its secrets among them, which reach the worker only on the agent's own input, as on this computer; its
 * program where the worker's check found it. One its operator registered there by the same name runs as they set it up,
 * with none of these; one that starts in a folder of its own is left out. `programs` is what the worker's check said: null
 * where its release doesn't run the person's servers, and undefined where it doesn't look for their programs (set up by
 * hand: its programs are its operator's), which gives each as it is.
 */
export const workerStdioMcp = (
  server: StdioServer,
  registered: ReadonlyArray<WorkerLocalMcpCommand> = [],
  programs?: ReadonlyArray<WorkerServerProgram> | null,
): { readonly server: StdioServer } | { readonly left: LeftOut } => {
  const command = registered.find(({ name }) => name === server.name)
  if (command !== undefined) return { server: { type: 'stdio', name: server.name, command: command.executable, args: [], env: {} } }
  if (server.cwd !== undefined) return { left: { name: server.name, why: 'checkout' } }
  if (programs === null) return { left: { name: server.name, why: 'update' } }
  const program = programOf(server.command)
  if (program === undefined || programs === undefined) return { server }
  const found = programs.find(({ name }) => name === program)
  // One it can't be asked for (a name with a space, say) is no more there than one it lacks.
  if (found === undefined) return { left: { name: server.name, why: isServerProgram(program) ? 'checking' : 'missing', program } }
  if (found.path === undefined) return { left: { name: server.name, why: 'missing', program } }
  return { server: { ...server, command: found.path } }
}
const MAX_BODY = 1024 * 1024
const MAX_ACTIVE = 4
export const WORKER_MCP_PATH = '/mounted-mcp'
const REQUEST_HEADERS = ['accept', 'content-type', 'mcp-protocol-version', 'mcp-session-id', 'last-event-id'] as const
const RESPONSE_HEADERS = ['content-type', 'mcp-protocol-version', 'mcp-session-id', 'cache-control'] as const

interface Mount {
  readonly upstream: string
  readonly headers: Headers
  readonly scope: AbortController
  active: number
}

const bodyOf = async (request: IncomingMessage) => {
  let size = 0
  const chunks: Buffer[] = []
  for await (const data of request as AsyncIterable<Buffer>) {
    size += data.length
    if (size > MAX_BODY) return null
    chunks.push(data)
  }
  return Uint8Array.from(Buffer.concat(chunks, size))
}

/** The worker sees a session capability, and the selected MCP server's credential stays on the workspace. */
export const workerMcpMounts = () => {
  const mounts = new Map<string, Mount>()
  return {
    grant(server: HttpServer, port: number): { readonly server: HttpServer; readonly revoke: () => void } | null {
      const url = URL.parse(server.url)
      if (
        url === null ||
        !['http:', 'https:'].includes(url.protocol) ||
        url.username ||
        url.password ||
        !Number.isInteger(port) ||
        port < 1 ||
        port > 65_535
      )
        return null
      let headers: Headers
      try {
        headers = new Headers(server.headers)
      } catch {
        return null
      }
      const token = randomBytes(24).toString('hex')
      const mount = { upstream: url.href, headers, scope: new AbortController(), active: 0 }
      mounts.set(token, mount)
      return {
        server: {
          type: 'http',
          name: server.name,
          url: `http://127.0.0.1:${port}${WORKER_MCP_PATH}`,
          headers: { Authorization: `Bearer ${token}` },
        },
        revoke: () => {
          mounts.delete(token)
          mount.scope.abort()
        },
      }
    },
    async serve(token: string | undefined, request: IncomingMessage, response: ServerResponse) {
      const mount = token === undefined ? undefined : mounts.get(token)
      if (mount === undefined) {
        response.writeHead(401).end()
        return
      }
      const method = request.method
      if (method !== 'GET' && method !== 'POST' && method !== 'DELETE') {
        response.writeHead(405).end()
        return
      }
      if (mount.active >= MAX_ACTIVE) {
        response.writeHead(429).end()
        return
      }
      mount.active++
      const connection = new AbortController()
      const close = () => connection.abort()
      response.once('close', close)
      const signal = AbortSignal.any([connection.signal, mount.scope.signal, AbortSignal.timeout(10 * 60_000)])
      try {
        const headers = new Headers(mount.headers)
        for (const name of REQUEST_HEADERS) {
          const value = request.headers[name]
          if (typeof value === 'string' && !headers.has(name)) headers.set(name, value)
        }
        const body = method === 'POST' ? await bodyOf(request) : undefined
        if (body === null) {
          response.writeHead(413).end()
          return
        }
        const result = await fetch(mount.upstream, { method, headers, signal, redirect: 'error', ...(body === undefined ? {} : { body }) })
        for (const name of RESPONSE_HEADERS) {
          const value = result.headers.get(name)
          if (value !== null) response.setHeader(name, value)
        }
        response.writeHead(result.status)
        if (result.body === null) response.end()
        else await pipeline(Readable.fromWeb(result.body as NodeReadableStream<Uint8Array>), response, { signal })
      } catch {
        if (!response.headersSent && !response.destroyed) response.writeHead(502).end()
        else response.destroy()
      } finally {
        mount.active--
        response.removeListener('close', close)
      }
    },
  }
}
