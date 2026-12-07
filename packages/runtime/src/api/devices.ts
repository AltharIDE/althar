import { API_CALLS, API_VERSION, type ApiError, codedError, socketCallsOf, type ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { CloudAccount } from '../connections/cloudAccount'
import { DevicePairings } from './clients/devicePairings'
import { RelayReaches } from './clients/relayReach'
import { RuntimeConfig } from '../store/instance/config'
import { Instance } from '../store/instance/instance'
import { ClientIdentities } from './clients/identities'
import { isAdmin } from '../store/instance/clientContext'
import type { ApiKit } from './kit'

/**
 * Which clients may reach the home: pairing a device, the phone, reaching it from anywhere through Althar's relay, and
 * the devices and sockets registered. Includes the connection info a client reads about itself.
 */
export const devicesHandlers = ({ identity, api }: ApiKit) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const identities = yield* ClientIdentities
    const pairings = yield* DevicePairings
    const reaches = yield* RelayReaches
    const cloud = yield* CloudAccount
    /**
     * The relay is the person's Althar account's, behind its feature flag: off, it reads as one that can't be switched
     * from a window, and a switch is refused before anything of it is kept.
     */
    const whileAccounts = <A>(effect: Effect.Effect<A, ApiError>) =>
      Effect.flatMap(cloud.on, (on) => (on ? effect : Effect.fail(codedError({ _tag: 'Forbidden', why: 'network' }))))
    const sql = yield* SqlClient.SqlClient
    const config = yield* RuntimeConfig
    return {
      GetConnectionInfo: () =>
        api(
          Effect.gen(function* () {
            const [last] = yield* sql<{
              cursor: number
              checkpoint: string
            }>`SELECT cursor, checkpoint FROM change_log ORDER BY cursor DESC LIMIT 1`
            // Where the home can be reached away from its network, so a device paired before its relay was on learns it.
            const relays = yield* pairings.relays()
            return {
              identity,
              hostDeviceId: instance.deviceId,
              apiVersion: API_VERSION,
              appVersion: config.appVersion,
              position: { homeId: instance.homeId, cursor: last?.cursor ?? 0, checkpoint: last?.checkpoint ?? null },
              ...(identity.role === 'socket' ? { calls: [...socketCallsOf(isAdmin(identity, instance))] } : {}),
              // What this home has, so a client of a newer release makes none of what it doesn't.
              has: [...API_CALLS],
              ...(relays.length === 0 ? {} : { relays: [...relays] }),
            }
          }),
        ),
      IssueDevicePairing: ({ tokenHash }) => pairings.issue(tokenHash),
      CreatePairingCode: () => pairings.create(),
      GetPairingStatus: ({ tokenHash }) => pairings.status(tokenHash),
      GetPhoneAccess: () => pairings.access(),
      SetPhoneAccess: ({ on }) => pairings.setAccess(on),
      GetRelayReach: () =>
        Effect.flatMap(cloud.on, (on) => (on ? reaches.read() : Effect.succeed({ switchable: false, on: false, state: 'off' as const }))),
      SetRelayReach: ({ on }) => whileAccounts(reaches.set(on)),
      NewRelayKey: () => whileAccounts(reaches.newKey()),
      ReportUnreached: ({ at }) => reaches.missed(identity.deviceId, at),
      RevokeConnectionDevice: ({ deviceId }) => pairings.revokeConnection(deviceId),
      ListClientDevices: (options) => identities.list(options),
      RegisterClientDevice: ({ name, publicKey, role }) => identities.register({ name, publicKey, role }),
      RevokeClientDevice: ({ deviceId }) => identities.revoke(deviceId),
    } satisfies Partial<ApiHandlers>
  })
