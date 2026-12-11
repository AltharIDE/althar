import { useRef } from 'react'

import { cx } from '../../../lib/cx'
import { KM } from '../../story/Altitude'
import st from '../../story/Story.module.css'
import type { IsoStyle } from './Iso'
import { ReviewGraph, useBeat } from './ReviewGraph'
import r from './Reviewed.module.css'
import { Steps, type StepsLook } from './Steps'

/*
 * PROTOTYPE (heroLab): copy and pasting, no more, as picked (round sixteen's
 * Graph, round nineteen's Paper): one task's step graph, drawn in the
 * features' language on the page's paper, on a flat tint as the features'
 * drawings are, playing round on its own clock while it's in view
 * (ReviewGraph), with nothing tied to the scroll. What the graph shows is
 * said again in three steps (Steps), four ways, on the section's clock, the
 * graph's: under it, or, Beside, stacked by the heading.
 */

export function Reviewed({ look, drawn }: { look: StepsLook; drawn: IsoStyle }) {
  const clock = useRef<HTMLDivElement>(null)
  const at = useBeat(clock)
  const words = (
    <div className={r.words}>
      <h2 id="review-h" className={cx(st.title, r.title)}>
        Copy and pasting. <b>No more.</b>
      </h2>
      <p className={r.lead}>
        Every change is reviewed by a model from another lab and fixed until it’s clean, the two agents handing it back and forth
        themselves.
      </p>
    </div>
  )
  return (
    <section id="review" className={cx(st.scene, r.review)} aria-labelledby="review-h" data-km={KM.review}>
      <div className={st.wrap}>
        {look === '4' ? (
          <div className={r.beside}>
            {words}
            <Steps look={look} at={at} drawn={drawn} />
          </div>
        ) : (
          words
        )}
        <div ref={clock} className={r.frame}>
          <ReviewGraph tone="light" at={at} />
        </div>
        {look !== '4' && <Steps look={look} at={at} drawn={drawn} />}
      </div>
    </section>
  )
}
