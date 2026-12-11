import { Icon } from '@althar/ui/foundations'
import { useRef } from 'react'

import { cx } from '../../../lib/cx'
import { CanvasScreen } from '../../bodies/desktop/CanvasScreen'
import { SCREENS } from '../../bodies/desktop/screens/list'
import { KM } from '../../story/Altitude'
import canvasStill from '../../story/canvas-signin.webp'
import st from '../../story/Story.module.css'
import x from './Gallery.module.css'

/*
 * PROTOTYPE (heroLab): the app's real screens, as the story's gallery shows
 * them (story/Story.tsx Screens), with nothing tied to the page's scroll: one
 * row running off the right edge, moved as any row is (a swipe, a trackpad,
 * the arrows by the heading), each screen snapping into place.
 */

const FILES = import.meta.glob<string>('../../bodies/desktop/screens/*-920h.webp', { eager: true, query: '?url', import: 'default' })
const screen = (file: string) => FILES[`../../bodies/desktop/screens/${file}-920h.webp`] ?? ''

export function Gallery() {
  const row = useRef<HTMLUListElement>(null)
  const by = (way: 1 | -1) => {
    const el = row.current
    const card = el?.querySelector('li')
    if (!el || !card) return
    el.scrollBy({
      left: way * (card.getBoundingClientRect().width + 24),
      behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth',
    })
  }
  return (
    <section id="gallery" className={cx(st.scene, x.gallery)} aria-labelledby="gallery-h" data-km={KM.gallery}>
      <div className={cx(st.wrap, x.top)}>
        <div className={x.head}>
          <h2 id="gallery-h" className={st.title}>
            Take a peek <b>inside.</b>
          </h2>
          <p className={st.lead}>Real screens from the app, on its demo projects.</p>
        </div>
        <div className={x.arrows}>
          <button type="button" className={x.arrow} aria-label="Back" onClick={() => by(-1)}>
            <Icon name="chevronL" size={16} />
          </button>
          <button type="button" className={x.arrow} aria-label="Next" onClick={() => by(1)}>
            <Icon name="chevron" size={16} />
          </button>
        </div>
      </div>
      <ul ref={row} className={x.row}>
        {SCREENS.map((s) => (
          <li key={s.file}>
            <figure className={x.shot}>
              <div className={cx(st.frame, x.frame)}>
                {s.file === 'canvas' ? (
                  <>
                    <div className={x.live}>
                      <CanvasScreen label={s.alt} />
                    </div>
                    <img className={x.still} src={canvasStill} alt={s.alt} loading="lazy" />
                  </>
                ) : (
                  <img src={screen(s.file)} alt={s.alt} loading="lazy" />
                )}
              </div>
              <figcaption>
                <b>{s.name}</b>
                <span>{s.line}</span>
              </figcaption>
            </figure>
          </li>
        ))}
      </ul>
    </section>
  )
}
