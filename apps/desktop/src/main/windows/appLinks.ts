import { type AppLink, appLinkIn } from '@althar/contracts'

/*
 * Links that open Althar (`althar://`, the scheme the phone app answers too):
 * `althar://new?project=…&text=…` opens the project with the task drafted
 * in its composer, waiting for the person to send it; `althar://task?id=…&project=…`
 * opens a task's thread. A link comes from anywhere on the web, so main reads
 * it here as it reads anything from outside (contracts' `appLinkIn`), and
 * hands the window only a plain draft or task, or why it can't be followed;
 * the window finds the project and puts the words under what its composer
 * holds, or finds the task on this computer or a home. Nothing is sent,
 * started or changed. macOS hands a link to the app (`open-url`), as it starts too;
 * Windows and Linux start Althar with it among its arguments, or hand a
 * second launch's to the first (`second-instance`). The system knows the
 * scheme from the Mac app's Info.plist and the Linux packages' desktop
 * files, as they are built (scripts/package.ts, the Flatpak's desktop
 * file), and from Windows' installer, which names it as it installs and
 * takes it away as it uninstalls (resources/installer.nsh); the packaged
 * app names it there too as it starts, for an install from before that.
 */

/** The scheme of a link to Althar. */
const APP_SCHEME = 'althar'

/** A link to Althar among a launch's arguments, as Windows and Linux start it with one. */
export const linkAmong = (argv: ReadonlyArray<string>): string | undefined => argv.find((arg) => /^althar:/i.test(arg))

/** Whether Althar says to the system that it opens `althar://` links as it starts: a packaged app on Windows, where its installer doesn't. */
const claimsScheme = (packaged: boolean, platform: NodeJS.Platform) => packaged && platform === 'win32'

/** What of Electron's app links reach: the events they come by, and the scheme Althar says it opens. */
export interface LinkApp {
  readonly isPackaged: boolean
  on(event: 'open-url', listener: (event: { preventDefault: () => void }, url: string) => void): unknown
  on(event: 'second-instance', listener: (event: unknown, argv: Array<string>) => void): unknown
  isDefaultProtocolClient(protocol: string): boolean
  setAsDefaultProtocolClient(protocol: string): boolean
}

/** How this Althar was started: its arguments, none in a second launch, which hands its own to the first, and its platform. */
export interface LinkLaunch {
  readonly argv: ReadonlyArray<string>
  readonly platform: NodeJS.Platform
}

/**
 * Links as main is handed them, heard from the start, since macOS hands one
 * over before the app is ready. Each waits for the first window to be open,
 * so it opens in the scheme the person chose, then brings the window
 * forward: on its task drafted in its project, or a task opened, or on why it
 * can't be (`open`); as the window was (`bringForward`) for another of
 * Althar's links, as the phone's pairing link, and for a second launch on
 * none. Althar started on another link opens its window as any launch does.
 */
export const holdLinks = (app: LinkApp, launch: LinkLaunch, open: (link: AppLink) => void, bringForward: () => void) => {
  let held: Array<() => void> | null = []
  const when = (does: () => void) => {
    if (held === null) does()
    else held.push(does)
  }
  const handed = (url: string | undefined) => {
    const link = url === undefined ? null : appLinkIn(url)
    when(link === null ? bringForward : () => open(link))
  }
  app.on('open-url', (event, url) => {
    event.preventDefault()
    handed(url)
  })
  app.on('second-instance', (_event, argv) => handed(linkAmong(argv)))
  const startedOn = linkAmong(launch.argv)
  const link = startedOn === undefined ? null : appLinkIn(startedOn)
  if (link !== null) when(() => open(link))
  if (claimsScheme(app.isPackaged, launch.platform) && !app.isDefaultProtocolClient(APP_SCHEME)) app.setAsDefaultProtocolClient(APP_SCHEME)
  return {
    /** The first window is open, or Althar started at login with none: links go to the window from now on. */
    windowsOpen: () => {
      const waiting = held ?? []
      held = null
      for (const does of waiting) does()
    },
  }
}
