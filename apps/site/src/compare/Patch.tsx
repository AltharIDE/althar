import { ahead, checkedOn, type Comparison, type Row } from '../content/compare'
import { cx } from '../lib/cx'
import { SiteNav } from '../shared/Bar'
import { Footer } from '../shared/footer/Footer'
import { LightUnder } from '../shared/LightUnder'
import p from './Compare.module.css'
import { Checked, End, Move, Pick } from './Pick'
import s from './Patch.module.css'

/*
 * Direction D, the patch: the page as the change you'd make by moving, the
 * way the home page draws its review (home/story/Patch.tsx). On its dark, a
 * file's bar and line numbers; the claim as a line taken out and a line put
 * in; then a hunk a topic. A row the two tools answer alike is one quiet
 * line; where they differ, the other tool's answer is the line taken out
 * and Althar's the line put in, and a row the other tool has more of says
 * so. Then who should pick which, bringing work over, and the download.
 */

type Line =
  | { kind: 'hunk'; text: string }
  | { kind: 'same'; text: string; note: string }
  | { kind: 'what'; text: string; lost: boolean }
  | { kind: 'del' | 'add'; text: string }

/** A row as lines: one where both answer alike; else its name, the other tool's answer out, Althar's in. */
const lines = (row: Row): Line[] =>
  row.althar.has === row.rival.has && row.althar.has === 'yes'
    ? [{ kind: 'same', text: row.what, note: 'both' }]
    : [
        { kind: 'what', text: row.what, lost: ahead(row) === 'rival' },
        { kind: 'del', text: row.rival.note },
        { kind: 'add', text: row.althar.note },
      ]

const SIGN = { hunk: '', same: '', what: '', del: '−', add: '+' } as const

export function Patch({ c }: { c: Comparison }) {
  const body: Line[] = c.topics.flatMap((topic) => [{ kind: 'hunk', text: topic.name } as Line, ...topic.rows.flatMap(lines)])
  const dels = body.filter((line) => line.kind === 'del').length
  const adds = body.filter((line) => line.kind === 'add').length
  return (
    <div className={cx(p.page, p.night, s.page)}>
      <SiteNav />

      <main id="main" tabIndex={-1} className={s.main}>
        <LightUnder tone="ink" className={s.under} />
        <div className={cx(p.wrap, s.wrap)}>
          <div className={s.patch}>
            <p className={s.file}>
              <b>{c.slug}-to-althar.diff</b>
              <span className={s.del}>−{dels + 1}</span>
              <span className={s.add}>+{adds + 1}</span>
              <span aria-hidden="true">·</span>
              <span>Checked {checkedOn(c)}</span>
            </p>

            <h1 className={s.title}>
              <span className={s.minus}>
                <i aria-hidden="true">−</i>
                <span className={s.old}>{c.claim[0]}</span>
              </span>{' '}
              <span className={s.plus}>
                <i aria-hidden="true">+</i>
                <b>{c.claim[1]}</b>
              </span>
            </h1>
            <p className={s.note}>
              <span aria-hidden="true">// </span>
              {c.short}
            </p>

            <ol className={s.lines} aria-label={`What changes, moving from ${c.rival.name} to Althar`}>
              {body.map((line, i) => (
                <li key={i} className={s.line} data-kind={line.kind}>
                  <span className={s.no} aria-hidden="true">
                    {i + 1}
                  </span>
                  <i aria-hidden="true">{SIGN[line.kind]}</i>
                  {line.kind === 'hunk' && (
                    <h2>
                      <span aria-hidden="true">@@ </span>
                      {line.text}
                      <span aria-hidden="true"> @@</span>
                    </h2>
                  )}
                  {line.kind === 'same' && (
                    <p>
                      {line.text}
                      <em>the same in both</em>
                    </p>
                  )}
                  {line.kind === 'what' && (
                    <p>
                      {line.text}
                      {line.lost && <em>{c.rival.name} has more of this</em>}
                    </p>
                  )}
                  {line.kind === 'del' && (
                    <p>
                      <span className={p.sr}>{c.rival.name}: </span>
                      {line.text}
                    </p>
                  )}
                  {line.kind === 'add' && (
                    <p>
                      <span className={p.sr}>Althar: </span>
                      {line.text}
                    </p>
                  )}
                </li>
              ))}
            </ol>
          </div>

          <section className={s.part} aria-labelledby="pick-h">
            <h2 id="pick-h" className={cx(p.h2, s.h2)}>
              Which to pick
            </h2>
            <Pick c={c} />
            <Checked c={c} className={s.checked} />
          </section>
          <Move c={c} className={s.part} />
          <End className={cx(s.part, s.end)} />
        </div>
      </main>

      <Footer />
    </div>
  )
}
