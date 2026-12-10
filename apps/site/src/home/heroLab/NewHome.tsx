import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Bar } from '../../shared/Bar'
import { Footer } from '../../shared/footer/Footer'
import { Nav, NavSpace } from '../../shared/Nav'
import s from '../Home.module.css'
import { Story } from '../story/Story'
import { Carousel } from './features/Carousel'
import { Grid } from './features/Grid'
import { Index } from './features/Index'
import { Lead } from './features/Lead'
import { Rows } from './features/Rows'
import { Tabs } from './features/Tabs'
import { HeroB } from './HeroB'
import { LabBar, useLab } from './LabBar'

/*
 * PROTOTYPE (heroLab): the redesigned home page, at the root while the home
 * page as it was stands at /next (app/App.tsx). Its first screen as picked
 * (HeroB), its foot in the direction the lab's bar has on, then the features,
 * in the take it has on (features/), first in the page's main content; then
 * the story as it was, and the footer.
 */

const TAKE = { a: Grid, b: Lead, c: Tabs, d: Index, e: Carousel, f: Rows } as const

export function NewHome() {
  const lab = useLab()
  const Take = TAKE[lab.take]
  return (
    <div className={s.page} id="top" data-frame={lab.frame}>
      <Bar />
      <div className={s.narrow}>
        <Nav />
      </div>
      <HeroB
        foot={lab.foot}
        nav={
          <div className={s.narrow}>
            <NavSpace />
          </div>
        }
      />
      <Story before={<Take />} />
      <Footer />
      <LabBar {...lab} />
    </div>
  )
}
