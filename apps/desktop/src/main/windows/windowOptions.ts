import { words } from '@althar/words'
import type { MenuItemConstructorOptions, NativeImage } from 'electron'

/*
 * How the window is dressed, by platform. macOS keeps its inset title bar
 * and the system's traffic lights; elsewhere the strip the tabs draw is the
 * window's own chrome, and on Linux the window manager reads the app's icon
 * from here (main/main.ts gives it already small: 256px and up silently overflow
 * X11's property size and leave the window iconless). The paper under the
 * page is the same everywhere, so nothing else shows before its first frame:
 * the page's dark shade when the theme is dark, so it never flashes white.
 *
 * Off a Mac Electron draws the application menu's bar at the top of every
 * window, frameless or not, so main/main.ts hides it per window; a trimmed menu is
 * kept for its accelerators only: text zoom, full screen and quit, with
 * reload and devtools while developing.
 */

/** The page's own colour (the kit's --n-2), light and dark, for what shows before the page has drawn and round it as it resizes. */
export const PAGE = { light: '#f4f2ec', dark: '#1c1a17' } as const

/** A raised sheet's colour (the kit's --n-1), light and dark: the menu bar's sheet, which draws its own paper. */
export const RAISED = { light: '#fcfbf8', dark: '#25231f' } as const

/**
 * `framed`, on Linux, is only where an X11 window manager can't move or resize a frameless window (desktop.ts decides, ADR-098):
 * the system's title bar goes round the window there, and the page draws no buttons of its own. Everywhere else the window is
 * frameless and its strip is its one bar.
 */
export const windowOptions = (platform: NodeJS.Platform, icon: NativeImage, dark = false, framed = false) => ({
  backgroundColor: dark ? PAGE.dark : PAGE.light,
  ...(platform === 'darwin'
    ? { titleBarStyle: 'hiddenInset' as const, trafficLightPosition: { x: 16, y: 14 } }
    : { frame: platform === 'linux' && framed, ...(platform === 'linux' ? { icon } : {}) }),
})

/** The menu off a Mac: accelerators without a bar; null on macOS, which keeps the system's own menu bar. */
export const appMenu = (platform: NodeJS.Platform, dev: boolean, workspaces?: () => void): MenuItemConstructorOptions[] | null =>
  platform === 'darwin'
    ? null
    : [
        {
          label: words.main.app.menu.file,
          submenu: [
            ...(workspaces === undefined
              ? []
              : [
                  { id: 'workspaces', label: words.main.app.menu.computers, accelerator: 'CommandOrControl+Shift+H', click: workspaces },
                  { type: 'separator' as const },
                ]),
            { role: 'quit' },
          ],
        },
        {
          label: words.main.app.menu.edit,
          submenu: [
            { role: 'undo' },
            { role: 'redo' },
            { type: 'separator' },
            { role: 'cut' },
            { role: 'copy' },
            { role: 'paste' },
            { role: 'selectAll' },
          ],
        },
        {
          label: words.main.app.menu.view,
          submenu: [
            { role: 'resetZoom' },
            { role: 'zoomIn' },
            { role: 'zoomOut' },
            { type: 'separator' },
            { role: 'togglefullscreen' },
            ...(dev ? [{ type: 'separator' as const }, { role: 'reload' as const }, { role: 'toggleDevTools' as const }] : []),
          ],
        },
      ]
