import { Shot } from '../../bodies/kit/Shot'
import a from './AppScreen.module.css'

/*
 * PROTOTYPE (heroLab): an app's screen on the design section's wall, as a
 * designer would have one there: a whole screen, laid out at the desktop
 * size it's made for (1280 by 860) and shown small, as a screenshot would
 * be (Shot). Stillwater, a meditation and sleep app, on its Today: the
 * sidebar, a search, good morning over a dawn with today's session to begin,
 * what to carry on with, the week's minutes, how you feel, what's next and
 * the sound playing.
 * Its other way, by night: good evening over a dusk, the moon up.
 */

export type AppTone = 'day' | 'night'

const NAV = [
  { name: 'Today', icon: 'M4 11.5 12 5l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5h-5v5H5a1 1 0 0 1-1-1Z' },
  { name: 'Explore', icon: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm3.5 5.5-2 5-5 2 2-5Z' },
  { name: 'Sleep', icon: 'M19 14.5A7.5 7.5 0 0 1 9.5 5a7.5 7.5 0 1 0 9.5 9.5Z' },
  { name: 'Breathe', icon: 'M3 9h11a3 3 0 1 0-3-3M3 13h15a3 3 0 1 1-3 3M3 17h7' },
  { name: 'Journal', icon: 'M6 4h11a1 1 0 0 1 1 1v15H7a2 2 0 0 1-2-2V5a1 1 0 0 1 1-1Zm3 4h6M9 12h6' },
  { name: 'Progress', icon: 'M5 19V11M10 19V6M15 19v-5M20 19V9' },
]
const COLLECTIONS = [
  { name: 'Morning ritual', count: 12, tint: '#f4a07a' },
  { name: 'Wind down', count: 8, tint: '#8f86d9' },
  { name: 'Deep focus', count: 5, tint: '#7fb8a4' },
  { name: 'Kind to yourself', count: 9, tint: '#e9a6c8' },
]
const CONTINUE = [
  { title: 'Body scan for busy days', by: 'Inès Moreau', long: '10 min', done: 0.62, art: 'a' },
  { title: 'Walking in the rain', by: 'Theo Park', long: '14 min', done: 0.3, art: 'b' },
  { title: 'Letting the day settle', by: 'Ama Owusu', long: '8 min', done: 0.85, art: 'c' },
]
const WEEK = [
  ['M', 14],
  ['T', 9],
  ['W', 18],
  ['T', 12],
  ['F', 6],
  ['S', 21],
  ['S', 6],
] as const
const MOODS = [
  ['Calm', '#7fb8a4'],
  ['Bright', '#f4c06a'],
  ['Okay', '#c9c4f2'],
  ['Tired', '#a9a2b5'],
  ['Restless', '#f4a07a'],
] as const
const NEXT = {
  day: [
    ['12:30', 'Midday reset', '3 min'],
    ['18:00', 'Unwind after work', '10 min'],
    ['22:15', 'Sleep story: The night ferry', '24 min'],
  ],
  night: [
    ['22:15', 'Sleep story: The night ferry', '24 min'],
    ['22:40', 'Rain on a tin roof', '45 min'],
    ['07:00', 'Soft start', '4 min'],
  ],
} as const

/** The sound playing, as its waveform: how loud each moment is, in shares of the tallest. */
const WAVE = [30, 52, 40, 70, 58, 86, 64, 44, 72, 90, 60, 38, 54, 78, 66, 48, 34, 58, 74, 50, 36, 62, 46, 30, 42, 56, 38, 28]

const Icon = ({ d }: { d: string }) => (
  <svg viewBox="0 0 24 24" aria-hidden="true">
    <path d={d} />
  </svg>
)

function Screen({ tone }: { tone: AppTone }) {
  const day = tone === 'day'
  return (
    <div className={a.app} data-tone={tone}>
      <aside className={a.side}>
        <div className={a.brand}>
          <i />
          Stillwater
        </div>
        <div className={a.nav}>
          {NAV.map((n, i) => (
            <span key={n.name} data-on={i === 0 || undefined}>
              <Icon d={n.icon} />
              {n.name}
            </span>
          ))}
        </div>
        <p className={a.label}>Collections</p>
        <div className={a.collections}>
          {COLLECTIONS.map((c) => (
            <span key={c.name}>
              <i style={{ background: c.tint }} />
              {c.name}
              <small>{c.count}</small>
            </span>
          ))}
        </div>
        <div className={a.streak}>
          <b>12 days</b>
          <span>in a row. Keep it gentle.</span>
          <span className={a.dots}>
            {[0, 1, 2, 3, 4, 5, 6].map((d) => (
              <i key={d} data-on={d < 5 || undefined} />
            ))}
          </span>
        </div>
        <div className={a.me}>
          <i className={a.face} />
          <span>
            <b>Mara Lind</b>
            <small>Member since March</small>
          </span>
        </div>
      </aside>

      <main className={a.main}>
        <div className={a.top}>
          <span className={a.search}>
            <Icon d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14Zm9 16-4-4" />
            Search sessions, teachers, sounds
            <kbd>⌘K</kbd>
          </span>
          <span className={a.bell}>
            <Icon d="M6 16V11a6 6 0 1 1 12 0v5l1.5 2h-15ZM10 20.5h4" />
            <i />
          </span>
          <i className={a.face} />
        </div>

        <div className={a.grid}>
          <div className={a.col}>
            <section className={a.hero}>
              <svg className={a.scene} viewBox="0 0 800 300" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <circle className={a.orb} cx="610" cy={day ? 110 : 80} r={day ? 46 : 30} />
                <path className={a.far} d="M0 200C120 160 220 175 330 190s250-40 470-10V300H0Z" />
                <path className={a.mid} d="M0 235c140-40 260-10 380 5s260-45 420-20V300H0Z" />
                <path className={a.near} d="M0 270c160-30 320-5 470 0s230-25 330-15V300H0Z" />
              </svg>
              <div className={a.words}>
                <small>{day ? 'Thursday, 11 December' : 'Thursday evening'}</small>
                <b>{day ? 'Good morning, Mara' : 'Good evening, Mara'}</b>
                <span>{day ? 'Today’s session · Soft Start with Inès · 4 min' : 'Tonight · Slow Down with Theo · 12 min'}</span>
                <span className={a.buttons}>
                  <em>
                    <svg viewBox="0 0 24 24" aria-hidden="true">
                      <path d="M8 5.5v13l10.5-6.5Z" />
                    </svg>
                    Begin
                  </em>
                  <em>Save for later</em>
                </span>
              </div>
              <span className={a.ring}>
                <svg viewBox="0 0 36 36" aria-hidden="true">
                  <circle cx="18" cy="18" r="15" />
                  <circle cx="18" cy="18" r="15" pathLength={100} strokeDasharray="71 100" />
                </svg>
                <span>
                  <b>71%</b>
                  <small>of this week’s goal</small>
                </span>
              </span>
            </section>

            <div className={a.row}>
              <h4>Carry on where you left off</h4>
              <small>See all</small>
            </div>
            <div className={a.cards}>
              {CONTINUE.map((c) => (
                <div key={c.title} className={a.card}>
                  <i className={a.art} data-art={c.art} />
                  <b>{c.title}</b>
                  <span>
                    {c.by} · {c.long}
                  </span>
                  <span className={a.bar}>
                    <i style={{ width: `${c.done * 100}%` }} />
                  </span>
                </div>
              ))}
            </div>
          </div>

          <div className={a.rail}>
            <section className={a.panel}>
              <div className={a.row}>
                <h4>This week</h4>
                <small>86 min</small>
              </div>
              <div className={a.chart}>
                {WEEK.map(([d, m], i) => (
                  <span key={i} data-on={i === 3 || undefined}>
                    <i style={{ height: `${(m / 21) * 100}%` }} />
                    <small>{d}</small>
                  </span>
                ))}
              </div>
            </section>
            <section className={a.panel}>
              <h4>How are you feeling?</h4>
              <div className={a.moods}>
                {MOODS.map(([name, tint], i) => (
                  <span key={name} data-on={i === 0 || undefined}>
                    <i style={{ background: tint }} />
                    {name}
                  </span>
                ))}
              </div>
            </section>
            <section className={a.panel}>
              <h4>Up next</h4>
              <div className={a.next}>
                {NEXT[tone].map(([at, what, long]) => (
                  <span key={what}>
                    <time>{at}</time>
                    <b>{what}</b>
                    <small>{long}</small>
                  </span>
                ))}
              </div>
            </section>
            <section className={a.player}>
              <i className={a.cover} />
              <span className={a.playing}>
                <b>{day ? 'Morning birdsong' : 'Rain on a tin roof'}</b>
                <small>Sounds · playing</small>
                <span className={a.wave}>
                  {WAVE.map((h, i) => (
                    <i key={i} style={{ height: `${h}%` }} data-on={i < 15 || undefined} />
                  ))}
                </span>
              </span>
              <em>
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M8 5h3v14H8zM13 5h3v14h-3z" />
                </svg>
              </em>
            </section>
          </div>
        </div>
      </main>
    </div>
  )
}

/** The screen, shown at the board's width. */
export function AppScreen({ tone }: { tone: AppTone }) {
  return (
    <Shot w={1280} h={860} maxScale={1} label="Stillwater, a meditation app, on its Today screen">
      <Screen tone={tone} />
    </Shot>
  )
}
