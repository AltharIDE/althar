import type { ChangeSummary, ShipRoute, ShipUnderWay, ThreadSnapshot } from '@althar/contracts'

/*
 * One merge wait on a task's pull request, however it was asked for: Merge when checks pass (or the coordinator's merge,
 * in Althar's merge line, `whenGreen`), or a Ship that goes as far as merged waiting at its merge stop (Ship to merge,
 * Review and merge). The card, its parts menu and its header show it once, the same way, with one Don't merge, which
 * calls off whichever it is: the line lets go of it, and the Ship stops at ready. The pull request stays open and ready.
 */

/** A task's Ship as it stands here: under way as the runtime says it, else as pressed, on its route as just changed here. */
export const shipNow = (
  task: Pick<ThreadSnapshot['task'], 'shipping'>,
  pressed: ShipUnderWay | null,
  rerouted: ShipRoute | null,
): ShipUnderWay | null => {
  const under = task.shipping ?? pressed
  return under == null ? null : { ...under, route: rerouted ?? under.route }
}

/** Its Ship waits at its merge stop to merge each pull request it sent to, its route still going that far. */
export const shipWaitsToMerge = (ship: ShipUnderWay | null): boolean => ship?.at === 'merge' && ship.route.far === 'merge'

/** Its Ship at its merge stop no longer goes as far as merged: called off, nothing more of it to show but its end. */
export const shipCalledOff = (ship: ShipUnderWay | null): boolean => ship?.at === 'merge' && ship.route.far !== 'merge'

/** Where Merge when checks pass stands, as `useWhenGreen` reads it, for a task. */
export interface GreenFor {
  readonly waiting: (change: ChangeSummary) => boolean
  readonly back: (change: ChangeSummary) => string | null
  readonly onPress: (url: string, head: string) => void
  readonly onLeave: (url: string) => void
}

/**
 * Merge when checks pass made the task's one merge wait: waiting where the merge line has it or its Ship waits to merge
 * it (out of its host's queue, which Ship's merge goes into and is done with); Don't merge lets go of both, so nothing
 * merges; and while it waits, or its Ship goes as far as merged anyway, it is never offered again beside it.
 */
export const mergeWaitOf = (
  green: GreenFor,
  ship: ShipUnderWay | null,
  changes: ReadonlyArray<ChangeSummary>,
  routeShip: (route: ShipRoute) => void,
): GreenFor & { readonly shipMerges: boolean } => {
  const shipWaits = shipWaitsToMerge(ship)
  const waiting = (change: ChangeSummary) => change.state === 'open' && (green.waiting(change) || (shipWaits && change.queued !== true))
  return {
    waiting,
    back: (change) => (shipWaits ? null : green.back(change)),
    onPress: green.onPress,
    onLeave: (url) => {
      const change = changes.find((one) => one.url === url)
      if (change !== undefined && green.waiting(change)) green.onLeave(url)
      if (ship !== null && shipWaits) routeShip({ ...ship.route, far: 'ready' })
    },
    shipMerges: ship !== null && ship.route.far === 'merge',
  }
}
