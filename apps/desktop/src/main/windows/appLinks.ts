import { type DraftLink, draftLinkIn } from '@althar/contracts'

/*
 * Links that open Althar (`althar://`, the scheme the phone app answers too):
 * `althar://new?project=…&text=…` opens the project with the task drafted
 * in its composer, waiting for the person to send it. A link comes from
 * anywhere on the web, so main reads it here as it reads anything from
 * outside (contracts' `draftLinkIn`), and hands the window only a plain
 * draft, or why it can't be followed; the window finds the project and puts
 * the words under what its composer holds. Nothing is sent, started or
 * changed. macOS hands a link to the app (`open-url`), as it starts too;
 * Windows and Linux start Althar with it among its arguments, or hand a
 * second launch's to the first (`second-instance`). The system knows the
 * scheme from the Mac app's Info.plist and the Linux packages' desktop
 * files, as they are built (scripts/package.ts, the Flatpak's desktop
 * file); Windows' installer doesn't say it, so the app does as it starts.
 */

/** The scheme of a link to Althar. */
export const APP_SCHEME = 'althar'

/** A link to Althar among a launch's arguments, as Windows and Linux start it with one. */
export const linkAmong = (argv: ReadonlyArray<string>): string | undefined => argv.find((arg) => /^althar:/i.test(arg))

/** Whether Althar says to the system that it opens `althar://` links as it starts: a packaged app on Windows, where its installer doesn't. */
export const claimsScheme = (packaged: boolean, platform: NodeJS.Platform) => packaged && platform === 'win32'

/**
 * Links as main is handed them. Those that come before the first window is
 * open, as Althar starts on one, wait for it, so it opens in the scheme the
 * person chose; then each brings the window forward on it (`open`).
 */
export const answerLinks = (open: (link: DraftLink) => void) => {
  let held: Array<DraftLink> | null = []
  return {
    /** A link handed to Althar: whether it drafts a task, which it then opens; another (the phone's pairing link) is left alone. */
    opened: (url: string): boolean => {
      const link = draftLinkIn(url)
      if (link === null) return false
      if (held === null) open(link)
      else held.push(link)
      return true
    },
    /** The first window is open, or Althar started at login with none: links go to the window from now on. */
    windowsOpen: () => {
      const waiting = held ?? []
      held = null
      for (const link of waiting) open(link)
    },
  }
}
