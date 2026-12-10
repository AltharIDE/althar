import cocoa from '../../../resources/icons/cocoa.png'
import fireside from '../../../resources/icons/fireside.png'
import firstSnow from '../../../resources/icons/first-snow.png'
import gingerbread from '../../../resources/icons/gingerbread.png'
import jumper from '../../../resources/icons/jumper.png'
import silentNight from '../../../resources/icons/silent-night.png'
import { felt } from './felt'
import { bauble, nightGlobe, snowGlobe, tree } from './glass'
import { cranberry, nightKnit, snowKnit, spruce } from './knits'
import { paperNight, paperSnow } from './paper'
import { sampler } from './stitch'

/*
 * Every Christmas icon the lab draws or keeps, by key: its name as Settings would say it, and its picture, either the
 * PNG main ships or a drawing.
 */

export interface Drawing {
  readonly key: string
  readonly name: string
  /** What it is, in a line, for the lab's captions. */
  readonly idea: string
  /** The PNG main ships, for one kept as it is. */
  readonly shipped?: string
  readonly draw?: () => string
}

export const CATALOG: ReadonlyArray<Drawing> = [
  // As main ships them.
  { key: 'first-snow', name: 'First snow', idea: 'As shipped', shipped: firstSnow },
  { key: 'silent-night', name: 'Silent night', idea: 'As shipped', shipped: silentNight },
  { key: 'jumper', name: 'Jumper', idea: 'Kept as it is: the bar the rest are held to', shipped: jumper },
  { key: 'fireside', name: 'Fireside', idea: 'Kept as it is: Jumper in charcoal', shipped: fireside },
  { key: 'gingerbread', name: 'Gingerbread', idea: 'As shipped', shipped: gingerbread },
  { key: 'cocoa', name: 'Cocoa', idea: 'As shipped', shipped: cocoa },
  // Knitted.
  { key: 'knit-snow', name: 'First snow', idea: 'Snow falling on Jumper’s cobalt and lying along its hem', draw: snowKnit },
  { key: 'knit-night', name: 'Silent night', idea: 'The same snow on midnight blue, a gold star knitted over the tip', draw: nightKnit },
  { key: 'cranberry', name: 'Cranberry', idea: 'Jumper in red: green rules and snowflakes for the trees', draw: cranberry },
  { key: 'spruce', name: 'Spruce', idea: 'Jumper in green: red rules and a row of trees', draw: spruce },
  // Handmade.
  {
    key: 'paper-snow',
    name: 'First snow',
    idea: 'Cut paper: the mark standing in a snowy valley, snow on its peak, paper flakes falling',
    draw: paperSnow,
  },
  { key: 'paper-night', name: 'Silent night', idea: 'The same valley at night, a lamp lit in the bore', draw: paperNight },
  {
    key: 'sampler',
    name: 'Sampler',
    idea: 'Cross-stitched on linen: the mark in red, a border and two small trees in green, a gold knot for the point',
    draw: sampler,
  },
  {
    key: 'felt',
    name: 'Evergreen',
    idea: 'A felt ornament hung from a ribbon: the mark cut from cream felt, sewn on green in red thread, a red button for the point',
    draw: felt,
  },
  // Glass and light.
  {
    key: 'globe',
    name: 'First snow',
    idea: 'A snow globe on a red base: the mark standing in cobalt water, snow settling',
    draw: snowGlobe,
  },
  { key: 'globe-night', name: 'Silent night', idea: 'The snow globe at night, a lamp lit in the bore', draw: nightGlobe },
  { key: 'bauble', name: 'Bauble', idea: 'A red glass bauble with the mark painted on it, hung on green velvet', draw: bauble },
  {
    key: 'tree',
    name: 'Tannenbaum',
    idea: 'The mark as a tree: green, strung with lights, a star on its tip and a red bauble in its bore',
    draw: tree,
  },
]

export const drawingOf = (key: string): Drawing => {
  const one = CATALOG.find((each) => each.key === key)
  if (one === undefined) throw new Error(`No icon "${key}" in the lab`)
  return one
}
