/**
 * A standalone workspace on a profile of its own, as on another computer: its own store, its own key, and its own agents'
 * settings, none of this desktop's. Served on its private API alone, which the SSH fixture (workspaceHost.ts) bridges a
 * window to. It says it's ready with a line of JSON, and stops on a signal.
 */
import { join } from 'node:path'

import { Agents } from '@althar/runtime'
import { Effect, Layer, Logger } from 'effect'

import { initializeWorkspace, serveWorkspace } from '../../host/src/workspace/workspace'
import { parseOptions } from '../../host/src/config/options'

const root = process.argv[2] ?? ''
const profile = join(root, 'profile')
const dependencies = {
  agents: Layer.succeed(Agents, Agents.from([])),
  // The workspace's own agents' settings: an account of its own, never this computer's.
  agentConfigs: { homeDir: join(root, 'agent-home'), folder: join(root, 'agent-sync'), env: {} },
}
const options = parseOptions(
  ['init', '--profile', profile, '--key-file', join(root, 'master-key'), '--project', join(root, 'remote-project')],
  {},
  root,
)
const stop = new AbortController()
process.once('SIGTERM', () => stop.abort())
process.once('SIGINT', () => stop.abort())

await Effect.runPromise(
  Effect.gen(function* () {
    yield* initializeWorkspace(options, dependencies)
    yield* serveWorkspace(
      options,
      (ready) => Effect.sync(() => void process.stdout.write(`${JSON.stringify({ workspaceId: ready.workspaceId, profile })}\n`)),
      dependencies,
    )
  }).pipe(Effect.provide(Logger.layer([]))),
  { signal: stop.signal },
).catch((error: unknown) => {
  if (!stop.signal.aborted) {
    console.error(error)
    process.exitCode = 1
  }
})
