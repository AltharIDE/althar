import { words } from '@althar/words'
import { EdgeSpot, unreachable } from '@althar/ui/foundations'

import type { EdgePlace } from '../../../main/edge/edge'

/*
 * Where Althar shows while the person works in another app, as Settings
 * says it. On a Mac whose screen has a notch it is a choice: round the
 * notch, or in the menu bar. Elsewhere it is wherever the system has room:
 * the menu bar of a Mac without a notch, the system tray of Windows or of a
 * Linux desktop, or, on a desktop with no tray, only Althar's own window.
 * The main process keeps the choice and knows the rest (main/edge/edge.ts).
 */

export type { EdgePlace }

export const edgePlaces: ReadonlyArray<{ readonly value: EdgePlace; readonly title: string; readonly note: string }> = [
  { value: 'island', ...words.app.shared.edge.places.island },
  { value: 'menu', ...words.app.shared.edge.places.menu },
]

export const isEdgePlace = (value: string): value is EdgePlace => edgePlaces.some((place) => place.value === value)

/** What the main process says of this computer: the system, and whether it has a notch and a tray. */
export interface EdgeRoom {
  readonly platform: string
  readonly notch: boolean
  readonly tray: boolean
}

/** Where Althar shows: the place chosen where a Mac's notch leaves a choice, and otherwise wherever the system has room. */
export const edgeSpotOf = (room: EdgeRoom, place: EdgePlace): EdgeSpot => {
  if (room.platform === 'darwin') return room.notch ? (place === 'menu' ? EdgeSpot.MenuBesideNotch : EdgeSpot.Island) : EdgeSpot.MenuBar
  if (!room.tray) return EdgeSpot.WindowOnly
  return room.platform === 'win32' ? EdgeSpot.WindowsTray : EdgeSpot.LinuxTray
}

/** Whether the person chooses where it shows there: only round a notch or beside it. */
export const choosing = (spot: EdgeSpot): boolean => spot === EdgeSpot.Island || spot === EdgeSpot.MenuBesideNotch

export interface EdgeWords {
  /** In a word, under its module's name. */
  readonly word: string
  /** In full, on its page. */
  readonly title: string
  /** How to reach what it shows. */
  readonly note: string
  /** Why it is there, or what the system may do with it. */
  readonly why?: string
}

export const edgeWords = (spot: EdgeSpot): EdgeWords => {
  const spots = words.app.shared.edge.spots
  switch (spot) {
    case EdgeSpot.Island:
      return spots.island
    case EdgeSpot.MenuBesideNotch:
      return spots.menuBesideNotch
    case EdgeSpot.MenuBar:
      return spots.menuBar
    case EdgeSpot.WindowsTray:
      return spots.windowsTray
    case EdgeSpot.LinuxTray:
      return spots.linuxTray
    case EdgeSpot.WindowOnly:
      return spots.windowOnly
    default:
      return unreachable(spot)
  }
}
