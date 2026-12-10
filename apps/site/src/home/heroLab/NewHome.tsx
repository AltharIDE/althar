import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Bar } from '../../shared/Bar'
import { Footer } from '../../shared/footer/Footer'
import { Nav, NavSpace } from '../../shared/Nav'
import s from '../Home.module.css'
import { Story } from '../story/Story'
import { Cards } from './features/Cards'
import { Checklist } from './features/Checklist'
import { Grid } from './features/Grid'
import { Rows } from './features/Rows'
import { Swaps } from './features/Swaps'
import { Tabs } from './features/Tabs'
import { Thumbs } from './features/Thumbs'
import { Tiers } from './features/Tiers'
import { HeroB } from './HeroB'
import { LabBar, useLab } from './LabBar'

/*
 * PROTOTYPE (heroLab): the redesigned home page, at the root while the home
 * page as it was stands at /next (app/App.tsx). Its first screen as picked
 * (HeroB), its foot in the direction the lab's bar has on, then the features,
 * in the take it has on (features/), first in the page's main content; then
 * the story as it was, and the footer.
 */

const TAKE = { a: Grid, b: Cards, c: Checklist, d: Tabs, e: Rows, f: Tiers, g: Swaps, h: Thumbs } as const

export function NewHome() {
  const lab = useLab()
  const Take = TAKE[lab.take]
  return (
    <div className={s.page} id="top">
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
