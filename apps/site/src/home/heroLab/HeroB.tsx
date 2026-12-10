import '@fontsource/instrument-serif/400.css'

import { CopyButton } from '@althar/ui/primitives'
import type { ReactNode } from 'react'

import { INSTALL } from '../../content/facts'
import { OsMark } from '../../shared/OsMark'
import { SCREENS } from '../bodies/desktop/screens/list'
import one from '../bodies/desktop/screens/project-home-whole-1x.webp'
import two from '../bodies/desktop/screens/project-home-whole-2x.webp'
import { Actions } from './Actions'
import { COPY, Title } from './Title'
import { KM } from '../story/Altitude'
import s from './HeroB.module.css'

/*
 * PROTOTYPE (heroLab), direction B, "Plate": set like a page of a good
 * book. The headline in the serif, the line and the buttons under it; beside
 * them the app as it is, a still screenshot of a project (the brand pack's),
 * running off the page's right edge, with a caption under it as a plate
 * has. Along the foot, over a hairline, where it runs and how to install it.
 */

const SYSTEMS = [
  { id: 'mac', name: 'macOS' },
  { id: 'linux', name: 'Linux' },
  { id: 'windows', name: 'Windows' },
] as const

const PROJECT = SCREENS.find((x) => x.file === 'project-home')!

export function HeroB({ nav }: { nav?: ReactNode }) {
  return (
    <header className={s.hero} data-km={KM.hero}>
      {nav}
      <div className={s.inner}>
        <div className={s.grid}>
          <div className={s.copy}>
            <Title className={s.title} />
            <p className={s.line}>{COPY.line}</p>
            <Actions className={s.actions} shape="key" />
          </div>
          <figure className={s.plate}>
            <div className={s.frame}>
              <img src={one} srcSet={`${one} 1x, ${two} 2x`} width={1680} height={1010} alt={PROJECT.alt} />
            </div>
            <figcaption>
              <span className={s.fig}>Fig. 1</span>
              <span>
                <b>{PROJECT.name}.</b> {PROJECT.line}
              </span>
            </figcaption>
          </figure>
        </div>
        <div className={s.foot}>
          <p className={s.fact}>
            <span className={s.label}>Runs on</span>
            {SYSTEMS.map((x) => (
              <span key={x.id} className={s.system}>
                <OsMark id={x.id} size={15} />
                {x.name}
              </span>
            ))}
          </p>
          <div className={s.fact}>
            <span className={s.label}>Install</span>
            <code>
              <span aria-hidden="true">$ </span>
              {INSTALL.brew}
            </code>
            <span className="ch-root">
              <CopyButton value={INSTALL.brew} ghost />
            </span>
          </div>
        </div>
      </div>
    </header>
  )
}
