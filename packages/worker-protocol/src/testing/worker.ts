import { create, fromBinary, type MessageInitShape, toBinary } from '@bufbuild/protobuf'
import { Client, credentials } from '@grpc/grpc-js'

import { runAgentMethod } from '../agentRuns/agentRuns.ts'
import { type AgentHomeFrame, AgentHomeFrameSchema, AgentWorkerFrameSchema } from '../index.ts'

/*
 * A worker's side of its agent stream, for a harness: it comes in over TLS with the certificate the workspace signed for its
 * key, as a worker does, and says what it is told to.
 */

/** Where a worker reaches its workspace, and what it proves itself with, each PEM. */
export interface WorkerTarget {
  readonly port: number
  readonly authority: string
  readonly certificate: string
  readonly key: string
  /** The name the workspace's certificate carries. */
  readonly serverName: string
}

type Payload = MessageInitShape<typeof AgentWorkerFrameSchema>['payload']
/** What a harness's worker says in its hello. */
export type WorkerHello = Partial<Extract<Extract<NonNullable<Payload>, { case: 'hello' }>['value'], { $typeName?: never }>>
/** What its workspace says to it. */
export type HomeSaid = AgentHomeFrame['payload']

/** A worker connected, until it goes: `hears` is told each frame of its workspace's, and `ended` why the stream did. */
export const connectWorker = (target: WorkerTarget, hears: (said: HomeSaid) => void, ended: (why: string) => void) => {
  const pem = (text: string) => Buffer.from(text)
  const tls = credentials.createSsl(pem(target.authority), pem(target.key), pem(target.certificate))
  const client = new Client(`127.0.0.1:${target.port}`, tls, { 'grpc.ssl_target_name_override': target.serverName })
  const { path, requestSerialize, responseDeserialize } = runAgentMethod
  const call = client.makeBidiStreamRequest(path, requestSerialize, responseDeserialize)
  call.on('data', (bytes: Buffer) => hears(fromBinary(AgentHomeFrameSchema, bytes).payload))
  call.on('error', (error: Error & { readonly details?: string }) => ended(error.details ?? error.message))
  call.on('end', () => ended('ended'))
  return {
    say: (payload: Payload) => {
      if (call.writable)
        call.write(
          Buffer.from(
            toBinary(
              AgentWorkerFrameSchema,
              create(AgentWorkerFrameSchema, { payload } as MessageInitShape<typeof AgentWorkerFrameSchema>),
            ),
          ),
        )
    },
    leave: () => {
      call.cancel()
      client.close()
    },
  }
}
