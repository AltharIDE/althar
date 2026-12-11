import { type AppIcon, isOffered } from '../../../main/system/appIcons'
import cobalt from '../../../../resources/icons/cobalt.png'
import cobaltDark from '../../../../resources/icons/cobalt-dark.png'
import cranberry from '../../../../resources/icons/cranberry.png'
import fireside from '../../../../resources/icons/fireside.png'
import firstSnow from '../../../../resources/icons/first-snow.png'
import ink from '../../../../resources/icons/ink.png'
import jumper from '../../../../resources/icons/jumper.png'
import paper from '../../../../resources/icons/paper.png'
import silentNight from '../../../../resources/icons/silent-night.png'
import solid from '../../../../resources/icons/solid.png'
import solidDark from '../../../../resources/icons/solid-dark.png'
import spruce from '../../../../resources/icons/spruce.png'

/*
 * The icons the person can give the app, in the order Settings shows them:
 * the same pictures the main process puts on the Dock. Each has a name of its
 * own, a pigment or a stone, never another's name with "dark" after it; their
 * ids stay as they were, since the profile keeps them. Christmas's six come
 * last, all knitted: First snow and Silent night, Jumper and Fireside, each
 * light one before its dark, then Jumper in red and in green. They leave on
 * 15 January 2027 (main/system/appIcons.ts), when Settings shows Cobalt for
 * any of them.
 */

export type { AppIcon }

export interface AppIconChoice {
  readonly value: AppIcon
  readonly title: string
  readonly picture: string
}

const all: ReadonlyArray<AppIconChoice> = [
  { value: 'cobalt', title: 'Cobalt', picture: cobalt },
  { value: 'cobalt-dark', title: 'Lapis', picture: cobaltDark },
  { value: 'paper', title: 'Paper', picture: paper },
  { value: 'ink', title: 'Ink', picture: ink },
  { value: 'solid', title: 'Keystone', picture: solid },
  { value: 'solid-dark', title: 'Monolith', picture: solidDark },
  { value: 'first-snow', title: 'First snow', picture: firstSnow },
  { value: 'silent-night', title: 'Silent night', picture: silentNight },
  { value: 'jumper', title: 'Jumper', picture: jumper },
  { value: 'fireside', title: 'Fireside', picture: fireside },
  { value: 'cranberry', title: 'Cranberry', picture: cranberry },
  { value: 'spruce', title: 'Spruce', picture: spruce },
]

/** The icons Settings offers at `now`: a season's only until it ends. */
export const appIcons = (now: Date = new Date()): ReadonlyArray<AppIconChoice> => all.filter((icon) => isOffered(icon.value, now))
