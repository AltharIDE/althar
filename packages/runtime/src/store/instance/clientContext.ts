import { AdminOnly, type ApiError, codedError, HereOnly, SocketAllowed, type ClientIdentity, type MessageSender } from '@althar/contracts'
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
 * Whether a client is one of the person's own, which a call whose rules say `admin` takes only from: their window, here
 * or paired with the workspace from another computer, or a socket on the workspace's own computer; never a socket from
 * another computer, as a phone paired over the network is.
 */
export const isAdmin = (identity: ClientIdentity, workspace: { readonly personId: string; readonly deviceId: string }): boolean =>
  identity.actorId === workspace.personId && (identity.role !== 'socket' || identity.deviceId === workspace.deviceId)

/**
 * Which of a call's rules (`packages/contracts/src/api/rpc.ts`) refuses a client it: one a socket may not make
 * (`socket`); one that is the runtime's computer's own, to a client on another computer, the person's paired window
 * included (`here`); and one only the person's own clients may make, to one that isn't, or came in on a listener that
 * takes none (`admin`). None where the client may make it. The runtime's middleware (`ClientAuthority`) holds every call
 * to it, and nothing else does.
 */
export const refusedBy = (
  rules: Context.Context<never>,
  identity: ClientIdentity,
  workspace: { readonly personId: string; readonly deviceId: string },
  listener: boolean,
): 'socket' | 'here' | 'admin' | undefined => {
  if (identity.role === 'socket' && !Context.get(rules, SocketAllowed)) return 'socket'
  if (Context.get(rules, HereOnly) && identity.role !== 'window' && identity.role !== 'internal') return 'here'
  if (Context.get(rules, AdminOnly) && !(listener && isAdmin(identity, workspace))) return 'admin'
  return undefined
}

/**
 * Who one call a phone approved is from (ADR-119): that phone, its approver and its challenge. Given by the API's
 * middleware to that call alone; a handler reads it where it keeps who sent a call (`callSender` in the API's kit).
 */
export const ApprovedBy = Context.Reference<MessageSender | undefined>('@althar/runtime/ApprovedBy', { defaultValue: () => undefined })

/** Who a client's messages and answers are from, as its identity says: a paired device, by its device, or its role. */
export const senderOf = (identity: ClientIdentity): MessageSender =>
  identity.role === 'paired_device' ? { kind: 'paired_device', deviceId: identity.deviceId } : { kind: identity.role }

/**
 * The error a call's rule refuses a client it with (`refusedBy`): what the runtime's middleware answers, and the Rust
 * runtime's protocol too (`apps/runtime/crates/protocol/tests/vectors/callAuthority.json` holds the two to it).
 */
export const refusalOf = (refused: 'socket' | 'here' | 'admin', tag: string): ApiError =>
  refused === 'socket'
    ? codedError({ _tag: 'PersonRequired', why: 'socket' })
    : refused === 'here'
      ? // This computer's own, asked from another: as a window there refuses it before it goes (`refusedHere`).
        codedError({ _tag: 'WorkspaceKeeps', call: tag }, { detail: tag })
      : codedError({ _tag: 'Forbidden', why: 'admin' })
