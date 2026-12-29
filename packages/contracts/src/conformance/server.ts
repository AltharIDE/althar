import type { Duration, Effect, Scope } from 'effect'
import type { RpcClient, RpcClientError } from 'effect/rpc'

import type { Api } from '../protocol/api'

/*
 * The server a case runs against, as its adapter gives it (shape plan, 1.4): a runtime in process, or another server of
 * the protocol, as Althar Cloud's sync service will be. A case speaks to it only through clients of the API; the adapter
 * does the little the wire can't, which a client never could: connect as someone, make a project as the server makes
 * one, cut or move a log's history, let time pass, and say when what the server started has settled.
 */

/** A client of the server's API, as a window, a phone or another server's client has it. */
export type Client = RpcClient.FromGroup<typeof Api, RpcClientError.RpcClientError>

/**
 * Who a client is: the person's first (`person`), as their window is; another of the person's devices (`device`), as
 * their phone is; or another person's (`actor`), with a socket's rights, who may watch.
 */
export type Who = 'person' | 'device' | 'actor'

export interface Server {
  /** A client of the server's, as `who` says, the person's by default: its connection closes as the scope does. */
  readonly connect: (who?: Who) => Effect.Effect<Client, unknown, Scope.Scope>
  /**
   * Over once what the server started has settled: what a command set going, what follows from it, and what the server
   * works out from it (a card), so what a read gives then is what nothing moves any more.
   */
  readonly settled: Effect.Effect<void, unknown>
  /** A project of the person's, made as the server makes one, with nothing in it yet: its id. */
  readonly project: Effect.Effect<string, unknown>
  /** Keeps only a log's last place, as a history trimmed would: a place before it is older than the log keeps. */
  readonly trim: (log: string) => Effect.Effect<void, unknown>
  /** A change on a project's log that lands past its next place, as one whose log moved elsewhere and back would. */
  readonly jump: (log: string) => Effect.Effect<void, unknown>
  /** The server's clock moves on by `duration`, and what it does as time passes is done: presence not said again goes. */
  readonly lapse: (duration: Duration.Input) => Effect.Effect<void, unknown>
  /**
   * An agent the server starts on a coordinator's thread (`StartSession`), and what it says each turn it is given: these
   * pieces, one after another, as one message. Together longer than the server saves of a message at once as it
   * streams, so it is saved more than once on the way; the first ends its first line, which is what a card shows of it.
   */
  readonly agent: { readonly id: string; readonly pieces: ReadonlyArray<string> }
  /**
   * When a card's rules turn next by the clock alone, which a card says (`turnsAt`) and no read gives a client. Where the
   * adapter can't say, a card is compared without it.
   */
  readonly turnsAt?: (taskId: string) => Effect.Effect<number | null, unknown>
}

/** One case of the protocol: what it says holds, and how it runs against a server, in a scope of its own. */
export interface Case {
  readonly name: string
  readonly run: (server: Server) => Effect.Effect<void, unknown, Scope.Scope>
}

/** A command's id, as a client makes one: new each time, so a case's commands are never taken for each other's. */
export const commandId = () =>
  `cmd_${Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, '0')).join('')}`
