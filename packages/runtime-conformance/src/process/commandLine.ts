import { existsSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout } from 'node:timers/promises'

import { Api, clientProtocol } from '@althar/contracts'
import type { Client } from '@althar/contracts/conformance'
import { openLocalConnection } from '@althar/transport-node'
import { Effect, Layer, type Scope } from 'effect'
import { RpcClient } from 'effect/rpc'

import { overheard } from './processRuntime'

/*
 * The command line, as the person's own is: a client of the profile's private socket (`@althar/transport-node`), where the
 * app says the person lets it in.
 */

const WITHIN = 20_000
const mode = (path: string) => (process.platform === 'win32' ? undefined : (statSync(path).mode & 0o777).toString(8))

/** Waits until the profile says where the socket is, or no more: what it says, but for the secret and the address, and who may read it. */
export const lineSaid = async (profile: string, on: boolean): Promise<unknown> => {
  const api = join(profile, 'api')
  const descriptor = join(api, 'endpoint.json')
  const from = Date.now()
  while (existsSync(descriptor) !== on) {
    if (Date.now() - from > WITHIN) throw new Error(`The command line's socket never ${on ? 'opened' : 'shut'}`)
    await setTimeout(10)
  }
  if (!on) return { on }
  const { address, secret, ...said } = JSON.parse(readFileSync(descriptor, 'utf8')) as Record<'address' | 'secret', string>
  return { on, said, secret: /^[0-9a-f]{64}$/.test(secret), modes: [api, descriptor, join(address, '..'), address].map(mode) }
}

/** A client of it, as the command line opens one; or why there is none. */
export const lineIn = (profile: string, heard: (message: unknown) => void): Effect.Effect<Client, unknown, Scope.Scope> =>
  Effect.gen(function* () {
    const { port } = yield* openLocalConnection(profile)
    const protocol = yield* Layer.build(clientProtocol(overheard(port, heard)))
    return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  })
