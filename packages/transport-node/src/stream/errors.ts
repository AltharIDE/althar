import { Schema } from 'effect'

export const TransportReason = Schema.Literals([
  'InvalidConnection',
  'UnsafeEndpoint',
  'HostUnavailable',
  'HomeMismatch',
  'ApiVersionMismatch',
  'AuthenticationFailed',
  'ApprovalUnavailable',
  'ConnectionClosed',
  'SshUnavailable',
  'SshHostKeyRejected',
  'SshAuthenticationFailed',
  'WslNotInstalled',
  'WslWontStart',
  'WslDistroMissing',
])
export class TransportError extends Schema.TaggedError<TransportError>()('TransportError', {
  reason: TransportReason,
  message: Schema.String,
  /** Its own kind within the reason, where a client words it its own way: nothing listens on the profile (`not_listening`). */
  why: Schema.optional(Schema.String),
}) {}
export const transportError = (reason: typeof TransportReason.Type, message: string, why?: string) =>
  new TransportError({ reason, message, ...(why === undefined ? {} : { why }) })
