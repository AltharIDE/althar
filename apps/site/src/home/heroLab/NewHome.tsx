import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Bar } from '../../shared/Bar'
import { Footer } from '../../shared/footer/Footer'
import { Nav, NavSpace } from '../../shared/Nav'
import s from '../Home.module.css'
import { Altitude } from '../story/Altitude'
import { Connect, End, Notch, ReviewScene } from '../story/Story'
import st from '../story/Story.module.css'
import { Grid } from './features/Grid'
import { HeroB } from './HeroB'
import { LabBar, useLab } from './LabBar'
import { Discord } from './sections/Discord'
import { Gallery } from './sections/Gallery'
import { Pocket } from './sections/Pocket'
import { Downloads } from './sections/Systems'
import { COPY } from './Title'

/*
 * PROTOTYPE (heroLab): the redesigned home page, at the root while the home
 * page as it was stands at /next (app/App.tsx). Its first screen as picked
 * (HeroB), the agents drifting by at its foot, and where it says the
 * systems it runs on in the spot the lab's bar has on (sections/Systems);
 * then the features (features/Grid), the phone app coming soon, as loud as
 * the hero (sections/Pocket), the community in the take the bar has on
 * (sections/Discord), and of the story as it was, the scenes kept: the review, the
 * connections on the page's paper, the notch, the app's screens
 * (sections/Gallery, with nothing tied to the scroll) and the download; then
 * the footer, saying the slogan.
 */

const SLOGAN = [COPY.title, COPY.beat] as const

export function NewHome() {
  const lab = useLab()
  return (
    <div className={s.page} id="top">
      <Bar />
      <div className={s.narrow}>
        <Nav />
      </div>
      <HeroB
        systems={lab.systems}
        nav={
          <div className={s.narrow}>
            <NavSpace />
          </div>
        }
      />
      <main id="main" tabIndex={-1} className={st.story}>
        <Grid />
        <Pocket />
        <Discord take={lab.discord} />
        <ReviewScene />
        <Connect paper />
        <Notch />
        <Gallery />
        <End {...(lab.systems === '5' ? { more: <Downloads /> } : {})} />
        <Altitude />
      </main>
      <Footer statement={SLOGAN} small />
      <LabBar {...lab} />
    </div>
  )
}
