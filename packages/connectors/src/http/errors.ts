import { Effect, Schema } from 'effect'

/**
 * Why a call to a code host or tracker didn't do what was asked, classified
 * so the runtime can act on it: sign in again, wait, or tell the person.
 *
 * - `unauthorized`: the token is missing, expired or revoked; sign in again.
 * - `forbidden`: signed in, but this account may not do it.
 * - `not_found`: it isn't there, or this account can't see it.
 * - `rate_limited`: too many calls; `retryAt` says when to try again.
 * - `unreachable`: the network, or the service, didn't answer.
 * - `rejected`: the service refused the request as it stands, such as a
 *   pull request whose branch has nothing to merge.
 * - `invalid_response`: an answer Althar couldn't read.
 */
export class ConnectorFailed extends Schema.TaggedError<ConnectorFailed>()('ConnectorFailed', {
  product: Schema.String,
  reason: Schema.Literals(['unauthorized', 'forbidden', 'not_found', 'rate_limited', 'unreachable', 'rejected', 'invalid_response']),
  message: Schema.String,
  /** A bounded response exceeded this byte limit; retrying cannot help. */
  sizeLimit: Schema.optional(Schema.Number),
  /** The host rejected an upload above this many bytes; a smaller upload may succeed. */
  uploadLimit: Schema.optional(Schema.Number),
  /** The HTTP status, when there was one. */
  status: Schema.optional(Schema.Number),
  /** When a rate-limited call may be tried again. */
  retryAt: Schema.optional(Schema.String),
  /** The scope, or the token's permission, a `forbidden` call needs and the connection lacks, where the adapter knows it. */
  scope: Schema.optional(Schema.String),
  /**
   * Whether nothing was done: what was asked was never sent, as a question asked before it failed, or its service had refused
   * it already. Without it, an answer that was lost (`unreachable`, `invalid_response`) may be to a call that was done.
   */
  undone: Schema.optional(Schema.Boolean),
}) {}

/** What is asked before something is done, or once its service refused it: failing, nothing was done. */
export const nothingDone = <A, R>(asked: Effect.Effect<A, ConnectorFailed, R>): Effect.Effect<A, ConnectorFailed, R> =>
  Effect.mapError(asked, ({ product, reason, message, sizeLimit, uploadLimit, status, retryAt, scope }) => {
    const limits = { ...(sizeLimit === undefined ? {} : { sizeLimit }), ...(uploadLimit === undefined ? {} : { uploadLimit }) }
    const said = { ...(status === undefined ? {} : { status }), ...(retryAt === undefined ? {} : { retryAt }) }
    return new ConnectorFailed({ product, reason, message, ...limits, ...said, ...(scope === undefined ? {} : { scope }), undone: true })
  })

/**
 * What is read once something was done, for how it came out: failing, whatever its service says of the read, it was done all
 * the same, and only its answer is lost. A read turned down (a rate limit, a sign-in that ran out) is no refusal of it.
 */
export const onceDone = <A, R>(asked: Effect.Effect<A, ConnectorFailed, R>): Effect.Effect<A, ConnectorFailed, R> =>
  Effect.mapError(
    asked,
    ({ product, reason, message }) =>
      new ConnectorFailed({ product, reason: reason === 'invalid_response' ? reason : 'unreachable', message }),
  )

/**
 * A call Althar won't make of a host as it was asked (`HostCalls`), refused by Althar itself, before the host was asked
 * or whatever it answered: its words are Althar's, to pass on as they are, and the host said nothing of it.
 */
export class CallRefused extends Schema.TaggedError<CallRefused>()('CallRefused', {
  product: Schema.String,
  message: Schema.String,
}) {}

/** A sign-in that ended without a token: the person said no, or the code expired before they said anything. */
export class SignInEnded extends Schema.TaggedError<SignInEnded>()('SignInEnded', {
  product: Schema.String,
  reason: Schema.Literals(['denied', 'expired']),
}) {}
