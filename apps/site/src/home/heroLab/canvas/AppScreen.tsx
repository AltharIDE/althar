import { Shot } from '../../bodies/kit/Shot'
import earth from './art/earth.webp'
import fuji from './art/fuji.webp'
import a from './AppScreen.module.css'

/*
 * PROTOTYPE (heroLab): an app's screen on the design section's wall, as a
 * designer would have one there: a whole window, laid out at a laptop's size
 * (1120 by 760) and shown small, as a screenshot would be (Shot). A music
 * app on a Mac, open at the album the record's sleeve on the wall is for,
 * Low Orbit's Earthset (Piece.tsx), with its songs, what plays next and the
 * song playing; kept to the wall's own colours (its swatches: Prussian, Foam
 * and Persimmon), its covers its photographs or drawn in them.
 * Its other way: the same, in the dark.
 */

export type AppTone = 'light' | 'dark'

/** A cover: the album's photograph, the red Fuji, or one drawn in the wall's colours. */
type Cover = 'earth' | 'fuji' | 'tide' | 'sun' | 'rings' | 'hours' | 'four' | 'dots' | 'half'

const LIBRARY = [
  { name: 'Home', icon: 'M4 11.5 12 5l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5h-5v5H5a1 1 0 0 1-1-1Z' },
  { name: 'Browse', icon: 'M4.5 4.5h6v6h-6zM13.5 4.5h6v6h-6zM4.5 13.5h6v6h-6zM13.5 13.5h6v6h-6z' },
  {
    name: 'Radio',
    icon: 'M12 10.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3ZM8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M6 6a8.5 8.5 0 0 0 0 12M18 6a8.5 8.5 0 0 1 0 12',
  },
]
const MINE = [
  { name: 'Recently Added', icon: 'M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16Zm0 4v4l2.8 1.8' },
  { name: 'Artists', icon: 'M12 4.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7ZM5.5 19.5a6.5 6.5 0 0 1 13 0' },
  { name: 'Albums', icon: 'M4.5 7.5h12v12h-12zM7.5 4.5h12v12' },
  { name: 'Songs', icon: 'M9 17.5V6.5l10-2v11M9 17.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0ZM19 15.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z' },
]
const PLAYLISTS: [string, Cover][] = [
  ['Night drive', 'rings'],
  ['Studio, mornings', 'four'],
  ['Sunday slow', 'sun'],
  ['Field recordings', 'tide'],
  ['For the boat', 'hours'],
  ['Late, quiet', 'dots'],
]

/** Earthset's songs, and which is playing. */
const SONGS = [
  ['Perigee', '4:12'],
  ['Terminator Line', '5:48'],
  ['Earthset', '6:20'],
  ['Lamp Room', '3:56'],
  ['Long Shadow', '4:41'],
  ['Albedo', '5:03'],
  ['Quiet Crater', '2:58'],
  ['Lagrange', '7:15'],
  ['Return Window', '4:30'],
] as const
const PLAYING = 2

const NEXT: [string, string, Cover][] = [
  ['Red Mountain', 'Low Orbit', 'fuji'],
  ['Tidal Lines', 'Halden', 'tide'],
  ['Persimmon', 'Mirela Sand', 'sun'],
  ['Orbits', 'The Quiet Fleet', 'rings'],
  ['Small Hours', 'Okabe', 'hours'],
  ['Four Rooms', 'Field Notes Ensemble', 'four'],
  ['Night Ferry', 'Mirela Sand', 'dots'],
  ['Salt', 'Okabe', 'half'],
]

const Icon = ({ d }: { d: string }) => (
  <svg viewBox="0 0 24 24" aria-hidden="true">
    <path d={d} />
  </svg>
)

const Art = ({ cover, className }: { cover: Cover; className?: string }) =>
  cover === 'earth' || cover === 'fuji' ? (
    <img className={className} src={cover === 'earth' ? earth : fuji} alt="" loading="lazy" />
  ) : (
    <i className={className} data-cover={cover} />
  )

function Screen({ tone }: { tone: AppTone }) {
  return (
    <div className={a.app} data-tone={tone}>
      <aside className={a.side}>
        <span className={a.lights}>
          <i />
          <i />
          <i />
        </span>
        <span className={a.search}>
          <Icon d="M11 5a6 6 0 1 0 0 12 6 6 0 0 0 0-12Zm8.5 14.5-4.2-4.2" />
          Search
        </span>
        <div className={a.list}>
          {LIBRARY.map((n) => (
            <span key={n.name}>
              <Icon d={n.icon} />
              {n.name}
            </span>
          ))}
        </div>
        <p className={a.label}>Library</p>
        <div className={a.list}>
          {MINE.map((n) => (
            <span key={n.name} data-on={n.name === 'Albums' || undefined}>
              <Icon d={n.icon} />
              {n.name}
            </span>
          ))}
        </div>
        <p className={a.label}>Playlists</p>
        <div className={a.list}>
          {PLAYLISTS.map(([name, cover]) => (
            <span key={name}>
              <Art cover={cover} className={a.tiny} />
              {name}
            </span>
          ))}
        </div>
      </aside>

      <main className={a.main}>
        <div className={a.bar}>
          <span className={a.back}>
            <Icon d="M14.5 6 8.5 12l6 6" />
            <Icon d="M9.5 6l6 6-6 6" />
          </span>
          <span className={a.crumbs}>Albums</span>
        </div>

        <section className={a.album}>
          <Art cover="earth" className={a.cover} />
          <div className={a.about}>
            <small>Album</small>
            <h3>Earthset</h3>
            <b>Low Orbit</b>
            <span className={a.meta}>
              Ambient · 2026 · <em>Lossless</em>
            </span>
            <p>Nine pieces made from the hum of a lighthouse’s lamp room, slowed until it sounds like weather.</p>
            <span className={a.actions}>
              <em>
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M8 5.5v13l10.5-6.5Z" />
                </svg>
                Play
              </em>
              <em>Shuffle</em>
              <i>
                <Icon d="M12 19s-7-4.4-7-9.5A3.8 3.8 0 0 1 12 7.6a3.8 3.8 0 0 1 7 1.9C19 14.6 12 19 12 19Z" />
              </i>
              <i>
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <circle cx="6" cy="12" r="1.6" />
                  <circle cx="12" cy="12" r="1.6" />
                  <circle cx="18" cy="12" r="1.6" />
                </svg>
              </i>
            </span>
          </div>
        </section>

        <div className={a.songs}>
          {SONGS.map(([name, long], i) => (
            <span key={name} data-on={i === PLAYING || undefined}>
              {i === PLAYING ? (
                <span className={a.eq}>
                  <i />
                  <i />
                  <i />
                </span>
              ) : (
                <small>{i + 1}</small>
              )}
              <b>{name}</b>
              <small>{long}</small>
            </span>
          ))}
          <small className={a.foot}>9 songs, 44 minutes · ℗ 2026 Low Orbit, under licence to Tide Tables</small>
        </div>
      </main>

      <aside className={a.queue}>
        <div className={a.head}>
          <h4>Playing Next</h4>
          <small>Clear</small>
        </div>
        <div className={a.next}>
          {NEXT.map(([name, by, cover]) => (
            <span key={name}>
              <Art cover={cover} className={a.thumb} />
              <span>
                <b>{name}</b>
                <small>{by}</small>
              </span>
            </span>
          ))}
        </div>
        <div className={a.auto}>
          <span>
            <b>Autoplay</b>
            <small>Similar music plays when your queue ends.</small>
          </span>
          <i />
        </div>
      </aside>

      <footer className={a.player}>
        <span className={a.now}>
          <Art cover="earth" className={a.thumb} />
          <span>
            <b>Earthset</b>
            <small>Low Orbit</small>
          </span>
        </span>
        <span className={a.controls}>
          <span className={a.buttons}>
            <Icon d="M4 7h3.5c4 0 5 10 9 10H20M4 17h3.5c1.6 0 2.7-1.6 3.6-3.6M14.2 9.6C15 8.2 15.6 7 16.5 7H20M18 4.5 20.5 7 18 9.5M18 14.5l2.5 2.5-2.5 2.5" />
            <svg viewBox="0 0 24 24" aria-hidden="true" className={a.fill}>
              <path d="M6 6h2v12H6zM9.5 12 19 6v12Z" />
            </svg>
            <span className={a.pause}>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M7.5 5h3v14h-3zM13.5 5h3v14h-3z" />
              </svg>
            </span>
            <svg viewBox="0 0 24 24" aria-hidden="true" className={a.fill}>
              <path d="M16 6h2v12h-2zM14.5 12 5 18V6Z" />
            </svg>
            <Icon d="M5 10V9a2 2 0 0 1 2-2h12l-3-3M19 14v1a2 2 0 0 1-2 2H5l3 3" />
          </span>
          <span className={a.time}>
            <small>2:41</small>
            <span className={a.track}>
              <i />
            </span>
            <small>6:20</small>
          </span>
        </span>
        <span className={a.end}>
          <Icon d="M5 6h14M5 12h9M5 18h6M17 15v5l3.5-2.5Z" />
          <Icon d="M4 6h16M4 12h16M4 18h10" />
          <Icon d="M5 10h3l4-4v12l-4-4H5Z M15.5 9.5a3.5 3.5 0 0 1 0 5" />
          <span className={a.track}>
            <i />
          </span>
        </span>
      </footer>
    </div>
  )
}

/** The window, shown at the board's width. */
export function AppScreen({ tone }: { tone: AppTone }) {
  return (
    <Shot w={1120} h={760} maxScale={1} label="A music app, open at Low Orbit’s album Earthset">
      <Screen tone={tone} />
    </Shot>
  )
}
