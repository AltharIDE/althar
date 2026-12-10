import { HIGHLIGHTS, PUBLISHED } from '../../../changelog/takes/logData'
import { Head } from './Head'
import x from './FlightLog.module.css'

/*
 * PROTOTYPE (heroLab), features, D, "Flight log": the changelog's night,
 * drawn by day. The features as they went out, from the flight log itself:
 * its instruments along the top (the mission's time since 0.1.0, the launch,
 * the version now), then the latest releases' highlights down a rail, each
 * stamped with the mission's time; at the foot, the planet's edge, lit
 * cobalt on the paper as it is in the dark, and the way to the whole log.
 */

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'] as const
const WORDS = [
  'No',
  'One',
  'Two',
  'Three',
  'Four',
  'Five',
  'Six',
  'Seven',
  'Eight',
  'Nine',
  'Ten',
  'Eleven',
  'Twelve',
  'Thirteen',
  'Fourteen',
  'Fifteen',
  'Sixteen',
  'Seventeen',
  'Eighteen',
  'Nineteen',
  'Twenty',
] as const

/** The releases out, newest first, by when GitHub published them. */
const OUT = Object.entries(PUBLISHED).sort(([, a], [, b]) => Date.parse(b) - Date.parse(a))
const LAUNCH = Date.parse(OUT[OUT.length - 1]![1])
const NOW = OUT[0]!
/** Read once, as the page loads: the mission's time in days changes once a day. */
const TODAY = Date.now()

const dated = (iso: string) => {
  const [, m, d] = iso.slice(0, 10).split('-').map(Number)
  return `${d} ${MONTHS[(m ?? 1) - 1]}`
}
/** The mission's time at `ms`, as the log stamps it: T+49d. */
const mission = (ms: number) => `T+${Math.max(0, Math.floor((ms - LAUNCH) / 86_400_000))}d`

/** The last few releases' lead highlights, the quiet ones left out. */
const SHOWN = OUT.flatMap(([version, at]) => {
  const lead = HIGHLIGHTS[version]?.[0]
  return lead ? [{ version, at, title: lead.title, why: lead.why }] : []
}).slice(0, 5)

export function FlightLog() {
  // The launch was the first; the releases since are the rest.
  const since = OUT.length - 1
  return (
    <section className={x.section} aria-labelledby="flight-h">
      <div className={x.window}>
        <div className={x.sky} aria-hidden="true">
          <div className={x.haze} />
          <div className={x.limb} />
        </div>
        <dl className={x.deck}>
          <div className={x.readout}>
            <dt>Mission time</dt>
            <dd>{mission(TODAY)}</dd>
          </div>
          <div className={`${x.readout} ${x.mid}`}>
            <dt>Launched</dt>
            <dd>
              {dated(new Date(LAUNCH).toISOString())} {new Date(LAUNCH).getUTCFullYear()}
            </dd>
          </div>
          <div className={`${x.readout} ${x.end}`}>
            <dt>Now on</dt>
            <dd>v{NOW[0]}</dd>
          </div>
        </dl>
        <div className={x.body}>
          <Head
            id="flight-h"
            start
            over="From the flight log"
            title="Launched in October."
            beat={`${WORDS[since] ?? since} releases since.`}
            lead="What each brought is in the changelog, every line of it. These are the last few, as they went out."
          />
          <ol className={x.rail}>
            {SHOWN.map((r, i) => (
              <li key={r.version} className={x.entry} data-latest={i === 0 || undefined}>
                <p className={x.stamp}>
                  <span className={x.t}>{mission(Date.parse(r.at))}</span>
                  <span>{dated(r.at)}</span>
                  <span>v{r.version}</span>
                </p>
                <h3 className={x.title}>{r.title}</h3>
                <p className={x.why}>{r.why}</p>
              </li>
            ))}
          </ol>
        </div>
        <a className={x.all} href="/changelog">
          The whole flight log →
        </a>
      </div>
    </section>
  )
}
