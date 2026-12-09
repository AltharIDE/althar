import type { ClientIdentity, MessageSender } from '@althar/contracts'
import { Context } from 'effect'

/** Authenticated ingress supplies this context; RPC payloads never do. Undefined only for in-process runtime work. */
export const CurrentClient = Context.Reference<ClientIdentity | undefined>('@althar/runtime/CurrentClient', {
  defaultValue: () => undefined,
})

/**
 * Whether the listener a client came in on lets the person's own clients make a call whose rules say `admin`. Each does
 * but the desktop's socket for the command line (`listenLocal`'s `admin`), which anything running as the person may
 * reach while Althar is open, agents too: pairing a device, the phone, the relay and adding a worker stay with the
 * person, in the window.
 */
export const AdminListener = Context.Reference<boolean>('@althar/runtime/AdminListener', { defaultValue: () => true })

/**
 * Whether a client is one of the person's own, which a call whose rules say `admin` takes only from: their window, or a
 * socket on the workspace's own computer; never a socket from another computer, as a phone paired over the network is.
 */
export const isAdmin = (identity: ClientIdentity, workspace: { readonly personId: string; readonly deviceId: string }): boolean =>
  identity.actorId === workspace.personId && (identity.role !== 'socket' || identity.deviceId === workspace.deviceId)

/** Who a client's messages and answers are from, as its identity says: a paired device, by its device, or its role. */
export const senderOf = (identity: ClientIdentity): MessageSender =>
  identity.role === 'paired_device' ? { kind: 'paired_device', deviceId: identity.deviceId } : { kind: identity.role }
