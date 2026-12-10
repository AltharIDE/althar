/*
 * The directions for the Christmas set, each a whole set as Settings would offer it: Jumper and Fireside in every
 * one, as the person asked, then that direction's First snow and Silent night, and a red and a green take. Today's
 * is the six as main ships them, to hold the others against. The ids are the catalog's (draw/catalog.ts).
 */

export type DirectionId = 'today' | 'a' | 'b' | 'c' | 'd'

export interface Direction {
  readonly id: DirectionId
  /** Its key on the bar. */
  readonly key: string
  readonly name: string
  /** What it is, in a line. */
  readonly idea: string
  /** The set, in the order Settings shows it. */
  readonly icons: ReadonlyArray<string>
  /** The one the Settings frames show chosen. */
  readonly chosen: string
}

export const DIRECTIONS: ReadonlyArray<Direction> = [
  {
    id: 'today',
    key: '0',
    name: 'Today',
    idea: 'The six main ships, to hold the others against.',
    icons: ['first-snow', 'silent-night', 'jumper', 'fireside', 'gingerbread', 'cocoa'],
    chosen: 'jumper',
  },
  {
    id: 'a',
    key: 'A',
    name: 'Knitted',
    idea: 'One drawer of jumpers. Every icon on Jumper’s needles: First snow knitted, Jumper in red and in green.',
    icons: ['jumper', 'fireside', 'knit-snow', 'knit-night', 'cranberry', 'spruce'],
    chosen: 'knit-snow',
  },
  {
    id: 'b',
    key: 'B',
    name: 'Handmade',
    idea: 'Made at the kitchen table, each in a craft of its own: snow in cut paper, a cross-stitch sampler, a felt ornament.',
    icons: ['jumper', 'fireside', 'paper-snow', 'paper-night', 'sampler', 'felt'],
    chosen: 'paper-snow',
  },
  {
    id: 'c',
    key: 'C',
    name: 'Glass and light',
    idea: 'The mantelpiece at night: a snow globe, a red glass bauble, the mark as a tree strung with lights.',
    icons: ['jumper', 'fireside', 'globe', 'globe-night', 'bauble', 'tree'],
    chosen: 'globe',
  },
  {
    id: 'd',
    key: 'D',
    name: 'A pick',
    idea: 'The strongest of each, as one set: the jumpers in all three colours, and First snow and Silent night in cut paper.',
    icons: ['jumper', 'fireside', 'cranberry', 'spruce', 'paper-snow', 'paper-night'],
    chosen: 'cranberry',
  },
]

export const directionOf = (id: string | null | undefined): Direction => DIRECTIONS.find((one) => one.id === id) ?? DIRECTIONS[1]!
