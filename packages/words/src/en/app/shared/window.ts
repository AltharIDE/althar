/* The window around its screens (shared/window). */

/** A read that failed, over what was read before (shared/window/ReadFailed.tsx). */
const readFailed = { again: 'Try again' }

/** What a screen reader hears while a screen is being read (shared/window/Pending.tsx). */
const pending = {
  thread: 'Reading the conversation',
  home: 'Reading what waits and what runs',
  page: 'Reading',
}

/** What a place beside the screen is called, as Settings offers it (shared/window/edge.ts). */
interface EdgeSpotText {
  /** Where it is, in a word or two. */
  word: string
  title: string
  note: string
  /** Why it is here and nowhere else. */
  why?: string
}

const menuNote = 'Click Althar’s mark to open it.'

const spots: Record<'island' | 'menuBesideNotch' | 'menuBar' | 'windowsTray' | 'linuxTray' | 'windowOnly', EdgeSpotText> = {
  island: { word: 'Round the notch', title: 'Round the notch', note: 'Point at it to open it.' },
  // oxlint-disable-next-line althar/mac-only -- only a Mac offers this place (main's edgeSpotOf)
  menuBesideNotch: { word: 'Menu bar', title: 'In the menu bar', note: menuNote },
  // oxlint-disable-next-line althar/mac-only -- only a Mac offers this place (main's edgeSpotOf)
  menuBar: { word: 'Menu bar', title: 'In the menu bar', note: menuNote, why: 'This screen has no notch.' },
  windowsTray: {
    word: 'System tray',
    title: 'In the system tray',
    note: 'Click Althar’s mark beside the clock to open it.',
    why: 'Windows may tuck it under the ^. Drag it onto the taskbar to keep it in sight.',
  },
  linuxTray: { word: 'System tray', title: 'In the system tray', note: menuNote, why: 'Without a tray, Althar shows only in its window.' },
  windowOnly: { word: 'No tray', title: 'Only in Althar’s window', note: 'This desktop has no system tray.' },
}

const edge = {
  places: {
    island: { title: 'Round the notch', note: 'Point at it to open it.' },
    // oxlint-disable-next-line althar/mac-only -- only a Mac offers this place (main's edgeSpotOf)
    menu: { title: 'In the menu bar', note: 'Click Althar’s mark to see what needs you and what runs.' },
  },
  spots,
}

/** The app icons a person can choose, by their names. */
const appIcons = {
  cobalt: 'Cobalt',
  'cobalt-dark': 'Lapis',
  paper: 'Paper',
  ink: 'Ink',
  solid: 'Keystone',
  'solid-dark': 'Monolith',
  'first-snow': 'First snow',
  'silent-night': 'Silent night',
  jumper: 'Jumper',
  fireside: 'Fireside',
  cranberry: 'Cranberry',
  spruce: 'Spruce',
}

export const windowWords = { readFailed, pending, edge, appIcons }
