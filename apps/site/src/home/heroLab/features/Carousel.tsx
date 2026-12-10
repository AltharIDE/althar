import { Icon } from '@althar/ui/foundations'
import { useRef } from 'react'

import { Anim } from './Anim'
import { ALL, ANIMS } from './anims'
import x from './Carousel.module.css'
import { Head } from './Head'

/*
 * PROTOTYPE (heroLab), features, E, "Carousel": the twelve in one row that
 * runs off the right edge, a little over three in view, scrolled as the page
 * is (a swipe, a trackpad, the arrows by the heading), each card snapping
 * into place. Nothing moves the row on its own.
 */

export function Carousel() {
  const row = useRef<HTMLUListElement>(null)
  const by = (way: 1 | -1) => {
    const el = row.current
    const card = el?.querySelector('li')
    if (!el || !card) return
    el.scrollBy({
      left: way * (card.getBoundingClientRect().width + 20),
      behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth',
    })
  }

  return (
    <section className={x.section} aria-labelledby="carousel-h">
      <div className={x.top}>
        <Head id="carousel-h" over="Features" title="Everything around the work," beat="looked after." start />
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
        {ALL.map((id) => (
          <li key={id} className={x.card}>
            <Anim id={id} />
            <h3 className={x.name}>{ANIMS[id].name}</h3>
            <p className={x.line}>{ANIMS[id].line}</p>
          </li>
        ))}
      </ul>
    </section>
  )
}
