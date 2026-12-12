import { Icon, Logo } from '@althar/ui/foundations'

import { LINKS } from '../../content/facts'
import { DiscordMark } from '../../shared/Bar'
import { KM } from '../altitude/Altitude'
import p from '../Home.module.css'
import x from './Community.module.css'

/*
 * The community: what people asked for on Discord, each message as the
 * server shows it, and hung under it what became of it, the release it
 * shipped in (the changelog's) or that it comes next; beside them, the way
 * in and the office hours. Who asked, and when, stand in for real messages.
 */

const ASKED = [
  {
    who: 'tomasz',
    tint: '#e0592f',
    when: 'in #ideas · 6 Nov',
    said: 'CodeRabbit already left twelve comments on my PR. Could the agent just read them and fix what’s fair?',
    came: { shipped: true, what: 'Review bots you trust', when: 'Shipped in 0.10 · 22 days later' },
  },
  {
    who: 'ines.k',
    tint: '#1f3a5f',
    when: 'in #ideas · 21 Oct',
    said: 'I’d love to see the page while the agent builds it, and just point at the bit that’s wrong.',
    came: { shipped: true, what: 'Canvases', when: 'Shipped in 0.8 · 23 days later' },
  },
  {
    who: 'kofi',
    tint: '#2f7460',
    when: 'in #help · 2 Dec',
    said: 'Is there a way to say yes to an agent from my phone? It always asks right after I leave the desk.',
    came: { shipped: false, what: 'Althar on your phone', when: 'Coming next' },
  },
] as const

export function Community() {
  return (
    <section id="community" className={x.community} aria-labelledby="community-h" data-km={KM.community}>
      <div className={p.wrap}>
        <div className={x.split}>
          <div className={x.head}>
            <h2 id="community-h" className={x.title}>
              You ask. <em>It ships.</em>
            </h2>
            <p className={x.line}>
              Althar is made in the open, on Discord. Say what gets in your way and you’ll hear back from the people who build it, often
              with a release.
            </p>
            <div className={x.ways}>
              <a className={x.join} href={LINKS.discord}>
                <DiscordMark size={18} />
                Join on Discord
              </a>
              <a className={x.more} href={LINKS.officeHours}>
                Office hours
                <Icon name="chevron" size={14} />
              </a>
            </div>
          </div>
          <ol className={x.thread}>
            {ASKED.map((a) => (
              <li key={a.who} className={x.item}>
                <div className={x.msg}>
                  <i className={x.face} style={{ background: a.tint }} aria-hidden="true">
                    {a.who[0]}
                  </i>
                  <p className={x.who}>
                    <b>{a.who}</b>
                    <span>{a.when}</span>
                  </p>
                  <p className={x.said}>{a.said}</p>
                </div>
                <p className={x.came} data-shipped={a.came.shipped || undefined}>
                  <span className={x.mark} aria-hidden="true">
                    <Logo size={12} />
                  </span>
                  <b>{a.came.what}</b>
                  <span>{a.came.when}</span>
                </p>
              </li>
            ))}
          </ol>
        </div>
      </div>
    </section>
  )
}
