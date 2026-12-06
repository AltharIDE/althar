import { Logo } from '@althar/ui/foundations'
import { Segmented } from '@althar/ui/primitives'
import { useState } from 'react'

import type { Comparison, Side } from '../content/compare'
import { cx } from '../lib/cx'
import { Bar } from '../shared/Bar'
import { Footer } from '../shared/footer/Footer'
import { Nav, NavSpace } from '../shared/Nav'
import p from './Compare.module.css'
import s from './Ledger.module.css'
import { HasMark, Names, RivalMark } from './Names'
import { Checked, End, Move, Pick } from './Pick'

/*
 * Direction A, the ledger: the page a person scans. On the home page's paper,
 * the difference in a line, what is the same in both, then every fact row by
 * row in one console seamed by a hairline, its two names held at the top as
 * it scrolls. Then who should pick which, bringing work over, and the
 * download.
 */

type Show = 'all' | 'differs'

function Cell({ side, who, mine }: { side: Side; who: React.ReactNode; mine?: boolean }) {
  return (
    <td className={cx(s.cell, mine && s.mine)} data-has={side.has}>
      <span className={s.who} aria-hidden="true">
        {who}
      </span>
      <HasMark has={side.has} />
      <span className={s.note}>{side.note}</span>
    </td>
  )
}

export function Ledger({ c }: { c: Comparison }) {
  const [show, setShow] = useState<Show>('all')
  const topics = c.topics
    .map((topic) => ({ ...topic, rows: topic.rows.filter((row) => show === 'all' || row.althar.has !== row.rival.has) }))
    .filter((topic) => topic.rows.length > 0)
  return (
    <div className={p.page}>
      <Bar />
      <div className={p.narrow}>
        <Nav />
        <NavSpace />
      </div>

      <main id="main" tabIndex={-1}>
        <header className={cx(p.wrap, s.head)}>
          <Names c={c} />
          <div className={s.claim}>
            <h1 className={p.title}>
              {c.claim[0]}
              <br />
              <b>{c.claim[1]}</b>
            </h1>
            <p className={p.lead}>{c.short}</p>
          </div>
          <div className={s.same}>
            <h2 className={p.label}>The same in both</h2>
            <ul>
              {c.same.map((fact) => (
                <li key={fact}>
                  <HasMark has="yes" size={16} />
                  {fact}
                </li>
              ))}
            </ul>
          </div>
        </header>

        <section className={cx(p.wrap, s.part)} aria-labelledby="rows-h">
          <div className={s.partHead}>
            <h2 id="rows-h" className={p.h2}>
              Row by row
            </h2>
            <span className="ch-root">
              <Segmented
                label="Rows shown"
                value={show}
                onChange={setShow}
                options={[
                  { value: 'all', label: 'Everything' },
                  { value: 'differs', label: 'Only what differs' },
                ]}
              />
            </span>
          </div>
          <table className={s.ledger}>
            <thead>
              <tr>
                <th scope="col" className={s.corner}>
                  <span className={p.sr}>What</span>
                </th>
                <th scope="col">
                  <Logo size={20} />
                  Althar
                </th>
                <th scope="col">
                  <RivalMark c={c} size={20} />
                  <span>{c.rival.name}</span>
                </th>
              </tr>
            </thead>
            {topics.map((topic, i) => (
              <tbody key={topic.name}>
                <tr className={s.plateRow}>
                  <th colSpan={3} scope="rowgroup" className={s.plate}>
                    <b>{String(i + 1).padStart(2, '0')}</b> {topic.name}
                  </th>
                </tr>
                {topic.rows.map((row, k) => (
                  <tr key={`${row.what}-${k}`}>
                    <th scope="row" className={s.what}>
                      {row.what}
                    </th>
                    <Cell side={row.althar} who={<Logo size={15} />} mine />
                    <Cell side={row.rival} who={<RivalMark c={c} size={15} />} />
                  </tr>
                ))}
              </tbody>
            ))}
          </table>
          <Checked c={c} className={s.checked} />
        </section>

        <section className={cx(p.wrap, s.part)} aria-labelledby="pick-h">
          <h2 id="pick-h" className={cx(p.h2, s.h2)}>
            Which to pick
          </h2>
          <Pick c={c} />
        </section>

        <section className={cx(p.wrap, s.part)}>
          <Move c={c} />
        </section>

        <section className={cx(p.wrap, s.part, s.last)}>
          <End />
        </section>
      </main>

      <Footer />
    </div>
  )
}
