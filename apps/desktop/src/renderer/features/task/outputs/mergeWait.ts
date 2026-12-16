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

/**
 * Whether its Ship's merge stop waits on this pull request's checks: those it names (`waiting`). From an older home, which
 * doesn't name them, only where it has one open pull request out of its host's queue, the one it can be: of several, none
 * is guessed at, and its wait is the task's (`shipWaitsUnnamed`).
 */
const shipTargets = (ship: ShipUnderWay | null, change: ChangeSummary, changes: ReadonlyArray<ChangeSummary>): boolean => {
  if (ship?.waiting !== undefined) return ship.waiting.includes(change.url)
  const candidates = unqueued(changes)
  return candidates.length === 1 && candidates[0]?.url === change.url
}

const unqueued = (changes: ReadonlyArray<ChangeSummary>) => changes.filter((one) => one.state === 'open' && one.queued !== true)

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
): Omit<GreenFor, 'onLeave'> & {
  /** Don't merge, for each of these at once: those that wait as one merge are called off at one press. */
  readonly onLeave: (...urls: ReadonlyArray<string>) => void
  readonly shipMerges: boolean
  readonly shipWaitsUnnamed: boolean
  readonly onLeaveShip: () => void
} => {
  const shipWaitsOn = (change: ChangeSummary) => shipWaitsToMerge(ship) && shipTargets(ship, change, changes)
  const leaveShip = () => {
    if (ship !== null && shipWaitsToMerge(ship)) routeShip({ ...ship.route, far: 'ready' })
  }
  const waiting = (change: ChangeSummary) => change.state === 'open' && (green.waiting(change) || shipWaitsOn(change))
  return {
    waiting,
    back: (change) => (shipWaitsOn(change) ? null : green.back(change)),
    onPress: green.onPress,
    onLeave: (...urls) => {
      const left = changes.filter((one) => urls.includes(one.url))
      for (const one of left) if (green.waiting(one)) green.onLeave(one.url)
      // The Ship's merge stop is one for all it sent to: called off once, it stops at ready for each.
      if (left.some(shipWaitsOn)) leaveShip()
    },
    shipMerges: ship !== null && ship.route.far === 'merge',
    // Its Ship waits to merge, from a home that doesn't say on which of several: one wait for the task, none of them named.
    shipWaitsUnnamed: shipWaitsToMerge(ship) && ship?.waiting === undefined && unqueued(changes).length > 1,
    onLeaveShip: leaveShip,
  }
}
