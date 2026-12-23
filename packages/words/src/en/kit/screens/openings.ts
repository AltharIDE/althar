/* What shows in the window’s place when it can’t open. */

/** ApiVersionMismatch: the window and its runtime speak different API versions. */
interface ApiVersionMismatchText {
  title: string
  /** Names both versions. */
  versions: (window: number | null, runtime: number) => string
  /** What to do, after the versions. */
  later: string
  /** Quits Althar, runtime and all, so the next open starts both from the same version. */
  quit: string
  retry: string
}

export const apiVersionMismatch: ApiVersionMismatchText = {
  title: 'This window and its runtime don’t match',
  versions: (window, runtime) =>
    window === null
      ? `The window didn’t say which API version it speaks; the runtime serves version ${runtime}.`
      : `The window speaks API version ${window}; the runtime serves version ${runtime}.`,
  later: 'Quit Althar and open it again. If this stays, reinstall it so both come from the same version.',
  quit: 'Quit Althar',
  retry: 'Try again',
}

/** OpenFailed: the window couldn’t open. */
interface OpenFailedText {
  title: string
  retry: string
}

export const openFailed: OpenFailedText = {
  title: 'Althar couldn’t open',
  retry: 'Try again',
}

/** ProfileInUse: another Althar has the profile open. */
interface ProfileInUseText {
  title: string
  /** What to do, after what was said. */
  later: string
  retry: string
}

export const profileInUse: ProfileInUseText = {
  title: 'Althar is open somewhere else',
  later: 'Close it, then try again.',
  retry: 'Try again',
}

/** DataNotMoved: an update couldn’t move the person’s data. */
interface DataNotMovedText {
  title: string
  /** A migration stopped, and the copy from before it is kept. */
  copied: string
  /** A migration stopped, with no copy made, as for data no earlier version had moved yet. */
  untouched: string
  /** The copy couldn't be made, so nothing was moved. */
  notCopied: string
  copy: string
  show: string
  stoppedBy: string
  report: string
}

export const dataNotMoved: DataNotMovedText = {
  title: 'This update couldn’t move your data',
  copied: 'A copy from before the update is kept.',
  untouched: 'Your data is as it was.',
  notCopied: 'Your data is as it was.',
  copy: 'Copy from before the update',
  // oxlint-disable-next-line althar/mac-only -- the kit's own, a Mac's: the app says the system's file manager (UpdateStoppedView)
  show: 'Show in Finder',
  stoppedBy: 'What stopped it',
  report: 'Report this',
}
