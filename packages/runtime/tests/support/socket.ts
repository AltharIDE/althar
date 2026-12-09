import { randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, ApiError, clientProtocol, emitterPort, type MessageSender } from '@althar/contracts'
import { authenticateApiClient, openApiSocket } from '@althar/transport-node'
import { Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'

import { Behind, connection } from '../../src/api/api'
import { listenLocalApi } from '../../src/api/clients/apiSocket'
import { Folders } from '../../src/workspace/projects/folders'
import { Nudges } from '../../src/read/host/nudges'
import { Queries } from '../../src/read/queries/queries'
import { UsageData } from '../../src/read/usage/usageData'

/*
 * A socket's client of a test's runtime, as a window on another computer or
 * a phone is: it gives none of the person's word, and the calls it makes go
 * through the API's own rules, as a socket's do.
 */

/** A runtime with what the API serves its clients by, as `services` gives a host: its screens' reads among them. */
export const served = <E, R, O>(runtime: Layer.Layer<O, E, R>) =>
  Layer.mergeAll(Nudges.layer, UsageData.layer, Folders.layer, Behind.layer).pipe(
    Layer.provideMerge(Queries.layer),
    Layer.provideMerge(runtime),
  )

/** A client of the runtime around it, as `sender` connects, until the scope closes. */
const clientAs = (sender: MessageSender) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    yield* Effect.forkScoped(
      Layer.launch(
        connection(
          emitterPort(channel.port1, (data) => data),
          sender,
        ),
      ),
    )
    const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
    return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  })

/** A socket's client of the runtime around it, until the scope closes. */
export const socketClient = clientAs({ kind: 'socket' })

/** The person's own window, beside a socket's client: what gives their word. */
export const windowClient = clientAs({ kind: 'window' })

/**
 * A socket's client over the workspace's own private socket, until the scope closes: as a window over SSH, or an agent running
 * on the home as the person's OS user, reaches it, with the launch's secret.
 */
export const privateSocketClient = Effect.gen(function* () {
  const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
  const port = yield* openApiSocket(endpoint.address)
  yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
  const protocol = yield* Layer.build(clientProtocol(port))
  return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
})

export const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

/** What a call was refused with, by its reason, or undefined where it went. */
export const refusal = (called: Effect.Effect<unknown, unknown>) =>
  Effect.map(Effect.exit(called), (exit) => {
    if (exit._tag === 'Success') return undefined
    const error = exit.cause.reasons.find((reason) => reason._tag === 'Fail')?.error
    return error instanceof ApiError ? error.reason : String(error)
  })
