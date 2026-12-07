import type { ClientIdentity, MessageSender } from '@althar/contracts'
import { Context } from 'effect'

/** Authenticated ingress supplies this context; RPC payloads never do. Undefined only for in-process runtime work. */
export const CurrentClient = Context.Reference<ClientIdentity | undefined>('@althar/runtime/CurrentClient', {
  defaultValue: () => undefined,
})

/**
 * Whether a client is one of the person's own, which a call whose rules say `admin` takes only from: their window, or a
 * socket on the home's own computer; never a socket from another computer, as a phone paired over the network is.
 */
export const isAdmin = (identity: ClientIdentity, home: { readonly personId: string; readonly deviceId: string }): boolean =>
  identity.actorId === home.personId && (identity.role !== 'socket' || identity.deviceId === home.deviceId)

/** Who a client's messages and answers are from, as its identity says: a paired device, by its device, or its role. */
export const senderOf = (identity: ClientIdentity): MessageSender =>
  identity.role === 'paired_device' ? { kind: 'paired_device', deviceId: identity.deviceId } : { kind: identity.role }
