import { existsSync, mkdtempSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { LOGO_BORE, LOGO_SECTION } from '@althar/ui/foundations'

import { BORE, SECTION } from '../../../scripts/trayPictures'
import { readAppIcon, writeAppIcon } from '../../../src/main/system/appIcon'
import { darkPanel, isSchemeChange, parseScheme, parseSystemUsesLightTheme, restartAfter } from '../../../src/main/windows/colorScheme'
import {
  edgeIn,
  findTray,
  markFile,
  notchIn,
  pointerOn,
  readEdge,
  saidYes,
  sheetBounds,
  trayItems,
  writeEdge,
} from '../../../src/main/edge/edge'

/*
 * Where Althar shows while the person is in another app: the notch AppKit
 * tells of, the choice kept beside the app's icon, and the menu bar's
 * pictures, drawn from the kit's mark.
 */

/** What osascript says on a MacBook Air 15 with a 27-inch screen beside it. */
const AIR_AND_SCREEN = JSON.stringify([
  { frame: [0, 0, 1470, 956], top: 32, left: [0, 646], right: [825, 645] },
  { frame: [1470, 499, 2560, 1440], top: 0, left: [0, 0], right: [0, 0] },
])

describe('the notch', () => {
  it('is where AppKit says, in Electron’s points from the primary screen’s top left', () => {
    expect(notchIn(AIR_AND_SCREEN, 956)).toEqual({ x: 646, y: 0, width: 179, height: 32 })
    // The notched screen under a primary one of 1440: AppKit counts up from the primary's foot, Electron down from its top.
    const below = JSON.stringify([{ frame: [0, -956, 1470, 956], top: 32, left: [0, 646], right: [825, 645] }])
    expect(notchIn(below, 1440)).toEqual({ x: 646, y: 1440, width: 179, height: 32 })
  })

  it('is none on screens without one, or in what can’t be read', () => {
    expect(notchIn(JSON.stringify([{ frame: [0, 0, 2560, 1440], top: 0, left: [0, 0], right: [0, 0] }]), 1440)).toBeNull()
    expect(notchIn('not json', 956)).toBeNull()
    expect(notchIn('{}', 956)).toBeNull()
    expect(notchIn(JSON.stringify([{ frame: [0, 0], top: 32 }, null]), 956)).toBeNull()
    expect(notchIn(JSON.stringify([{ frame: [0, 0, 1470, 956], top: 32, left: [0, 646], right: [600, 645] }]), 956)).toBeNull()
  })

  it('decides the island: without one, it is the menu bar, whatever was chosen', () => {
    const notch = { x: 646, y: 0, width: 179, height: 32 }
    expect(edgeIn('island', notch)).toBe('island')
    expect(edgeIn('menu', notch)).toBe('menu')
    expect(edgeIn('island', null)).toBe('menu')
  })
})

describe('the island and the pointer', () => {
  it('is pointed at by where it draws, from where its window is now', () => {
    const drawn = { x: 61, y: 0, width: 478, height: 32 }
    expect(pointerOn(drawn, { x: 436, y: 0, width: 600, height: 640 }, { x: 735, y: 12 })).toBe(true)
    expect(pointerOn(drawn, { x: 436, y: 0, width: 600, height: 640 }, { x: 735, y: 40 })).toBe(false)
    // The screens changed and the window moved: the same page, somewhere else.
    expect(pointerOn(drawn, { x: 1906, y: -983, width: 600, height: 640 }, { x: 735, y: 12 })).toBe(false)
    expect(pointerOn(drawn, { x: 1906, y: -983, width: 600, height: 640 }, { x: 2205, y: -970 })).toBe(true)
  })
})

describe('the menu bar’s sheet', () => {
  const screen = { x: 0, y: 25, width: 1440, height: 875 }
  const size = { width: 400, height: 420 }

  it('hangs under the menu bar on a Mac, under the mark, kept on the screen', () => {
    expect(sheetBounds({ mark: { x: 1100, y: -40, width: 30, height: 24 }, workArea: screen, size, gap: 6, mac: true })).toEqual({
      x: 915,
      y: 31,
      width: 400,
      height: 420,
    })
    expect(sheetBounds({ mark: { x: 1420, y: 0, width: 20, height: 24 }, workArea: screen, size, gap: 6, mac: true }).x).toBe(1034)
  })

  it('stands over a taskbar at the foot, and goes under one at the top', () => {
    const foot = { x: 0, y: 0, width: 1920, height: 1032 }
    expect(sheetBounds({ mark: { x: 1700, y: 1040, width: 24, height: 40 }, workArea: foot, size, gap: 6, mac: false }).y).toBe(606)
    expect(sheetBounds({ mark: { x: 1700, y: 0, width: 24, height: 24 }, workArea: { ...foot, y: 30 }, size, gap: 6, mac: false }).y).toBe(
      36,
    )
  })

  it('goes to the top right where the mark’s place is unknown, and is never taller than the screen', () => {
    expect(sheetBounds({ mark: null, workArea: screen, size: { width: 400, height: 2000 }, gap: 6, mac: false })).toEqual({
      x: 1034,
      y: 31,
      width: 400,
      height: 863,
    })
  })
})

describe('the choice, kept in the profile', () => {
  it('is the island until one is made, or when what is kept isn’t a place', async () => {
    const profile = mkdtempSync(join(tmpdir(), 'althar-edge-'))
    expect(await readEdge(profile)).toBe('island')
    writeFileSync(join(profile, 'desktop.json'), '{"edge":"dock"}')
    expect(await readEdge(profile)).toBe('island')
  })

  it('is kept beside the icon, both written at once', async () => {
    const profile = join(mkdtempSync(join(tmpdir(), 'althar-edge-')), 'new')
    await Promise.all([writeEdge(profile, 'menu'), writeAppIcon(profile, 'ink')])
    expect(await readEdge(profile)).toBe('menu')
    expect(await readAppIcon(profile)).toBe('ink')
  })
})

describe('the menu bar’s pictures', () => {
  it('are drawn from the kit’s mark', () => {
    expect(SECTION).toBe(LOGO_SECTION)
    expect(BORE).toBe(LOGO_BORE)
  })

  it('are there, at both sizes, as template images', () => {
    const tray = join(import.meta.dirname, '../../../resources/tray')
    for (const name of ['markTemplate', 'markYoursTemplate', 'markLight', 'markYoursLight', 'markDark', 'markYoursDark'])
      for (const scale of ['', '@2x']) {
        const path = join(tray, `${name}${scale}.png`)
        expect(existsSync(path), path).toBe(true)
        expect(statSync(path).size).toBeGreaterThan(100)
      }
  })
})

describe('the tray off a Mac', () => {
  it('draws a light mark on a dark panel, a dark one on a light panel, and a template on a Mac', () => {
    expect(markFile('linux', true, false)).toBe('markLight.png')
    expect(markFile('win32', false, true)).toBe('markYoursDark.png')
    expect(markFile('darwin', true, true)).toBe('markYoursTemplate.png')
    expect(markFile('darwin', false, false)).toBe('markTemplate.png')
  })

  it('has a menu that opens, says what waits, and quits', () => {
    expect(trayItems(0).map((item) => ('label' in item ? item.label : '-'))).toEqual(['Open Althar', '-', 'Quit Althar'])
    expect(trayItems(1)[1]).toMatchObject({ label: '1 thing waiting on you', action: 'open' })
    expect(trayItems(3)[1]).toMatchObject({ label: '3 things waiting on you' })
  })
})

describe('the desktop colour scheme on Linux', () => {
  it('reads the portal value, as gdbus prints it for a read and for the change signal', () => {
    expect(parseScheme('(<<uint32 1>>,)\n')).toBe(1)
    expect(parseScheme('(<uint32 2>,)')).toBe(2)
    const signal = "SettingChanged ('org.freedesktop.appearance', 'color-scheme', <uint32 0>)"
    expect(parseScheme(`/org/freedesktop/portal/desktop: org.freedesktop.portal.Settings.${signal}`)).toBe(0)
    expect(parseScheme('Error: no such interface')).toBeUndefined()
  })

  it('has a light mark on a dark panel unless the desktop says light', () => {
    expect(darkPanel(1)).toBe(true)
    expect(darkPanel(2)).toBe(false)
    expect(darkPanel(0)).toBe(true)
    expect(darkPanel(undefined)).toBe(true)
  })
})

describe('the monitor and the Windows taskbar', () => {
  it('takes only the colour-scheme change of the appearance namespace', () => {
    const line = (namespace: string, key: string) =>
      `/org/freedesktop/portal/desktop: org.freedesktop.portal.Settings.SettingChanged ('${namespace}', '${key}', <uint32 1>)`
    expect(isSchemeChange(line('org.freedesktop.appearance', 'color-scheme'))).toBe(true)
    expect(isSchemeChange(line('org.freedesktop.appearance', 'accent-color'))).toBe(false)
    expect(isSchemeChange(line('org.gnome.desktop.interface', 'color-scheme'))).toBe(false)
    expect(isSchemeChange('Monitoring signals on object /org/freedesktop/portal/desktop')).toBe(false)
  })

  it('waits longer each time the monitor ends again, up to a minute', () => {
    expect([0, 1, 2, 3].map(restartAfter)).toEqual([1000, 2000, 4000, 8000])
    expect(restartAfter(20)).toBe(60_000)
  })

  it('reads the taskbar theme from the registry, not the apps one', () => {
    const query = (name: string, value: string) =>
      `\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n    ${name}    REG_DWORD    ${value}\r\n`
    expect(parseSystemUsesLightTheme(query('SystemUsesLightTheme', '0x0'))).toBe(false)
    expect(parseSystemUsesLightTheme(query('SystemUsesLightTheme', '0x1'))).toBe(true)
    expect(parseSystemUsesLightTheme(query('AppsUseLightTheme', '0x1'))).toBeUndefined()
    expect(parseSystemUsesLightTheme('ERROR: The system was unable to find the specified registry key or value.')).toBeUndefined()
  })
})

describe('the tray', () => {
  /** A session bus as gdbus answers it: whether a StatusNotifierWatcher is there, and whether a tray shows what it holds. */
  const bus = (watcher: boolean, host: boolean) => {
    const asked: string[] = []
    const ask = async (args: ReadonlyArray<string>) => {
      const method = args[args.indexOf('--method') + 1] ?? ''
      asked.push(method)
      if (method === 'org.freedesktop.DBus.NameHasOwner') return `(${watcher},)\n`
      if (!watcher) throw new Error('GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown')
      return `(<${host}>,)\n`
    }
    return { ask, asked }
  }

  it('reads gdbus’s yes, from a method and from a property', () => {
    expect(saidYes('(true,)\n')).toBe(true)
    expect(saidYes('(<true>,)')).toBe(true)
    expect(saidYes('(false,)')).toBe(false)
    expect(saidYes('(<false>,)')).toBe(false)
    expect(saidYes('Error: GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown')).toBe(false)
  })

  it('is always there on a Mac and on Windows, without asking', async () => {
    const { ask, asked } = bus(false, false)
    expect(await findTray('darwin', ask)).toBe(true)
    expect(await findTray('win32', ask)).toBe(true)
    expect(asked).toEqual([])
  })

  it('is there on Linux where the bus has a watcher and a tray shows what it holds, as KDE’s and Ubuntu’s do', async () => {
    expect(await findTray('linux', bus(true, true).ask)).toBe(true)
    // A watcher with nothing to show its marks.
    expect(await findTray('linux', bus(true, false).ask)).toBe(false)
  })

  it('is not there on stock GNOME, which has no watcher, and none is started for the asking', async () => {
    const { ask, asked } = bus(false, false)
    expect(await findTray('linux', ask)).toBe(false)
    expect(asked).toEqual(['org.freedesktop.DBus.NameHasOwner'])
  })

  it('is not there where the bus can’t be asked', async () => {
    expect(await findTray('linux', () => Promise.reject(new Error('gdbus: not found')))).toBe(false)
  })
})
