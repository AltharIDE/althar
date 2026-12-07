/*
 * Homes switched in place (docs/decisions/desktop-app.md, "Homes in one
 * window"): a window the person moves to another
 * home doesn't open another beside it. The home's own window takes its place,
 * at its size and where it was, maximized or full screen as it was, and the
 * window it took the place of is parked: hidden, still on its home and
 * connected, its tabs and drafts as they were, until the person comes back to
 * it, which is as quick again. Each home keeps a window of its own underneath,
 * its storage, connection and cache apart as before (ARCHITECTURE.md,
 * "Personal home connections").
 *
 * A place is the windows that take turns in it, one shown at a time; closing
 * the one shown closes the window, every home parked behind it with it.
 */

/** What taking a place needs of a window: Electron's BrowserWindow has all of it. */
export interface Placed {
  readonly getBounds: () => Electron.Rectangle
  readonly getNormalBounds: () => Electron.Rectangle
  readonly setBounds: (bounds: Electron.Rectangle) => void
  readonly isMaximized: () => boolean
  readonly maximize: () => void
  readonly unmaximize: () => void
  readonly isMinimized: () => boolean
  readonly restore: () => void
  readonly isFullScreen: () => boolean
  readonly setFullScreen: (on: boolean) => void
  readonly show: () => void
  readonly showInactive: () => void
  readonly focus: () => void
  readonly hide: () => void
  readonly once: (event: 'leave-full-screen', listener: () => void) => unknown
}

/**
 * `to` takes `from`'s place: the same size and spot, maximized or full screen where `from` was, shown and in front
 * before `from` hides, so nothing behind the window shows between them. A full-screen window leaves full screen first
 * and hides once it has, as a hidden window can't leave its own space; `to` takes full screen in its stead.
 */
export const takePlace = (from: Placed, to: Placed, quiet: boolean) => {
  const full = from.isFullScreen()
  const maximized = from.isMaximized()
  if (to.isMinimized()) to.restore()
  if (to.isMaximized()) to.unmaximize()
  to.setBounds(full || maximized ? from.getNormalBounds() : from.getBounds())
  if (maximized) to.maximize()
  if (quiet) to.showInactive()
  else {
    to.show()
    to.focus()
  }
  if (!full) return from.hide()
  to.setFullScreen(true)
  from.once('leave-full-screen', () => from.hide())
  from.setFullScreen(false)
}

/** Which windows share a place, and which of them is parked there: all but the one shown. */
export const windowPlaces = <W>() => {
  /** Each window's place: the windows in it, in the order each was last shown there. */
  const placeOf = new Map<W, Set<W>>()
  const parked = new Set<W>()
  const leave = (window: W) => {
    const place = placeOf.get(window)
    place?.delete(window)
    placeOf.delete(window)
  }
  const join = (window: W, beside?: W) => {
    leave(window)
    const place = (beside === undefined ? undefined : placeOf.get(beside)) ?? new Set<W>()
    if (beside !== undefined && !placeOf.has(beside)) {
      place.add(beside)
      placeOf.set(beside, place)
    }
    place.add(window)
    placeOf.set(window, place)
  }
  return {
    /** A window of its own place, or (`beside`) one parked in another's, until it takes it. */
    add: (window: W, beside?: W) => {
      join(window, beside)
      if (beside !== undefined) parked.add(window)
    },
    /** It has the place it shares, shown: the one shown there before is parked. */
    shown: (window: W, from?: W) => {
      if (from !== undefined && from !== window) {
        join(window, from)
        parked.add(from)
      }
      parked.delete(window)
      // Last shown, last in its place's order.
      const place = placeOf.get(window)
      place?.delete(window)
      place?.add(window)
    },
    /** It goes to a place of its own, as a home opened in a window apart does: shown there. */
    apart: (window: W) => {
      join(window)
      parked.delete(window)
    },
    isParked: (window: W) => parked.has(window),
    /** The window parked behind one, shown there most lately: what going back from it shows. */
    behind: (window: W) => [...(placeOf.get(window) ?? [])].findLast((one) => one !== window && parked.has(one)),
    /** The window shown in the place `window` is parked in, where there is one. */
    shownBy: (window: W) => [...(placeOf.get(window) ?? [])].find((one) => one !== window && !parked.has(one)),
    /** Whether two windows share a place. */
    together: (one: W, other: W) => placeOf.get(one)?.has(other) === true,
    /**
     * It closed. Where it was the one shown, the windows parked behind it are said, for them to close with it: the
     * window the person closed was all of them.
     */
    gone: (window: W): W[] => {
      const wasShown = placeOf.has(window) && !parked.has(window)
      const others = [...(placeOf.get(window) ?? [])].filter((one) => one !== window)
      leave(window)
      parked.delete(window)
      return wasShown ? others : []
    },
  }
}

export type WindowPlaces<W> = ReturnType<typeof windowPlaces<W>>
