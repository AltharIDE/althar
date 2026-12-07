import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Logo } from '@althar/ui/foundations'
import { useContext } from 'react'

import { checkedShort, comparisonAt } from '../content/compare'
import { pathOf } from '../content/pages'
import { cx } from '../lib/cx'
import { Pathname } from '../lib/pathname'
import { SiteNav } from '../shared/Bar'
import { Footer } from '../shared/footer/Footer'
import { Night, night as n, Readout, Window } from '../shared/night/Night'
import p from './parts.module.css'
import { Checked, End, Move } from './End'
import { HasMark, RivalMark } from './RivalMark'
import s from './Compare.module.css'

/*
 * Althar beside another tool, at /compare/<tool>: the answer first. The
 * night window the other pages open on, with the day checked and what both
 * are along its top, the difference as its headline, and who should pick
 * which on two panes of smoked glass on the planet's lit edge. On paper under
 * it, the few things that differ, each said for both beside a real screen of
 * Althar's; then every fact as marks, small; bringing work over; and the
 * download.
 */

const SCREENS = import.meta.glob<string>('../home/bodies/desktop/screens/*-920h.webp', { eager: true, query: '?url', import: 'default' })
/** A screen of the home page's gallery, by its file. */
const screen = (file: string) => SCREENS[`../home/bodies/desktop/screens/${file}-920h.webp`] ?? ''

export function Compare() {
  const c = comparisonAt(pathOf(useContext(Pathname)))
  if (!c) return null
  return (
    <div className={p.page}>
      <SiteNav />

      <main id="main" tabIndex={-1}>
        <Night head>
          <Window
            className={s.window}
            deck={
              <>
                <Readout label="Checked" href="#facts">
                  <b>{checkedShort(c)}</b>
                </Readout>
                <Readout label={c.both[0].label} href="#facts" at="mid">
                  <b>{c.both[0].value}</b>
                </Readout>
                <Readout label={c.both[1].label} href="#facts" at="end">
                  <b>{c.both[1].value}</b>
                </Readout>
              </>
            }
          >
            <div className={n.head}>
              <p className={n.over}>
                <span className={n.overLit}>Althar and {c.rival.name}</span>
                <span>compared</span>
              </p>
              <h1 className={cx(n.headline, s.headline)}>
                {c.claim[0]} <span>{c.claim[1]}</span>
              </h1>
              <p className={n.why}>{c.short}</p>
            </div>
            <div className={s.panes}>
              <div>
                <h2>
                  <RivalMark c={c} size={20} />
                  <span>Pick {c.rival.name} if</span>
                </h2>
                <ul>
                  {c.pick.rival.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              </div>
              <div>
                <h2>
                  <Logo size={20} />
                  <span>Pick Althar if</span>
                </h2>
                <ul>
                  {c.pick.althar.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              </div>
            </div>
          </Window>
        </Night>

        <div className={cx(p.wrap, s.sheet)}>
          <ol className={s.differences}>
            {c.differences.map((d, i) => (
              <li key={d.title} className={s.difference}>
                <div className={s.words}>
                  <p className={p.label}>
                    <b>{String(i + 1).padStart(2, '0')}</b> What differs
                  </p>
                  <h2 className={p.h2}>{d.title}</h2>
                  <dl className={s.sides}>
                    <div className={s.mine}>
                      <dt>
                        <Logo size={16} />
                        Althar
                      </dt>
                      <dd>{d.althar}</dd>
                    </div>
                    <div>
                      <dt>
                        <RivalMark c={c} size={16} />
                        <span>{c.rival.name}</span>
                      </dt>
                      <dd>{d.rival}</dd>
                    </div>
                  </dl>
                </div>
                <figure className={s.frame}>
                  <img src={screen(d.screen)} alt={d.alt} loading="lazy" />
                </figure>
              </li>
            ))}
          </ol>

          <section id="facts" className={s.facts} aria-labelledby="facts-h">
            <div className={s.factsHead}>
              <h2 id="facts-h" className={p.h2}>
                Everything else, at a glance
              </h2>
              {/* The two columns of marks, named once. */}
              <p className={s.key} aria-hidden="true">
                <span>
                  <Logo size={16} />
                  Althar
                </span>
                <span>
                  <RivalMark c={c} size={16} />
                  {c.rival.name}
                </span>
              </p>
            </div>
            <div className={s.topics}>
              {c.topics.map((topic) => (
                <section key={topic.name} className={s.topic}>
                  <h3 className={p.label}>{topic.name}</h3>
                  <ul>
                    {topic.rows.map((row, k) => (
                      <li key={`${row.what}-${k}`}>
                        <span className={s.what}>{row.what}</span>
                        <span className={cx(s.mark, s.mineMark)} title={`Althar: ${row.althar.note}`}>
                          <span className={p.sr}>Althar: </span>
                          <HasMark has={row.althar.has} size={17} />
                          <span className={p.sr}>{row.althar.note}</span>
                        </span>
                        <span className={s.mark} title={`${c.rival.name}: ${row.rival.note}`}>
                          <span className={p.sr}>{c.rival.name}: </span>
                          <HasMark has={row.rival.has} size={17} />
                          <span className={p.sr}>{row.rival.note}</span>
                        </span>
                      </li>
                    ))}
                  </ul>
                </section>
              ))}
            </div>
            <Checked c={c} className={s.checked} />
          </section>

          <Move c={c} />
          <End />
        </div>
      </main>

      <Footer />
    </div>
  )
}
