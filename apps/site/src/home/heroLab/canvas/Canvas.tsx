import { cx } from '../../../lib/cx'
import pk from '../sections/Pocket.module.css'
import c from './Canvas.module.css'
import { Wall } from './Wall'

/*
 * PROTOTYPE (heroLab): a section for design, right after the hero, as picked
 * (round twenty-four's Wall): the canvases a project's agents draw, beside
 * the conversation, that you point at, say what you think of and pick from,
 * laid out as a wall of boards round the heading. Its words are a
 * placeholder, as the hero's line is.
 */

const SOON = 'Canvases'
const LINE =
  'Your agents draw the page, the mockup or three directions to choose from, right beside the conversation. Point at a spot and say what you’d change, or pick one, and it’s drawn again.'

/** The section's heading: the pill, the words and the line, standing in the middle of the wall. */
function Head() {
  return (
    <div className={cx(pk.head, c.head)}>
      <p className={pk.soon}>
        <i aria-hidden="true" />
        {SOON}
      </p>
      <h2 id="canvas-h" className={pk.title}>
        The IDE for <em>creative folks.</em>
      </h2>
      <p className={pk.line}>{LINE}</p>
    </div>
  )
}

export function Canvas() {
  return (
    <section id="canvas" className={cx(pk.pocket, c.canvas)} aria-labelledby="canvas-h">
      <div className={pk.wrap}>
        <Wall head={<Head />} />
      </div>
    </section>
  )
}
