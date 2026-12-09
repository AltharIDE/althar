/*
 * The client's store (docs/plans/sync.md, 2.2): what a client keeps of its workspace, current with it, for every screen and
 * every client alike. It stands on the contract and Effect alone.
 */
export * from './kept/inMemory'
export * from './kept/kept'
export * from './screens/selectors'
export * from './store/collections'
export * from './store/objects'
export * from './store/presses'
export * from './store/snapshot'
export * from './store/store'
export * from './sync/driver'
export * from './sync/workspace'
export * from './sync/loader'
