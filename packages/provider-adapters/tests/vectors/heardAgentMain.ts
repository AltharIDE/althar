/*
 * The fake agent as a process, with the options a case of `heardCases.ts` gives it as JSON, its first argument: for the
 * TypeScript client and the Rust one to be told the same by the same agent. Run it with Bun.
 */
import { Readable, Writable } from 'node:stream'

import * as acp from '@agentclientprotocol/sdk'

import { fakeAgentApp } from '../../src/testing/fakeAgent'
import type { AgentCase } from './heardCases'

const { connection, ...options } = JSON.parse(process.argv[2] ?? '{}') as AgentCase

fakeAgentApp({
  exit: () => process.exit(3),
  ...options,
  ...(connection === undefined ? {} : { connection: () => connection }),
}).connect(acp.ndJsonStream(Writable.toWeb(process.stdout), Readable.toWeb(process.stdin) as ReadableStream<Uint8Array>))
