/*
 * Workspaces switched in place (docs/decisions/desktop-app.md, "Workspaces in one
 * window"): a window the person moves to another
 * workspace doesn't open another beside it. The workspace's own window takes its place,
 * at its size and where it was, maximized or full screen as it was, and the
 * window it took the place of is parked: hidden, still on its home and
 * connected, its tabs and drafts as they were, until the person comes back to
 * it, which is as quick again. Each workspace keeps a window of its own underneath,
 * its storage, connection and cache apart as before (ARCHITECTURE.md,
 * "Personal workspace connections").
 *
 * A place is the windows that take turns in it, one shown at a time; closing
 * the one shown closes the window, every workspace parked behind it with it.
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
  readonly once: {
    (event: 'enter-full-screen', listener: () => void): unknown
    (event: 'leave-full-screen', listener: () => void): unknown
  }
}

/**
 * Windows asked into full screen that haven't entered it yet: the system's transition takes a moment, through which a
 * window doesn't say it's full screen, and a window taking the place from one then takes full screen all the same.
 */
const entering = new WeakSet<Placed>()

/**
 * `to` takes `from`'s place: the same size and spot, maximized or full screen where `from` was, shown and in front
 * before `from` hides, so nothing behind the window shows between them. A full-screen window leaves full screen first
 * and hides once it has, as a hidden window can't leave its own space; `to` takes full screen in its stead. Where
 * `from` has been shown again by then (the person went back before the system had finished), it stays: `stillAway`
 * says whether it's still parked.
 */
export const takePlace = (from: Placed, to: Placed, quiet: boolean, stillAway: () => boolean = () => true) => {
  const full = from.isFullScreen() || entering.has(from)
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
  entering.add(to)
  to.once('enter-full-screen', () => entering.delete(to))
  to.setFullScreen(true)
  entering.delete(from)
  from.once('leave-full-screen', () => {
    if (stillAway()) from.hide()
  })
  from.setFullScreen(false)
}

/**
 * Which windows share a place, and how each stands there: the one shown; those parked behind it; and those coming, opened
 * there and not drawn yet, which take the place once they have, where none was picked there after them.
 */
export const windowPlaces = <W>() => {
  interface Place {
    /** The windows in it, in the order each was last shown there. */
    readonly windows: Set<W>
    /** The window coming that the place waits on, the person's latest pick there: none once another was shown. */
    next: W | undefined
  }
  const placeOf = new Map<W, Place>()
  const parked = new Set<W>()
  const coming = new Set<W>()
  const leave = (window: W) => {
    const place = placeOf.get(window)
    if (place === undefined) return
    place.windows.delete(window)
    if (place.next === window) place.next = undefined
    placeOf.delete(window)
  }
  /** Puts a window in `beside`'s place, or one of its own: last in its order, or (`first`) first, as one never shown there. */
  const join = (window: W, beside?: W, first = false): Place => {
    leave(window)
    let place = beside === undefined ? undefined : placeOf.get(beside)
    if (place === undefined) {
      place = { windows: new Set<W>(), next: undefined }
      if (beside !== undefined) {
        place.windows.add(beside)
        placeOf.set(beside, place)
      }
    }
    const rest = first ? [...place.windows] : []
    if (first) place.windows.clear()
    place.windows.add(window)
    for (const one of rest) place.windows.add(one)
    placeOf.set(window, place)
    return place
  }
  const isShown = (window: W) => !parked.has(window) && !coming.has(window)
  const shownIn = (place: Place | undefined, but: W) => [...(place?.windows ?? [])].find((one) => one !== but && isShown(one))
  return {
    /** A window of its own place, or (`beside`) one coming in another's, the latest pick there, until it has drawn. */
    add: (window: W, beside?: W) => {
      const place = join(window, beside, true)
      if (beside === undefined) return
      coming.add(window)
      place.next = window
    },
    /** A window coming, asked for again: the latest pick in the place `from` is in, or its own where none is said. */
    ask: (window: W, from?: W) => {
      if (!coming.has(window)) return
      const place = from === undefined || from === window ? placeOf.get(window) : join(window, from, true)
      if (place !== undefined) place.next = window
    },
    /**
     * A window coming has drawn. Where it's still the latest pick in its place, the window shown there, whose place it
     * takes; where a later pick overtook it, it's parked behind that, drawn and connected; none in a place alone.
     */
    ready: (window: W): W | undefined => {
      if (!coming.delete(window)) return undefined
      const place = placeOf.get(window)
      const shown = shownIn(place, window)
      if (place?.next === window) {
        place.next = undefined
        return shown
      }
      if (shown !== undefined) parked.add(window)
      return undefined
    },
    /** It has the place it shares, shown: the one shown there before is parked, and a window coming there is overtaken. */
    shown: (window: W, from?: W) => {
      if (from !== undefined && from !== window) {
        join(window, from)
        parked.add(from)
      }
      parked.delete(window)
      coming.delete(window)
      const place = placeOf.get(window)
      if (place === undefined) return
      place.next = undefined
      // Last shown, last in its place's order.
      place.windows.delete(window)
      place.windows.add(window)
    },
    /**
     * The person's latest pick from a window kept it where it is, or brought forward a window shown elsewhere: the window
     * coming in its place is overtaken, and waits parked once drawn.
     */
    overtake: (window: W) => {
      const place = placeOf.get(window)
      if (place !== undefined) place.next = undefined
    },
    /** It goes to a place of its own, as a workspace opened in a window apart does: shown there, or once it has drawn. */
    apart: (window: W) => {
      join(window)
      parked.delete(window)
      coming.delete(window)
    },
    isParked: (window: W) => parked.has(window),
    isComing: (window: W) => coming.has(window),
    /** Neither parked nor coming: the window shown in its place. */
    isShown,
    /** The window parked behind one, shown there most lately: what going back from it shows. */
    behind: (window: W) => [...(placeOf.get(window)?.windows ?? [])].findLast((one) => one !== window && parked.has(one)),
    /** The window shown in the place `window` is parked or coming in, where there is one. */
    shownBy: (window: W) => shownIn(placeOf.get(window), window),
    /** Whether two windows share a place. */
    together: (one: W, other: W) => placeOf.get(one)?.windows.has(other) === true,
    /**
     * It closed. Where it was the one shown, the windows parked or coming behind it are said, for them to close with it:
     * the window the person closed was all of them.
     */
    gone: (window: W): W[] => {
      const wasShown = placeOf.has(window) && isShown(window)
      const others = [...(placeOf.get(window)?.windows ?? [])].filter((one) => one !== window)
      leave(window)
      parked.delete(window)
      coming.delete(window)
      return wasShown ? others : []
    },
  }
}

export type WindowPlaces<W> = ReturnType<typeof windowPlaces<W>>
