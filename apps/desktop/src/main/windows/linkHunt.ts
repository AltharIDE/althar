/*
 * A link to a task carries no home: the window on this computer's home looks first, and where it hasn't the task, the
 * window of each other home is asked in turn (main/windows/windows.ts), one that shows before one parked. The homes
 * already asked travel with the link, so nothing is kept here between one window's answer and the next.
 */

/** A window on a home, by the home's key (`local`, or the home's id), and whether it shows. */
export interface HomeWindow<W> {
  readonly window: W
  readonly home: string
  readonly shown: boolean
}

/** The window of the first home not asked yet, one that shows before one parked; none where every home was asked. */
export const nextHome = <W>(windows: ReadonlyArray<HomeWindow<W>>, asked: ReadonlyArray<string>): HomeWindow<W> | undefined => {
  const left = windows.filter((one) => !asked.includes(one.home))
  return left.find((one) => one.shown) ?? left[0]
}
