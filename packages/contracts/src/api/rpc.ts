import { Context, Schema } from 'effect'
import { Rpc, RpcMiddleware } from 'effect/rpc'
import { ApiError, CommandId } from './shared'

/*
 * What every area's group is made with: its calls, its commands and its streams, each with its rules, declared where
 * it is made: who besides the person's own window may make it, and how it is answered. The runtime's middleware
 * (`ClientAuthority`) holds every call to its rules, streams too, before its handler runs; no handler checks them again.
 */

/** ADR-048: a socket may make a call only where the call says so (`socket: true`). */
export const SocketAllowed = Context.Reference<boolean>('@althar/contracts/SocketAllowed', { defaultValue: () => false })

/**
 * Only the person's own clients may make it: their window, or a socket on the home's own computer; never a socket from
 * another computer, as a phone paired over the network or an agent's there is. Pairing devices and changing workers are.
 */
export const AdminOnly = Context.Reference<boolean>('@althar/contracts/AdminOnly', { defaultValue: () => false })

/**
 * Only a window on the computer the runtime runs on may make it: what is that computer's own, as an editor opened there,
 * a browser opened for a sign-in, its disk measured, or its Althar account. Never a client on another computer, the
 * person's window paired with a workspace included, which has its own computer for these.
 */
export const HereOnly = Context.Reference<boolean>('@althar/contracts/HereOnly', { defaultValue: () => false })

/** The lane a call runs in when its request says it's in the background (`LANE_HEADER`): behind, or as it comes. */
export const Lane = Context.Reference<'immediate' | 'background'>('@althar/contracts/Lane', { defaultValue: () => 'immediate' })

/** A command: it carries the client's id for it, so a retry gets the first one's receipt. */
export const IsCommand = Context.Reference<boolean>('@althar/contracts/IsCommand', { defaultValue: () => false })

/** Enforced by the runtime for each connection, including streaming calls. */
export class ClientAuthority extends RpcMiddleware.Service<ClientAuthority>()('@althar/contracts/ClientAuthority', { error: ApiError }) {}

/**
 * A call's rules. Unsaid, a socket may not make it, any of the person's clients may, their window paired with a
 * workspace on another computer too, and it is answered as it comes.
 */
export interface Rules {
  /** A socket may make it: a window on another computer, a phone's link through one, an agent's. */
  readonly socket?: true
  /** Only the person's own clients may make it (`AdminOnly`). */
  readonly admin?: true
  /** Only a window on the runtime's own computer may make it (`HereOnly`); never said with `socket`. */
  readonly here?: true
  /**
   * One of the store's large reads, which the window's feed reads again on almost every change and which hold the
   * runtime's thread while they run: put behind when its request says nobody waits on it. A read that waits on a process
   * or the network holds nothing meanwhile, so it stays answered as it comes.
   */
  readonly lane?: 'background'
}

/** An RPC with its rules: for what `call`, `command` and `stream` don't make, as a read with no payload. */
export const ruled = <Tag extends string, P extends Schema.Top, S extends Schema.Top, E extends Schema.Top>(
  rpc: Rpc.Rpc<Tag, P, S, E>,
  rules: Rules,
): Rpc.Rpc<Tag, P, S, E> =>
  rpc
    .annotate(SocketAllowed, rules.socket === true)
    .annotate(AdminOnly, rules.admin === true)
    .annotate(HereOnly, rules.here === true)
    .annotate(Lane, rules.lane ?? 'immediate')

export const call = <const Tag extends string, P extends Schema.Struct.Fields, S extends Schema.Top>(
  tag: Tag,
  payload: P,
  success: S,
  rules: Rules = {},
) => ruled(Rpc.make(tag, { payload, success, error: ApiError }), rules)

/** A command: what it says, and the client's id for it. */
export const command = <const Tag extends string, P extends Schema.Struct.Fields, S extends Schema.Top>(
  tag: Tag,
  payload: P,
  success: S,
  rules: Rules = {},
) => call(tag, { commandId: CommandId, ...payload }, success, rules).annotate(IsCommand, true)

/** A stream: what the client hears, piece by piece, until it ends or the client stops listening. */
export const stream = <const Tag extends string, P extends Schema.Struct.Fields, S extends Schema.Top>(
  tag: Tag,
  payload: P,
  success: S,
  rules: Rules = {},
) => ruled(Rpc.make(tag, { payload, success, error: ApiError, stream: true }), rules)

export const limit = Schema.optional(Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 500 })))
