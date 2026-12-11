import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Icon } from '@althar/ui/foundations'

import { Bar } from '../../shared/Bar'
import { Footer } from '../../shared/footer/Footer'
import { Nav, type NavLook, NavSpace } from '../../shared/Nav'
import s from '../Home.module.css'
import { GROUPS } from '../bodies/desktop/Connections'
import { Altitude } from '../story/Altitude'
import { Connect, End, Notch } from '../story/Story'
import st from '../story/Story.module.css'
import { AnyMark } from './Foot'
import { Grid } from './features/Grid'
import { HeroB } from './HeroB'
import { LabBar, type NavPick, useLab } from './LabBar'
import { Discord } from './sections/Discord'
import { Gallery } from './sections/Gallery'
import { Pocket } from './sections/Pocket'
import { Reviewed } from './sections/Reviewed'
import { COPY } from './Title'

/*
 * PROTOTYPE (heroLab): the redesigned home page, at the root while the home
 * page as it was stands at /next (app/App.tsx). Its first screen as picked
 * (HeroB), its download's menu of every system's build
 * (sections/DownloadMenu), the agents drifting by at its foot; then the
 * features (features/Grid), the phone app coming soon, its heading in the
 * layout the lab's bar has on (sections/Pocket), the review's graph, on the
 * paper or in the night as the bar has it (sections/Reviewed), the community
 * as one line (sections/Discord), and of the story as it was, the scenes kept: the
 * connections on the page's paper, the notch, the app's screens
 * (sections/Gallery) and the download; then the footer, saying the slogan.
 */

const SLOGAN = [COPY.title, COPY.beat] as const

/** The lab's nav, past the bar as it is: the lens at every width, in a look of its own. */
const LENS: Record<Exclude<NavPick, 'a'>, NavLook> = { b: 'lens', c: 'split', d: 'morph', e: 'ink' }

/** What it works with, as the old page lists it, and beside the agents any that speaks ACP, beside any MCP server any skill. */
const WORKS_WITH: typeof GROUPS = GROUPS.map((group) =>
  group.name === 'Agents'
    ? { ...group, items: [...group.items, { id: 'acp', name: 'Any agent that speaks ACP', mark: <AnyMark size={20} /> }] }
    : group.name === 'Everything else'
      ? { ...group, items: [...group.items, { id: 'skill', name: 'Any skill', mark: <Icon name="knowledge" size={20} /> }] }
      : group,
)

export function NewHome() {
  const lab = useLab()
  return (
    <div className={s.page} id="top">
      {lab.nav === 'a' ? (
        <>
          <Bar />
          <div className={s.narrow}>
            <Nav />
          </div>
        </>
      ) : (
        <Nav look={LENS[lab.nav]} />
      )}
      <HeroB
        nav={
          lab.nav === 'a' ? (
            <div className={s.narrow}>
              <NavSpace />
            </div>
          ) : (
            <NavSpace />
          )
        }
      />
      <main id="main" tabIndex={-1} className={st.story}>
        <Grid />
        <Pocket head={lab.pocket} />
        <Reviewed take={lab.review} />
        <Discord />
        <Connect paper groups={WORKS_WITH} />
        <Notch />
        <Gallery />
        <End />
        <Altitude />
      </main>
      <Footer statement={SLOGAN} small />
      <LabBar {...lab} />
    </div>
  )
}
