import { Menu, type MenuItemConstructorOptions } from 'electron'

import { appMenu } from './windowOptions'

/*
 * The app's menu: Electron's own, as it was before Althar set one, with
 * Check for Updates… under About on a Mac, where the app updates (ADR-024),
 * and Help holding what Althar adds there in place of Electron's links:
 * Report a problem (DEV-61), which opens the dialog in the window the person
 * is in.
 */

// A Mac's menus are in title case; elsewhere, as the window's words are.
export const menuText = {
  checkForUpdates: 'Check for Updates…',
  report: (mac: boolean) => (mac ? 'Report a Problem…' : 'Report a problem…'),
}

export const setAppMenu = ({
  name,
  checkForUpdates,
  report,
  workspaces,
}: {
  readonly name: string
  readonly checkForUpdates?: () => void
  readonly report: () => void
  readonly workspaces?: () => void
}) => {
  const mac = process.platform === 'darwin'
  const check: ReadonlyArray<MenuItemConstructorOptions> =
    checkForUpdates === undefined ? [] : [{ label: menuText.checkForUpdates, click: () => checkForUpdates() }]
  const template: Array<MenuItemConstructorOptions> = [
    ...(mac
      ? [
          {
            label: name,
            submenu: [
              { role: 'about' },
              ...check,
              { type: 'separator' },
              { role: 'services' },
              { type: 'separator' },
              { role: 'hide' },
              { role: 'hideOthers' },
              { role: 'unhide' },
              { type: 'separator' },
              { role: 'quit' },
            ] satisfies Array<MenuItemConstructorOptions>,
          },
        ]
      : []),
    workspaces === undefined
      ? { role: 'fileMenu' }
      : {
          role: 'fileMenu',
          submenu: [
            { id: 'workspaces', label: 'Computers…', accelerator: 'CommandOrControl+Shift+H', click: workspaces },
            { type: 'separator' },
            { role: 'close' },
          ],
        },
    { role: 'editMenu' },
    { role: 'viewMenu' },
    { role: 'windowMenu' },
    { role: 'help', submenu: [{ id: 'report', label: menuText.report(mac), click: () => report() }] },
  ]
  Menu.setApplicationMenu(Menu.buildFromTemplate(template))
}

/**
 * The app's menu, once the app is ready. macOS keeps its system menu with the updater command, and Help → Report a
 * Problem…, which opens the dialog in Althar's window, brought forward (main/report/reports.ts). Elsewhere the hidden app menu
 * keeps zoom, full screen, quit and dev tools' accelerators (windowOptions.ts); Report a problem is at the quick settings'
 * foot and in Settings' About there.
 */
export const showMenu = ({
  name,
  dev,
  checkForUpdates,
  report,
  workspaces,
}: {
  readonly name: string
  /** A build from source, not a packaged app: its menu keeps reload and dev tools. */
  readonly dev: boolean
  readonly checkForUpdates: (() => void) | undefined
  readonly report: () => void
  readonly workspaces: () => void
}) => {
  if (process.platform === 'darwin') {
    setAppMenu({ name, ...(checkForUpdates === undefined ? {} : { checkForUpdates }), report, workspaces })
  } else {
    const menu = appMenu(process.platform, dev, workspaces)
    if (menu !== null) Menu.setApplicationMenu(Menu.buildFromTemplate(menu))
  }
}
