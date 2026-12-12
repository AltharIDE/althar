import { cx } from '../../lib/cx'
import { KM } from '../altitude/Altitude'
import pk from '../phone/Pocket.module.css'
import c from './Canvas.module.css'
import { Wall } from './Wall'

/*
 * A section for design, right after the hero: the canvases a project's agents draw, beside
 * the conversation, that you point at, say what you think of and pick from,
 * laid out as a wall of boards round the heading. Its words are a
 * placeholder, as the hero's line is.
 */

const LINE =
  'Your agents draw the page, the mockup or three directions to choose from, right beside the conversation. Point at a spot and say what you’d change, or pick one, and it’s drawn again.'

/** The section's heading: the words and the line, standing in the middle of the wall. */
function Head() {
  return (
    <div className={cx(pk.head, c.head)}>
      <h2 id="canvas-h" className={pk.title}>
        A home for <em>creative folks.</em>
      </h2>
      <p className={pk.line}>{LINE}</p>
    </div>
  )
}

export function Canvas() {
  return (
    <section id="canvas" className={cx(pk.pocket, c.canvas)} aria-labelledby="canvas-h" data-km={KM.design}>
      <div className={pk.wrap}>
        <Wall head={<Head />} />
      </div>
    </section>
  )
}
