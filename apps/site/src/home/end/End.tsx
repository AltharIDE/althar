import { useRef } from 'react'

import { LINKS } from '../../content/facts'
import { useDownload } from '../../lib/download'
import { LightUnder } from '../../shared/LightUnder'
import { KM } from '../altitude/Altitude'
import { useScrolled } from '../bodies/kit/scroll'
import p from '../Home.module.css'
import s from './End.module.css'

/*
 * The download, on cobalt: the two lines and the two buttons in the middle,
 * Aurora's light along the foot rising as the section comes in (scroll.ts
 * writes its --p), its blocks brightening each on a beat of its own.
 */

const LINE = ['The craft of a paid app.', 'The freedom of open source.'] as const

/** The light's blocks along the foot, each brightening on its own beat. */
const BLOCKS = [1, 2, 3, 4, 5] as const

export function End() {
  const box = useRef<HTMLElement>(null)
  const download = useDownload()
  useScrolled(box, { enter: true })
  return (
    <section ref={box} id="end" className={s.end} aria-label="Download Althar" data-km={KM.end}>
      <LightUnder tone="light" className={s.under} />
      <div className={s.aurora} aria-hidden="true">
        <i />
        {BLOCKS.map((b) => (
          <i key={b} className={s.block} data-block={b} />
        ))}
      </div>
      <div className={p.wrap}>
        <p className={s.line}>
          {LINE[0]}
          <br />
          <b>{LINE[1]}</b>
        </p>
        <div className={s.ctas}>
          <a className={s.get} href={download.href}>
            {download.pending ? 'Download' : download.label}
          </a>
          <a className={s.star} href={LINKS.repo}>
            Star on GitHub
          </a>
        </div>
      </div>
    </section>
  )
}
