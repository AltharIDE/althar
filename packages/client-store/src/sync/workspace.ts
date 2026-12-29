import type { CollectionAsk, CollectionsRead, ConnectionInfo, FeedPositions, HeardEvent, ObjectsWanted } from '@althar/contracts'
import { Effect, type Stream } from 'effect'

import type { Projections } from '../store/store'

/*
 * What the store needs of a workspace: collections read (`GetCollections`), the feed from where it stands (`WatchFrom`),
 * and the numbers it works each kind of object out by (`GetConnectionInfo`). A client gives it its own connection's
 * calls (`workspaceOf`); a test, a workspace of its own (testing/fakeWorkspace.ts) or the runtime's.
 */
export interface Workspace {
  readonly getCollections: (asks: ReadonlyArray<CollectionAsk>) => Effect.Effect<CollectionsRead, unknown>
  readonly watchFrom: (positions: FeedPositions, objects: ObjectsWanted) => Stream.Stream<HeardEvent, unknown>
  /** Absent from a workspace before objects: none dropped. */
  readonly projections: Effect.Effect<Projections | undefined, unknown>
}

/** The calls a client of the contract makes them by (`RpcClient` of the API): the three the store needs. */
export interface WorkspaceCalls {
  readonly GetCollections: (input: { readonly collections: ReadonlyArray<CollectionAsk> }) => Effect.Effect<CollectionsRead, unknown>
  readonly WatchFrom: (input: { readonly positions: FeedPositions; readonly objects: ObjectsWanted }) => Stream.Stream<HeardEvent, unknown>
  readonly GetConnectionInfo: (input: Record<string, never>) => Effect.Effect<ConnectionInfo, unknown>
}

export const workspaceOf = (calls: WorkspaceCalls): Workspace => ({
  getCollections: (asks) => calls.GetCollections({ collections: asks }),
  watchFrom: (positions, objects) => calls.WatchFrom({ positions, objects }),
  projections: Effect.map(calls.GetConnectionInfo({}), (info) => info.projections),
})
