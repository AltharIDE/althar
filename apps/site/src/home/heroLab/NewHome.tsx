import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Icon } from '@althar/ui/foundations'

import { Footer } from '../../shared/footer/Footer'
import { Nav, NavSpace } from '../../shared/Nav'
import s from '../Home.module.css'
import { GROUPS } from '../bodies/desktop/Connections'
import { Altitude } from '../story/Altitude'
import { Connect, End } from '../story/Story'
import st from '../story/Story.module.css'
import { AnyMark } from './Foot'
import { Grid } from './features/Grid'
import { HeroB } from './HeroB'
import { Canvas } from './canvas/Canvas'
import { Community, type CommunityKind } from './community/Community'
import { LabBar, type CommunityPick, type TexturePick, useLab } from './LabBar'
import { Gallery } from './sections/Gallery'
import { Pocket } from './sections/Pocket'
import { Reach } from './reach/Reach'
import { Reviewed } from './sections/Reviewed'
import { Join, Texture, type TextureKind } from './sections/Texture'
import { COPY } from './Title'

/*
 * PROTOTYPE (heroLab): the redesigned home page, at the root while the home
 * page as it was stands at /next (app/App.tsx). Its first screen as picked
 * (HeroB), its download's menu of every system's build
 * (sections/DownloadMenu), the agents drifting by at its foot; then the
 * features (features/Grid), the phone app coming soon (sections/Pocket),
 * the review's graph on the paper, its three steps drawn under it
 * (sections/Reviewed), the community, five ways on the lab's bar
 * (community/Community), the
 * connections on the page's paper (the story's, its lead cut to a line),
 * where Althar stays in reach on the system the page is read on
 * (reach/Reach), the app's screens (sections/Gallery) and the download;
 * then the footer, saying the slogan. Under the sections from the features
 * to the screens, the texture the bar has on (sections/Texture); over it
 * all, the nav, the lens's row (Nav's morph).
 */

const SLOGAN = [COPY.title, COPY.beat] as const

/** What connecting does, in a line as long as its heading: the list under it names them all. */
const CONNECT_LEAD = 'Connect each once, and every agent can use it.'
/** The lab's texture, by its key. */
const TEXTURE: Record<TexturePick, TextureKind> = { f: 'plain', g: 'grain', h: 'rules', i: 'folio' }
/** The community's section, by its key. */
const COMMUNITY: Record<CommunityPick, CommunityKind> = { a: 'line', b: 'channels', c: 'shipped', d: 'cursors', e: 'hours' }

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
  const texture = TEXTURE[lab.texture]
  return (
    <div className={s.page} id="top">
      <Nav look="morph" />
      <HeroB nav={<NavSpace />} />
      <main id="main" tabIndex={-1} className={st.story}>
        <Texture kind={texture}>
          <Join kind={texture} n={1} name="Design" />
          <Canvas />
          <Join kind={texture} n={2} name="Features" />
          <Grid />
          <Join kind={texture} n={3} name="Phone" />
          <Pocket />
          <Join kind={texture} n={4} name="Review" />
          <Reviewed />
          <Join kind={texture} n={5} name="Community" />
          <Community kind={COMMUNITY[lab.community]} />
          <Join kind={texture} n={6} name="Connections" />
          <Connect paper groups={WORKS_WITH} lead={CONNECT_LEAD} />
          <Join kind={texture} n={7} name="Notch" />
          <Reach system={lab.system} />
          <Join kind={texture} n={8} name="Inside" />
          <Gallery />
        </Texture>
        <End />
        <Altitude />
      </main>
      <Footer statement={SLOGAN} small />
      <LabBar {...lab} />
    </div>
  )
}
