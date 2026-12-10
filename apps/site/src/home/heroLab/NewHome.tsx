import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Bar } from '../../shared/Bar'
import { Footer } from '../../shared/footer/Footer'
import { Nav, NavSpace } from '../../shared/Nav'
import s from '../Home.module.css'
import { Story } from '../story/Story'
import { FeaturesLab } from './features/FeaturesLab'
import { HeroB } from './HeroB'

/*
 * PROTOTYPE (heroLab): the redesigned home page, at the root while the home
 * page as it was stands at /next (app/App.tsx). Its first screen as picked
 * (HeroB, the spec sheet at its foot), then the features, in the concepts the
 * lab's bar swaps (features/), first in the page's main content; then the
 * story as it was, and the footer.
 */

export function NewHome() {
  return (
    <div className={s.page} id="top">
      <Bar />
      <div className={s.narrow}>
        <Nav />
      </div>
      <HeroB
        nav={
          <div className={s.narrow}>
            <NavSpace />
          </div>
        }
      />
      <Story before={<FeaturesLab />} />
      <Footer />
    </div>
  )
}
