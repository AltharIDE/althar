/*
 * The fake agent as a process, speaking ACP over stdio, for tests of the
 * process transport. Run it with Bun, which runs TypeScript directly. Its
 * script comes from the test that serves one (socketScript.ts), if any does.
 */
import { Readable, Writable } from 'node:stream'

import * as acp from '@agentclientprotocol/sdk'

import { fakeAgentApp } from './fakeAgent'
import { FAKE_SCRIPT, scriptAt } from './socketScript'

const served = process.env[FAKE_SCRIPT]

fakeAgentApp({ exit: () => process.exit(3), ...(served === undefined ? {} : await scriptAt(served)) }).connect(
  acp.ndJsonStream(Writable.toWeb(process.stdout), Readable.toWeb(process.stdin) as ReadableStream<Uint8Array>),
)
