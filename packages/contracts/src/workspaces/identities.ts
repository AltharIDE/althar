import { Schema } from 'effect'

import { RelayNames } from './relayNames'

const identity = (prefix: string) => Schema.String.check(Schema.isPattern(new RegExp(`^${prefix}_[0-9a-f]{32}$`)))

/** A durable runtime workspace, independent of its current process, machine or URL. */
export const WorkspaceId = identity('home')
export const ClientDeviceId = identity('dev')
export const PersonId = identity('act')
export const OrganizationId = identity('org')
export const ProjectIdentity = identity('proj')

/** Ownership is independent of hosting, a signed-in device, and the account paying for compute. */
export const ProjectOwner = Schema.Union([
  Schema.Struct({ kind: Schema.Literal('person'), id: PersonId }),
  Schema.Struct({ kind: Schema.Literal('organization'), id: OrganizationId }),
])
export type ProjectOwner = typeof ProjectOwner.Type

export const ClientRole = Schema.Literals(['window', 'paired_device', 'socket', 'internal'])
export type ClientRole = typeof ClientRole.Type

/** Established by authenticated ingress. None of these fields are accepted from an ordinary RPC payload. */
export const ClientIdentity = Schema.Struct({
  workspaceId: WorkspaceId,
  actorId: PersonId,
  deviceId: ClientDeviceId,
  role: ClientRole,
})
export type ClientIdentity = typeof ClientIdentity.Type

/** Ed25519 raw public key and signature, encoded as unpadded base64url. Private keys never reach a workspace. */
export const ClientPublicKey = Schema.String.check(Schema.isPattern(/^[A-Za-z0-9_-]{43}$/))
export const ClientSignature = Schema.String.check(Schema.isPattern(/^[A-Za-z0-9_-]{86}$/))
export const ClientName = Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(120))

export const RegisteredClient = Schema.Struct({
  deviceId: ClientDeviceId,
  name: ClientName,
  publicKey: ClientPublicKey,
  role: Schema.Literals(['paired_device', 'socket']),
  revision: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)),
  createdAt: Schema.String,
  revokedAt: Schema.NullOr(Schema.String),
})
export type RegisteredClient = typeof RegisteredClient.Type

export const ClientListOptions = Schema.Struct({
  after: Schema.optional(ClientDeviceId),
  limit: Schema.optional(Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 100 }))),
})
export type ClientListOptions = typeof ClientListOptions.Type
export const ClientPage = Schema.Struct({ clients: Schema.Array(RegisteredClient), next: Schema.NullOr(ClientDeviceId) })
export type ClientPage = typeof ClientPage.Type

/**
 * One of a workspace's logs of changes, by whose it is: a project's, by the project's id, which holds every change of the
 * project, its own too (made, renamed, inked, archived, brought back); or the workspace's own, by the workspace's, which holds
 * what is of no project. A newer workspace may keep logs of other kinds: a client keeps its place in one as in any other.
 */
export const FeedLog = Schema.String.check(Schema.isPattern(/^[a-z]+_[0-9a-f]{32}$/))
export type FeedLog = typeof FeedLog.Type

/** A change's checkpoint: which change it is, so a history restored or gone another way is told from the one a client saw. */
export const FeedCheckpoint = Schema.String.check(Schema.isPattern(/^[0-9a-f]{32}$/))

/**
 * A place in one of a workspace's logs, where a client watches it again from: it keeps one for each log it holds. It
 * belongs to the log's history as the client saw it: a place from another database must never silently skip changes.
 */
export const FeedPosition = Schema.Struct({
  log: FeedLog,
  /** How many of the log's changes are at or before it: 0 before its first. */
  sequence: Schema.Int.check(Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(Number.MAX_SAFE_INTEGER)),
  /** The change at this place, detecting restored or divergent history. Null only at sequence zero. */
  checkpoint: Schema.NullOr(FeedCheckpoint),
})
export type FeedPosition = typeof FeedPosition.Type

/**
 * Where each log a connection may see stands, in one workspace: the workspace's own and every project's not archived, a place
 * in each, and one archived since the read, so a client hears it go. A read a client watches from says them as it
 * read (`GetConnectionInfo`, `ListProjects`, `GetHome`, `GetThread`), so the watch misses nothing after it.
 */
export const FeedPositions = Schema.Struct({ workspaceId: WorkspaceId, logs: Schema.Array(FeedPosition) })
export type FeedPositions = typeof FeedPositions.Type

/** Sent before a client and a workspace agree on a version, so its id keeps the key `homeId` a client of another release reads. */
export const ClientChallenge = Schema.Struct({
  protocol: Schema.Literal(1),
  workspaceId: WorkspaceId,
  deviceId: ClientDeviceId,
  apiVersion: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)),
  nonce: Schema.String.check(Schema.isPattern(/^[A-Za-z0-9_-]{43}$/)),
  expiresAt: Schema.Int.check(Schema.isGreaterThanOrEqualTo(0)),
}).pipe(Schema.encodeKeys({ workspaceId: 'homeId' }))
export type ClientChallenge = typeof ClientChallenge.Type

/** Domain-separated, unambiguous signing input. The workspace, device, version, nonce and expiry are all authenticated. */
export const clientChallengeMessage = (challenge: ClientChallenge): string =>
  JSON.stringify([
    'althar.client.authentication',
    challenge.protocol,
    challenge.workspaceId,
    challenge.deviceId,
    challenge.apiVersion,
    challenge.nonce,
    challenge.expiresAt,
  ])

export const ConnectionInfo = Schema.Struct({
  identity: ClientIdentity,
  hostDeviceId: ClientDeviceId,
  apiVersion: Schema.Int,
  appVersion: Schema.String,
  /** Where each log the connection may see stands now. */
  positions: FeedPositions,
  /**
   * The calls this connection may make, where its role allows fewer than
   * all: a socket's, and from 19 Dec 2026 a paired window's, which makes every
   * one but its workspace's computer's own (`here`). Absent from workspaces
   * before 22 Nov 2026, which allowed a socket less: no making projects there, say.
   */
  calls: Schema.optional(Schema.Array(Schema.String)),
  /**
   * Every call this workspace has, whatever this connection may make of them: a
   * client of a newer release makes none it doesn't list (`workspaceHas`).
   * Absent from workspaces before 1 Dec 2026, which a client takes to have every
   * call it knows.
   */
  has: Schema.optional(Schema.Array(Schema.String)),
  /**
   * The workspace's names at Althar's relay, in the order to try them, while it
   * holds a relay pass: how a device it paired reaches it away from its
   * network. Absent from workspaces without one; older clients ignore it.
   */
  relays: Schema.optional(RelayNames),
  /**
   * How the workspace works out each kind of object it sends on the feed (sync, Phase 1), by kind, as a number it raises where
   * it changes what an object says rather than its shape: a client drops what it kept of a kind whose number moved, and
   * reads it again. Absent from workspaces before objects; older clients ignore it.
   */
  projections: Schema.optional(Schema.Record(Schema.String, Schema.Int)),
})
export type ConnectionInfo = typeof ConnectionInfo.Type
