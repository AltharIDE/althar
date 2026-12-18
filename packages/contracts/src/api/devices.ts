import { Schema } from 'effect'
import { RpcGroup } from 'effect/rpc'
import {
  ClientDeviceId,
  ClientListOptions,
  ClientName,
  ClientPage,
  ClientPublicKey,
  ConnectionInfo,
  RegisteredClient,
} from '../workspaces/identities'
import { PairingCodeMade, PairingInvitation, PairingStatus, PairingTokenHash, PhoneAccess } from '../workspaces/pairing'
import { RelayReach } from '../workspaces/relayReach'
import { call, ClientAuthority, command } from './rpc'

/**
 * Which clients may reach the workspace: pairing a device, the phone, reaching it from anywhere through Althar's relay, and
 * the devices and sockets registered. Includes the connection info a client reads about itself.
 */
export const DevicesApi = RpcGroup.make(
  call('GetConnectionInfo', {}, ConnectionInfo, { socket: true }),
  command('IssueDevicePairing', { tokenHash: PairingTokenHash }, PairingInvitation, { socket: true, admin: true }),
  // A call, not a command: a command's receipt would keep the code, a bearer, in the profile's database.
  call('CreatePairingCode', {}, PairingCodeMade, { socket: true, admin: true }),
  call('GetPairingStatus', { tokenHash: PairingTokenHash }, PairingStatus, { socket: true, admin: true }),
  call('GetPhoneAccess', {}, PhoneAccess, { socket: true, admin: true }),
  command('SetPhoneAccess', { on: Schema.Boolean }, PhoneAccess, { socket: true, admin: true }),
  call('GetRelayReach', {}, RelayReach, { socket: true, admin: true }),
  command('SetRelayReach', { on: Schema.Boolean }, RelayReach, { socket: true, admin: true }),
  // A new relay key, after another computer linked with a copy of this one's: the copy is shut out.
  command('NewRelayKey', {}, RelayReach, { socket: true, admin: true }),
  // A paired device back on the workspace's network says it couldn't reach it from away, where it had no relay to try.
  command('ReportUnreached', { at: Schema.Int }, Schema.Void, { socket: true }),
  command('RevokeConnectionDevice', { deviceId: ClientDeviceId }, Schema.Void, { socket: true, admin: true }),
  call('ListClientDevices', ClientListOptions.fields, ClientPage, { socket: true, admin: true }),
  command(
    'RegisterClientDevice',
    { name: ClientName, publicKey: ClientPublicKey, role: Schema.Literals(['paired_device', 'socket']) },
    RegisteredClient,
  ),
  command('RevokeClientDevice', { deviceId: ClientDeviceId }, Schema.Void),
).middleware(ClientAuthority)
