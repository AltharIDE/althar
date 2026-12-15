import { Icon, Logo } from '@althar/ui/foundations'

import { RELEASES, ROADMAP, type Stage } from '../../content/changelog'
import { LINKS } from '../../content/facts'
import { DiscordMark } from '../../shared/DiscordMark'
import { KM } from '../altitude/Altitude'
import p from '../Home.module.css'
import x from './Community.module.css'

/*
 * The community: the kind of thing people ask for on Discord, each message
 * as the server shows it, and hung under it what became of it: the release
 * it shipped in and the day it came out, from the changelog, or where it
 * stands on the roadmap. The asks are written for the page, and it says so
 * under them; only what became of them is a record.
 */

interface Asked {
  who: string
  tint: string
  channel: string
  said: string
  /** What it became, and the release it shipped in, or the roadmap's title for it. */
  came: { what: string; release: string } | { what: string; planned: string }
}

export const ASKED: readonly Asked[] = [
  {
    who: 'tomasz',
    tint: '#e0592f',
    channel: 'ideas',
    said: 'CodeRabbit already left twelve comments on my PR. Could the agent just read them and fix what’s fair?',
    came: { what: 'Review bots you trust', release: '0.10.0' },
  },
  {
    who: 'ines.k',
    tint: '#1f3a5f',
    channel: 'ideas',
    said: 'I’d love to see the page while the agent builds it, and just point at the bit that’s wrong.',
    came: { what: 'Canvases', release: '0.8.0' },
  },
  {
    who: 'kofi',
    tint: '#2f7460',
    channel: 'help',
    said: 'Is there a way to say yes to an agent from my phone? It always asks right after I leave the desk.',
    came: { what: 'Althar on your phone', planned: 'Mobile app' },
  },
]

/** Said under the asks: they are examples, and what came of them is the record. */
export const EXAMPLES = 'Example asks, written for this page. What came of each is from the changelog and the roadmap.'

const day = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', timeZone: 'UTC' })
const STANDS: Record<Stage, string> = { now: 'Being built now', next: 'Coming next', later: 'On the roadmap' }

/** What became of it, in a few words: the release and the day it came out, or where the roadmap has it; nothing if neither knows it. */
export function cameOf(asked: Asked): { shipped: boolean; words: string } | null {
  if ('release' in asked.came) {
    const { release: version } = asked.came
    const release = RELEASES.find((r) => r.version === version)
    if (!release) return null
    return { shipped: true, words: `Shipped in ${version.replace(/\.0$/, '')} · ${day.format(new Date(release.date))}` }
  }
  const { planned } = asked.came
  const plan = ROADMAP.find((p) => p.title === planned)
  return plan ? { shipped: false, words: STANDS[plan.stage] } : null
}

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
          <figure className={x.asks}>
            <ol className={x.thread}>
              {ASKED.map((a) => {
                const came = cameOf(a)
                return (
                  <li key={a.who} className={x.item}>
                    <div className={x.msg}>
                      <i className={x.face} style={{ background: a.tint }} aria-hidden="true">
                        {a.who[0]}
                      </i>
                      <p className={x.who}>
                        <b>{a.who}</b>
                        <span>in #{a.channel}</span>
                      </p>
                      <p className={x.said}>{a.said}</p>
                    </div>
                    <p className={x.came} data-shipped={came?.shipped || undefined}>
                      <span className={x.mark} aria-hidden="true">
                        <Logo size={12} />
                      </span>
                      <span className={x.what}>
                        <b>{a.came.what}</b>
                        {came && <span>{came.words}</span>}
                      </span>
                    </p>
                  </li>
                )
              })}
            </ol>
            <figcaption className={x.note}>{EXAMPLES}</figcaption>
          </figure>
        </div>
      </div>
    </section>
  )
}
