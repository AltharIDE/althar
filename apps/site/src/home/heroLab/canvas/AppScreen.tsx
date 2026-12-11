import { useId } from 'react'

import { Shot } from '../../bodies/kit/Shot'
import a from './AppScreen.module.css'

/*
 * PROTOTYPE (heroLab): an app's screen on the design section's wall, as a
 * designer would have one there: a whole screen, laid out at a laptop's
 * size (1120 by 760) and shown small, as a screenshot would be (Shot). Stillwater, a meditation and sleep app, on its Today: the
 * sidebar, a search, good morning over a dawn on a lake, the sun coming up
 * between the hills, with today's session to begin,
 * what to carry on with, the week's minutes, how you feel, what's next and
 * the sound playing.
 * Its other way, by night: good evening, the moon up over the lake, stars.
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

/** Stars over the lake at night: where each is, and how large. */
const STARS = [
  [40, 30, 1.4],
  [92, 64, 1],
  [150, 22, 1.2],
  [210, 52, 0.9],
  [262, 18, 1.5],
  [318, 70, 1],
  [372, 34, 1.2],
  [430, 14, 0.9],
  [470, 58, 1.3],
  [520, 26, 1],
  [660, 40, 1.4],
  [706, 82, 1],
  [748, 24, 1.2],
  [790, 60, 0.9],
  [120, 110, 0.9],
  [560, 120, 1],
] as const

/** A pine on the far shore, its foot at x, y, as tall as h. */
const pine = (x: number, y: number, h: number) =>
  `M${x} ${y - h}L${x + h * 0.22} ${y - h * 0.55}H${x + h * 0.12}L${x + h * 0.3} ${y - h * 0.2}H${x + h * 0.06}V${y}H${x - h * 0.06}V${y - h * 0.2}H${x - h * 0.3}L${x - h * 0.12} ${y - h * 0.55}H${x - h * 0.22}Z`
const PINES = [pine(652, 316, 40), pine(674, 308, 58), pine(696, 304, 46), pine(716, 300, 64)].join('')

/** The hills, far and nearer, a gap between them where the sun comes up. */
const FAR =
  'M100 252V190L150 140L198 168L240 150L300 194L352 176L410 202L470 168L526 192L574 214L614 228L650 212L690 180L740 150L760 160V252Z'
const MID_LEFT = 'M100 252V206L130 214L200 192L268 232L330 222L384 252Z'
const MID_RIGHT = 'M670 252L716 226L760 212V252Z'

/** Good morning over a dawn on a lake, or good evening under the moon: the sky, the glow, the hills, the mist, the water and what it gives back. */
function Scene({ day }: { day: boolean }) {
  const id = useId()
  const sun = day ? { x: 628, y: 218, r: 40 } : { x: 636, y: 124, r: 22 }
  return (
    <svg className={a.scene} viewBox="120 0 580 380" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <defs>
        <linearGradient id={`${id}sky`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" className={a.s1} />
          <stop offset="0.42" className={a.s2} />
          <stop offset="0.72" className={a.s3} />
          <stop offset="1" className={a.s4} />
        </linearGradient>
        <radialGradient id={`${id}glow`}>
          <stop offset="0" className={a.g1} />
          <stop offset="1" className={a.g2} />
        </radialGradient>
        <linearGradient id={`${id}lake`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" className={a.l1} />
          <stop offset="1" className={a.l2} />
        </linearGradient>
        <linearGradient id={`${id}shade`} x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" className={a.h1} />
          <stop offset="0.62" className={a.h2} />
        </linearGradient>
        <filter id={`${id}soft`} x="-20%" y="-200%" width="140%" height="500%">
          <feGaussianBlur stdDeviation="9" />
        </filter>
      </defs>
      <rect x="100" width="660" height="252" fill={`url(#${id}sky)`} />
      {!day && STARS.map(([x, y, r]) => <circle key={`${x}${y}`} className={a.star} cx={x} cy={y} r={r} />)}
      <circle cx={sun.x} cy={sun.y} r={day ? 190 : 120} fill={`url(#${id}glow)`} />
      <circle className={a.orb} cx={sun.x} cy={sun.y} r={sun.r} />
      <g className={a.cloud}>
        <rect x="100" y="104" width="200" height="7" rx="3.5" />
        <rect x="150" y="118" width="130" height="5" rx="2.5" />
        <rect x="560" y="150" width="170" height="6" rx="3" />
        <rect x="610" y="162" width="100" height="4" rx="2" />
      </g>
      {day && <path className={a.bird} d="M420 74q7-6 12 0q5-6 12 0M456 90q5-4 9 0q4-4 9 0" />}
      <path className={a.far} d={FAR} />
      <path className={a.mid} d={MID_LEFT} />
      <path className={a.mid} d={MID_RIGHT} />
      <rect x="100" y="252" width="660" height="128" fill={`url(#${id}lake)`} />
      <g className={a.mirror} transform="matrix(1 0 0 -1 0 504)">
        <path d={FAR} />
        <path d={MID_LEFT} />
        <path d={MID_RIGHT} />
      </g>
      <g className={a.shine}>
        <rect x={sun.x - 50} y="260" width="100" height="4" rx="2" />
        <rect x={sun.x - 34} y="272" width="68" height="3.5" rx="1.75" />
        <rect x={sun.x - 22} y="286" width="44" height="3" rx="1.5" />
        <rect x={sun.x - 12} y="302" width="24" height="2.5" rx="1.25" />
      </g>
      <ellipse className={a.mist} cx="430" cy="250" rx="360" ry="12" filter={`url(#${id}soft)`} />
      <path className={a.near} d="M760 380V290C720 284 680 296 656 310C640 322 632 348 630 380Z" />
      <path className={a.near} d={PINES} />
      <rect x="100" width="660" height="380" fill={`url(#${id}shade)`} />
    </svg>
  )
}

/** A session's picture, drawn: a morning in the woods, rain at sea, or the moon over the hills. */
function Art({ kind }: { kind: string }) {
  return (
    <svg className={a.art} data-art={kind} viewBox="0 0 200 120" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      {kind === 'a' && (
        <>
          <circle cx="138" cy="50" r="17" fill="#fff4d6" />
          <path d="M0 120V78C40 62 80 70 120 82S180 74 200 70V120Z" fill="#8cc6a0" />
          <path d="M0 120V94C50 84 110 88 200 98V120Z" fill="#2f7460" />
          <path d="M26 98l9-26 9 26ZM42 100l11-34 11 34ZM160 104l8-22 8 22ZM172 106l10-30 10 30Z" fill="#1b4a3e" />
        </>
      )}
      {kind === 'b' && (
        <>
          <path d="M20 40c8-14 30-14 38-2 10-8 28-4 30 8H14c0-3 2-5 6-6Z" fill="#dfe6ff" opacity="0.8" />
          <path d="M0 120V82C50 76 120 86 200 80V120Z" fill="#26397e" />
          <path d="M0 96C50 90 120 100 200 94" stroke="#7d93d6" strokeWidth="2" fill="none" />
          <path
            d="M40 50l-8 20M70 46l-8 20M100 52l-8 20M130 44l-8 20M160 50l-8 20M186 46l-8 20M58 64l-6 14M118 62l-6 14M172 66l-6 14"
            stroke="#fff"
            strokeOpacity="0.5"
            strokeWidth="1.6"
            strokeLinecap="round"
          />
        </>
      )}
      {kind === 'c' && (
        <>
          <circle cx="58" cy="40" r="13" fill="#ffe9c9" />
          <circle cx="130" cy="22" r="1.2" fill="#fff" />
          <circle cx="164" cy="44" r="1" fill="#fff" />
          <circle cx="100" cy="56" r="0.9" fill="#fff" />
          <path d="M0 120V84C40 70 90 74 130 86S180 80 200 76V120Z" fill="#7a3f73" />
          <path d="M0 120V100C60 90 120 96 200 104V120Z" fill="#2c1a40" />
        </>
      )}
    </svg>
  )
}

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
          <span className={a.plus}>Try Plus</span>
          <span className={a.bell}>
            <Icon d="M6 16V11a6 6 0 1 1 12 0v5l1.5 2h-15ZM10 20.5h4" />
            <i />
          </span>
          <i className={a.face} />
        </div>

        <div className={a.grid}>
          <div className={a.col}>
            <section className={a.hero}>
              <Scene day={day} />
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
                  <span className={a.pic}>
                    <Art kind={c.art} />
                    <small>{c.long}</small>
                  </span>
                  <b>{c.title}</b>
                  <span>{c.by}</span>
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
              <span className={a.cover}>
                <Art kind={day ? 'a' : 'b'} />
              </span>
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
    <Shot w={1120} h={760} maxScale={1} label="Stillwater, a meditation app, on its Today screen">
      <Screen tone={tone} />
    </Shot>
  )
}
