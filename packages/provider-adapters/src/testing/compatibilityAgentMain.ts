/** The compatibility protocol peer over real process stdio, for runtime integration tests: at fault as its first argument says. */
import { Readable, Writable } from 'node:stream'
import * as acp from '@agentclientprotocol/sdk'
import { COMPATIBILITY_FAULTS, compatibilityPeer } from './compatibilityPeer'

compatibilityPeer(COMPATIBILITY_FAULTS.find((fault) => fault === process.argv[2]) ?? null).agent.app.connect(
  acp.ndJsonStream(Writable.toWeb(process.stdout), Readable.toWeb(process.stdin) as ReadableStream<Uint8Array>),
)
