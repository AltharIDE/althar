/*
 * The icons the person can give Althar, as both the main process and Settings
 * know them; no Node here, so the window reads it too. Each is a picture in
 * resources/icons. Cobalt is the one Althar starts with, and what any choice
 * it can't show falls back to, a season's once it is over among them.
 */

export const APP_ICONS = [
  'cobalt',
  'cobalt-dark',
  'paper',
  'ink',
  'solid',
  'solid-dark',
  'first-snow',
  'silent-night',
  'jumper',
  'fireside',
  'gingerbread',
  'cocoa',
] as const
export type AppIcon = (typeof APP_ICONS)[number]
export const DEFAULT_APP_ICON: AppIcon = 'cobalt'

/** Christmas 2026's icons leave on 15 January 2027, at the start of that day where the person is. */
export const CHRISTMAS_ENDS = new Date(2027, 0, 15)

/** A season's icons, and the moment each is no longer offered or shown. */
const ENDS: Partial<Record<AppIcon, Date>> = {
  'first-snow': CHRISTMAS_ENDS,
  'silent-night': CHRISTMAS_ENDS,
  jumper: CHRISTMAS_ENDS,
  fireside: CHRISTMAS_ENDS,
  gingerbread: CHRISTMAS_ENDS,
  cocoa: CHRISTMAS_ENDS,
}

export const isAppIcon = (value: unknown): value is AppIcon =>
  typeof value === 'string' && (APP_ICONS as ReadonlyArray<string>).includes(value)

/** When a season's icon stops being offered; undefined for one offered always. */
export const endOf = (icon: AppIcon): Date | undefined => ENDS[icon]

/** The next moment after `now` a season's icons stop being offered, or undefined where none is to come. */
export const nextEnd = (now: Date = new Date()): Date | undefined =>
  Object.values(ENDS)
    .filter((ends) => ends.getTime() > now.getTime())
    .reduce<Date | undefined>((soonest, ends) => (soonest === undefined || ends < soonest ? ends : soonest), undefined)

/** An icon Althar offers and shows at `now`: any of them but a season's that is over. */
export const isOffered = (icon: AppIcon, now: Date = new Date()): boolean => {
  const ends = ENDS[icon]
  return ends === undefined || now.getTime() < ends.getTime()
}

/** What the Dock shows for what is kept: the icon where it is offered now, and Cobalt for anything else. */
export const shownIcon = (value: unknown, now: Date = new Date()): AppIcon =>
  isAppIcon(value) && isOffered(value, now) ? value : DEFAULT_APP_ICON
