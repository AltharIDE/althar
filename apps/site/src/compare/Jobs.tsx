import { Logo } from '@althar/ui/foundations'

import type { Comparison, Step } from '../content/compare'
import { cx } from '../lib/cx'
import { Bar } from '../shared/Bar'
import { Footer } from '../shared/footer/Footer'
import { Nav, NavSpace } from '../shared/Nav'
import p from './Compare.module.css'
import s from './Jobs.module.css'
import { HasMark, Names, RivalMark } from './Names'
import { Checked, End, Move, Pick } from './Pick'

/*
 * Direction C, the same jobs: no table of features. A few jobs a person
 * does in a day, each done in the other tool on the left and in Althar on
 * the right, step by step down a line. A step that is yours to do is marked
 * in violet, as the app marks what needs a person; a step done for you is a
 * check. The two names hold under the bar as the jobs pass. Then what is
 * the same in both, who should pick which, bringing work over, and the
 * download.
 */

function Steps({ steps, mine }: { steps: readonly Step[]; mine?: boolean }) {
  return (
    <ol className={cx(s.steps, mine && s.mine)}>
      {steps.map((step, i) => (
        <li key={`${step.does}-${i}`} data-who={step.who}>
          <span className={s.dot} aria-hidden="true">
            {step.who === 'it' && (
              <svg viewBox="0 0 18 18" width="18" height="18">
                <path
                  d="M5 9.5l2.7 2.7L13 6.6"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
            )}
          </span>
          <span className={p.sr}>{step.who === 'you' ? 'You: ' : 'Done for you: '}</span>
          <span>{step.does}</span>
        </li>
      ))}
    </ol>
  )
}

export function Jobs({ c }: { c: Comparison }) {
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
          <h1 className={p.title}>
            {c.claim[0]}
            <br />
            <b>{c.claim[1]}</b>
          </h1>
          <p className={p.lead}>{c.short}</p>
        </header>

        <section className={cx(p.wrap, s.jobs)} aria-labelledby="jobs-h">
          <div className={s.jobsHead}>
            <h2 id="jobs-h" className={p.h2}>
              The same jobs, in each
            </h2>
            <ul className={s.key}>
              <li data-who="you">
                <span className={s.dot} aria-hidden="true" />
                Yours to do
              </li>
              <li data-who="it">
                <span className={s.dot} aria-hidden="true">
                  <svg viewBox="0 0 18 18" width="18" height="18">
                    <path
                      d="M5 9.5l2.7 2.7L13 6.6"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="2"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                </span>
                Done for you
              </li>
            </ul>
          </div>

          {/* The two names, held under the bar while the jobs pass. */}
          <div className={s.columns} aria-hidden="true">
            <span>
              <RivalMark c={c} size={20} />
              <span>In {c.rival.name}</span>
            </span>
            <span>
              <Logo size={20} />
              <span>In Althar</span>
            </span>
          </div>

          <ol className={s.list}>
            {c.jobs.map((job, i) => (
              <li key={job.name} className={s.job}>
                <h3 className={s.jobName}>
                  <b>{String(i + 1).padStart(2, '0')}</b>
                  <span>{job.name}</span>
                </h3>
                <div className={s.pair}>
                  <div className={s.side}>
                    <p className={s.whose}>
                      <RivalMark c={c} size={16} />
                      <span>In {c.rival.name}</span>
                    </p>
                    <Steps steps={job.rival} />
                  </div>
                  <div className={cx(s.side, s.mineSide)}>
                    <p className={s.whose}>
                      <Logo size={16} />
                      <span>In Althar</span>
                    </p>
                    <Steps steps={job.althar} mine />
                  </div>
                </div>
              </li>
            ))}
          </ol>
        </section>

        <section className={cx(p.wrap, s.part)} aria-labelledby="same-h">
          <div className={s.same}>
            <h2 id="same-h" className={p.h2}>
              The same in both
            </h2>
            <ul>
              {c.same.map((fact) => (
                <li key={fact}>
                  <HasMark has="yes" size={17} />
                  {fact}
                </li>
              ))}
            </ul>
          </div>
        </section>

        <section className={cx(p.wrap, s.part)} aria-labelledby="pick-h">
          <h2 id="pick-h" className={cx(p.h2, s.h2)}>
            Which to pick
          </h2>
          <Pick c={c} />
          <Checked c={c} className={s.checked} />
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
