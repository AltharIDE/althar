import { API_CALLS, API_VERSION, pairedCallsOf, socketCallsOf, type ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'

import { CloudAccount } from '../connections/cloudAccount'
import { DevicePairings } from './clients/devicePairings'
import { RelayReaches } from './clients/relayReach'
import { RuntimeConfig } from '../store/instance/config'
import { Instance } from '../store/instance/instance'
import { ClientIdentities } from './clients/identities'
import { Queries } from '../read/queries/queries'
import { wirePositions } from '../read/queries/feed'
import { PROJECTIONS } from '../read/queries/objects'
import { AdminListener, isAdmin } from '../store/instance/clientContext'
import type { ApiKit } from './kit'

/**
 * Which clients may reach the workspace: pairing a device, the phone, reaching it from anywhere through Althar's relay, and
 * the devices and sockets registered. Includes the connection info a client reads about itself.
 */
export const devicesHandlers = ({ identity, api }: ApiKit) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const identities = yield* ClientIdentities
    const pairings = yield* DevicePairings
    const reaches = yield* RelayReaches
    const cloud = yield* CloudAccount
    /*
     * The relay is the person's Althar account's, behind its feature flag: off, it reads as one that can't be switched
     * from a window, and a switch is refused before anything of it is kept, the flag asked again as its turn comes.
     */
    const queries = yield* Queries
    const config = yield* RuntimeConfig
    const listener = yield* AdminListener
    return {
      GetConnectionInfo: () =>
        api(
          Effect.gen(function* () {
            // Where each log the connection may see stands now: what it watches from, after its first reads.
            const { places } = yield* queries.positionsAt(yield* queries.cursor)
            // Where the workspace can be reached away from its network, so a device paired before its relay was on learns it.
            const relays = yield* pairings.relays()
            return {
              identity,
              hostDeviceId: instance.deviceId,
              apiVersion: API_VERSION,
              appVersion: config.appVersion,
              positions: wirePositions(instance.workspaceId, places),
              // A socket's calls, and the person's paired window's: every one but its workspace's computer's own (`here`). By name,
              // as `has` is.
              ...(identity.role === 'socket'
                ? { calls: socketCallsOf(listener && isAdmin(identity, instance)).toSorted() }
                : identity.role === 'paired_device'
                  ? { calls: pairedCallsOf(listener && isAdmin(identity, instance)).toSorted() }
                  : {}),
              // What this workspace has, so a client of a newer release makes none of what it doesn't: by name, whichever
              // runtime answers.
              has: API_CALLS.toSorted(),
              ...(relays.length === 0 ? {} : { relays: [...relays] }),
              // How each kind of object the feed sends is worked out: a client drops a kind whose number moved.
              projections: { ...PROJECTIONS },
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
      SetRelayReach: ({ on }) => reaches.set(on, cloud.on),
      NewRelayKey: () => reaches.newKey(cloud.on),
      ReportUnreached: ({ at }) => reaches.missed(identity.deviceId, at),
      RevokeConnectionDevice: ({ deviceId }) => pairings.revokeConnection(deviceId),
      ListClientDevices: (options) => identities.list(options),
      RegisterClientDevice: ({ name, publicKey, role }) => identities.register({ name, publicKey, role }),
      RevokeClientDevice: ({ deviceId }) => identities.revoke(deviceId),
    } satisfies Partial<ApiHandlers>
  })
