import { cx } from '../../../lib/cx'
import pk from '../sections/Pocket.module.css'
import c from './Canvas.module.css'
import { Float } from './Float'
import { Point } from './Point'
import { Wall } from './Wall'

/*
 * PROTOTYPE (heroLab): a section for design, three ways on the lab's bar
 * (Canvas, Point, Wall): the canvases a project's agents draw, beside the
 * conversation, that you point at, say what you think of and pick from. Its
 * words are a placeholder, as the hero's line is.
 */

export type CanvasLook = 'float' | 'point' | 'wall'

const SOON = 'Canvases'
const LINE =
  'Your agents draw the page, the mockup or three directions to choose from, right beside the conversation. Point at a spot and say what you’d change, or pick one, and it’s drawn again.'

/** The section's heading: the pill, the words and the line. */
export function Head({ className }: { className?: string }) {
  return (
    <div className={cx(pk.head, className)}>
      <p className={pk.soon}>
        <i aria-hidden="true" />
        {SOON}
      </p>
      <h2 id="canvas-h" className={pk.title}>
        Point at it. <em>Say what you think.</em>
      </h2>
      <p className={pk.line}>{LINE}</p>
    </div>
  )
}

export function Canvas({ look }: { look: CanvasLook }) {
  return (
    <section id="canvas" className={cx(pk.pocket, c.canvas)} aria-labelledby="canvas-h">
      <div className={pk.wrap}>
        {look !== 'wall' && <Head />}
        {look === 'float' && <Float />}
        {look === 'point' && <Point />}
        {look === 'wall' && <Wall head={<Head className={c.inWall} />} />}
      </div>
    </section>
  )
}
