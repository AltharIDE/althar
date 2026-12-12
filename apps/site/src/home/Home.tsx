import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Footer } from '../shared/footer/Footer'
import { Nav, NavSpace } from '../shared/Nav'
import { Altitude } from './altitude/Altitude'
import { Canvas } from './canvas/Canvas'
import { Community } from './community/Community'
import { Connections } from './connections/Connections'
import { End } from './end/End'
import { Grid } from './features/Grid'
import { Gallery } from './gallery/Gallery'
import { Hero } from './hero/Hero'
import { COPY } from './hero/Title'
import s from './Home.module.css'
import { Pocket } from './phone/Pocket'
import { Reach } from './reach/Reach'
import { Reviewed } from './review/Reviewed'
import { Join, Rules } from './rules/Rules'

/*
 * The home page, top to bottom: the first screen (hero/), the app live in
 * Aurora's light; then, drawn as a sheet with each section's number at its
 * head (rules/), design on a canvas (canvas/), the features (features/),
 * the phone app coming soon (phone/), the review (review/), the community
 * (community/), what Althar works with (connections/), where it stays in
 * reach on the system the page is read on (reach/) and the app's screens
 * (gallery/); then the download (end/) and the footer, saying the slogan.
 * Over it all, the nav, a row across the top that gathers into the lens
 * once read on, and in the corner the way down, counted (altitude/).
 */

const SLOGAN = [COPY.title, COPY.beat] as const

export function Home() {
  return (
    <div className={s.page} id="top">
      <Nav look="morph" />
      <Hero nav={<NavSpace />} />
      <main id="main" tabIndex={-1} className={s.main}>
        <Rules>
          <Join n={1} name="Design" />
          <Canvas />
          <Join n={2} name="Features" />
          <Grid />
          <Join n={3} name="Phone" />
          <Pocket />
          <Join n={4} name="Review" />
          <Reviewed />
          <Join n={5} name="Community" />
          <Community />
          <Join n={6} name="Connections" />
          <Connections />
          <Join n={7} name="In reach" />
          <Reach />
          <Join n={8} name="Inside" />
          <Gallery />
        </Rules>
        <End />
        <Altitude />
      </main>
      <Footer statement={SLOGAN} small />
    </div>
  )
}
