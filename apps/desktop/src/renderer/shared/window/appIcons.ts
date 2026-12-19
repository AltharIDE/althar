import { words } from '@althar/words'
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
  { value: 'cobalt', title: words.app.shared.appIcons.cobalt, picture: cobalt },
  { value: 'cobalt-dark', title: words.app.shared.appIcons['cobalt-dark'], picture: cobaltDark },
  { value: 'paper', title: words.app.shared.appIcons.paper, picture: paper },
  { value: 'ink', title: words.app.shared.appIcons.ink, picture: ink },
  { value: 'solid', title: words.app.shared.appIcons.solid, picture: solid },
  { value: 'solid-dark', title: words.app.shared.appIcons['solid-dark'], picture: solidDark },
  { value: 'first-snow', title: words.app.shared.appIcons['first-snow'], picture: firstSnow },
  { value: 'silent-night', title: words.app.shared.appIcons['silent-night'], picture: silentNight },
  { value: 'jumper', title: words.app.shared.appIcons.jumper, picture: jumper },
  { value: 'fireside', title: words.app.shared.appIcons.fireside, picture: fireside },
  { value: 'cranberry', title: words.app.shared.appIcons.cranberry, picture: cranberry },
  { value: 'spruce', title: words.app.shared.appIcons.spruce, picture: spruce },
]

/** The icons Settings offers at `now`: a season's only until it ends. */
export const appIcons = (now: Date = new Date()): ReadonlyArray<AppIconChoice> => all.filter((icon) => isOffered(icon.value, now))
