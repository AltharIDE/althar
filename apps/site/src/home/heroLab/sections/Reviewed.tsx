import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'

import { cx } from '../../../lib/cx'
import { LightUnder } from '../../../shared/LightUnder'
import { KM } from '../../story/Altitude'
import st from '../../story/Story.module.css'
import { type GraphTone, ReviewGraph } from './ReviewGraph'
import r from './Reviewed.module.css'

/*
 * PROTOTYPE (heroLab): copy and pasting, no more, as picked (round sixteen's
 * Graph): one task's step graph, drawn in the features' language and playing
 * round on its own clock while it's in view (ReviewGraph), with nothing tied
 * to the scroll. Where the page might go dark, four ways, the lab's bar
 * picking one (6 to 9). 6, Paper: on the page's paper, the graph on a flat
 * tint as the features' drawings are. 7, Band: the section a band of the
 * night, edge to edge. 8, Night: the whole page goes dark while the section
 * is in the middle of the window, and comes back to the paper as you go on:
 * a fade on a clock, not on the scroll. 9, Island: the night as a panel in
 * the paper, the size of the page's measure.
 */

export type ReviewTake = '6' | '7' | '8' | '9'

const FACTS = [
  { title: 'Another lab reviews it', body: 'Claude’s work is read by GPT or Gemini, theirs by Claude, or any of it by an open model.' },
  { title: 'Fixed until it’s clean', body: 'The lead settles every finding, then the review goes round again, your criteria in hand.' },
  { title: 'Then it reaches you', body: 'A pull request with its checks passed, each finding kept at its line with what was done.' },
]

/** Whether the middle of the window is inside `box`, while `on`: the night falls while it is. */
function useMiddle(box: React.RefObject<Element | null>, on: boolean) {
  const [inside, setInside] = useState(false)
  useEffect(() => {
    const el = box.current
    if (!el || !on) return
    const io = new IntersectionObserver(([e]) => setInside(Boolean(e?.isIntersecting)), { rootMargin: '-46% 0px -46% 0px' })
    io.observe(el)
    return () => io.disconnect()
  }, [box, on])
  return on && inside
}

/** Whether the page has run its script: the night is put over the whole page only then. */
function useMounted() {
  const [mounted, setMounted] = useState(false)
  useEffect(() => {
    const t = window.setTimeout(() => setMounted(true), 0)
    return () => window.clearTimeout(t)
  }, [])
  return mounted
}

function Body({ tone }: { tone: GraphTone }) {
  return (
    <>
      <div className={r.words}>
        <h2 id="review-h" className={cx(st.title, r.title)}>
          Copy and pasting. <b>No more.</b>
        </h2>
        <p className={r.lead}>
          Every change is reviewed by a model from another lab and fixed until it’s clean, the two agents handing it back and forth
          themselves.
        </p>
      </div>
      <div className={r.frame}>
        <ReviewGraph tone={tone} />
      </div>
      <ul className={r.facts}>
        {FACTS.map((f) => (
          <li key={f.title}>
            <b>{f.title}</b>
            <span>{f.body}</span>
          </li>
        ))}
      </ul>
    </>
  )
}

export function Reviewed({ take }: { take: ReviewTake }) {
  const box = useRef<HTMLElement>(null)
  const night = useMiddle(box, take === '8')
  const mounted = useMounted()
  const dark = take === '7' || take === '9' || night
  return (
    <section
      ref={box}
      id="review"
      className={cx(st.scene, r.review, take === '7' && r.band, take === '8' && r.night, take === '9' && r.island)}
      data-dark={dark || undefined}
      aria-labelledby="review-h"
      data-km={KM.review}
    >
      {take === '7' && <LightUnder tone="ink" />}
      {/* The night over the whole page, under the section, fading in while the section has the window's middle; the nav goes graphite on it. */}
      {take === '8' &&
        mounted &&
        createPortal(
          <div className={r.dusk} data-on={night || undefined} aria-hidden="true">
            {night && <LightUnder tone="ink" className={r.duskUnder} />}
          </div>,
          document.body,
        )}
      <div className={st.wrap}>
        {take === '9' ? (
          <div className={r.panel}>
            <LightUnder tone="ink" />
            <Body tone="dark" />
          </div>
        ) : (
          <Body tone={dark ? 'dark' : 'light'} />
        )}
      </div>
    </section>
  )
}
