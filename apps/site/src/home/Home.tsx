import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Footer } from '../shared/footer/Footer'
import { Bar } from '../shared/Bar'
import { Nav, NavSpace } from '../shared/Nav'
import s from './Home.module.css'
// PROTOTYPE: three directions for the first screen in place of Hero, with a bar to swap them (heroLab/).
import { HeroLab } from './heroLab/HeroLab'
import { Story } from './story/Story'

/*
 * The developer page, in daylight: its own bar across the top (shared/Bar; on
 * a phone, the site's nav and its menu), the first screen with the flat orrery
 * (Hero), the product told scene by scene as you scroll (story/), and the
 * footer (shared/footer).
 */

export function Home() {
  return (
    <div className={s.page} id="top">
      <Bar />
      <div className={s.narrow}>
        <Nav />
      </div>
      <HeroLab
        nav={
          <div className={s.narrow}>
            <NavSpace />
          </div>
        }
      />
      <Story />
      <Footer />
    </div>
  )
}
