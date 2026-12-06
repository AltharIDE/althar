import { nativeTheme } from 'electron'

import type { Appearance } from '../preferences/appPreferences'
import { FIRST_SCHEME_WAIT, followDesktopScheme, keptSchemeIn, openingScheme, type Scheme, themeSourceFor } from './colorScheme'

/*
 * Light, dark or as the system is (Settings › Appearance): Electron's nativeTheme is told, and every window's page
 * follows the scheme that gives, and its paper with it (windows.ts). On Linux, where Electron has no word of the
 * desktop's own setting, the Settings portal's is followed while Appearance is as the system is (themeSourceFor).
 */

/** Starts following the desktop's scheme, on Linux, for `appearance` as the person chose it. */
export const followAppearance = (appearance: () => Appearance, profile: () => string) => {
  let linuxScheme: Scheme | undefined
  const apply = () => {
    nativeTheme.themeSource = themeSourceFor(appearance(), process.platform, linuxScheme)
  }
  if (process.platform === 'linux') {
    const stop = followDesktopScheme((scheme) => {
      linuxScheme = scheme
      apply()
    })
    // On the process's exit, as the tray's watch: quitting ends in app.exit, which skips will-quit.
    process.once('exit', stop)
  }
  return {
    /** Tells Electron the appearance chosen now. */
    apply,
    /**
     * Before the first window opens: on Linux, matching the desktop, the scheme it said last time, or once it has said
     * it (a moment at most) on a first launch, since Electron can't tell it. Nothing to wait for anywhere else.
     */
    first: () =>
      process.platform === 'linux' && appearance() === 'system'
        ? openingScheme(followDesktopScheme, FIRST_SCHEME_WAIT, keptSchemeIn(profile())).then((scheme) => {
            // What was kept, until the desktop says now.
            if (linuxScheme !== undefined || scheme === undefined) return
            linuxScheme = scheme
            apply()
          })
        : undefined,
  }
}
