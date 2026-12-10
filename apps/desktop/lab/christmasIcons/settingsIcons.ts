import type { AppIconChoice } from '../../src/renderer/shared/window/appIcons'

/*
 * What Settings offers in a frame of the lab, through its seam (vite.config.ts): the icons offered all year as main
 * has them, then the direction's Christmas set in place of main's six.
 */

const CHRISTMAS = new Set(['first-snow', 'silent-night', 'jumper', 'fireside', 'gingerbread', 'cocoa'])

let set: ReadonlyArray<AppIconChoice> = []

export const offerChristmas = (choices: ReadonlyArray<{ value: string; title: string; picture: string }>): void => {
  set = choices as ReadonlyArray<AppIconChoice>
}

export const labChoices = (all: ReadonlyArray<AppIconChoice>): ReadonlyArray<AppIconChoice> => [
  ...all.filter((one) => !CHRISTMAS.has(one.value)),
  ...set,
]
