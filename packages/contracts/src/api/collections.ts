import { Schema } from 'effect'
import { RpcGroup } from 'effect/rpc'
import { FeedLog, FeedPositions } from '../workspaces/identities'
import { CollectionKey, CollectionPlace } from '../sync/collections'
import { FeedObjects } from '../sync/objects'
import { OpenLiterals, OpenUnion } from '../versions/open'
import { call, ClientAuthority } from './rpc'
import { Cursor } from './shared'

/*
 * Collections read in one call (docs/plans/sync.md, "Collections: lists that know what they hold", 2.2): a client
 * gathers the loads its screens ask for within a moment and names them together, each with the part it needs, and the
 * workspace reads them all at one place in its order, on its readers. Each member is the object the feed would send for it
 * (`FeedObject`), made the same way, so a client keeps one store whichever brought it.
 */

/** The most collections one call reads. */
export const COLLECTIONS_AT_ONCE = 32
/**
 * The most members of a paged collection (a thread's items, a project's settled cards) a call reads, and how many it
 * reads where a client doesn't say. A project's open cards and the projects are read whole, whatever the ask's limit:
 * a board and the projects list show all of theirs, and hold no more than a person keeps open.
 */
export const COLLECTION_PAGE = { most: 200, unsaid: 50 } as const

const Limit = Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: COLLECTION_PAGE.most }))
/** Where a collection was current to, and the version it held it at: what moved since is what it lacks. */
export const CollectionSince = Schema.Struct({ cursor: Cursor, version: Schema.NullOr(Schema.Int) })

/**
 * One collection, and the part of it wanted: its newest members; those older than one it holds (`before`), newest
 * first, a page older than the oldest held; or what moved in it since a place in the workspace's order it was current to
 * (`since`), for one held whole or from a place, each member moved as it is now, gone or moved elsewhere too. One ask is
 * one of the three, never two.
 */
export const CollectionAsk = Schema.Union([
  Schema.Struct({
    key: CollectionKey,
    limit: Schema.optional(Limit),
    before: Schema.optional(Schema.Never),
    since: Schema.optional(Schema.Never),
  }),
  Schema.Struct({ key: CollectionKey, limit: Schema.optional(Limit), before: CollectionPlace, since: Schema.optional(Schema.Never) }),
  Schema.Struct({ key: CollectionKey, limit: Schema.optional(Limit), since: CollectionSince, before: Schema.optional(Schema.Never) }),
])
export type CollectionAsk = typeof CollectionAsk.Type

/**
 * Why a collection asked for what moved since a place was read again from its newest instead: more moved than one read
 * says at once (`far`); its version moved, so what was held is of another conversation (`version`); the workspace keeps no
 * record of what moved that far back (`unfilled`); the place is past where the workspace stands, from another history
 * (`ahead`); or this kind is read whole rather than caught up (`whole`).
 */
export const RESTARTS = ['far', 'version', 'unfilled', 'ahead', 'whole'] as const

/** A part of a collection, from a place to the newest, or the members it read older than the one asked. */
export const CollectionRange = Schema.Struct({
  _tag: Schema.Literal('Range'),
  /** The members read, as the feed would send each, in no order to rely on: a client places each by `collectionsOf`. */
  members: FeedObjects,
  /**
   * Where the part read begins: every member from here on is among those read, up to the newest, or up to the one asked
   * for older than (`before`). Null where it reaches the start, so what is read and held of it is all of it.
   */
  from: Schema.NullOr(CollectionPlace),
  /** Its version, for a collection its record rewrites (a thread's conversation): a part held at another is let go. */
  version: Schema.NullOr(Schema.Int),
  /** The log whose changes move it, for a collection of one: a client lets it go where that log needs a fresh read. */
  log: Schema.NullOr(FeedLog),
  /** Read from its newest in place of what moved since, where that was asked: why. */
  restarted: Schema.optional(OpenLiterals(RESTARTS, 'unknown')),
})
export type CollectionRange = typeof CollectionRange.Type

/** What moved in a collection since the place asked, each member as it is now: one gone or moved elsewhere leaves it. */
export const CollectionChanges = Schema.Struct({
  _tag: Schema.Literal('Changes'),
  members: FeedObjects,
  version: Schema.NullOr(Schema.Int),
  log: Schema.NullOr(FeedLog),
})
export type CollectionChanges = typeof CollectionChanges.Type

/**
 * A collection the workspace has no parent of: a thread or a project it doesn't have, or doesn't let this client see. A
 * client shows it as not read, never as empty, and asks for it again only once it is held again or a change touches it.
 */
export const CollectionNotFound = Schema.Struct({ _tag: Schema.Literal('NotFound') })
export type CollectionNotFound = typeof CollectionNotFound.Type

/**
 * A collection as read: a part of it, what moved in it, or none to read. A newer workspace's other answer reads as
 * `Unknown`: read it again.
 */
export const CollectionRead = OpenUnion('_tag', [CollectionRange, CollectionChanges, CollectionNotFound], 'Unknown')
export type CollectionRead = typeof CollectionRead.Type

/** Every collection asked, in the order asked, read at one place in the workspace's order. */
export const CollectionsRead = Schema.Struct({
  /** Where the workspace's one order stood as they were read: each member is as new as it, and holds every change up to it. */
  cursor: Cursor,
  /** Where each log stood: what a client watches from where it has no place yet (`WatchFrom`). */
  positions: FeedPositions,
  collections: Schema.Array(CollectionRead),
})
export type CollectionsRead = typeof CollectionsRead.Type

/** Several collections in one call: the loads a client gathered, read together on the workspace's readers. */
export const CollectionsApi = RpcGroup.make(
  call(
    'GetCollections',
    { collections: Schema.Array(CollectionAsk).check(Schema.isMinLength(1), Schema.isMaxLength(COLLECTIONS_AT_ONCE)) },
    CollectionsRead,
    { socket: true, lane: 'background' },
  ),
).middleware(ClientAuthority)
