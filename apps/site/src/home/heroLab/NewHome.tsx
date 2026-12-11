import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Icon } from '@althar/ui/foundations'

import { Footer } from '../../shared/footer/Footer'
import { Nav, NavSpace } from '../../shared/Nav'
import s from '../Home.module.css'
import { GROUPS } from '../bodies/desktop/Connections'
import { Altitude } from '../story/Altitude'
import { Connect, End, Notch } from '../story/Story'
import st from '../story/Story.module.css'
import { AnyMark } from './Foot'
import { Grid } from './features/Grid'
import { HeroB } from './HeroB'
import { Canvas, type CanvasLook } from './canvas/Canvas'
import { type CanvasPick, LabBar, type LinkPick, type NavPick, type TexturePick, useLab } from './LabBar'
import { type LabLook, LabNav } from './nav/LabNav'
import { Discord } from './sections/Discord'
import { Gallery } from './sections/Gallery'
import { Pocket } from './sections/Pocket'
import { Reviewed } from './sections/Reviewed'
import type { StepsLink } from './sections/Steps'
import { Join, Texture, type TextureKind } from './sections/Texture'
import { COPY } from './Title'

/*
 * PROTOTYPE (heroLab): the redesigned home page, at the root while the home
 * page as it was stands at /next (app/App.tsx). Its first screen as picked
 * (HeroB), its download's menu of every system's build
 * (sections/DownloadMenu), the agents drifting by at its foot; then the
 * features (features/Grid), the phone app coming soon (sections/Pocket),
 * the review's graph on the paper, its three steps under it or beside its
 * words, as the lab's bar has them (sections/Reviewed), the
 * community as one line (sections/Discord), and of the story as it was, the
 * scenes kept: the connections on the page's paper, the notch, the app's
 * screens (sections/Gallery) and the download; then the footer, saying the
 * slogan. Under the sections from the features to the screens, the texture
 * the bar has on (sections/Texture); over it all, the nav the bar has on,
 * the lens's row (Nav's morph) or one of the lab's own (nav/LabNav).
 */

const SLOGAN = [COPY.title, COPY.beat] as const

/** The lab's nav, by its key: morph (the site's Nav), and four new looks (nav/LabNav). */
const LOOKS: Record<Exclude<NavPick, 'a'>, LabLook> = { b: 'rail', c: 'tabs', d: 'command', e: 'dock' }
/** How the review's drawn steps are linked, by its key. */
const LINKS: Record<LinkPick, StepsLink> = {
  l: 'apart',
  m: 'wire',
  n: 'ground',
  o: 'joins',
  p: 'carried',
  q: 'track',
  r: 'stepper',
}
/** The design section, by its key. */
const CANVASES: Record<CanvasPick, CanvasLook> = { s: 'float', t: 'point', u: 'wall' }
/** The lab's texture, by its key. */
const TEXTURE: Record<TexturePick, TextureKind> = { f: 'plain', g: 'grain', h: 'rules', i: 'hatch' }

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
      {lab.nav === 'a' ? <Nav look="morph" /> : <LabNav look={LOOKS[lab.nav]} />}
      <HeroB nav={<NavSpace />} />
      <main id="main" tabIndex={-1} className={st.story}>
        <Texture kind={texture}>
          <Join kind={texture} n={1} name="Features" />
          <Grid />
          <Join kind={texture} n={2} name="Phone" />
          <Pocket tilt={lab.tilt === 'k' ? 'scene' : 'cards'} />
          <Join kind={texture} n={3} name="Review" />
          <Reviewed look={lab.steps} link={LINKS[lab.link]} />
          <Join kind={texture} n={4} name="Design" />
          <Canvas look={CANVASES[lab.canvas]} />
          <Join kind={texture} n={5} name="Community" />
          <Discord />
          <Join kind={texture} n={6} name="Connections" />
          <Connect paper groups={WORKS_WITH} />
          <Join kind={texture} n={7} name="Notch" />
          <Notch />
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
