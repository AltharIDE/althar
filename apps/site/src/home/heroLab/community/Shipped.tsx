import { Logo } from '@althar/ui/foundations'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { Head, Join, More } from './Community'
import x from './Community.module.css'
import s from './Shipped.module.css'

/*
 * PROTOTYPE (heroLab): the community as what was asked in it and what became
 * of it (C): a message from the server, and under it, Althar's answer, the
 * release it shipped in (the changelog's), or that it's next. Who asked,
 * and what, are placeholders for what people really asked.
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

export function Shipped() {
  return (
    <div className={cx(x.split, s.shipped)}>
      <Head
        title={
          <>
            You ask. <em>It ships.</em>
          </>
        }
        line="Althar is made in the open, on Discord. Say what gets in your way and you’ll hear back from the people who build it, often with a release."
      >
        <Join />
        <More href={LINKS.officeHours}>Office hours</More>
      </Head>
      <ol className={s.thread}>
        {ASKED.map((a) => (
          <li key={a.who} className={s.item}>
            <div className={s.msg}>
              <i className={s.face} style={{ background: a.tint }} aria-hidden="true">
                {a.who[0]}
              </i>
              <p className={s.who}>
                <b>{a.who}</b>
                <span>{a.when}</span>
              </p>
              <p className={s.said}>{a.said}</p>
            </div>
            <p className={s.then} data-shipped={a.came.shipped || undefined}>
              <span className={s.mark} aria-hidden="true">
                <Logo size={12} />
              </span>
              <b>{a.came.what}</b>
              <span>{a.came.when}</span>
            </p>
          </li>
        ))}
      </ol>
    </div>
  )
}
