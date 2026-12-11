import { type IconName } from '@althar/ui/foundations'
import { type RefObject } from 'react'

import { useLightUnder } from '../../../shared/LightUnder'
import g from './Glass.module.css'

/*
 * PROTOTYPE (heroLab): what the lab's other navs (Rail, Tabs, Command, Dock)
 * share with the lens: its glass, a layer of its own under what reads on it,
 * turning to the light's cobalt smoke or to graphite with the ground under
 * it, the words on it turning white on the same turn; and an icon for each
 * of the site's pages.
 */

/** The class a nav's root takes for its words' colours, with the ground under it as `data-tone` (useTone). */
export const toned = g.toned

/** The icon each of the site's pages (Nav's PAGES) is drawn by where a nav draws them. */
export const ICONS: Record<string, IconName> = { '/': 'house', '/changelog': 'news', '/docs': 'knowledge', '/office-hours': 'cup' }

/** What is under `ref`, as its `data-tone`: the light, a dark section, or paper (none). */
export const useTone = (ref: RefObject<HTMLElement | null>) => useLightUnder(ref) ?? undefined

/** The glass: paper glass, the cobalt smoke over it and the graphite, the ground under the nav showing one. */
export function Glass() {
  return (
    <>
      <span className={g.glass} aria-hidden="true" />
      <span className={g.tint} aria-hidden="true" />
      <span className={g.graphite} aria-hidden="true" />
    </>
  )
}
