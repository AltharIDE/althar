import { connect } from 'node:net'

import { ConnectorFailed } from '@althar/connectors'
import { Deferred, Effect, Layer, Schema } from 'effect'

import { ToolServer, type ToolAccess, type ToolRole } from '../../src/agents/tools/toolServer'
import { Errands } from '../../src/connections/errands/errands'
import { ToolRefused } from '../../src/kit/errors/toolErrors'
import { defineTool, type Tool } from '../../src/store/tools/toolDefinition'

/*
 * The runtime's own tool server with a few tools made up for the tests of it: what it answers over HTTP is kept for the Rust
 * to answer the same (tests/agents/tools/toolWire.test.ts), and the Rust's test server (apps/runtime/crates/tools,
 * examples/tool_server.rs) has the same tools, so real clients are held to hear one thing of both. The errands' own tools
 * come first in it, as they do in every runtime.
 */

const EVERY: ReadonlyArray<ToolRole> = ['coordinator', 'lead', 'reviewer']
/** A picture of one point, for a tool that answers with one. */
const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='

/** What the calls that wait have come to, which each test asks by the call's name. */
export interface Waits {
  /** Each call that waits, as it comes to: begun, let go and over, or stopped. */
  readonly log: Array<string>
  /** Lets the calls of a name go on to their end. */
  readonly go: (name: string) => Effect.Effect<void>
}

const madeTools = (log: Array<string>, letGo: (name: string) => Deferred.Deferred<void>): ReadonlyArray<Tool> => {
  const wait = (name: string) =>
    Effect.gen(function* () {
      log.push(`${name} began`)
      yield* Deferred.await(letGo(name))
      log.push(`${name} ended`)
      return `Waited for ${name}.`
    }).pipe(Effect.onInterrupt(() => Effect.sync(() => void log.push(`${name} stopped`))))
  const Named = Schema.Struct({ name: Schema.String })
  const named = { type: 'object', properties: { name: { type: 'string' } }, required: ['name'] }
  return [
    defineTool({
      name: 'say_back',
      roles: EVERY,
      description: 'Says the words back, “as they are”, so many times.',
      input: {
        type: 'object',
        properties: { words: { type: 'string', description: 'What to say.' }, times: { type: ['integer', 'null'], minimum: 1 } },
        required: ['words'],
      },
      decode: Schema.Struct({ words: Schema.String, times: Schema.optional(Schema.NullOr(Schema.Int)) }),
      call: ({ words, times }) => Effect.succeed(Array.from({ length: times ?? 1 }, () => words).join(' ')),
    }),
    defineTool({
      name: 'who_calls',
      roles: EVERY,
      description: 'Says who is calling.',
      input: { type: 'object', properties: {} },
      call: (_, access) =>
        Effect.succeed([access.role, access.threadId, access.taskId ?? 'no task', access.turnId ?? 'no turn'].join(', ')),
    }),
    defineTool({
      name: 'count_letters',
      roles: EVERY,
      description: 'Counts the letters of a text, however long.',
      input: { type: 'object', properties: { text: { type: 'string' } }, required: ['text'] },
      decode: Schema.Struct({ text: Schema.String }),
      call: ({ text }) => Effect.succeed(`${text.length} letters.`),
    }),
    defineTool({
      name: 'draw',
      roles: ['lead'],
      inReview: true,
      description: 'Draws a point.',
      input: { type: 'object', properties: {} },
      call: () => Effect.succeed({ text: 'A point.', image: { data: PICTURE, mimeType: 'image/png' } }),
    }),
    defineTool({
      name: 'go_wrong',
      roles: EVERY,
      description: 'Goes wrong, in the way asked.',
      input: { type: 'object', properties: { how: { type: 'string' } }, required: ['how'] },
      decode: Schema.Struct({ how: Schema.String }),
      call: ({ how }): Effect.Effect<string, unknown> => {
        switch (how) {
          case 'refused':
            return Effect.fail(new ToolRefused({ message: 'Not now: Bearer made-up-for-a-test is what it said.' }))
          case 'host':
            return Effect.fail(new ConnectorFailed({ product: 'github', reason: 'not_found', message: 'No such issue.', status: 404 }))
          case 'died':
            return Effect.die(new Error('The store is gone; password=made-up-for-a-test'))
          case 'nothing':
            return Effect.fail({})
          default:
            return Effect.fail(new Error(how))
        }
      },
    }),
    defineTool({
      name: 'wait_on',
      roles: EVERY,
      description: 'Waits until it is let go, whoever leaves.',
      input: named,
      decode: Named,
      call: ({ name }) => wait(name),
    }),
    defineTool({
      name: 'wait_with',
      roles: EVERY,
      privateInput: true,
      cancelWithRequest: true,
      description: 'Waits until it is let go, or its caller leaves.',
      input: named,
      decode: Named,
      call: ({ name }) => wait(name),
    }),
    defineTool({
      name: 'ask_for',
      roles: ['coordinator', 'lead'],
      description: 'Does something the person asked for.',
      input: { type: 'object', properties: { target: { type: 'string' } }, required: ['target'] },
      decode: Schema.Struct({ target: Schema.String }),
      action: ({ target }) => Effect.succeed({ target } as never),
    }),
    defineTool({
      name: 'finish_step',
      roles: 'lead',
      description: 'Finishes the step.',
      input: { type: 'object', properties: {} },
      call: () => Effect.succeed('Finished.'),
    }),
  ]
}

/** What the server is given and told in a test: its tools, their waits, and what it says of each call. */
export interface TestServer {
  readonly waits: Waits
  /** Each call it told of, as a thread keeps it. */
  readonly told: Array<unknown>
  /** A session's address and its header, until it is ended. */
  readonly grant: (
    access: ToolAccess,
  ) => Effect.Effect<{ readonly url: string; readonly authorization: string; readonly end: Effect.Effect<void> }>
  /** Every tool served, in order. */
  readonly tools: ReadonlyArray<Tool>
}

/** A session of a role in the test server: a lead has a helper at work, so finish_step isn't offered it. */
export const sessionOf = (role: ToolRole, threadId = 'thread'): ToolAccess => ({
  role,
  projectId: 'project',
  threadId,
  sessionId: 'session',
  taskId: role === 'coordinator' ? null : 'task',
})

/** The runtime's tool server, with the made-up tools, for as long as the scope it is made in. */
export const testServer = Effect.gen(function* () {
  const log: Array<string> = []
  const told: Array<unknown> = []
  const waiting = new Map<string, Deferred.Deferred<void>>()
  const letGo = (name: string) => {
    const made = waiting.get(name) ?? Deferred.makeUnsafe<void>()
    waiting.set(name, made)
    return made
  }
  const errands = Errands.of({
    // Its turn, but for a thread the store has nothing of.
    turn: (access: ToolAccess) =>
      access.threadId === 'lost'
        ? Effect.die(new Error('The store is gone; password=made-up-for-a-test'))
        : Effect.succeed({ turnId: 'turn', origin: 'person', byPerson: true, messages: ['said'], socketMessages: [] }),
    execute: (tool: string, access: ToolAccess, action: { readonly target: string }) =>
      action.target === 'nothing'
        ? Effect.fail(new ToolRefused({ message: 'Nobody asked for that.' }))
        : Effect.succeed(`Did ${tool} to ${action.target} in ${access.turnId}.`),
  } as never)
  const context = yield* Layer.build(ToolServer.layer.pipe(Layer.provide(Layer.succeed(Errands, errands))))
  const provided = <A>(work: Effect.Effect<A, never, ToolServer>) => Effect.provideContext(work, context)
  const tools: Array<Tool> = []
  const server = yield* provided(ToolServer)
  yield* server.serve(madeTools(log, letGo))
  let hearing = true
  yield* server.guard(EVERY, (tool) =>
    Effect.sync(() => {
      if (hearing && !tools.includes(tool)) tools.push(tool)
      return null
    }),
  )
  yield* server.guard('lead', (tool) =>
    Effect.succeed(
      tool.name === 'finish_step'
        ? 'Your helpers are still at work: "Sketcher". Their results come as new turns; wait for them, or stop them with stop_helper, then call finish_step.'
        : null,
    ),
  )
  const grant: TestServer['grant'] = (access) =>
    Effect.map(server.grant(access), ({ server: at, revoke }) => {
      if (at.type !== 'http') throw new Error('Althar’s tools are served over HTTP.')
      return { url: at.url, authorization: at.headers?.Authorization ?? '', end: revoke }
    })
  const lead = yield* grant(sessionOf('lead'))
  yield* Effect.promise(() =>
    fetch(lead.url, {
      method: 'POST',
      headers: { authorization: lead.authorization, 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list' }),
    }).then((answer) => answer.text()),
  )
  yield* lead.end
  hearing = false
  yield* server.observe((called) => Effect.sync(() => void told.push(called)))
  return { waits: { log, go: (name) => Effect.asVoid(Deferred.succeed(letGo(name), undefined)) }, told, grant, tools } satisfies TestServer
})

/**
 * What came back on a connection of its own: its status, each header but those of when and in how many pieces it was sent,
 * its body put together, and whether it was still open at the end.
 */
export interface Raw {
  readonly head: ReadonlyArray<string>
  readonly body: string
  readonly open?: true
}

/**
 * Sends bytes as they are, and reads the answer as it came. An answer that doesn't end is read for `patience`, then left.
 */
export const exchange = (port: number, sent: string | Uint8Array, patience = 400): Promise<Raw> =>
  new Promise((resolve, reject) => {
    const socket = connect(port, '127.0.0.1')
    let heard = Buffer.alloc(0)
    let timer: NodeJS.Timeout | undefined
    const over = (open: boolean) => {
      clearTimeout(timer)
      socket.destroy()
      const at = heard.indexOf('\r\n\r\n')
      const head = heard.subarray(0, Math.max(at, 0)).toString().split('\r\n')
      const { body } = bodyOf(head, heard.subarray(at + 4))
      const headers = head.slice(1).map((line) => line.replace(/^[^:]+/, (name) => name.toLowerCase()))
      const said = headers.filter((line) => !/^(?:date|content-length|transfer-encoding):/.test(line)).sort()
      resolve({ head: [head[0] ?? '', ...said], body: body.toString(), ...(open ? { open: true } : {}) })
    }
    socket.on('connect', () => socket.write(sent))
    socket.on('data', (data) => {
      heard = Buffer.concat([heard, data])
      const at = heard.indexOf('\r\n\r\n')
      if (at < 0) return
      const head = heard.subarray(0, at).toString().split('\r\n')
      // An answer to HEAD says what the body would have been, and has none.
      if (bodyOf(head, heard.subarray(at + 4)).whole || sent.toString().startsWith('HEAD ')) return over(false)
      timer ??= setTimeout(() => over(true), patience)
    })
    socket.on('close', () => over(false))
    socket.on('error', reject)
  })

/** A body as its head says it is written, whether all of it is there, and how many bytes it took. */
export const bodyOf = (
  head: ReadonlyArray<string>,
  from: Buffer,
): { readonly body: Buffer; readonly whole: boolean; readonly length: number } => {
  const said = (name: string) => head.find((line) => line.toLowerCase().startsWith(`${name}: `))?.slice(name.length + 2)
  if (/ (?:1\d\d|204|304) /.test(`${head[0]} `)) return { body: Buffer.alloc(0), whole: true, length: 0 }
  const length = said('content-length')
  if (length !== undefined) {
    const body = from.subarray(0, Number(length))
    return { body, whole: from.length >= Number(length), length: body.length }
  }
  if (said('transfer-encoding') !== 'chunked') return { body: from, whole: false, length: from.length }
  const chunks: Array<Buffer> = []
  for (let at = 0; ;) {
    const line = from.indexOf('\r\n', at)
    if (line < 0) return { body: Buffer.concat(chunks), whole: false, length: from.length }
    const size = Number.parseInt(from.subarray(at, line).toString(), 16)
    if (size === 0) return { body: Buffer.concat(chunks), whole: from.length >= line + 4, length: line + 4 }
    chunks.push(from.subarray(line + 2, line + 2 + size))
    at = line + 2 + size + 2
  }
}
