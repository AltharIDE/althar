import { device } from '@althar/ui/device'

import { SWITCH_KEY } from './HomesMenu'
import { onPc } from './platform'
import type { DirectionKey, Moment } from './state'
import type { Count } from './world'

/*
 * The lab's directions and moments, with what each direction trades off and a
 * caption for each scene. The bar reads it, and so does shoot.ts.
 */

export const DIRECTIONS: readonly { key: DirectionKey; name: string; trade: string }[] = [
  {
    key: 'a',
    name: 'Switch the window',
    trade:
      'Closest to today, so the cheapest to build: the screens are one home’s at a time, and the others are only glanced at for the menu’s counts. Always plain where you are. But what other homes need hides behind one dot and the menu, and two homes side by side still take a second window.',
  },
  {
    key: 'b',
    name: 'Home is every home',
    trade:
      'Nothing that waits on you is out of sight, and the tabs stay one home’s, so they never mix. But Home reads every home’s calls in full, grows with each home, and acting on another home’s call moves the whole window, tabs and all, under you.',
  },
  {
    key: 'c',
    name: 'One window, every home',
    trade:
      'The calmest once it works: nothing to switch, no “where am I”. But it’s the biggest change (one window on every home at once), the same project on two homes needs telling apart everywhere, and what belongs to a home (its settings, workers, updates, a new project) has to ask which.',
  },
]

export const MOMENTS: readonly { key: Moment; n: string; name: string }[] = [
  { key: 'switch', n: '1', name: 'Switching' },
  { key: 'switched', n: '2', name: 'On another home' },
  { key: 'down', n: '3', name: onPc ? 'Stopped' : 'Offline' },
  { key: 'asleep', n: '4', name: 'Asleep' },
  { key: 'connect', n: '5', name: 'Connect a home' },
]

export const COUNTS: readonly { key: Count; name: string }[] = [
  { key: '1', name: '1 home' },
  { key: '3', name: '3 homes' },
  { key: 'many', name: 'Many homes' },
]

/** With one home, there's nothing to switch: only these moments apply. */
export const momentsFor = (count: Count) =>
  count === '1' ? MOMENTS.filter((one) => one.key === 'switch' || one.key === 'connect') : MOMENTS

const second = onPc ? 'Ubuntu' : 'studio'
const went = onPc ? 'stopped' : 'went offline'
const project = 'Ledger'

const CAPTIONS: Record<DirectionKey, Record<Moment, string>> = {
  a: {
    switch: `The home leads the bar: its menu has every home, with what waits there in violet or how it stands, and picks one in place. ${SWITCH_KEY} opens it, as it opens the Computers menu now.`,
    switched: `On ${second}: its own tabs as they were left, ${project}’s board with the window. ${device.This}’s tabs wait for you, and its call shows as the dot after the name.`,
    down: `${second} ${went}. Picking it still switches at once, to its tabs and Home as last read, with ${onPc ? `Start ${second}` : 'Reconnect'} beside its name and nothing to answer until it’s back.`,
    asleep: 'Althar Cloud was asleep: the window is on it at once, on what it last read, and catches up as it wakes.',
    connect:
      'Connect a home, the app’s own. Once connected, the window goes to the new home in place, on its welcome, rather than opening a window of its own.',
  },
  b: {
    switch:
      'Home is every home: over it, each home and how it stands; under it, what waits on you everywhere, by project and its home. A home pressed takes the window, and its tabs with it.',
    switched: `Opening ${project} · ${second} from Home took the window to ${second}: its tabs, and its name on the chip. Home still shows every home.`,
    down: `${second} ${went}: its card says so, with ${onPc ? `Start ${second}` : 'Reconnect'}. Its calls leave Home until it’s back, since they can’t be answered from here.`,
    asleep:
      'Althar Cloud is asleep: its card says so, and its work stays on Home as last read. Pressed, it wakes, and the window is there at once.',
    connect: 'Connect a home, the app’s own. Once connected, the window goes to the new home’s welcome, and it joins the homes over Home.',
  },
  c: {
    switch: `Nothing to switch: Home has what waits in every home, and the bar holds projects from any home side by side. The chip at the end is today’s, with every home and how it stands.`,
    switched: `${project}, on ${second}, beside Meridian on ${device.this}: its home is said at its header’s end. A tab says its home only where two tabs share a name.`,
    down: `${second} ${went}: the chip says so, with ${onPc ? `Start ${second}` : 'Reconnect'}; Home says what it holds, and ${project}’s tab opens as last read.`,
    asleep: 'Kestrel’s tab woke Althar Cloud: its board as last read at once, then current.',
    connect: 'Connect a home, the app’s own. Once connected, its welcome shows; the projects made there join the same bar and Home.',
  },
}

const ONE: Record<Moment, string> = {
  switch: `With one home, every direction is today’s window: the plug’s menu has ${device.This} and Connect a home…. The directions part once a second home comes: 5 connects one.`,
  switched: '',
  down: '',
  asleep: '',
  connect:
    'Connect a home, the app’s own. Once connected, each direction takes the window to the new home’s welcome in place, and from then on shows its switch.',
}

export const captionOf = (d: DirectionKey, count: Count, moment: Moment) => (count === '1' ? ONE[moment] : CAPTIONS[d][moment])
