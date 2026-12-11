import { Icon } from '@althar/ui/foundations'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import c from './Channels.module.css'
import { Head, Join } from './Community'
import x from './Community.module.css'

/*
 * PROTOTYPE (heroLab): the community as the server's channels (B): what's in
 * there, each a line to it, the last the office hours, booked. The names are
 * placeholders for the server's own.
 */

const CHANNELS = [
  { name: 'announcements', what: 'What shipped, the day it ships.', href: LINKS.discord },
  { name: 'help', what: 'Ask how anything works. Someone who built it answers.', href: LINKS.discord },
  { name: 'show-and-tell', what: 'What people made with their agents this week.', href: LINKS.discord },
  { name: 'ideas', what: 'Say what should come next, and see it argued for.', href: LINKS.discord },
  { name: 'office-hours', what: 'Twenty minutes on a call with Balázs and Niko.', href: LINKS.officeHours, voice: true },
] as const

export function Channels() {
  return (
    <div className={cx(x.split, c.channels)}>
      <Head
        title={
          <>
            Built in the open, <em>with you.</em>
          </>
        }
        line="Althar is made in public, in a Discord anyone can join. Here’s what you’ll find in it."
      >
        <Join />
      </Head>
      <ul className={c.list}>
        {CHANNELS.map((ch) => (
          <li key={ch.name}>
            <a href={ch.href}>
              <span className={c.glyph} aria-hidden="true">
                {'voice' in ch ? <Icon name="sound" size={16} /> : '#'}
              </span>
              <b>{ch.name}</b>
              <span className={c.what}>{ch.what}</span>
              <Icon name="chevron" size={14} />
            </a>
          </li>
        ))}
      </ul>
    </div>
  )
}
