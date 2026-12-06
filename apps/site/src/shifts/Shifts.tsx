import { Brand, BrandMark } from '@althar/ui/foundations'
import type { CSSProperties } from 'react'
import { useEffect, useState } from 'react'

import { LINKS } from '../content/facts'
import { KIND_WORD, SHIFTS, ShiftKind, UPCOMING, type Shift, type Upcoming } from '../content/shifts'
import { useHash, useToday } from '../lib/browser'
import { cx } from '../lib/cx'
import { Footer } from '../shared/footer/Footer'
import { SiteNav } from '../shared/Bar'
import { Night, night as n, Readout, Window } from '../shared/night/Night'
import {
  byMonth,
  countByKind,
  daysCovered,
  monthYear,
  newestFirst,
  onlyKind,
  shortDate,
  soonestFirst,
  stillAhead,
  untilWord,
} from './group'
import s from './Shifts.module.css'

/*
 * Shifts: what changed under developers who code with agents, since August.
 * It opens on the night window the changelog does: the last shift, how many
 * companies moved and what is announced along its top; the count and the
 * argument in the middle; every shift on one strip of days standing on the
 * planet's lit edge, the newest lit. Then the list by month, in the dark,
 * filterable by kind, each entry linking its source. The argument is made
 * once, at the top; the entries are only facts. A second view lists what is
 * announced but not yet in effect, soonest first; it opens from #upcoming.
 */

const MARK_OF: Record<string, Brand> = {
  Anthropic: Brand.Anthropic,
  OpenAI: Brand.OpenAI,
  Google: Brand.Google,
  GitHub: Brand.GitHub,
  DeepSeek: Brand.DeepSeek,
  Cursor: Brand.Cursor,
  'Z.ai': Brand.Zai,
  Alibaba: Brand.Alibaba,
}

const DAY = 86_400_000
const time = (date: string) => Date.parse(`${date}T00:00:00Z`)

/** Every shift on one strip of days, from the first of the oldest month to the newest shift, which is lit. */
function Strip({ shifts }: { shifts: readonly Shift[] }) {
  const sorted = newestFirst(shifts)
  const newest = sorted[0]
  const oldest = sorted.at(-1)
  if (!newest || !oldest) return null
  const start = time(`${oldest.date.slice(0, 7)}-01`)
  const days = Math.round((time(newest.date) - start) / DAY) + 1
  const months = byMonth(shifts).map((m) => ({ ...m, at: (time(`${m.key}-01`) - start) / DAY / days }))
  const seen = new Map<string, number>()
  return (
    <div className={s.strip}>
      <ol className={s.marks}>
        {[...sorted].reverse().map((x) => {
          const stack = seen.get(x.date) ?? 0
          seen.set(x.date, stack + 1)
          const at = ((time(x.date) - start) / DAY + 0.5) / days
          return (
            <li key={x.id} style={{ '--at': at, '--stack': stack } as CSSProperties}>
              <a
                href={`#${x.id}`}
                className={cx(s.mark, x === newest && s.newest)}
                data-kind={x.kind}
                data-side={at < 0.2 ? 'start' : at > 0.8 ? 'end' : undefined}
                aria-label={`${shortDate(x.date)}: ${x.title}`}
              >
                <span className={s.tip}>
                  <b>{shortDate(x.date)}</b> {x.title}
                </span>
              </a>
            </li>
          )
        })}
      </ol>
      <div className={s.axis} aria-hidden="true">
        {months.map((m) => (
          <span key={m.key} style={{ '--at': m.at } as CSSProperties}>
            <span className={s.monthLong}>{m.label}</span>
            <span className={s.monthShort}>{m.label.slice(0, 3)}</span>
          </span>
        ))}
      </div>
    </div>
  )
}

type View = 'happened' | 'upcoming'

const isUpcoming = (x: Shift | Upcoming): x is Upcoming => 'announced' in x

/** The view a link's #fragment points at: #upcoming, or the id of one entry, else the list so far. */
function viewOf(hash: string): View {
  const id = hash.replace(/^#/, '')
  return id === 'upcoming' || UPCOMING.some((x) => x.id === id) ? 'upcoming' : 'happened'
}

function Entry({ shift, ahead }: { shift: Shift | Upcoming; ahead?: { announced: string; until: string } }) {
  const mark = MARK_OF[shift.who]
  const monthOnly = isUpcoming(shift) && shift.when !== undefined
  return (
    <li id={shift.id} className={s.entry}>
      <time className={s.date} dateTime={monthOnly ? shift.date.slice(0, 7) : shift.date}>
        {monthOnly ? monthYear(shift.date) : shortDate(shift.date)}
      </time>
      <p className={s.who}>
        {mark && <BrandMark brand={mark} size={18} />}
        {shift.who}
      </p>
      <div className={s.body}>
        <p className={s.kind} data-kind={shift.kind}>
          {KIND_WORD[shift.kind]}
          {ahead && (
            <span className={s.ahead}>
              {' '}
              · {ahead.until} · announced {shortDate(ahead.announced)}
            </span>
          )}
        </p>
        <h3 className={s.title}>{shift.title}</h3>
        <p className={s.what}>{shift.what}</p>
      </div>
      <a className={s.source} href={shift.source.url} rel="noopener noreferrer" target="_blank">
        {shift.source.name}
        <span aria-hidden="true"> ↗</span>
      </a>
    </li>
  )
}

export function Shifts() {
  /* The view the address points at, until one is picked; the address's #fragment is read once the page has hydrated. */
  const hash = useHash()
  const [picked, setPicked] = useState<View | null>(null)
  const view = picked ?? viewOf(hash)
  const [kind, setKind] = useState<ShiftKind | null>(null)
  const now = time(useToday())
  const upcoming = soonestFirst(stillAhead(UPCOMING, now))
  const upcomingView = view === 'upcoming'
  const shown = upcomingView ? upcoming : SHIFTS
  const counts = countByKind(shown)
  const kinds = Object.values(ShiftKind).filter((k) => counts[k] > 0)
  const months = upcomingView ? byMonth(onlyKind(upcoming, kind), soonestFirst) : byMonth(onlyKind(SHIFTS, kind))
  const newest = newestFirst(SHIFTS)[0]
  const companies = new Set(SHIFTS.map((x) => x.who)).size

  const show = (next: View) => {
    setPicked(next)
    setKind(null)
    window.history.replaceState(null, '', next === 'upcoming' ? '#upcoming' : window.location.pathname)
  }

  // A link to an entry in the other view (the strip's marks, a shared link) opens that view first.
  useEffect(() => {
    const follow = () => {
      setPicked(null)
      setKind(null)
    }
    window.addEventListener('hashchange', follow)
    return () => window.removeEventListener('hashchange', follow)
  }, [])
  useEffect(() => {
    const id = window.location.hash.replace(/^#/, '')
    if (id && id !== 'upcoming') document.getElementById(id)?.scrollIntoView()
  }, [view])

  return (
    <div className={s.page}>
      <SiteNav />
      <Night>
        <Window
          deck={
            <>
              {newest && (
                <Readout label="Last shift" href={`#${newest.id}`}>
                  <b>
                    {shortDate(newest.date)} {newest.date.slice(0, 4)}
                  </b>
                </Readout>
              )}
              <Readout label="Companies" href="#every" at="mid">
                <b>{companies}</b>
              </Readout>
              <Readout label="Announced" href="#upcoming" at="end">
                <b>{upcoming.length} ahead</b>
              </Readout>
            </>
          }
        >
          <div className={n.head}>
            <p className={n.over}>
              <span className={n.overLit}>{SHIFTS.length}</span>
              <span>shifts in {daysCovered(SHIFTS)} days</span>
            </p>
            <h1 className={n.headline}>The ground keeps moving.</h1>
            <p className={n.why}>
              New models, new limits, new owners, new terms, new security incidents: what changed for people who code with agents, since
              August. Each one is a reason not to tie your work to a single agent.
            </p>
          </div>
          <div className={s.stripPic}>
            <Strip shifts={SHIFTS} />
          </div>
        </Window>

        <section id="every" className={s.list} aria-label="Every shift">
          <div className={s.wrap}>
            {/* Where #upcoming lands: the views, the upcoming one open. */}
            <fieldset id="upcoming" className={cx(s.filters, s.views)}>
              <legend className={s.legend}>View</legend>
              <button type="button" aria-pressed={!upcomingView} onClick={() => show('happened')}>
                Happened <span>{SHIFTS.length}</span>
              </button>
              <button type="button" aria-pressed={upcomingView} onClick={() => show('upcoming')}>
                Upcoming <span>{upcoming.length}</span>
              </button>
            </fieldset>
            <fieldset className={s.filters}>
              <legend className={s.legend}>Show</legend>
              <button type="button" aria-pressed={kind === null} onClick={() => setKind(null)}>
                All <span>{shown.length}</span>
              </button>
              {kinds.map((k) => (
                <button key={k} type="button" aria-pressed={kind === k} onClick={() => setKind(kind === k ? null : k)} data-kind={k}>
                  <i className={s.shape} data-kind={k} aria-hidden="true" />
                  {KIND_WORD[k]} <span>{counts[k]}</span>
                </button>
              ))}
            </fieldset>
            {upcomingView && <p className={s.lead}>Announced, and not in effect yet. Each one goes into the list when its day comes.</p>}
            {upcomingView && upcoming.length === 0 && <p className={s.lead}>Nothing scheduled that we know of.</p>}
            {months.map((m) => (
              <section key={m.key} className={s.month} aria-labelledby={`m-${m.key}`}>
                <h2 id={`m-${m.key}`} className={s.monthName}>
                  {m.label}
                  <span>{m.items.length}</span>
                </h2>
                <ol className={s.entries}>
                  {m.items.map((x) => (
                    <Entry
                      key={x.id}
                      shift={x}
                      ahead={isUpcoming(x) ? { announced: x.announced, until: x.when ?? untilWord(x.date, now) } : undefined}
                    />
                  ))}
                </ol>
              </section>
            ))}
            <p className={s.note}>
              We link the reporting; we don’t host it. Missing a shift, or one we got wrong? <a href={LINKS.issues}>Tell us on GitHub</a>.
            </p>
          </div>
        </section>
      </Night>
      <Footer />
    </div>
  )
}
