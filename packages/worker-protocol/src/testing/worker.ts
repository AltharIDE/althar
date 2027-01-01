import type { Duplex } from 'node:stream'

import { create, fromBinary, type MessageInitShape, toBinary } from '@bufbuild/protobuf'
import { Client, credentials } from '@grpc/grpc-js'

import { agentPreviewMethod } from '../agentRuns/agentPreviews.ts'
import { runAgentMethod } from '../agentRuns/agentRuns.ts'
import { agentToolsMethod } from '../agentRuns/agentTools.ts'
import {
  type AgentHomeFrame,
  AgentHomeFrameSchema,
  AgentPreviewRequestSchema,
  AgentPreviewResponseSchema,
  AgentToolsRequestSchema,
  AgentToolsResponseSchema,
  AgentWorkerFrameSchema,
} from '../index.ts'

/*
 * A worker's side of its agent stream, for a harness: it comes in over TLS with the certificate the workspace signed for its
 * key, as a worker does, and says what it is told to.
 */

/** The most of what an agent asks of the tools that one frame carries. */
const TOOLS_CHUNK = 2_048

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
/** What a harness's worker says. */
export type WorkerSays = Payload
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
    /** Carries one of the previews the workspace opened, by its tunnel, to what it is of. */
    previews: (tunnelId: string, reach: () => Duplex) => {
      const { path, requestSerialize, responseDeserialize } = agentPreviewMethod
      const carries = client.makeBidiStreamRequest(path, requestSerialize, responseDeserialize)
      const says = (payload: MessageInitShape<typeof AgentPreviewRequestSchema>['payload']) =>
        carries.write(
          Buffer.from(
            toBinary(
              AgentPreviewRequestSchema,
              create(AgentPreviewRequestSchema, { payload } as MessageInitShape<typeof AgentPreviewRequestSchema>),
            ),
          ),
        )
      says({ case: 'tunnelId', value: tunnelId })
      const served = reach()
      served.on('data', (data: Buffer) => says({ case: 'data', value: data }))
      served.on('end', () => carries.end())
      // Nothing answers there: the preview ends with nothing said.
      served.on('error', () => carries.cancel())
      carries.on('data', (bytes: Buffer) => served.write(fromBinary(AgentPreviewResponseSchema, bytes).data))
      carries.on('end', () => served.end())
      carries.on('error', () => served.destroy())
    },
    /** Carries what an agent of a run asks of the workspace's tools, over the connection it made there. */
    tools: (runId: string, asks: Duplex) => {
      const { path, requestSerialize, responseDeserialize } = agentToolsMethod
      const carries = client.makeBidiStreamRequest(path, requestSerialize, responseDeserialize)
      const says = (payload: MessageInitShape<typeof AgentToolsRequestSchema>['payload']) =>
        carries.write(
          Buffer.from(
            toBinary(
              AgentToolsRequestSchema,
              create(AgentToolsRequestSchema, { payload } as MessageInitShape<typeof AgentToolsRequestSchema>),
            ),
          ),
        )
      says({ case: 'runId', value: runId })
      asks.on('data', (data: Buffer) => {
        for (let at = 0; at < data.length; at += TOOLS_CHUNK) says({ case: 'data', value: data.subarray(at, at + TOOLS_CHUNK) })
      })
      asks.on('end', () => carries.end())
      asks.on('error', () => carries.cancel())
      carries.on('data', (bytes: Buffer) => asks.write(fromBinary(AgentToolsResponseSchema, bytes).data))
      carries.on('end', () => asks.end())
      carries.on('error', () => asks.destroy())
    },
    leave: () => {
      call.cancel()
      client.close()
    },
  }
}
