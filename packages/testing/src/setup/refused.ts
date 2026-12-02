/*
 * Moves the runtime refused under the tests (its records.ts, `move`): a move along an edge a lifecycle doesn't draw.
 * `move` tells each to the list the setup puts on the global under this name (setup.ts), however the refusal was then
 * caught, and the setup fails the test that made one once it ends.
 */

/** The name of the global list `move` tells a refusal to: the runtime names it too, as it can't import this package. */
export const REFUSED = Symbol.for('althar.refusedMoves')

/** The list the setup listens on, made where there is none. */
export const refusedList = (): Array<string> => {
  const global = globalThis as { [REFUSED]?: Array<string> }
  global[REFUSED] ??= []
  return global[REFUSED]
}

/** The moves refused in this test so far, taken: a test that makes one on purpose takes it, so the setup doesn't fail it. */
export const takeRefused = (): ReadonlyArray<string> => refusedList().splice(0)
