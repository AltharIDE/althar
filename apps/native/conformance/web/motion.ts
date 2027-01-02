/*
 * The motion of a story (README, `motion.json`), from what the page's clock measured (motionInPage.ts): when the
 * samples are taken, and each thing that moved turned into the README's values, relative to where it settles.
 */

import { type Box, type Motion, type MotionItem, type MotionValues, relativeTo, round } from '../compare/case'
import type { MotionItem as Measured, MotionOutcome, MotionPlan, MotionRow } from './motionInPage'

/** When to sample: these times after the trigger, then every half second until nothing moves, for five seconds at most. */
export const motionPlan: MotionPlan = {
  times: [0, 16, 33, 50, 75, 100, 150, 200, 300, 400, 500, 700, 1000],
  every: 500,
  cap: 5000,
  frame: 1000 / 60,
  patience: 5000,
}

/** What a node of the motion page's tree is, for the words: its role and name. */
export interface NodeWords {
  readonly role: string
  readonly name: string
}

const centre = (box: Box) => ({ x: box.x + box.width / 2, y: box.y + box.height / 2 })
const scaleOf = (matrix: MotionRow['matrix']) => Math.hypot(matrix[0], matrix[1])
const three = (value: number) => Math.round(value * 1000) / 1000
const four = (value: number) => Math.round(value * 10000) / 10000

/*
 * The file: each sample's time, and for each thing drawn at it, its values. A node is named by its index into the
 * case's nodes (`nodeOf` finds it from the mark the page gave it), anything else by its part. Translation and scale
 * are read from the painted box against the box it settles in, so they hold what an ancestor's transform does as
 * well as its own; a pseudo-element, which has no box to read, has them from its own transform, and anything that
 * turns has its scale from its own transform too, since a turned box's bounds grow.
 */
export const motionFile = (
  outcome: MotionOutcome,
  measured: readonly Measured[],
  nodeOf: (mark: number) => { index: number; words: NodeWords } | null,
  root: Box,
  treeDiffers: boolean,
): Motion => {
  const keyed = measured.map((item) => {
    const node = item.stays ? nodeOf(item.mark) : null
    const key = node ? { index: node.index } : { part: item.part }
    const named: MotionItem = node
      ? { index: node.index, role: node.words.role, name: node.words.name }
      : { part: item.part, what: item.what, ...(item.stays ? {} : { gone: true }) }
    const drawn = item.rows.filter((row): row is MotionRow => row !== null)
    const turns = drawn.some((row) => Math.abs(row.rotate - item.rest.rotate) > 0.01)
    const colours = new Set(drawn.map((row) => row.color)).size > 1
    const backgrounds = new Set(drawn.map((row) => row.background)).size > 1
    return { item, key, named, turns, colours, backgrounds }
  })
  const valuesOf = ({ item, key, turns, colours, backgrounds }: (typeof keyed)[number], row: MotionRow): MotionValues => {
    const rest = item.rest
    let dx = 0
    let dy = 0
    let scale = 1
    if (row.box && rest.box) {
      const here = centre(row.box)
      const there = centre(rest.box)
      dx = here.x - there.x
      dy = here.y - there.y
      if (rest.box.width > 0) scale = row.box.width / rest.box.width
      else if (rest.box.height > 0) scale = row.box.height / rest.box.height
    } else {
      dx = row.matrix[4] - rest.matrix[4]
      dy = row.matrix[5] - rest.matrix[5]
    }
    if (!row.box || turns) scale = scaleOf(rest.matrix) > 0 ? scaleOf(row.matrix) / scaleOf(rest.matrix) : 1
    return {
      ...key,
      opacity: three(row.opacity),
      dx: round(dx),
      dy: round(dy),
      scale: four(scale),
      ...(row.box ? { box: relativeTo(row.box, root) } : {}),
      ...(turns ? { rotate: round(row.rotate) } : {}),
      ...(colours ? { color: row.color } : {}),
      ...(backgrounds ? { background: row.background } : {}),
    }
  }
  return {
    trigger: outcome.trigger,
    frame: three(motionPlan.frame),
    settled: outcome.settled,
    ...(outcome.infinite > 0 ? { infinite: outcome.infinite } : {}),
    ...(outcome.impatient.length > 0 ? { impatient: outcome.impatient } : {}),
    ...(treeDiffers ? { treeDiffers } : {}),
    items: keyed.map(({ named }) => named),
    ...(outcome.interactions.length > 0 ? { interactions: outcome.interactions } : {}),
    samples: outcome.times.map((t, at) => ({
      t,
      nodes: keyed.flatMap((one) => {
        const row = one.item.rows[at]
        return row ? [valuesOf(one, row)] : []
      }),
    })),
  }
}
