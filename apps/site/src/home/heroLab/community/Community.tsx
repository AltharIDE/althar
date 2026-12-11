import { Icon } from '@althar/ui/foundations'
import type { ReactNode } from 'react'

import { LINKS } from '../../../content/facts'
import { DiscordMark } from '../../../shared/Bar'
import { KM } from '../../story/Altitude'
import st from '../../story/Story.module.css'
import { Discord } from '../sections/Discord'
import { Channels } from './Channels'
import x from './Community.module.css'
import { Cursors } from './Cursors'
import { Hours } from './Hours'
import { Shipped } from './Shipped'

/*
 * PROTOTYPE (heroLab): the community, five ways, the lab's bar picking one
 * (A to E). A, Line: as picked in round sixteen (sections/Discord). B,
 * Channels: what's in the server, as its channels, each a line to it. C,
 * Asked, then shipped: what people asked for there and what became of it.
 * D, Cursors: the people in it, as cursors on a canvas round the heading,
 * yours with them. E, Office hours: twenty minutes with the two who make it,
 * as a booking card. Their words, the channels' names and what was asked
 * are placeholders.
 */

export type CommunityKind = 'line' | 'channels' | 'shipped' | 'cursors' | 'hours'

/** The section's heading, as the directions beside a picture say it. */
export function Head({ title, line, children }: { title: ReactNode; line: string; children?: ReactNode }) {
  return (
    <div className={x.head}>
      <h2 id="community-h" className={x.title}>
        {title}
      </h2>
      <p className={x.line}>{line}</p>
      {children && <div className={x.ways}>{children}</div>}
    </div>
  )
}

/** The way in: Discord's mark and the words, dark on the paper. */
export function Join({ children = 'Join on Discord' }: { children?: ReactNode }) {
  return (
    <a className={x.join} href={LINKS.discord}>
      <DiscordMark size={18} />
      {children}
    </a>
  )
}

/** A quieter way: the words and a chevron. */
export function More({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a className={x.more} href={href}>
      {children}
      <Icon name="chevron" size={14} />
    </a>
  )
}

export function Community({ kind }: { kind: CommunityKind }) {
  if (kind === 'line') return <Discord />
  return (
    <section id="community" className={x.community} aria-labelledby="community-h" data-km={KM.community}>
      <div className={st.wrap}>
        {kind === 'channels' && <Channels />}
        {kind === 'shipped' && <Shipped />}
        {kind === 'cursors' && <Cursors />}
        {kind === 'hours' && <Hours />}
      </div>
    </section>
  )
}
